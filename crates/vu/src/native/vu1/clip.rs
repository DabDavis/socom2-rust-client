//! (lane vu1clip, N2) The clip path natively: the commands a visual's batch runs when its triangles (tag 2)
//! or lines (tag 4) may cross the view volume (`CVisual::VuBatchProgram`, decomp `vis_vu.cpp`: tag 2 when
//! `data_004B4EB0` is 0 and `m_1c == 3`, tag 4 otherwise), the continuations their lists end with (76
//! after a triangle's commands, 78 after a line's) and the subroutines they call: the triangle clipper
//! (1731, five planes through the edge clipper 1882 and the polygon closer 1874) and the line clipper
//! (1684, five planes through the segment clipper 1510).
//!
//! **The flow.** Tag 2 walks the batch's triangle records (each two quadwords: three vertex offsets and a
//! flag word); a record without flag bit 0 is skipped, one with it is clipped. A polygon left after the
//! clip is handed to the rest of the list (`b 876`: the commands after tag 2 transform, light and kick
//! it), which ends with tag 76: back into the triangle loop, the list's cursor reset from the `.y` word
//! of the quadword after it (`ilw.y vi14, 340(vi14)`: the count VuCommand wrote, the index of the first
//! command after tag 2). The last triangle ends the launch from inside the handler (`b 872`, the E bit),
//! so the list's end command is never reached. Tag 4 and 78 are the same for line strips, kicking each
//! clipped segment itself (`xgkick` of qw 423).
//!
//! **Timing** (`vu --example plan_dump`, the recordings' 140,000 launches; every pair here met one timing
//! fact on every path):
//!
//! * The edge clipper's FMANDs read the MAC of the FMAC four pairs before: 1900 sees 1896's (the new
//!   vertex's distance, `addw.z` after a three-cycle stall), 1903 sees 1899's (the previous vertex's). The
//!   segment clipper's, laid out the same way, likewise: 1525 sees 1521's, 1531 sees 1527's.
//! * The plane tests' branches read **vi08's value from before the two pairs that compute the plane's
//!   bit** (`analyzeBranchVI`: the pair just before the branch wrote it, and so did the one before that,
//!   within four cycles). In the triangle clipper that older value is a buffer address (40 or 76), never
//!   0, so every plane is clipped whatever 27.x says. In the line clipper it is the bit of the PREVIOUS
//!   plane -- and for the first plane vi08 as the clipper was entered with it, because 1686's `iand`
//!   stalls two cycles on 1684's ILW and so 1685 is still within the four cycles -- except at 1713 on the
//!   path through 1710, whose delay slot (1711) starts the history afresh: there the value is 1711's 8.
//! * Q: each DIV's quotient is read only after it lands (1919 after `waitq`; 1937 eleven pairs after 1907;
//!   1544 after `waitq`), and no launch or handler ends with one in flight, so Q is simply the newest
//!   quotient.
//! * Two branches sit in a `bal`'s delay slot (1767, 1791): taken, the subroutine's first pair (1874) runs as
//!   their delay slot and the clipper returns.
//!
//! **Registers**: every VF, VI, ACC lane, Q, MAC and CLIP the pairs write is written here, the dead ones
//! included (the link registers vi02/vi15, the plane registers vf28/vf30, the scratch vf25-27); MAC is the
//! last FMAC's flags on the path taken, written where a routine leaves. Floats are [`hw`]'s four-lane forms
//! (the interpreter's own), nothing simplified (`vf21 + vf00.x` is computed: DAZ and -0).

#![allow(clippy::needless_range_loop)]

use super::{Cx, LOOP, Next};
use crate::core::{MAX_STEPS, kick};
use crate::float as fl;
use crate::float::hw;

type V = [u32; 4];

const Z: u32 = 2;
const W: u32 = 1;
const XYZ: u32 = 14;
const YZ: u32 = 6;
const YZW: u32 = 7;
const XYZW: u32 = 15;

/// The jump-table entries (`884 + tag`).
pub const TAG2: u32 = 886;
pub const TAG4: u32 = 888;
pub const TAG76: u32 = 960;
pub const TAG78: u32 = 962;

/// (negative controls) A planted fault, for `tests/native_plant.rs`: 0 none (the default, and the only value
/// outside that test); 1 the edge clipper's first FMAND reads the previous vertex's MAC (1899's, not 1896's);
/// 2 the triangle clipper honours 27.x's plane bits (the branches read vi08's NEW value); 3 the line clipper's
/// first plane test reads vi08 as 1685 left it (the stall at 1686 ignored); 4 the 1767 branch-in-delay-slot
/// skips 1874's load; 5 the end MAC is 1903's rather than 1904's on the paths that return early. Read once
/// a handler.
#[doc(hidden)]
pub static PLANT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

fn plant() -> u8 {
    PLANT.load(std::sync::atomic::Ordering::Relaxed)
}

/// MAC's bits for a result on a dest (zero bits 3..0, sign bits 7..4, x first), as the interpreter's.
#[inline(always)]
fn mac_of(v: V, d: u32) -> u32 {
    fl::mac4(v) & (d | d << 4)
}

#[inline(always)]
fn bc(v: V, c: usize) -> V {
    [v[c]; 4]
}

/// The lanes of `v` on dest `d` over `into`.
#[inline(always)]
fn put(into: &mut V, d: u32, v: V) {
    for c in 0..4 {
        if d & (8 >> c) != 0 {
            into[c] = v[c];
        }
    }
}

/// A quadword address as the interpreter forms it (masked to data memory), in words.
#[inline(always)]
fn qa(base: i32) -> usize {
    ((base & 1023) * 4) as usize
}

/// A VI as an address base (`sx16`).
#[inline(always)]
fn sx(v: u32) -> i32 {
    v as u16 as i16 as i32
}

impl Cx<'_> {
    #[inline(always)]
    fn vi(&self, r: usize) -> u32 {
        self.s.vi[r]
    }
    #[inline(always)]
    fn set_vi(&mut self, r: usize, v: u32) {
        debug_assert!(r != 0);
        self.s.vi[r] = v & 0xFFFF;
    }
    #[inline(always)]
    fn vf(&self, r: usize) -> V {
        self.s.vf[r]
    }
    /// `ilw.c vit, imm(vis)`.
    #[inline(always)]
    fn ilw(&self, base: usize, imm: i32, c: usize) -> u32 {
        self.m[qa(sx(self.s.vi[base]) + imm) + c] & 0xFFFF
    }
    /// `isw.c vit, imm(vis)` (one lane).
    #[inline(always)]
    fn isw(&mut self, base: usize, imm: i32, c: usize, v: u32) {
        let a = qa(sx(self.s.vi[base]) + imm);
        self.m[a + c] = v & 0xFFFF;
    }
    /// `lq.xyzw` from a quadword.
    #[inline(always)]
    fn lq(&self, base: usize, imm: i32) -> V {
        let a = qa(sx(self.s.vi[base]) + imm);
        [self.m[a], self.m[a + 1], self.m[a + 2], self.m[a + 3]]
    }
    /// `sq.dest` to a quadword.
    #[inline(always)]
    fn sq(&mut self, base: usize, imm: i32, d: u32, v: V) {
        let a = qa(sx(self.s.vi[base]) + imm);
        for c in 0..4 {
            if d & (8 >> c) != 0 {
                self.m[a + c] = v[c];
            }
        }
    }
    /// `lqi.xyzw vf, (vi++)`: the load, the VI stepped.
    #[inline(always)]
    fn lqi(&mut self, r: usize) -> V {
        let a = qa(self.s.vi[r] as i32);
        self.set_vi(r, self.s.vi[r] + 1);
        [self.m[a], self.m[a + 1], self.m[a + 2], self.m[a + 3]]
    }
    /// `sqi.xyzw vf, (vi++)`.
    #[inline(always)]
    fn sqi(&mut self, r: usize, v: V) {
        let a = qa(self.s.vi[r] as i32);
        self.m[a..a + 4].copy_from_slice(&v);
        self.set_vi(r, self.s.vi[r] + 1);
    }
    fn runaway(&self) -> Result<(), super::Refusal> {
        if self.steps > MAX_STEPS as u64 {
            Err(super::Refusal::Runaway)
        } else {
            Ok(())
        }
    }
}

// ---------------------------------------------------------------------------------------------------
// tag 2 / 76: triangles

/// Tag 2 (886 `b 1006`): the batch's triangle list. 1006 `ilw.x vi15, 2(vi01)` (the list's offset) and
/// 1007 `ilw.w vi12, 2(vi01)` (its count), 1010 `iadd vi15, vi15, vi01`; then the loop at 1011.
pub fn tag2(cx: &mut Cx) -> Result<Next, super::Refusal> {
    cx.steps += 2; // 886, 887
    let v = cx.ilw(1, 2, 0);
    cx.set_vi(15, v);
    let v = cx.ilw(1, 2, 3);
    cx.set_vi(12, v);
    cx.set_vi(15, cx.vi(15) + cx.vi(1)); // 1008, 1009 NOP/NOP; 1010
    cx.steps += 5;
    triangles(cx, false)
}

/// Tag 76 (960 `b 1049`): back from a clipped triangle's commands to the next triangle.
pub fn tag76(cx: &mut Cx) -> Result<Next, super::Refusal> {
    cx.steps += 2; // 960, 961
    triangles(cx, true)
}

/// 1011-1057: per triangle record, from 1011 (or from 1049, the next one, when `next`).
fn triangles(cx: &mut Cx, mut next: bool) -> Result<Next, super::Refusal> {
    loop {
        if !next {
            cx.set_vi(3, cx.vi(1) + 4); // 1011 iaddiu vi03, vi01, 4: the vertices
            cx.set_vi(11, 1); // 1012
            let w = cx.ilw(15, 0, 3); // 1013 ilw.w vi13, 0(vi15): the flags
            cx.set_vi(13, w);
            let a = cx.ilw(15, 0, 0); // 1014-1016: the three vertex offsets
            cx.set_vi(5, a);
            let b = cx.ilw(15, 0, 1);
            cx.set_vi(6, b);
            let c = cx.ilw(15, 0, 2);
            cx.set_vi(7, c);
            cx.set_vi(11, cx.vi(13) & cx.vi(11)); // 1017
            cx.set_vi(15, cx.vi(15) + 2); // 1018 iaddi vi15, vi15, 2
            // 1019 ibeq vi11, vi00, 1049 (vi11 current: 1018 wrote another VI); 1020 its delay slot,
            // isw.z vi15, 329(vi00): the cursor kept (vi15 is the clipper's link)
            let v15 = cx.vi(15);
            cx.isw(0, 329, 2, v15);
            cx.steps += 10;
            if cx.vi(11) != 0 {
                cx.set_vi(11, 2); // 1021
                cx.set_vi(13, cx.vi(13) & cx.vi(11)); // 1022
                let v13 = cx.vi(13);
                cx.isw(0, 112, 3, v13); // 1023 isw.w vi13, 112(vi00)
                cx.set_vi(5, cx.vi(3) + cx.vi(5)); // 1024
                cx.s.vf[17] = cx.lq(5, 0); // 1025-1027
                cx.s.vf[18] = cx.lq(5, 1);
                cx.s.vf[19] = cx.lq(5, 2);
                cx.set_vi(6, cx.vi(3) + cx.vi(6)); // 1028
                cx.s.vf[26] = cx.lq(6, 0); // 1029-1031
                cx.s.vf[27] = cx.lq(6, 1);
                cx.s.vf[28] = cx.lq(6, 2);
                cx.set_vi(7, cx.vi(3) + cx.vi(7)); // 1032
                cx.s.vf[29] = cx.lq(7, 0); // 1033-1035
                cx.s.vf[30] = cx.lq(7, 1);
                cx.s.vf[31] = cx.lq(7, 2);
                cx.set_vi(10, 3); // 1036
                cx.set_vi(11, 3); // 1037
                cx.set_vi(15, 1040); // 1038 bal vi15, 1731; 1039 NOP/NOP
                cx.steps += 19;
                clip_triangle(cx)?;
                // 1040 ibeq vi10, vi00, 1049; 1041 NOP/NOP (the return's delay slot just before: vi10 current)
                cx.steps += 2;
                if cx.vi(10) != 0 {
                    // 1042-1046: the GIF tag at 112, NLOOP the polygon's vertices with EOP, the rest
                    // from the batch's own (vi01's .yz)
                    let g = cx.lq(1, 0);
                    cx.set_vi(11, cx.vi(10) + 32767);
                    cx.set_vi(11, cx.vi(11) + 1);
                    let v11 = cx.vi(11);
                    cx.isw(0, 112, 0, v11);
                    cx.sq(0, 112, YZ, g);
                    cx.s.vf[22] = g;
                    cx.steps += 7; // .. 1047 b 876, 1048
                    return Ok(Next::Loop);
                }
            }
        }
        next = false;
        // 1049 iaddi vi12, vi12, -1; 1050 ilw.z vi15, 329(vi00); 1051 ibeq vi12, vi00, 1056 (1050 wrote
        // another VI: vi12 current); 1052 NOP/NOP
        cx.set_vi(12, cx.vi(12).wrapping_sub(1));
        let v = cx.ilw(0, 329, 2);
        cx.set_vi(15, v);
        cx.steps += 4;
        if cx.vi(12) == 0 {
            // 1056 b 872, 1057, 872 (the E bit), 873: the batch's end ends the launch
            cx.steps += 4;
            return Ok(Next::End(LOOP));
        }
        // 1053 ilw.y vi14, 340(vi14): the list's cursor back to the triangle's commands; 1054 b 1011, 1055
        let v = cx.ilw(14, 340, 1);
        cx.set_vi(14, v);
        cx.steps += 3;
        cx.runaway()?;
    }
}

/// A vertex through the matrix vf13-16 (`mulax/madday/maddaz.xyzw acc`, `maddw.xyzw` with vf00.w): ACC
/// after the third, the result.
#[inline(always)]
fn transform(cx: &Cx, v: V) -> (V, V) {
    let s = &cx.s;
    let acc = hw::mul4(s.vf[13], bc(v, 0));
    let acc = hw::madd4(acc, s.vf[14], bc(v, 1));
    let acc = hw::madd4(acc, s.vf[15], bc(v, 2));
    (acc, hw::madd4(acc, s.vf[16], bc(s.vf[0], 3)))
}

/// CLIPW.xyz: the clip flags shifted in.
#[inline(always)]
fn clipw(cx: &mut Cx, v: V) {
    let w = fl::cmp_value(v[3] & 0x7FFF_FFFF);
    let mut bits = 0u32;
    for (c, &a) in v.iter().take(3).enumerate() {
        let x = fl::cmp_value(a);
        if x > w {
            bits |= 1 << (2 * c);
        }
        if x < -w {
            bits |= 1 << (2 * c + 1);
        }
    }
    cx.s.clip = ((cx.s.clip << 6) | bits) & 0xFF_FFFF;
}

/// 1731-1873: the triangle (vf17-19, vf26-28, vf29-31: three quadwords a vertex) clipped against five
/// planes; vi10 the vertices left (0: none), the polygon in the buffer vi05 names (40 or 76).
fn clip_triangle(cx: &mut Cx) -> Result<(), super::Refusal> {
    // 1731-1742: the three positions transformed (vf23-25), each upper beside a lower that reads no
    // register it writes
    let v4 = cx.ilw(0, 27, 0); // 1731 ilw.x vi04, 27(vi00): the plane bits
    cx.set_vi(4, v4);
    cx.set_vi(5, 40); // 1732
    cx.set_vi(8, cx.vi(5)); // 1733
    cx.set_vi(6, 76); // 1734
    let (_, p0) = transform(cx, cx.vf(17));
    cx.s.vf[23] = p0;
    let (_, p1) = transform(cx, cx.vf(26));
    cx.s.vf[24] = p1;
    let (acc, p2) = transform(cx, cx.vf(29));
    cx.s.acc = acc;
    cx.s.vf[25] = p2;
    // 1735-1746: the vertices to 40..51, the first again at the end (the polygon closed)
    let v = [17, 18, 19, 26, 27, 28, 29, 30, 31, 17, 18, 19].map(|r| cx.vf(r));
    for (k, q) in v.into_iter().enumerate() {
        cx.sq(8, k as i32, XYZW, q);
    }
    clipw(cx, p0); // 1743
    clipw(cx, p1); // 1744
    clipw(cx, p2); // 1746
    // 1747 iaddiu vi08, vi00, 32; 1748 iand vi08, vi04, vi08; 1749 ibeq vi08, vi00, 1771 reads vi08 from
    // before 1747: 1733's 40, never 0 -- plane 1 is always clipped
    let old = cx.vi(8);
    cx.set_vi(8, cx.vi(4) & 32);
    if plant() == 2 && cx.vi(8) == 0 {
        return planted_skip(cx);
    }
    debug_assert!(old != 0);
    cx.s.vf[28] = cx.lq(0, 31); // 1750 (the delay slot) lq vf28, 31(vi00): the plane's point
    cx.s.vf[30] = cx.lq(0, 32); // 1751 lq vf30, 32(vi00): its normal
    cx.set_vi(8, cx.vi(5)); // 1752
    cx.set_vi(9, cx.vi(6)); // 1753
    cx.set_vi(10, 3); // 1754
    cx.set_vi(11, 0); // 1755
    cx.s.vf[21] = cx.lqi(8); // 1756-1758
    cx.s.vf[22] = cx.lqi(8);
    cx.s.vf[23] = cx.lqi(8);
    cx.steps += 28; // 1731-1758
    edges(cx, 1761);
    // 1765 iadd vi08, vi00, vi06; 1766 bal vi02, 1874; 1767 ibeq vi11, vi00, 1872 in its delay slot
    if !close_a(cx, 1768) {
        return Ok(());
    }
    // planes 2 and 3: 1771-1794, 1795-1819 (point 30, normals 33 and 34)
    plane_head(cx, 2, 33);
    edges(cx, 1785);
    if !close_a(cx, 1792) {
        return Ok(());
    }
    plane_head(cx, 1, 34);
    edges(cx, 1809);
    if !close_b(cx, 1816) {
        return Ok(());
    }
    // planes 4 and 5: 1820-1844, 1845-1869 (normals 35 and 36)
    plane_head(cx, 8, 35);
    edges(cx, 1834);
    if !close_b(cx, 1841) {
        return Ok(());
    }
    plane_head(cx, 4, 36);
    edges(cx, 1859);
    if !close_b(cx, 1866) {
        return Ok(());
    }
    cx.set_vi(8, cx.vi(5)); // 1870 iaddi vi08, vi05, 0
    cx.set_vi(10, cx.vi(11)); // 1871
    cx.steps += 4; // 1870, 1871, 1872 jr vi15, 1873
    Ok(())
}

/// (plant 2 only) The skip a branch reading vi08's new value would take: straight to the next plane's
/// head, the buffers unswapped. Not the game's path.
fn planted_skip(cx: &mut Cx) -> Result<(), super::Refusal> {
    cx.set_vi(10, 0);
    cx.steps += 4;
    Ok(())
}

/// A plane's head (1771-1782 and its copies): vi08 the plane's bit of 27.x (vi04), the branch past the
/// plane reading vi08 from before -- the buffer address the closer left (40 or 76), never 0 -- so the plane
/// is clipped; vf28 the point (30), vf30 the normal; the input polygon from vi05 to the output vi06.
fn plane_head(cx: &mut Cx, bit: u32, normal: i32) {
    let old = cx.vi(8);
    cx.set_vi(8, cx.vi(4) & bit);
    debug_assert!(old != 0);
    cx.s.vf[28] = cx.lq(0, 30);
    cx.s.vf[30] = cx.lq(0, normal);
    cx.set_vi(8, cx.vi(5));
    cx.set_vi(9, cx.vi(6));
    cx.set_vi(10, cx.vi(11));
    cx.set_vi(11, 0);
    cx.s.vf[21] = cx.lqi(8);
    cx.s.vf[22] = cx.lqi(8);
    cx.s.vf[23] = cx.lqi(8);
    cx.steps += 12;
}

/// The edge loop (1759-1764 and its copies): `bal vi02, 1882` per input vertex, vi10 counting down
/// (`isubiu`, then `ibne vi10, vi00` reading the current value: a NOP sits between). `link` is the bal's
/// return pc.
fn edges(cx: &mut Cx, link: u32) {
    loop {
        cx.set_vi(2, link); // bal vi02, 1882; its delay slot NOP/NOP
        cx.steps += 2;
        edge(cx);
        cx.set_vi(10, cx.vi(10).wrapping_sub(1)); // isubiu vi10, vi10, 1; NOP/NOP; ibne; NOP/NOP
        cx.steps += 4;
        if cx.vi(10) == 0 {
            return;
        }
    }
}

/// The closer after planes 1 and 2 (1765-1770, 1789-1794): `bal vi02, 1874` with `ibeq vi11, vi00, 1872`
/// IN ITS DELAY SLOT. With no vertex out (taken), 1874 runs as the ibeq's delay slot (vf21 loaded) and
/// the clipper returns (1872 jr vi15, 1873): false. Otherwise 1874 closes the output polygon and the
/// buffers swap (vi05 <-> vi06, vi08 the old output).
fn close_a(cx: &mut Cx, link: u32) -> bool {
    cx.set_vi(8, cx.vi(6)); // 1765 iadd vi08, vi00, vi06
    cx.set_vi(2, link); // 1766 bal vi02, 1874
    cx.steps += 3; // 1765-1767
    if cx.vi(11) == 0 {
        if plant() != 4 {
            cx.s.vf[21] = cx.lq(8, 0); // 1874 lq vf21, 0(vi08), as the ibeq's delay slot
        }
        cx.steps += 3; // 1874, 1872, 1873
        return false;
    }
    copy_first(cx);
    cx.set_vi(8, cx.vi(6)); // 1768
    cx.set_vi(6, cx.vi(5)); // 1769
    cx.set_vi(5, cx.vi(8)); // 1770
    cx.steps += 3;
    true
}

/// The closer after planes 3-5 (1813-1819 and copies): `bal vi02, 1874` with a NOP delay slot, then
/// `ibeq vi11, vi00, 1872` with `iadd vi08, vi00, vi06` in ITS delay slot; the swap after.
fn close_b(cx: &mut Cx, link: u32) -> bool {
    cx.set_vi(8, cx.vi(6)); // iadd vi08, vi00, vi06
    cx.set_vi(2, link); // bal vi02, 1874; NOP/NOP
    cx.steps += 3;
    copy_first(cx);
    cx.set_vi(8, cx.vi(6)); // ibeq vi11, vi00, 1872; iadd vi08, vi00, vi06 (the delay slot)
    cx.steps += 2;
    if cx.vi(11) == 0 {
        cx.steps += 2; // 1872, 1873
        return false;
    }
    cx.set_vi(6, cx.vi(5));
    cx.set_vi(5, cx.vi(8));
    cx.steps += 2;
    true
}

/// 1874-1881: the output polygon's first vertex (vi08) appended at vi09 (the polygon closed for the next
/// plane); `jr vi02`.
fn copy_first(cx: &mut Cx) {
    let a = cx.lq(8, 0);
    let b = cx.lq(8, 1);
    let c = cx.lq(8, 2);
    cx.s.vf[21] = a;
    cx.s.vf[22] = b;
    cx.s.vf[23] = c;
    cx.sqi(9, a);
    cx.sqi(9, b);
    cx.sqi(9, c);
    cx.steps += 8;
}

/// The plane's signed distances: for `u` (a position less the plane's point) times the normal, `dot`'s
/// steps as the pairs make them -- `mulax.w acc, vf00, u.x`, `madday.w acc, vf00, u.y`, `maddz.w u, vf00,
/// u.z` -- the w lane of each four-lane op kept (ACC's w, then `u.w`).
#[inline(always)]
fn dist(cx: &mut Cx, u: &mut V) {
    let v0 = cx.s.vf[0];
    let acc = hw::mul4(v0, bc(*u, 0));
    cx.s.acc[3] = acc[3];
    let acc = hw::madd4(cx.s.acc, v0, bc(*u, 1));
    cx.s.acc[3] = acc[3];
    let r = hw::madd4(cx.s.acc, v0, bc(*u, 2));
    u[3] = r[3];
}

/// 1882-1956: the edge from the previous vertex (vf21-23 in, to vf17-19) to the next (loaded from vi08,
/// to vf21-23) against the plane (point vf28, normal vf30): the previous vertex written to vi09 if
/// inside, the crossing if the edge crosses (vi11 counting what was written); `jr vi02`.
fn edge(cx: &mut Cx) {
    let x0 = bc(cx.s.vf[0], 0);
    // 1882-1884: addx.xyzw vf17, vf21, vf00x | lqi.xyzw vf21, (vi08++) -- each reads before either writes
    for k in 0..3 {
        let p = hw::add4(cx.s.vf[21 + k], x0);
        let n = cx.lqi(8);
        cx.s.vf[17 + k] = p;
        cx.s.vf[21 + k] = n;
    }
    let s = &mut *cx.s;
    let mut a = hw::sub4(s.vf[21], s.vf[28]); // 1885 sub.xyzw vf25, vf21, vf28
    let mut b = hw::sub4(s.vf[17], s.vf[28]); // 1886 sub.xyzw vf26, vf17, vf28
    {
        let m = hw::mul4(a, s.vf[30]);
        put(&mut a, XYZ, m);
    } // 1889 mul.xyz vf25, vf25, vf30
    {
        let m = hw::mul4(b, s.vf[30]);
        put(&mut b, XYZ, m);
    } // 1890
    dist(cx, &mut a); // 1893-1895 (1894's lower: iaddiu vi07, vi00, 32)
    let v0 = cx.s.vf[0];
    let r = hw::add4(v0, bc(a, 3)); // 1896 addw.z vf25, vf00, vf25w
    a[2] = r[2];
    let mac_new = mac_of(r, Z);
    dist(cx, &mut b); // 1897-1899
    let mac_prev = mac_of(b, W);
    // 1900 fmand vi07, vi07: 1896's MAC (four pairs on); 1901 iaddiu vi13, vi00, 16
    let seen = if plant() == 1 { mac_prev } else { mac_new };
    cx.set_vi(7, seen & 32);
    cx.set_vi(13, 16);
    // 1903 subz.w vf25, vf26, vf25z | fmand vi13, vi13 (1899's MAC)
    let r3 = hw::sub4(b, bc(a, 2));
    a[3] = r3[3];
    cx.set_vi(13, mac_prev & 16);
    // 1904 subw.z vf26, vf25, vf26w | ior vi13, vi13, vi07
    let r4 = hw::sub4(a, bc(b, 3));
    b[2] = r4[2];
    cx.set_vi(13, cx.vi(13) | cx.vi(7));
    cx.set_vi(7, 48); // 1905
    // 1906 ibeq vi13, vi00, 1951; 1907 (its delay slot) div q, vf26w, vf25w
    cx.s.q = hw::div(b[3], a[3]);
    cx.steps += 26; // 1882-1907
    let s = &mut *cx.s;
    s.vf[25] = a;
    s.vf[26] = b;
    match cx.vi(13) {
        0 => {
            // 1951-1954: both inside, the previous vertex out
            for k in 0..3 {
                let v = cx.s.vf[17 + k];
                cx.sqi(9, v);
            }
            cx.set_vi(11, cx.vi(11) + 1);
            cx.s.mac = if plant() == 5 { mac_of(r3, W) } else { mac_of(r4, Z) };
            cx.steps += 6; // 1951-1956
        }
        48 => {
            // 1908 ibeq vi13, vi07, 1955; 1909: both outside, nothing out
            cx.s.mac = if plant() == 5 { mac_of(r3, W) } else { mac_of(r4, Z) };
            cx.steps += 4; // 1908, 1909, 1955 jr vi02, 1956
        }
        16 => {
            // 1910 iaddiu vi07, vi00, 16; 1912 ibne vi13, vi07, 1933 falls through: the previous vertex
            // outside, the next inside -- the crossing out, Q the next's distance over the difference
            cx.set_vi(7, 16);
            let s = &mut *cx.s;
            s.q = hw::div(s.vf[25][2], s.vf[26][2]); // 1914 div q, vf25z, vf26z; 1918 waitq
            let qv = [s.q; 4];
            let mut out = [[0u32; 4]; 3];
            for k in 0..3 {
                let d = hw::sub4(s.vf[17 + k], s.vf[21 + k]); // 1915-1917
                let m = hw::mul4(d, qv); // 1919-1921
                out[k] = hw::add4(m, s.vf[21 + k]); // 1923-1925
            }
            s.vf[25] = out[0];
            s.vf[26] = out[1];
            s.vf[27] = out[2];
            s.mac = mac_of(out[2], XYZW);
            for o in out {
                cx.sqi(9, o); // 1927-1929
            }
            cx.set_vi(11, cx.vi(11) + 1); // 1930
            cx.steps += 6 + 19 + 2; // 1908-1913, 1914-1932, 1955, 1956
        }
        _ => {
            // 32: 1933-1950, the previous vertex inside, the next outside: the previous vertex and the
            // crossing out (Q 1907's, landed by 1937)
            cx.set_vi(7, 16);
            let s = &mut *cx.s;
            let qv = [s.q; 4];
            let mut out = [[0u32; 4]; 3];
            for k in 0..3 {
                let d = hw::sub4(s.vf[21 + k], s.vf[17 + k]); // 1933-1935
                let m = hw::mul4(d, qv); // 1937-1939
                out[k] = hw::add4(m, s.vf[17 + k]); // 1941-1943
            }
            s.vf[25] = out[0];
            s.vf[26] = out[1];
            s.vf[27] = out[2];
            s.mac = mac_of(out[2], XYZW);
            for k in 0..3 {
                let v = cx.s.vf[17 + k];
                cx.sqi(9, v); // 1936, 1940, 1944
            }
            for o in out {
                cx.sqi(9, o); // 1945-1947
            }
            cx.set_vi(11, cx.vi(11) + 2); // 1948
            cx.steps += 6 + 18 + 2; // 1908-1913, 1933-1950, 1955, 1956
        }
    }
}

// ---------------------------------------------------------------------------------------------------
// tag 4 / 78: lines

/// Tag 4 (888 `b 1058`): the batch's line strip. 1058 `ilw.x vi10, 1(vi01)` (the count, its low 15 bits),
/// vi12 the count less one, vi10 the vertices (vi01 + 2), the GIF tag at 112 (NLOOP 2 with EOP, the rest
/// from vi01's .yzw); then the loop at 1069.
pub fn tag4(cx: &mut Cx) -> Result<Next, super::Refusal> {
    cx.steps += 2; // 888, 889
    let v = cx.ilw(1, 1, 0);
    cx.set_vi(10, v); // 1058; 1059 NOP/NOP
    cx.set_vi(11, 32767); // 1060
    cx.set_vi(12, cx.vi(10) & cx.vi(11)); // 1061
    cx.set_vi(10, cx.vi(1) + 2); // 1062
    cx.set_vi(12, cx.vi(12).wrapping_sub(1)); // 1063 iaddi vi12, vi12, -1
    let g = cx.lq(1, 0); // 1064 lq.xyzw vf22, 0(vi01)
    cx.s.vf[22] = g;
    cx.set_vi(11, cx.vi(11) + 3); // 1065; 1066 NOP/NOP
    let v11 = cx.vi(11);
    cx.isw(0, 112, 0, v11); // 1067 isw.x vi11, 112(vi00)
    cx.sq(0, 112, YZW, g); // 1068 sq.yzw vf22, 112(vi00)
    cx.steps += 11;
    lines(cx, false)
}

/// Tag 78 (962 `b 1092`): back from a kicked segment's commands to the next.
pub fn tag78(cx: &mut Cx) -> Result<Next, super::Refusal> {
    cx.steps += 2; // 962, 963
    lines(cx, true)
}

/// 1069-1100: per segment of the strip (vi10 its first vertex, three quadwords each).
fn lines(cx: &mut Cx, mut next: bool) -> Result<Next, super::Refusal> {
    loop {
        if !next {
            // 1069-1074: the two vertices, in the order vf17, vf19, vf18 and vf21, vf23, vf22
            for (k, r) in [17, 19, 18, 21, 23, 22].into_iter().enumerate() {
                cx.s.vf[r] = cx.lq(10, k as i32);
            }
            cx.set_vi(10, cx.vi(10) + 3); // 1075
            cx.set_vi(11, 2); // 1076
            cx.set_vi(15, 1079); // 1077 bal vi15, 1684; 1078 NOP/NOP
            cx.steps += 10;
            clip_line(cx);
            // 1079 ibeq vi11, vi00, 1092 (the return's delay slot just before: current); 1080 NOP/NOP
            cx.steps += 2;
            if cx.vi(11) != 0 {
                // 1081-1086: the segment to 40..45; 1087 iaddiu vi04, vi00, 423; 1088 xgkick vi04
                for (k, r) in [17, 19, 18, 21, 23, 22].into_iter().enumerate() {
                    let v = cx.s.vf[r];
                    cx.sq(0, 40 + k as i32, XYZW, v);
                }
                cx.set_vi(4, 423);
                kick(cx.m, 423, cx.k);
                cx.steps += 11; // 1081-1091 (1090 b 876)
                return Ok(Next::Loop);
            }
        }
        next = false;
        // 1092 iaddi vi12, vi12, -1; 1093 NOP/NOP; 1094 ibeq vi12, vi00, 1099 (a NOP between: current); 1095
        cx.set_vi(12, cx.vi(12).wrapping_sub(1));
        cx.steps += 4;
        if cx.vi(12) == 0 {
            cx.steps += 4; // 1099 b 872, 1100, 872 (the E bit), 873
            return Ok(Next::End(LOOP));
        }
        // 1096 ilw.y vi14, 340(vi14); 1097 b 1069; 1098
        let v = cx.ilw(14, 340, 1);
        cx.set_vi(14, v);
        cx.steps += 3;
        cx.runaway()?;
    }
}

/// 1684-1730: the segment (vf17-19 to vf21-23) clipped against the planes 27.x's bits name, each through
/// 1510; vi11 0 if nothing is left. Each plane's branch reads vi08 from before the two pairs computing
/// its bit (see the module's doc): plane 1 vi08 as entered, planes 2-5 the previous plane's bit, but
/// plane 4 after a clipped plane 3: 1711's 8.
fn clip_line(cx: &mut Cx) {
    let entry = cx.vi(8);
    let v4 = cx.ilw(0, 27, 0); // 1684 ilw.x vi04, 27(vi00)
    cx.set_vi(4, v4);
    cx.set_vi(8, 32); // 1685
    cx.set_vi(8, cx.vi(4) & cx.vi(8)); // 1686 (a two-cycle stall on 1684's ILW)
    // 1687 ibeq vi08, vi00, 1694: vi08 from before 1685; 1688 (its delay slot) lq vf28, 31(vi00): plane
    // 1's point (the others' is 30)
    let seen = if plant() == 3 { 32 } else { entry };
    cx.s.vf[28] = cx.lq(0, 31);
    cx.steps += 5;
    if seen != 0 && !line_plane(cx, 32, 1692) {
        return;
    }
    // 1694 iaddiu vi08, vi00, 2; 1695 iand; 1696 ibeq: vi08 from before 1694 (plane 1's bit); 1697 lq vf28
    let seen = cx.vi(8);
    cx.set_vi(8, cx.vi(4) & 2);
    cx.s.vf[28] = cx.lq(0, 30);
    cx.steps += 4;
    if seen != 0 && !line_plane(cx, 33, 1701) {
        return;
    }
    // 1703-1706 likewise, plane 2's bit seen
    let seen = cx.vi(8);
    cx.set_vi(8, cx.vi(4) & 1);
    cx.s.vf[28] = cx.lq(0, 30);
    cx.steps += 4;
    let seen4;
    if seen != 0 {
        // 1707 lq vf30, 34; 1708 bal vi02, 1510; 1709; 1510; 1710 ibeq vi11, vi00, 1729 with 1711
        // (iaddiu vi08, vi00, 8) its delay slot -- the history starts after it, so 1713 reads 1711's 8
        cx.s.vf[30] = cx.lq(0, 34);
        cx.set_vi(2, 1710);
        cx.steps += 3;
        segment(cx);
        cx.set_vi(8, 8);
        cx.steps += 2; // 1710, 1711
        if cx.vi(11) == 0 {
            cx.steps += 2; // 1729 jr vi15, 1730
            return;
        }
        seen4 = 8;
    } else {
        // 1711 iaddiu vi08, vi00, 8 reached by the branch: 1713 reads vi08 from before it (plane 3's bit)
        seen4 = cx.vi(8);
        cx.set_vi(8, 8);
        cx.steps += 1;
    }
    // 1712 iand vi08, vi04, vi08; 1713 ibeq vi08, vi00, 1720; 1714 (delay slot) lq vf28, 30
    cx.set_vi(8, cx.vi(4) & 8);
    cx.s.vf[28] = cx.lq(0, 30);
    cx.steps += 3;
    if seen4 != 0 && !line_plane(cx, 35, 1718) {
        return;
    }
    // 1720 iaddiu vi08, vi00, 4; 1721 iand; 1722 ibeq vi08, vi00, 1729 (plane 4's bit seen); 1723 lq vf28
    let seen = cx.vi(8);
    cx.set_vi(8, cx.vi(4) & 4);
    cx.s.vf[28] = cx.lq(0, 30);
    cx.steps += 4;
    if seen != 0 {
        // 1724 lq vf30, 36; 1725 bal; 1726; 1510; 1727 ibeq vi11, vi00, 1729; 1728: 1729 either way
        cx.s.vf[30] = cx.lq(0, 36);
        cx.set_vi(2, 1727);
        cx.steps += 3;
        segment(cx);
        cx.steps += 2;
    }
    cx.steps += 2; // 1729 jr vi15, 1730
}

/// A line plane (1689-1693 and copies): `lq vf30, normal(vi00)`, `bal vi02, 1510` (its NOP delay slot),
/// the segment clipped, then `ibeq vi11, vi00, 1729` (its NOP delay slot): false when nothing is left
/// (the clipper returned: 1729, 1730 counted).
fn line_plane(cx: &mut Cx, normal: i32, link: u32) -> bool {
    cx.s.vf[30] = cx.lq(0, normal);
    cx.set_vi(2, link);
    cx.steps += 3;
    segment(cx);
    cx.steps += 2;
    if cx.vi(11) == 0 {
        cx.steps += 2;
        return false;
    }
    true
}

/// 1510-1567: the segment (vf17-19, vf21-23) against the plane (point vf28, normal vf30): both inside,
/// kept; both outside, vi11 = 0; across, the outside end replaced by the crossing. `jr vi02`.
fn segment(cx: &mut Cx) {
    let s = &mut *cx.s;
    let mut a = hw::sub4(s.vf[21], s.vf[28]); // 1510 sub.xyzw vf25, vf21, vf28
    let mut b = hw::sub4(s.vf[17], s.vf[28]); // 1511 sub.xyzw vf26, vf17, vf28
    {
        let m = hw::mul4(a, s.vf[30]);
        put(&mut a, XYZ, m);
    } // 1514 mul.xyz vf25, vf25, vf30
    {
        let m = hw::mul4(b, s.vf[30]);
        put(&mut b, XYZ, m);
    } // 1515
    dist(cx, &mut a); // 1518-1520 (1519's lower: iaddiu vi07, vi00, 32)
    let r = hw::add4(cx.s.vf[0], bc(a, 3)); // 1521 addw.z vf25, vf00, vf25w
    a[2] = r[2];
    let mac_second = mac_of(r, Z);
    dist(cx, &mut b); // 1525-1527 (1525's lower: fmand vi07, vi07 -- 1521's MAC; 1526's: iaddiu vi13, 16)
    let mac_first = mac_of(b, W);
    cx.set_vi(7, mac_second & 32);
    cx.set_vi(13, mac_first & 16); // 1531 fmand vi13, vi13: 1527's MAC
    cx.set_vi(13, cx.vi(13) | cx.vi(7)); // 1533
    let r3 = hw::sub4(b, bc(a, 2)); // 1534 subz.w vf25, vf26, vf25z | iaddiu vi07, vi00, 48
    a[3] = r3[3];
    cx.set_vi(7, 48);
    cx.s.vf[25] = a;
    cx.s.vf[26] = b;
    cx.steps += 27; // 1510-1536 (1535 ibeq vi13, vi00, 1566; 1536)
    match cx.vi(13) {
        0 => {
            cx.s.mac = mac_of(r3, W);
            cx.steps += 2; // 1566 jr vi02, 1567
        }
        48 => {
            // 1537 ibeq vi13, vi07, 1565; 1538; 1565 iaddiu vi11, vi00, 0
            cx.s.mac = mac_of(r3, W);
            cx.set_vi(11, 0);
            cx.steps += 5; // 1537, 1538, 1565-1567
        }
        f => {
            let s = &mut *cx.s;
            s.q = hw::div(b[3], a[3]); // 1539 div q, vf26w, vf25w; 1543 waitq
            let qv = [s.q; 4];
            let mut out = [[0u32; 4]; 3];
            for k in 0..3 {
                let d = hw::sub4(s.vf[21 + k], s.vf[17 + k]); // 1540-1542
                let m = hw::mul4(d, qv); // 1544-1546
                out[k] = hw::add4(m, s.vf[17 + k]); // 1548-1550
            }
            s.vf[25] = out[0];
            s.vf[26] = out[1];
            s.vf[27] = out[2];
            cx.set_vi(7, 16); // 1549's lower
            // 1551 ibeq vi13, vi07, 1555; 1552: the first end outside (16) is replaced, else the second
            let x0 = bc(cx.s.vf[0], 0);
            let dst = if f == 16 { 17 } else { 21 };
            let mut last = [0; 4];
            for (k, o) in out.into_iter().enumerate() {
                last = hw::add4(o, x0); // addx.xyzw vfN, vf25.., vf00x
                cx.s.vf[dst + k] = last;
            }
            cx.s.mac = mac_of(last, XYZW);
            cx.steps += 14 + if f == 16 { 9 } else { 11 }; // 1537-1550; 1551-1559 or 1551-1554, 1560-1564; 1566, 1567
        }
    }
}
