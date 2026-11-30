//! (lane vu1pipe, N3) The common pipeline natively: the commands a visual's batch runs between the header
//! and the kick (`CVisual::VuBatchProgram` / `VuCommand`, decomp `vis_vu.cpp`). Most come in families of
//! four jump-table entries sharing one body: the first (`tag`) reads its source from the batch (vi01 + 4,
//! the count at +2.z) into the vertex buffer at 40; the second (`tag + 2`) works on the clip path's
//! polygon (vi08 the clipper's output, vi10 its count, the buffer at 150); the third (`tag + 4`) on a
//! two-vertex buffer (40 -> 150); the fourth (`tag + 6`) on the line path's (vi01 + 2, the count +1.x's low
//! 15 bits, to 41). They differ only in the registers they set before branching into the body.
//!
//! | tags | body | what |
//! |---|---|---|
//! | 104 (+106/108/110), 112 | 356-395, 407-446 | the batch's packed vertices to floats: position (ITOF4, or ITOF15 times +3.w: 112), UV (ITOF12/15), colour (ITOF0), to qw 40.. |
//! | 8 (+10/12/14) | 447-497 | positions through vf01-04 (the camera), 1/w by DIV, the screen-space vertex |
//! | 16 (+18/20/22) | 498-558 | fog: the distance to qw 28 scaled by 29, clamped to 0..255, times the 1/w term |
//! | 24 (+26/28/30) | 648-710 | lit: the normal through the light matrix vf05-07, clamped, the colour times the light |
//! | 32 (+34/36/38) | 559-647 | local lights: per light (count at the command's `.z`, read through vi14) per vertex, ERLENG/MFP falloff |
//! | 84 (+86/88) | 187-205 | the colour at qw 327 into every vertex |
//! | 6 | 711-751 | back faces: per triangle record, FMAND on the facing's sign sets flag bit 0 |
//! | 40, 64 | 752-812 (64: 813) | the kick: triangles whose flag bits pass, three vertices FTOI'd to a GIF buffer (329's double buffer) and kicked |
//! | 42 (+44/46) | 816-871 | the strip kick: the polygon's vertices FTOI'd behind the GIF tag at 112, kicked with the tag at 423 |
//! | 100 | 149-154 | kick the packet at 330 |
//!
//! **Timing** (`vu --example plan_dump` over the three recordings, 140,000 launches; the never-recorded
//! paths by the same rules from the interpreter's model): every pair here sees the newest value of every
//! register. No conditional branch reads a VI the pair before it wrote, except 740's on 739's FMAND, which
//! `analyzeBranchVI` never delays (a FMAND's write); 739's FMAND reads the MAC of 735 (four pairs back, on
//! every invocation recorded: 503,275); tag 8's Q reads (466, 476) come seven and eight pairs after their
//! DIVs (459, 468: latency 7) and see the new quotient; tag 32's MFP (605) reads P after WAITP (603) on a
//! light's first vertex and 23 pairs after the last ERLENG (606, latency 24, counted in cycles, at least one
//! a pair) on the next, so the new P; no DIV or ERLENG is still in flight where a handler leaves (the last
//! is ten and 27 pairs before). So each body is straight code over the registers in pair order: within a
//! pair the upper's operands and the lower's are read before either writes (`itof15.w vf21, vf20 | lq
//! vf20`: the old vf20 converted).
//!
//! **Registers**: every VF, VI, ACC lane, Q, P, I and MAC the pairs write is written; MAC through [`Cx::fm`]
//! / [`Cx::fa`] (the newest FMAC, folded in after the handler); the pairs are counted exactly.

#![allow(clippy::needless_range_loop)]

use super::{Cx, Next, V, bc, mac_of};
use crate::core::kick;
use crate::float as fl;
use crate::float::hw;

const X: u32 = 8;
const Z: u32 = 2;
const W: u32 = 1;
const XY: u32 = 12;
const XYZ: u32 = 14;
const YZ: u32 = 6;
const ZW: u32 = 3;
const XYZW: u32 = 15;

/// The LOI immediates (the I bit's lower words): 456's 254.0, 519's 255.0, 524's 1.0.
const F254: u32 = 0x437E_0000;
const F255: u32 = 0x437F_0000;
const ONE: u32 = 0x3F80_0000;

/// (negative controls) A planted fault for `tests/native_plant.rs`: 0 none (the default, and the only value
/// outside that test); 1 739's FMAND reads the MAC of 734 (an ACC write) rather than 735's; 2 tag 104's
/// `itof15.w vf21, vf20` reads the vf20 its own pair's lower loads; 3 tag 8's 476 reads the Q from before
/// 468's DIV; 4 tag 32's MFP reads the P before the last ERLENG; 5 tag 40's MAC left at 755's (the end MAC
/// one handler stale).
#[doc(hidden)]
pub static PLANT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

fn plant() -> u8 {
    PLANT.load(std::sync::atomic::Ordering::Relaxed)
}

/// The jump-table entries (`884 + tag`).
pub const TAG6: u32 = 890;
pub const TAG8: u32 = 892;
pub const TAG10: u32 = 894;
pub const TAG12: u32 = 896;
pub const TAG14: u32 = 898;
pub const TAG16: u32 = 900;
pub const TAG18: u32 = 902;
pub const TAG20: u32 = 904;
pub const TAG22: u32 = 906;
pub const TAG24: u32 = 908;
pub const TAG26: u32 = 910;
pub const TAG28: u32 = 912;
pub const TAG30: u32 = 914;
pub const TAG32: u32 = 916;
pub const TAG34: u32 = 918;
pub const TAG36: u32 = 920;
pub const TAG38: u32 = 922;
pub const TAG40: u32 = 924;
pub const TAG42: u32 = 926;
pub const TAG44: u32 = 928;
pub const TAG46: u32 = 930;
pub const TAG64: u32 = 948;
pub const TAG84: u32 = 968;
pub const TAG86: u32 = 970;
pub const TAG88: u32 = 972;
pub const TAG100: u32 = 984;
pub const TAG104: u32 = 988;
pub const TAG106: u32 = 990;
pub const TAG108: u32 = 992;
pub const TAG110: u32 = 994;
pub const TAG112: u32 = 996;

#[inline(always)]
fn itof(v: V, s: u32) -> V {
    hw::itof4(v, s)
}

#[inline(always)]
fn ftoi(v: V, s: u32) -> V {
    hw::ftoi4(v, s)
}

#[inline(always)]
fn max4(a: V, b: V) -> V {
    std::array::from_fn(|c| fl::max(a[c], b[c]))
}

#[inline(always)]
fn min4(a: V, b: V) -> V {
    std::array::from_fn(|c| fl::min(a[c], b[c]))
}

/// The three entries of a family besides the batch's own (`tag`: [`Cx::batch`] or its own pairs): what each sets before the shared body (`vi03` the source, `vi04` the
/// destination, `vi09` the count).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Entry {
    /// `tag + 2`: `iaddi vi03, vi08, 0`, `iaddiu vi04, vi00, 150`, `iaddiu vi09, vi10, 0` (the clipped polygon).
    Clipped,
    /// `tag + 4`: vi03 40, vi04 150, vi09 2.
    Pair,
    /// `tag + 6`: `ilw.x vi10, 1(vi01)`, vi03 vi01 + 2, vi04 41 (or 40: tag 38), vi11 32767, vi09 vi10 & vi11.
    Line(u32),
}

impl Cx<'_> {
    /// The entries' registers (their pairs: 3, 4, 4 and 6 including the `b` and its delay slot) for the
    /// three that are not the batch's.
    fn entry(&mut self, e: Entry) {
        match e {
            Entry::Clipped => {
                self.set_vi(3, self.vi(8));
                self.set_vi(4, 150);
                self.set_vi(9, self.vi(10));
                self.steps += 4;
            }
            Entry::Pair => {
                self.set_vi(3, 40);
                self.set_vi(4, 150);
                self.set_vi(9, 2);
                self.steps += 4;
            }
            Entry::Line(dst) => {
                let n = self.ilw(1, 1, 0);
                self.set_vi(10, n);
                self.set_vi(3, self.vi(1) + 2);
                self.set_vi(4, dst);
                self.set_vi(11, 32767);
                self.set_vi(9, self.vi(10) & self.vi(11));
                self.steps += 6;
            }
        }
    }
    /// The batch entry's common start: `iaddiu vi03, vi01, 4`, `iaddiu vi04, vi00, 40`, `ilw.z vi09, 2(vi01)`.
    fn batch(&mut self) {
        self.set_vi(3, self.vi(1) + 4);
        self.set_vi(4, 40);
        let n = self.ilw(1, 2, 2);
        self.set_vi(9, n);
    }
    #[inline(always)]
    fn vs(&self, r: usize) -> i32 {
        self.s.vi[r] as u16 as i16 as i32
    }
}

// ---------------------------------------------------------------------------------------------------
// tag 100, tag 84 (+86/88)

/// Tag 100 (984 `b 149`): 149 `iaddiu vi02, vi00, 330`, 151 `xgkick vi02`, 153 `b 876`.
pub fn tag100(cx: &mut Cx) -> Result<Next, super::Refusal> {
    cx.set_vi(2, 330);
    kick(cx.m, 330, cx.k);
    cx.steps += 2 + 6; // 984, 985, 149-154
    Ok(Next::Loop)
}

pub fn tag84(cx: &mut Cx) -> Result<Next, super::Refusal> {
    // 187 iaddiu vi04, vi00, 40; 188 ilw.z vi09, 2(vi01)
    cx.set_vi(4, 40);
    let n = cx.ilw(1, 2, 2);
    cx.set_vi(9, n);
    cx.steps += 2 + 2;
    colour(cx)
}
pub fn tag86(cx: &mut Cx) -> Result<Next, super::Refusal> {
    // 200 iaddiu vi04, vi00, 150; 201 b 189; 202 iaddiu vi09, vi10, 0
    cx.set_vi(4, 150);
    cx.set_vi(9, cx.vi(10));
    cx.steps += 2 + 3;
    colour(cx)
}
pub fn tag88(cx: &mut Cx) -> Result<Next, super::Refusal> {
    // 203 iaddiu vi04, vi00, 150; 204 b 189; 205 iaddi vi09, vi00, 2
    cx.set_vi(4, 150);
    cx.set_vi(9, 2);
    cx.steps += 2 + 3;
    colour(cx)
}

/// 189-199: qw 327 (vf28) into each vertex's colour (vi04 + 1, + 4, + 7: three vertices a pass, vi09 less
/// 3 each) while vi09 stays above 0.
fn colour(cx: &mut Cx) -> Result<Next, super::Refusal> {
    let c = cx.lq(0, 327); // 189; 190, 191 NOP/NOP
    cx.s.vf[28] = c;
    cx.steps += 3;
    loop {
        cx.set_vi(9, cx.vi(9).wrapping_sub(3)); // 192 iaddi vi09, vi09, -3
        cx.sq(4, 1, XYZW, c); // 193-195
        cx.sq(4, 4, XYZW, c);
        cx.sq(4, 7, XYZW, c);
        cx.set_vi(4, cx.vi(4) + 9); // 196 ibgtz vi09, 192; 197 iaddi vi04, vi04, 9 (its delay slot)
        cx.steps += 6;
        if cx.vs(9) <= 0 {
            break;
        }
    }
    cx.steps += 2; // 198 b 876, 199
    Ok(Next::Loop)
}

// ---------------------------------------------------------------------------------------------------
// tags 104 (+106/108/110) and 112: the batch's vertices to floats

pub fn tag104(cx: &mut Cx) -> Result<Next, super::Refusal> {
    // 356 iaddiu vi03, vi01, 4; 357 ilw.z vi09, 2(vi01)
    cx.set_vi(3, cx.vi(1) + 4);
    let n = cx.ilw(1, 2, 2);
    cx.set_vi(9, n);
    cx.steps += 2 + 2;
    unpack(cx, false)
}
pub fn tag106(cx: &mut Cx) -> Result<Next, super::Refusal> {
    // 396 iaddi vi03, vi08, 0; 397 b 358; 398 iaddiu vi09, vi10, 0
    cx.set_vi(3, cx.vi(8));
    cx.set_vi(9, cx.vi(10));
    cx.steps += 2 + 3;
    unpack(cx, false)
}
pub fn tag108(cx: &mut Cx) -> Result<Next, super::Refusal> {
    // 399 iaddiu vi03, vi00, 40; 400 b 358; 401 iaddi vi09, vi00, 2
    cx.set_vi(3, 40);
    cx.set_vi(9, 2);
    cx.steps += 2 + 3;
    unpack(cx, false)
}
pub fn tag110(cx: &mut Cx) -> Result<Next, super::Refusal> {
    // 402 ilw.x vi10, 1(vi01); 403 iaddiu vi03, vi01, 2; 404 iaddiu vi11, vi00, 32767; 405 b 358;
    // 406 iand vi09, vi10, vi11
    let n = cx.ilw(1, 1, 0);
    cx.set_vi(10, n);
    cx.set_vi(3, cx.vi(1) + 2);
    cx.set_vi(11, 32767);
    cx.set_vi(9, cx.vi(10) & cx.vi(11));
    cx.steps += 2 + 5;
    unpack(cx, false)
}
pub fn tag112(cx: &mut Cx) -> Result<Next, super::Refusal> {
    // 407 iaddiu vi03, vi01, 4; 408 ilw.z vi09, 2(vi01)
    cx.set_vi(3, cx.vi(1) + 4);
    let n = cx.ilw(1, 2, 2);
    cx.set_vi(9, n);
    cx.steps += 2 + 2;
    unpack(cx, true)
}

/// 358-395 (tag 104's) and 409-446 (tag 112's, `scaled`): two vertices a pass (six quadwords from vi03:
/// position, UV, colour each), converted in place (stored six quadwords back) while the count vi09, less 2
/// a pass, stays non-negative. The position is ITOF4 plus +3 (104) or ITOF15 times +3.w (112), its w and
/// the UV's z/w ITOF15, the UV's x/y ITOF12, the colour ITOF0. Both bodies are the same pairs in the same
/// order but for the upper op and where `iaddiu vi03, vi03, 6` sits in the first part (371 / 419: no pair
/// between reads vi03).
fn unpack(cx: &mut Cx, scaled: bool) -> Result<Next, super::Refusal> {
    let (sh, op): (u32, fn(V, V) -> V) = if scaled {
        (15, |a, k| hw::mul4(a, bc(k, 3)))
    } else {
        (4, hw::add4)
    };
    // 358/409: vf27 the batch's +3 (the offset or the scale); 359-364: the first two vertices
    let k = cx.lq(1, 3);
    cx.s.vf[27] = k;
    let v20 = cx.lq(3, 0);
    let v30 = cx.lq(3, 1);
    let v19 = cx.lq(3, 2);
    let v26 = cx.lq(3, 3);
    let v18 = cx.lq(3, 4);
    let v24 = cx.lq(3, 5);
    cx.s.vf[19] = v19;
    cx.s.vf[24] = v24;
    // 364-373 / 415-424
    cx.put(21, XYZ, itof(v20, sh));
    cx.put(31, ZW, itof(v30, 15));
    cx.put(22, XYZW, itof(v19, 0));
    cx.put(25, XYZ, itof(v26, sh));
    cx.put(17, ZW, itof(v18, 15));
    cx.put(23, XYZW, itof(v24, 0));
    let r = op(cx.vf(21), k);
    cx.fm(21, XYZ, r);
    let r = op(cx.vf(25), k);
    cx.fm(25, XYZ, r);
    cx.set_vi(3, cx.vi(3) + 6);
    cx.put(25, W, itof(v26, 15));
    cx.put(17, XY, itof(v18, 12));
    // 374/425 `itof15.w vf21, vf20 | lq vf20, 0(vi03)`, 375/426 `itof12.xy vf31, vf30 | lq vf30, 1(vi03)`: the
    // old vertex's
    let u = itof(if plant() == 2 { cx.lq(3, 0) } else { v20 }, 15);
    cx.s.vf[20] = cx.lq(3, 0);
    cx.put(21, W, u);
    let u = itof(v30, 12);
    cx.s.vf[30] = cx.lq(3, 1);
    cx.put(31, XY, u);
    cx.s.vf[26] = cx.lq(3, 3); // 376/427
    cx.s.vf[18] = cx.lq(3, 4); // 377/428
    cx.steps += 20; // 358-377 / 409-428
    loop {
        cx.set_vi(9, cx.vi(9).wrapping_sub(2)); // 378/429
        // 379/430 itofN.xyz vf21, vf20 | sq vf21, -6(vi03); 380/431 itof15.zw vf31, vf30 | sq vf31, -5(vi03)
        let u = itof(cx.vf(20), sh);
        let o = cx.vf(21);
        cx.sq(3, -6, XYZW, o);
        cx.put(21, XYZ, u);
        let u = itof(cx.vf(30), 15);
        let o = cx.vf(31);
        cx.sq(3, -5, XYZW, o);
        cx.put(31, ZW, u);
        // 381/432 ibltz vi09, 876; 382/433 sq vf22, -4(vi03) (its delay slot)
        let o = cx.vf(22);
        cx.sq(3, -4, XYZW, o);
        cx.steps += 5;
        if cx.vs(9) < 0 {
            return Ok(Next::Loop);
        }
        // 383/434 itofN.xyz vf25, vf26 | sq vf25, -3; 384/435 itof15.zw vf17, vf18 | sq vf17, -2
        let u = itof(cx.vf(26), sh);
        let o = cx.vf(25);
        cx.sq(3, -3, XYZW, o);
        cx.put(25, XYZ, u);
        let u = itof(cx.vf(18), 15);
        let o = cx.vf(17);
        cx.sq(3, -2, XYZW, o);
        cx.put(17, ZW, u);
        // 385/436 op vf21 | sq vf23, -1; 386/437 op vf25 | iaddiu vi03, vi03, 6
        let r = op(cx.vf(21), cx.vf(27));
        let o = cx.vf(23);
        cx.sq(3, -1, XYZW, o);
        cx.fm(21, XYZ, r);
        let r = op(cx.vf(25), cx.vf(27));
        cx.set_vi(3, cx.vi(3) + 6);
        cx.fm(25, XYZ, r);
        // 387-393 / 438-444: the converted halves, the next vertices loaded beside
        let u = itof(cx.vf(26), 15);
        cx.s.vf[19] = cx.lq(3, -4);
        cx.put(25, W, u);
        let u = itof(cx.vf(18), 12);
        cx.s.vf[24] = cx.lq(3, -1);
        cx.put(17, XY, u);
        let u = itof(cx.vf(20), 15);
        cx.s.vf[20] = cx.lq(3, 0);
        cx.put(21, W, u);
        let u = itof(cx.vf(30), 12);
        cx.s.vf[30] = cx.lq(3, 1);
        cx.put(31, XY, u);
        let u = itof(cx.vf(19), 0);
        cx.s.vf[26] = cx.lq(3, 3);
        cx.put(22, XYZW, u);
        // 392/443 itof0 vf23, vf24 | ibgtz vi09, 378; 393/444 lq vf18, 4(vi03) (its delay slot)
        let u = itof(cx.vf(24), 0);
        cx.put(23, XYZW, u);
        cx.s.vf[18] = cx.lq(3, 4);
        cx.steps += 11;
        if cx.vs(9) <= 0 {
            cx.steps += 2; // 394/445 b 876, 395/446
            return Ok(Next::Loop);
        }
    }
}

// ---------------------------------------------------------------------------------------------------
// tag 8 (+10/12/14): through the camera

pub fn tag8(cx: &mut Cx) -> Result<Next, super::Refusal> {
    cx.batch(); // 447-449
    cx.steps += 2 + 3;
    project(cx)
}
pub fn tag10(cx: &mut Cx) -> Result<Next, super::Refusal> {
    // 481 iaddiu vi04, vi00, 423; 482 xgkick vi04 (the clipped polygon's GIF tag); 483; then tag 8's +2
    cx.set_vi(4, 423);
    kick(cx.m, 423, cx.k);
    cx.steps += 3;
    cx.entry(Entry::Clipped); // 484-487
    cx.steps += 2;
    project(cx)
}
pub fn tag12(cx: &mut Cx) -> Result<Next, super::Refusal> {
    cx.entry(Entry::Pair); // 488-491
    cx.steps += 2;
    project(cx)
}
pub fn tag14(cx: &mut Cx) -> Result<Next, super::Refusal> {
    cx.entry(Entry::Line(41)); // 492-497
    cx.steps += 2;
    project(cx)
}

/// 450-480: per vertex (three quadwords from vi03: position, UV, colour; vi04 the output), the position
/// through vf01-04 (`mulax/madday/maddaz` + `maddw` by vf00.w), copied (`addx vf28, vf27, vf00x`), Q =
/// 1/w (`div q, vf00w, vf27w`); the output's position the projected one times Q (xyz) and its w (the
/// vertex's own after a copy), the UV times Q with z 1 and the colour's w 254 (456/457's I). Software
/// pipelined: the loop at 468 finishes one vertex while transforming the next.
fn project(cx: &mut Cx) -> Result<Next, super::Refusal> {
    let x0 = bc(cx.vf(0), 0);
    let w0 = bc(cx.vf(0), 3);
    let m = [cx.vf(1), cx.vf(2), cx.vf(3), cx.vf(4)];
    let transform = |cx: &mut Cx, v: V| -> V {
        let a = hw::mul4(m[0], bc(v, 0));
        cx.fa(XYZW, a);
        let a = hw::madd4(a, m[1], bc(v, 1));
        cx.fa(XYZW, a);
        let a = hw::madd4(a, m[2], bc(v, 2));
        cx.fa(XYZW, a);
        let r = hw::madd4(a, m[3], w0);
        cx.fm(27, XYZW, r);
        r
    };
    // 450 lq vf20, 0(vi03); 451 lq.xy vf30, 1(vi03); 452-455 the first transform (453 vi03 += 3, 455 the
    // next position loaded)
    let p = cx.lq(3, 0);
    cx.s.vf[20] = p;
    let uv = cx.lq(3, 1);
    cx.put(30, XY, uv);
    cx.set_vi(3, cx.vi(3) + 3);
    transform(cx, p);
    cx.s.vf[20] = cx.lq(3, 0);
    // 456 addw.z vf30, vf00, vf00w (I = 254.0); 457 addi.w vf26, vf00, i
    cx.s.i = F254;
    let r = hw::add4(cx.vf(0), w0);
    cx.fm(30, Z, r);
    let r = hw::add4(cx.vf(0), [cx.s.i; 4]);
    cx.fm(26, W, r);
    // 459 addx vf28, vf27, vf00x | div q, vf00w, vf27w
    let r = hw::add4(cx.vf(27), x0);
    cx.s.q = hw::div(cx.vf(0)[3], cx.vf(27)[3]);
    cx.fm(28, XYZW, r);
    // 460-463 the second transform (461 vi03 += 3, 463 the third position loaded)
    let p = cx.vf(20);
    cx.set_vi(3, cx.vi(3) + 3);
    transform(cx, p);
    cx.s.vf[20] = cx.lq(3, 0);
    // 465 addx vf29, vf28, vf00x; 466 addq.xyz vf17, vf00, q (459's quotient, seven pairs on: landed);
    // 467 addx vf28, vf27, vf00x
    let r = hw::add4(cx.vf(28), x0);
    cx.fm(29, XYZW, r);
    let r = hw::add4(cx.vf(0), [cx.s.q; 4]);
    cx.fm(17, XYZ, r);
    let r = hw::add4(cx.vf(27), x0);
    cx.fm(28, XYZW, r);
    cx.steps += 18; // 450-467
    loop {
        // 468 div q, vf00w, vf27w
        let q_before = cx.s.q;
        cx.s.q = hw::div(cx.vf(0)[3], cx.vf(27)[3]);
        // 469 mulw.w vf31, vf00, vf29w | lq vf24, -4(vi03) (the colour two vertices back)
        let r = hw::mul4(cx.vf(0), bc(cx.vf(29), 3));
        cx.s.vf[24] = cx.lq(3, -4);
        cx.fm(31, W, r);
        // 470 mul.xyz vf26, vf29, vf17 | iaddi vi09, vi09, -1; 471 mulx.xyz vf31, vf30, vf17x | iaddi vi04, 3
        let r = hw::mul4(cx.vf(29), cx.vf(17));
        cx.set_vi(9, cx.vi(9).wrapping_sub(1));
        cx.fm(26, XYZ, r);
        let r = hw::mul4(cx.vf(30), bc(cx.vf(17), 0));
        cx.set_vi(4, cx.vi(4) + 3);
        cx.fm(31, XYZ, r);
        // 472-475 the next transform: 472 lq.xy vf30, -2(vi03); 473 vi03 += 3; 474 sq vf24, -2(vi04);
        // 475 lq vf20, 0(vi03)
        let p = cx.vf(20);
        let a = hw::mul4(m[0], bc(p, 0));
        let uv = cx.lq(3, -2);
        cx.put(30, XY, uv);
        cx.fa(XYZW, a);
        let a = hw::madd4(a, m[1], bc(p, 1));
        cx.set_vi(3, cx.vi(3) + 3);
        cx.fa(XYZW, a);
        let a = hw::madd4(a, m[2], bc(p, 2));
        let o = cx.vf(24);
        cx.sq(4, -2, XYZW, o);
        cx.fa(XYZW, a);
        let r = hw::madd4(a, m[3], w0);
        cx.s.vf[20] = cx.lq(3, 0);
        cx.fm(27, XYZW, r);
        // 476 addq.xyz vf17, vf00, q (468's, eight pairs on) | sq vf26, -1(vi04)
        let q = if plant() == 3 { q_before } else { cx.s.q };
        let r = hw::add4(cx.vf(0), [q; 4]);
        let o = cx.vf(26);
        cx.sq(4, -1, XYZW, o);
        cx.fm(17, XYZ, r);
        // 477 addx vf29, vf28, vf00x | ibgtz vi09, 468; 478 addx vf28, vf27, vf00x | sq vf31, -3(vi04)
        let r = hw::add4(cx.vf(28), x0);
        cx.fm(29, XYZW, r);
        let r = hw::add4(cx.vf(27), x0);
        let o = cx.vf(31);
        cx.sq(4, -3, XYZW, o);
        cx.fm(28, XYZW, r);
        cx.steps += 11;
        if cx.vs(9) <= 0 {
            cx.steps += 2; // 479 b 876, 480
            return Ok(Next::Loop);
        }
    }
}

// ---------------------------------------------------------------------------------------------------
// tag 16 (+18/20/22): fog

pub fn tag16(cx: &mut Cx) -> Result<Next, super::Refusal> {
    // 498 ilw.z vi09, 2(vi01); 499 iaddiu vi03, vi01, 4; 500 iaddiu vi04, vi00, 40
    let n = cx.ilw(1, 2, 2);
    cx.set_vi(9, n);
    cx.set_vi(3, cx.vi(1) + 4);
    cx.set_vi(4, 40);
    cx.steps += 2 + 3;
    fog(cx)
}
pub fn tag18(cx: &mut Cx) -> Result<Next, super::Refusal> {
    cx.entry(Entry::Clipped); // 545-548
    cx.steps += 2;
    fog(cx)
}
pub fn tag20(cx: &mut Cx) -> Result<Next, super::Refusal> {
    cx.entry(Entry::Pair); // 549-552 (vi09, vi03, b, vi04: the same registers)
    cx.steps += 2;
    fog(cx)
}
pub fn tag22(cx: &mut Cx) -> Result<Next, super::Refusal> {
    cx.entry(Entry::Line(41)); // 553-558
    cx.steps += 2;
    fog(cx)
}

/// 501-544: two vertices a pass (positions at vi03 + 0 / + 3, the outputs' w at vi04 + 2 / + 5): the
/// position less qw 28 (the eye) times qw 29's xyz, summed through ACC's w (a dot: `mulax/madday/maddaz` by
/// vf00.w -- not a squared length, as this comment once said), MINI'd with 1.0
/// and MAX'd with 0 (529/530: vf28/vf29.w); the output's w times 29.w plus 28.w, MINI'd with 255 and
/// MAX'd with 0, times that -- stored at the output's w (-4 / -1 after vi04 moved) while vi09, less 2 a
/// pass, stays non-negative (538) and positive (541).
fn fog(cx: &mut Cx) -> Result<Next, super::Refusal> {
    let x0 = bc(cx.vf(0), 0);
    let v0 = cx.vf(0);
    let e = cx.lq(0, 28); // 501
    let k = cx.lq(0, 29); // 502
    cx.s.vf[17] = e;
    cx.s.vf[18] = k;
    cx.s.vf[20] = cx.lq(3, 0); // 503-508
    cx.s.vf[21] = cx.lq(3, 3);
    cx.s.vf[24] = cx.lq(4, 2);
    cx.s.vf[25] = cx.lq(4, 5);
    cx.s.vf[30] = cx.lq(4, 0);
    cx.s.vf[31] = cx.lq(4, 3);
    let r = hw::sub4(cx.vf(20), e); // 509 sub.xyz vf22, vf20, vf17
    cx.fm(22, XYZ, r);
    let r = hw::sub4(cx.vf(21), e); // 510
    cx.fm(23, XYZ, r);
    let r = hw::mul4(cx.vf(30), bc(k, 3)); // 511 mulw.w vf14, vf30, vf18w
    cx.fm(14, W, r);
    let r = hw::mul4(cx.vf(31), bc(k, 3)); // 512
    cx.fm(15, W, r);
    cx.steps += 12; // 501-512
    loop {
        let r = hw::mul4(cx.vf(22), k); // 513 mul.xyz vf26, vf22, vf18 | iaddi vi03, vi03, 6
        cx.set_vi(3, cx.vi(3) + 6);
        cx.fm(26, XYZ, r);
        let r = hw::mul4(cx.vf(23), k); // 514 | iaddi vi04, vi04, 6
        cx.set_vi(4, cx.vi(4) + 6);
        cx.fm(27, XYZ, r);
        let r = hw::add4(cx.vf(14), bc(e, 3)); // 515 addw.w vf14, vf14, vf17w | lq vf20, 0(vi03)
        cx.s.vf[20] = cx.lq(3, 0);
        cx.fm(14, W, r);
        let r = hw::add4(cx.vf(15), bc(e, 3)); // 516 | lq vf21, 3(vi03)
        cx.s.vf[21] = cx.lq(3, 3);
        cx.fm(15, W, r);
        // 517-519 vf26's xyz summed into its w (the dot (pos - 28) . 29; 519 also I = 255.0)
        let a = hw::mul4(v0, bc(cx.vf(26), 0));
        cx.fa(W, a);
        let a = hw::madd4(cx.s.acc, v0, bc(cx.vf(26), 1));
        cx.fa(W, a);
        cx.s.i = F255;
        let r = hw::madd4(cx.s.acc, v0, bc(cx.vf(26), 2));
        cx.fm(26, W, r);
        // 520 minii.w vf14, vf14, i | lq vf24, 2(vi04); 521 the same for vf15 | lq vf25, 5(vi04)
        let i = [cx.s.i; 4];
        let u = min4(cx.vf(14), i);
        cx.s.vf[24] = cx.lq(4, 2);
        cx.put(14, W, u);
        let u = min4(cx.vf(15), i);
        cx.s.vf[25] = cx.lq(4, 5);
        cx.put(15, W, u);
        // 522-524 vf27's (522 lq vf30, 0(vi04); 523 lq vf31, 3(vi04); 524 I = 1.0)
        let a = hw::mul4(v0, bc(cx.vf(27), 0));
        cx.s.vf[30] = cx.lq(4, 0);
        cx.fa(W, a);
        let a = hw::madd4(cx.s.acc, v0, bc(cx.vf(27), 1));
        cx.s.vf[31] = cx.lq(4, 3);
        cx.fa(W, a);
        cx.s.i = ONE;
        let r = hw::madd4(cx.s.acc, v0, bc(cx.vf(27), 2));
        cx.fm(27, W, r);
        // 525 minii.w vf26, vf26, i; 526/527 maxx.w vf14/15, vf00x; 528 minii.w vf27; 529/530 maxx.w vf28/29
        let i = [cx.s.i; 4];
        let u = min4(cx.vf(26), i);
        cx.put(26, W, u);
        let u = max4(cx.vf(14), x0);
        cx.put(14, W, u);
        let u = max4(cx.vf(15), x0);
        cx.put(15, W, u);
        let u = min4(cx.vf(27), i);
        cx.put(27, W, u);
        let u = max4(cx.vf(26), x0);
        cx.put(28, W, u);
        let u = max4(cx.vf(27), x0);
        cx.put(29, W, u);
        // 531 sub.xyz vf22, vf20, vf17; 532 sub.xyz vf23, vf21, vf17 | iaddi vi09, vi09, -2
        let r = hw::sub4(cx.vf(20), e);
        cx.fm(22, XYZ, r);
        let r = hw::sub4(cx.vf(21), e);
        cx.set_vi(9, cx.vi(9).wrapping_sub(2));
        cx.fm(23, XYZ, r);
        // 533 mulw.w vf14, vf14, vf28w; 534 vf15 by vf29w
        let r = hw::mul4(cx.vf(14), bc(cx.vf(28), 3));
        cx.fm(14, W, r);
        let r = hw::mul4(cx.vf(15), bc(cx.vf(29), 3));
        cx.fm(15, W, r);
        // 537 sq.w vf14, -4(vi04); 538 ibltz vi09, 543; 539
        let o = cx.vf(14);
        cx.sq(4, -4, W, o);
        cx.steps += 27; // 513-539
        if cx.vs(9) < 0 {
            break;
        }
        // 540 sq.w vf15, -1(vi04); 541 mulw.w vf14, vf30, vf18w | ibgtz vi09, 513; 542 mulw.w vf15 (delay)
        let o = cx.vf(15);
        cx.sq(4, -1, W, o);
        let r = hw::mul4(cx.vf(30), bc(k, 3));
        cx.fm(14, W, r);
        let r = hw::mul4(cx.vf(31), bc(k, 3));
        cx.fm(15, W, r);
        cx.steps += 3;
        if cx.vs(9) <= 0 {
            break;
        }
    }
    cx.steps += 2; // 543 b 876, 544
    Ok(Next::Loop)
}

// ---------------------------------------------------------------------------------------------------
// tag 24 (+26/28/30): lit

pub fn tag24(cx: &mut Cx) -> Result<Next, super::Refusal> {
    // 648 lq vf31, 27(vi00); 649-651 the batch's registers
    cx.s.vf[31] = cx.lq(0, 27);
    cx.batch();
    cx.steps += 2 + 4;
    lit(cx)
}
pub fn tag26(cx: &mut Cx) -> Result<Next, super::Refusal> {
    cx.s.vf[31] = cx.lq(0, 27); // 694
    cx.entry(Entry::Clipped); // 695-698
    cx.steps += 2 + 1;
    lit(cx)
}
pub fn tag28(cx: &mut Cx) -> Result<Next, super::Refusal> {
    cx.s.vf[31] = cx.lq(0, 27); // 699
    cx.entry(Entry::Pair); // 700-703
    cx.steps += 2 + 1;
    lit(cx)
}
pub fn tag30(cx: &mut Cx) -> Result<Next, super::Refusal> {
    cx.s.vf[31] = cx.lq(0, 27); // 704
    cx.entry(Entry::Line(41)); // 705-710
    cx.steps += 2 + 1;
    lit(cx)
}

/// 652-693: the light matrix (vf09-12) scaled by 27.y (27.z for the last column) to vf13-16; two vertices
/// a pass (vi03: the normal's w and z/w at +0.w, +1.zw; vi04 the output, its colour at -5 / -2 after the
/// step): the normal through vf05-07 (`mulaw/maddaz/maddw`), MAX'd with 0 (xyz), through vf13-16 with
/// ACC's w zeroed (`mulax.w acc, vf00, vf00x`) plus the vertex's colour times vf00.w, times the colour
/// quadword (vi03 -4 / -1) -- stored at the output (-11 / -8) while vi09, less 2, stays positive.
fn lit(cx: &mut Cx) -> Result<Next, super::Refusal> {
    let x0 = bc(cx.vf(0), 0);
    let w0 = bc(cx.vf(0), 3);
    let v0 = cx.vf(0);
    let l = cx.vf(31);
    // 652-655 muly/muly/muly/mulz to vf13-16 | the first two vertices' normals (vf20-23)
    let r = hw::mul4(cx.vf(9), bc(l, 1));
    cx.s.vf[20] = cx.lq(3, 0);
    cx.fm(13, XYZW, r);
    let r = hw::mul4(cx.vf(10), bc(l, 1));
    cx.s.vf[21] = cx.lq(3, 1);
    cx.fm(14, XYZW, r);
    let r = hw::mul4(cx.vf(11), bc(l, 1));
    cx.s.vf[22] = cx.lq(3, 3);
    cx.fm(15, XYZW, r);
    let r = hw::mul4(cx.vf(12), bc(l, 2));
    cx.s.vf[23] = cx.lq(3, 4);
    cx.fm(16, XYZW, r);
    let lm = [cx.vf(5), cx.vf(6), cx.vf(7)];
    let normal = |cx: &mut Cx, a: V, b: V, out: usize| {
        let acc = hw::mul4(lm[0], bc(a, 3));
        cx.fa(XYZW, acc);
        let acc = hw::madd4(acc, lm[1], bc(b, 2));
        cx.fa(XYZW, acc);
        let r = hw::madd4(acc, lm[2], bc(b, 3));
        cx.fm(out, XYZW, r);
    };
    // 656-661
    normal(cx, cx.vf(20), cx.vf(21), 29);
    normal(cx, cx.vf(22), cx.vf(23), 30);
    cx.set_vi(3, cx.vi(3) + 6); // 662
    cx.set_vi(4, cx.vi(4) + 6); // 663
    let u = max4(cx.vf(29), x0); // 664 maxx.xyz vf29; 665 vf30
    cx.put(29, XYZ, u);
    let u = max4(cx.vf(30), x0);
    cx.put(30, XYZ, u);
    cx.steps += 14; // 652-665
    let m = [cx.vf(13), cx.vf(14), cx.vf(15), cx.vf(16)];
    // the lighting of a normal n plus the colour c (ACC xyz through vf13-16, w zeroed; `maddw` c by vf00.w)
    let light = |cx: &mut Cx, n: V| {
        let a = hw::mul4(m[0], bc(n, 0));
        cx.fa(XYZW, a);
        let a = hw::madd4(cx.s.acc, m[1], bc(n, 1));
        cx.fa(XYZW, a);
        let a = hw::madd4(cx.s.acc, m[2], bc(n, 2));
        cx.fa(XYZW, a);
        let a = hw::madd4(cx.s.acc, m[3], w0);
        cx.fa(XYZ, a);
        let a = hw::mul4(v0, x0);
        cx.fa(W, a);
    };
    loop {
        cx.s.vf[17] = cx.lq(4, -5); // 666
        cx.s.vf[28] = cx.lq(4, -2); // 667
        // 668-674: the first vertex (668 vi09 -= 2; 669-674 the next normals and colours loaded beside)
        let n = cx.vf(29);
        light(cx, n);
        cx.set_vi(9, cx.vi(9).wrapping_sub(2));
        cx.s.vf[18] = cx.lq(3, -4);
        cx.s.vf[19] = cx.lq(3, -1);
        cx.s.vf[20] = cx.lq(3, 0);
        cx.s.vf[21] = cx.lq(3, 1);
        let r = hw::madd4(cx.s.acc, cx.vf(17), w0); // 673 maddw.xyzw vf24, vf17, vf00w | lq vf22, 3(vi03)
        cx.s.vf[22] = cx.lq(3, 3);
        cx.fm(24, XYZW, r);
        let r = hw::mul4(cx.vf(18), cx.vf(24)); // 674 mul.xyzw vf26, vf18, vf24 | lq vf23, 4(vi03)
        cx.s.vf[23] = cx.lq(3, 4);
        cx.fm(26, XYZW, r);
        // 675-681: the second (677 vi03 += 6, 678 vi04 += 6)
        let n = cx.vf(30);
        light(cx, n);
        cx.set_vi(3, cx.vi(3) + 6);
        cx.set_vi(4, cx.vi(4) + 6);
        let r = hw::madd4(cx.s.acc, cx.vf(28), w0); // 680
        cx.fm(25, XYZW, r);
        let r = hw::mul4(cx.vf(19), cx.vf(25)); // 681
        cx.fm(27, XYZW, r);
        // 682-687 the next normals; 688/689 the two outputs stored
        normal(cx, cx.vf(20), cx.vf(21), 29);
        normal(cx, cx.vf(22), cx.vf(23), 30);
        let o = cx.vf(26);
        cx.sq(4, -11, XYZW, o);
        let o = cx.vf(27);
        cx.sq(4, -8, XYZW, o);
        // 690 maxx.xyz vf29 | ibgtz vi09, 666; 691 maxx.xyz vf30 (its delay slot)
        let u = max4(cx.vf(29), x0);
        cx.put(29, XYZ, u);
        let u = max4(cx.vf(30), x0);
        cx.put(30, XYZ, u);
        cx.steps += 26; // 666-691
        if cx.vs(9) <= 0 {
            cx.steps += 2; // 692 b 876, 693
            return Ok(Next::Loop);
        }
    }
}

// ---------------------------------------------------------------------------------------------------
// tag 32 (+34/36/38): local lights

pub fn tag32(cx: &mut Cx) -> Result<Next, super::Refusal> {
    cx.batch(); // 559-561
    cx.steps += 2 + 3;
    local_lights(cx)
}
pub fn tag34(cx: &mut Cx) -> Result<Next, super::Refusal> {
    cx.entry(Entry::Clipped); // 634-637
    cx.steps += 2;
    local_lights(cx)
}
pub fn tag36(cx: &mut Cx) -> Result<Next, super::Refusal> {
    cx.entry(Entry::Pair); // 638-641
    cx.steps += 2;
    local_lights(cx)
}
pub fn tag38(cx: &mut Cx) -> Result<Next, super::Refusal> {
    cx.entry(Entry::Line(40)); // 642-647
    cx.steps += 2;
    local_lights(cx)
}

/// ERLENG.xyz: 1 / sqrt(x^2 + y^2 + z^2), as the interpreter's EFU computes it (`(y^2 + x^2) + z^2`).
#[inline(always)]
fn erleng(v: V) -> u32 {
    let (s0, s1, s2) = (hw::mul(v[0], v[0]), hw::mul(v[1], v[1]), hw::mul(v[2], v[2]));
    hw::div(ONE, hw::sqrt(hw::add(hw::add(s1, s0), s2)))
}

/// 562-633: vi03/vi04/vi09 kept at 339 (563-565); the light count from the command's own `.z` (566 `ilw.z
/// vi07, 339(vi14)`: vi14 already past the command); per light (two quadwords from 400: vf17 the position,
/// vf28 the colour and range) and per vertex (vi03: position, normal at +1; vi04 the output's colour at
/// +1): the vertex's offset from the light (vf30), its inverse length (ERLENG, read a vertex later by MFP),
/// the normal's dot with it (vf31.w, MAX'd with 0), the squared length (vf20.w); the falloff `(28.w -
/// (light.w - len^2) ...)` clamped to 0..1, the colour times both added into the output.
fn local_lights(cx: &mut Cx) -> Result<Next, super::Refusal> {
    let x0 = bc(cx.vf(0), 0);
    let w0 = bc(cx.vf(0), 3);
    let v0 = cx.vf(0);
    cx.set_vi(5, 400); // 562
    let (a, b, c) = (cx.vi(3), cx.vi(4), cx.vi(9));
    cx.isw(0, 339, 0, a); // 563-565
    cx.isw(0, 339, 1, b);
    cx.isw(0, 339, 2, c);
    let n = cx.ilw(14, 339, 2); // 566
    cx.set_vi(7, n);
    cx.steps += 5;
    let dot_w = |cx: &mut Cx, v: V, out: usize| {
        let a = hw::mul4(v0, bc(v, 0));
        cx.fa(W, a);
        let a = hw::madd4(cx.s.acc, v0, bc(v, 1));
        cx.fa(W, a);
        let r = hw::madd4(cx.s.acc, v0, bc(v, 2));
        cx.fm(out, W, r);
    };
    loop {
        // 567-569 the vertex registers back from 339; 570 lq vf28, 1(vi05); 571 lq vf17, 0(vi05); 572 vi05
        // += 2; 573 vi07 -= 1; 574/575 the first vertex (vf24, vf25)
        let v = cx.ilw(0, 339, 0);
        cx.set_vi(3, v);
        let v = cx.ilw(0, 339, 1);
        cx.set_vi(4, v);
        let v = cx.ilw(0, 339, 2);
        cx.set_vi(9, v);
        cx.s.vf[28] = cx.lq(5, 1);
        cx.s.vf[17] = cx.lq(5, 0);
        cx.set_vi(5, cx.vi(5) + 2);
        cx.set_vi(7, cx.vi(7).wrapping_sub(1));
        cx.s.vf[24] = cx.lq(3, 0);
        cx.s.vf[25] = cx.lq(3, 1);
        let lp = cx.vf(17);
        let lc = cx.vf(28);
        // 578 sub.xyz vf30, vf17, vf24; 579 mr32.yz vf26, vf25; 581 vi03 += 3
        let r = hw::sub4(lp, cx.vf(24));
        cx.fm(30, XYZ, r);
        let m = cx.vf(25);
        cx.put(26, YZ, [0, m[2], m[3], 0]);
        cx.set_vi(3, cx.vi(3) + 3);
        // 583 addw.x vf26, vf00, vf24w | erleng.xyz p, vf30 (WAITP at 603 makes it P)
        let r = hw::add4(v0, bc(cx.vf(24), 3));
        let mut p_next = erleng(cx.vf(30));
        cx.fm(26, X, r);
        // 584 mul.xyz vf20, vf30, vf30; 585/586 the next vertex; 587 mul.xyzw vf31, vf30, vf26
        let r = hw::mul4(cx.vf(30), cx.vf(30));
        cx.fm(20, XYZ, r);
        cx.s.vf[24] = cx.lq(3, 0);
        cx.s.vf[25] = cx.lq(3, 1);
        let r = hw::mul4(cx.vf(30), cx.vf(26));
        cx.fm(31, XYZW, r);
        // 589 addw.x vf26, vf00, vf24w
        let r = hw::add4(v0, bc(cx.vf(24), 3));
        cx.fm(26, X, r);
        // 591-593 vf31.w the dot; 594-596 vf20.w the squared length (594 mr32.yz vf26, vf25 beside)
        dot_w(cx, cx.vf(31), 31);
        let a = hw::mul4(v0, bc(cx.vf(20), 0));
        let m = cx.vf(25);
        cx.put(26, YZ, [0, m[2], m[3], 0]);
        cx.fa(W, a);
        let a = hw::madd4(cx.s.acc, v0, bc(cx.vf(20), 1));
        cx.fa(W, a);
        let r = hw::madd4(cx.s.acc, v0, bc(cx.vf(20), 2));
        cx.fm(20, W, r);
        // 597 maxx.w vf31, vf31, vf00x; 598 vi03 += 3; 600 subw.w vf22, vf17, vf20w; 601 sub.xyz vf30,
        // vf17, vf24; 603 waitp
        let u = max4(cx.vf(31), x0);
        cx.put(31, W, u);
        cx.set_vi(3, cx.vi(3) + 3);
        let r = hw::sub4(lp, bc(cx.vf(20), 3));
        cx.fm(22, W, r);
        let r = hw::sub4(lp, cx.vf(24));
        cx.fm(30, XYZ, r);
        cx.s.p = p_next;
        cx.steps += 37; // 567-603
        loop {
            // 604 mulw.w vf22, vf22, vf28w; 605 mfp.x vf19, p (the newest ERLENG: after WAITP, or 23 pairs on)
            let r = hw::mul4(cx.vf(22), bc(lc, 3));
            cx.fm(22, W, r);
            let p_old = cx.s.p;
            cx.s.p = p_next;
            cx.s.vf[19][0] = if plant() == 4 { p_old } else { cx.s.p };
            // 606 erleng.xyz p, vf30
            p_next = erleng(cx.vf(30));
            // 607 mul.xyz vf20, vf30, vf30 | lq vf24, 0(vi03); 608 maxx.w vf22, vf22, vf00x | lq vf25, 1(vi03)
            let r = hw::mul4(cx.vf(30), cx.vf(30));
            cx.s.vf[24] = cx.lq(3, 0);
            cx.fm(20, XYZ, r);
            let u = max4(cx.vf(22), x0);
            cx.s.vf[25] = cx.lq(3, 1);
            cx.put(22, W, u);
            // 609 mulx.w vf21, vf31, vf19x; 611 mul.xyzw vf31, vf30, vf26
            let r = hw::mul4(cx.vf(31), bc(cx.vf(19), 0));
            cx.fm(21, W, r);
            let r = hw::mul4(cx.vf(30), cx.vf(26));
            cx.fm(31, XYZW, r);
            // 612 miniw.w vf22, vf22, vf00w | mr32.yz vf26, vf25; 613 miniw.w vf21, vf21, vf00w
            let u = min4(cx.vf(22), w0);
            let m = cx.vf(25);
            cx.put(26, YZ, [0, m[2], m[3], 0]);
            cx.put(22, W, u);
            let u = min4(cx.vf(21), w0);
            cx.put(21, W, u);
            // 615 mulax.w, 616 madday.w (vf31's dot into ACC); 617 mulw.w vf21, vf21, vf22w; 618 maddz.w vf31
            let a = hw::mul4(v0, bc(cx.vf(31), 0));
            cx.fa(W, a);
            let a = hw::madd4(cx.s.acc, v0, bc(cx.vf(31), 1));
            cx.fa(W, a);
            let r = hw::mul4(cx.vf(21), bc(cx.vf(22), 3));
            cx.fm(21, W, r);
            let r = hw::madd4(cx.s.acc, v0, bc(cx.vf(31), 2));
            cx.fm(31, W, r);
            // 619 mulax.w, 620 madday.w (vf20's) | lq vf27, 1(vi04); 621 mulw.xyz vf21, vf28, vf21w;
            // 622 maddz.w vf20
            let a = hw::mul4(v0, bc(cx.vf(20), 0));
            cx.fa(W, a);
            let a = hw::madd4(cx.s.acc, v0, bc(cx.vf(20), 1));
            cx.s.vf[27] = cx.lq(4, 1);
            cx.fa(W, a);
            let r = hw::mul4(lc, bc(cx.vf(21), 3));
            cx.fm(21, XYZ, r);
            let r = hw::madd4(cx.s.acc, v0, bc(cx.vf(20), 2));
            cx.fm(20, W, r);
            // 623 maxx.w vf31; 624 addw.x vf26, vf00, vf24w; 625 add.xyz vf27, vf21, vf27 | vi03 += 3;
            // 626 subw.w vf22, vf17, vf20w | vi09 -= 1; 627 sub.xyz vf30, vf17, vf24 | vi04 += 3
            let u = max4(cx.vf(31), x0);
            cx.put(31, W, u);
            let r = hw::add4(v0, bc(cx.vf(24), 3));
            cx.fm(26, X, r);
            let r = hw::add4(cx.vf(21), cx.vf(27));
            cx.set_vi(3, cx.vi(3) + 3);
            cx.fm(27, XYZ, r);
            let r = hw::sub4(lp, bc(cx.vf(20), 3));
            cx.set_vi(9, cx.vi(9).wrapping_sub(1));
            cx.fm(22, W, r);
            let r = hw::sub4(lp, cx.vf(24));
            cx.set_vi(4, cx.vi(4) + 3);
            cx.fm(30, XYZ, r);
            // 628 ibne vi09, vi00, 604; 629 sq vf27, -2(vi04) (its delay slot)
            let o = cx.vf(27);
            cx.sq(4, -2, XYZW, o);
            cx.steps += 26; // 604-629
            if cx.vi(9) == 0 {
                break;
            }
            cx.runaway()?;
        }
        // the last ERLENG lands: 27 pairs before the handler leaves, more before the next light's
        cx.s.p = p_next;
        // 630 ibne vi07, vi00, 567; 631
        cx.steps += 2;
        if cx.vi(7) == 0 {
            break;
        }
        cx.runaway()?;
    }
    cx.steps += 2; // 632 b 876, 633
    Ok(Next::Loop)
}

// ---------------------------------------------------------------------------------------------------
// tag 6: back faces

/// Tag 6 (890 `b 711`): per triangle record (vi04 = vi01 + 2.x, two quadwords each, vi09 = 2.w of them):
/// the first vertex's position (vi03 = vi01 + 4, + the record's .x) from the eye (qw 30) times the
/// record's normal (ITOF15 of +1), its sum in w (735); 739's FMAND takes that sum's sign (735's MAC, four
/// pairs on: `vi05` 16, the w sign), and the record's flag word (+0.w) keeps bits 1-14 and sets bit 0 when
/// the sum is not negative (740 `ibgtz` skips 742's `ior`).
pub fn tag6(cx: &mut Cx) -> Result<Next, super::Refusal> {
    let a = cx.ilw(1, 2, 0); // 711
    cx.set_vi(4, a);
    let n = cx.ilw(1, 2, 3); // 712
    cx.set_vi(9, n);
    let eye = cx.lq(0, 30); // 713
    cx.s.vf[26] = eye;
    cx.set_vi(3, cx.vi(1) + 4); // 714
    cx.set_vi(4, cx.vi(4) + cx.vi(1)); // 715
    let v = cx.ilw(4, 0, 0); // 716
    cx.set_vi(8, v);
    cx.s.vf[29] = cx.lq(4, 1); // 717
    cx.set_vi(5, 16); // 718
    cx.set_vi(11, cx.vi(3) + cx.vi(8)); // 720
    let u = itof(cx.vf(29), 15); // 721 itof15.xyzw vf29, vf29 | lq vf28, 0(vi11)
    cx.s.vf[28] = cx.lq(11, 0);
    cx.put(29, XYZW, u);
    let r = hw::sub4(eye, cx.vf(28)); // 725 sub.xyzw vf27, vf26, vf28
    cx.fm(27, XYZW, r);
    cx.steps += 2 + 18; // 890, 891, 711-728
    let v0 = cx.vf(0);
    loop {
        // 729 mul.xyzw vf30, vf27, vf29 | ilw.x vi08, 2(vi04); 730 lq vf29, 3(vi04); 731 ilw.w vi12, 0(vi04)
        let r = hw::mul4(cx.vf(27), cx.vf(29));
        let v = cx.ilw(4, 2, 0);
        cx.set_vi(8, v);
        cx.fm(30, XYZW, r);
        cx.s.vf[29] = cx.lq(4, 3);
        let f = cx.ilw(4, 0, 3);
        cx.set_vi(12, f);
        // 733 mulax.w acc, vf00, vf30x | iadd vi11, vi03, vi08; 734 madday.w | lq vf28, 0(vi11);
        // 735 maddz.w vf30, vf00, vf30z | iaddiu vi08, vi00, 32766
        let a = hw::mul4(v0, bc(cx.vf(30), 0));
        cx.set_vi(11, cx.vi(3) + cx.vi(8));
        cx.fa(W, a);
        let a = hw::madd4(cx.s.acc, v0, bc(cx.vf(30), 1));
        cx.s.vf[28] = cx.lq(11, 0);
        cx.fa(W, a);
        let r = hw::madd4(cx.s.acc, v0, bc(cx.vf(30), 2));
        cx.set_vi(8, 32766);
        cx.fm(30, W, r);
        let flags = if plant() == 1 { mac_of(a, W) } else { mac_of(r, W) };
        // 736 iand vi12, vi12, vi08; 737 itof15.xyzw vf29, vf29 | iaddiu vi08, vi00, 1
        cx.set_vi(12, cx.vi(12) & cx.vi(8));
        let u = itof(cx.vf(29), 15);
        cx.set_vi(8, 1);
        cx.put(29, XYZW, u);
        // 739 fmand vi13, vi05: 735's MAC; 740 ibgtz vi13, 743 (a FMAND's write: never delayed); 741
        cx.set_vi(13, flags & cx.vi(5));
        cx.steps += 13; // 729-741
        if cx.vs(13) <= 0 {
            cx.set_vi(12, cx.vi(12) | cx.vi(8)); // 742 ior vi12, vi12, vi08
            cx.steps += 1;
        }
        // 743 isw.w vi12, 0(vi04); 744 sub.xyzw vf27, vf26, vf28 | iaddi vi09, vi09, -1; 745 iaddi vi04, 2;
        // 746 ibgtz vi09, 729; 747
        let f = cx.vi(12);
        cx.isw(4, 0, 3, f);
        let r = hw::sub4(eye, cx.vf(28));
        cx.set_vi(9, cx.vi(9).wrapping_sub(1));
        cx.fm(27, XYZW, r);
        cx.set_vi(4, cx.vi(4) + 2);
        cx.steps += 5;
        if cx.vs(9) <= 0 {
            cx.steps += 2; // 748 b 876, 749
            return Ok(Next::Loop);
        }
    }
}

// ---------------------------------------------------------------------------------------------------
// tags 40 and 64: the triangles kicked

pub fn tag40(cx: &mut Cx) -> Result<Next, super::Refusal> {
    // 752 lq vf20, 38(vi00); 753 lq vf19, 1(vi01)
    cx.s.vf[20] = cx.lq(0, 38);
    cx.s.vf[19] = cx.lq(1, 1);
    cx.steps += 2 + 2;
    kick_triangles(cx)
}
pub fn tag64(cx: &mut Cx) -> Result<Next, super::Refusal> {
    // 813 lq vf19, 26(vi00); 814 b 754; 815
    cx.s.vf[19] = cx.lq(0, 26);
    cx.steps += 2 + 3;
    kick_triangles(cx)
}

/// 754-812: ACC = (vf20.w, vf20.w, vf20.w, 0) (the offset, `addaw.xyz` / `subaw.w`); the GIF tag (vf19)
/// with NLOOP 3 + EOP (32771) at both of 329's buffers (290, 300); per triangle record (vi04 = vi01 + 2.x,
/// vi13 = 2.w of them): when flag bit 0 is set and bit 1 or 39.w is, the three vertices (offsets in .x/.y/
/// .z, three quadwords each from 40) -- position plus ACC times (38.xyz, 327.w) FTOI0, UV FTOI4, colour --
/// to the buffer 329.x names, kicked, and the buffers swapped (329.x <-> 329.y), stored back at the end.
fn kick_triangles(cx: &mut Cx) -> Result<Next, super::Refusal> {
    let v0 = cx.vf(0);
    let a = hw::add4(v0, bc(cx.vf(20), 3)); // 754 addaw.xyz acc, vf00, vf20w | ilw.x vi04, 2(vi01)
    let r = cx.ilw(1, 2, 0);
    cx.set_vi(4, r);
    cx.fa(XYZ, a);
    let a = hw::sub4(v0, bc(v0, 3)); // 755 subaw.w acc, vf00, vf00w | iaddiu vi11, vi00, 32767
    cx.set_vi(11, 32767);
    cx.fa(W, a);
    let mac755 = cx.last;
    cx.set_vi(11, cx.vi(11) + 4); // 756
    cx.set_vi(4, cx.vi(4) + cx.vi(1)); // 757
    let tag = cx.vf(19);
    cx.sq(0, 290, XYZW, tag); // 758-761
    cx.sq(0, 300, XYZW, tag);
    let t = cx.vi(11);
    cx.isw(0, 290, 0, t);
    cx.isw(0, 300, 0, t);
    let n = cx.ilw(1, 2, 3); // 762
    cx.set_vi(13, n);
    let w = cx.lq(0, 327); // 763 lq.w vf20, 327(vi00)
    cx.put(20, W, w);
    let b = cx.ilw(0, 329, 0); // 764
    cx.set_vi(2, b);
    let b = cx.ilw(0, 329, 1); // 765
    cx.set_vi(8, b);
    cx.steps += 12; // 754-765
    let scale = cx.vf(20);
    loop {
        // 766 ilw.w vi12, 0(vi04); 767 vi11 1; 768/769 vi05/vi06 .x/.y; 770 iand vi03, vi12, vi11;
        // 771 ilw.w vi09, 39(vi00); 772 ibeq vi03, vi00, 806; 773 ilw.z vi07, 0(vi04) (its delay slot)
        let f = cx.ilw(4, 0, 3);
        cx.set_vi(12, f);
        cx.set_vi(11, 1);
        let a = cx.ilw(4, 0, 0);
        cx.set_vi(5, a);
        let b = cx.ilw(4, 0, 1);
        cx.set_vi(6, b);
        cx.set_vi(3, cx.vi(12) & cx.vi(11));
        let g = cx.ilw(0, 39, 3);
        cx.set_vi(9, g);
        let c = cx.ilw(4, 0, 2);
        cx.set_vi(7, c);
        cx.steps += 8;
        let mut draw = cx.vi(3) != 0;
        if draw {
            // 774 vi11 2; 775 iand vi03, vi12, vi11; 777 ior vi03, vi03, vi09; 779 ibeq vi03, vi00, 806;
            // 780 lq vf18, 41(vi05) (its delay slot)
            cx.set_vi(11, 2);
            cx.set_vi(3, cx.vi(12) & cx.vi(11));
            cx.set_vi(3, cx.vi(3) | cx.vi(9));
            cx.s.vf[18] = cx.lq(5, 41);
            cx.steps += 7;
            draw = cx.vi(3) != 0;
        }
        if draw {
            // 781-788: the three vertices' quadwords (vi05/06/07 + 40, 41, 42); 784-786 madd.xyzw the
            // positions (`acc + pos * vf20`), 787-792 FTOI4 the UVs, FTOI0 the positions
            cx.s.vf[27] = cx.lq(6, 41);
            cx.s.vf[30] = cx.lq(7, 41);
            cx.s.vf[19] = cx.lq(5, 42);
            let r = hw::madd4(cx.s.acc, cx.vf(18), scale);
            cx.s.vf[28] = cx.lq(6, 42);
            cx.fm(18, XYZW, r);
            let r = hw::madd4(cx.s.acc, cx.vf(27), scale);
            cx.s.vf[31] = cx.lq(7, 42);
            cx.fm(27, XYZW, r);
            let r = hw::madd4(cx.s.acc, cx.vf(30), scale);
            cx.s.vf[17] = cx.lq(5, 40);
            cx.fm(30, XYZW, r);
            let u = ftoi(cx.vf(19), 4);
            cx.s.vf[26] = cx.lq(6, 40);
            cx.put(19, XYZW, u);
            let u = ftoi(cx.vf(18), 0);
            cx.s.vf[29] = cx.lq(7, 40);
            cx.put(18, XYZW, u);
            // 789-791 the buffers swapped (vi11 the old vi02)
            cx.put(28, XYZW, ftoi(cx.vf(28), 4));
            cx.set_vi(11, cx.vi(2));
            cx.put(27, XYZW, ftoi(cx.vf(27), 0));
            cx.set_vi(2, cx.vi(8));
            cx.put(31, XYZW, ftoi(cx.vf(31), 4));
            cx.set_vi(8, cx.vi(11));
            cx.put(30, XYZW, ftoi(cx.vf(30), 0));
            // 792-800 the vertices behind the tag at vi02; 804 xgkick vi02
            // (the order differs from the pairs': nine distinct quadwords)
            for (k, r) in [17, 18, 19, 26, 27, 28, 29, 30, 31].into_iter().enumerate() {
                let o = cx.vf(r);
                cx.sq(2, k as i32 + 1, XYZW, o);
            }
            let q = cx.vi(2) & 1023;
            kick(cx.m, q, cx.k);
            cx.steps += 25; // 781-805
        }
        // 806 iaddi vi13, vi13, -1; 807 iaddi vi04, vi04, 2; 808 ibgtz vi13, 766; 809
        cx.set_vi(13, cx.vi(13).wrapping_sub(1));
        cx.set_vi(4, cx.vi(4) + 2);
        cx.steps += 4;
        if cx.vs(13) <= 0 {
            break;
        }
    }
    // 810 isw.x vi02, 329(vi00); 811 b 876; 812 isw.y vi08, 329(vi00) (its delay slot)
    let (a, b) = (cx.vi(2), cx.vi(8));
    cx.isw(0, 329, 0, a);
    cx.isw(0, 329, 1, b);
    cx.steps += 3;
    if plant() == 5 {
        cx.last = mac755;
    }
    Ok(Next::Loop)
}

// ---------------------------------------------------------------------------------------------------
// tag 42 (+44/46): the polygon kicked

/// Tag 42 (926 `b 847`): the clipped polygon (vi03 150, vi04 113, vi09 vi10 vertices) kicked when the GIF
/// tag at 112 (its .w) or 39.w is non-zero; otherwise nothing.
pub fn tag42(cx: &mut Cx) -> Result<Next, super::Refusal> {
    cx.set_vi(4, 113); // 847
    let a = cx.ilw(4, -1, 3); // 848 ilw.w vi05, -1(vi04)
    cx.set_vi(5, a);
    let b = cx.ilw(0, 39, 3); // 849
    cx.set_vi(6, b);
    cx.set_vi(3, 150); // 850
    cx.set_vi(9, cx.vi(10)); // 851 iadd vi09, vi10, vi00
    cx.set_vi(6, cx.vi(6) | cx.vi(5)); // 853; 855 ibne vi06, vi00, 816; 856
    cx.steps += 2 + 10;
    if cx.vi(6) == 0 {
        cx.steps += 2; // 857 b 876, 858
        return Ok(Next::Loop);
    }
    strip(cx)
}
pub fn tag44(cx: &mut Cx) -> Result<Next, super::Refusal> {
    // 859 vi03 150; 860 vi04 113; 861 b 816; 862 iaddi vi09, vi00, 2
    cx.set_vi(3, 150);
    cx.set_vi(4, 113);
    cx.set_vi(9, 2);
    cx.steps += 2 + 4;
    strip(cx)
}
pub fn tag46(cx: &mut Cx) -> Result<Next, super::Refusal> {
    // 863 lq vf19, 1(vi01); 864 vi05 40; 865 ilw.x vi10, 1(vi01); 866 vi03 41; 867 vi04 41; 868 sq vf19,
    // 0(vi05); 869 vi11 32767; 870 b 816; 871 iand vi09, vi10, vi11
    let g = cx.lq(1, 1);
    cx.s.vf[19] = g;
    cx.set_vi(5, 40);
    let n = cx.ilw(1, 1, 0);
    cx.set_vi(10, n);
    cx.set_vi(3, 41);
    cx.set_vi(4, 41);
    cx.sq(5, 0, XYZW, g);
    cx.set_vi(11, 32767);
    cx.set_vi(9, cx.vi(10) & cx.vi(11));
    cx.steps += 2 + 9;
    strip(cx)
}

/// 816-846: vf28 = (38.xyz, 327.w), ACC (38.w, 38.w, 38.w, 0); vi05 = vi04 - 1 (the GIF tag); per vertex
/// (three quadwords from vi03: position, UV, colour) to vi04: the colour plus vf00.x, the UV FTOI4, the
/// position `acc + pos * vf28` FTOI0 -- software pipelined, one vertex ahead -- while vi09 stays positive;
/// then the tag at 423 and the polygon at vi05 kicked.
fn strip(cx: &mut Cx) -> Result<Next, super::Refusal> {
    let v0 = cx.vf(0);
    let x0 = bc(v0, 0);
    cx.s.vf[28] = cx.lq(0, 38); // 816
    let a = hw::add4(v0, bc(cx.vf(28), 3)); // 817 addaw.xyz acc, vf00, vf28w | lq vf18, 1(vi03)
    cx.s.vf[18] = cx.lq(3, 1);
    cx.fa(XYZ, a);
    let a = hw::sub4(v0, bc(v0, 3)); // 818 subaw.w acc, vf00, vf00w | lq.w vf28, 327(vi00)
    let w = cx.lq(0, 327);
    cx.put(28, W, w);
    cx.fa(W, a);
    cx.set_vi(5, cx.vi(4).wrapping_sub(1)); // 819
    cx.s.vf[19] = cx.lq(3, 2); // 820
    cx.s.vf[17] = cx.lq(3, 0); // 821
    let s = cx.vf(28);
    let r = hw::madd4(cx.s.acc, cx.vf(18), s); // 822 madd.xyzw vf31, vf18, vf28
    cx.fm(31, XYZW, r);
    let u = ftoi(cx.vf(19), 4); // 824 ftoi4 vf30, vf19 | iaddi vi03, vi03, 3
    cx.set_vi(3, cx.vi(3) + 3);
    cx.put(30, XYZW, u);
    let r = hw::add4(cx.vf(17), x0); // 825 addx.xyzw vf21, vf17, vf00x
    cx.fm(21, XYZW, r);
    cx.s.vf[18] = cx.lq(3, 1); // 826
    let u = ftoi(cx.vf(31), 0); // 827 ftoi0 vf29, vf31 | lq vf19, 2(vi03)
    cx.s.vf[19] = cx.lq(3, 2);
    cx.put(29, XYZW, u);
    cx.s.vf[17] = cx.lq(3, 0); // 828
    cx.set_vi(3, cx.vi(3) + 3); // 829
    cx.steps += 14; // 816-829
    loop {
        // 830 madd.xyzw vf31, vf18, vf28 | sq vf30, 2(vi04); 831 sq vf29, 1(vi04); 832 sq vf21, 0(vi04)
        let r = hw::madd4(cx.s.acc, cx.vf(18), s);
        let o = cx.vf(30);
        cx.sq(4, 2, XYZW, o);
        cx.fm(31, XYZW, r);
        let o = cx.vf(29);
        cx.sq(4, 1, XYZW, o);
        let o = cx.vf(21);
        cx.sq(4, 0, XYZW, o);
        // 833 ftoi4 vf30, vf19 | lq vf18, 1(vi03); 834 addx vf21, vf17, vf00x | lq vf19, 2(vi03);
        // 835 lq vf17, 0(vi03); 836 ftoi0 vf29, vf31 | iaddi vi09, vi09, -1; 837 iaddi vi04, vi04, 3
        let u = ftoi(cx.vf(19), 4);
        cx.s.vf[18] = cx.lq(3, 1);
        cx.put(30, XYZW, u);
        let r = hw::add4(cx.vf(17), x0);
        cx.s.vf[19] = cx.lq(3, 2);
        cx.fm(21, XYZW, r);
        cx.s.vf[17] = cx.lq(3, 0);
        let u = ftoi(cx.vf(31), 0);
        cx.set_vi(9, cx.vi(9).wrapping_sub(1));
        cx.put(29, XYZW, u);
        cx.set_vi(4, cx.vi(4) + 3);
        // 838 ibgtz vi09, 830; 839 iaddi vi03, vi03, 3 (its delay slot)
        cx.set_vi(3, cx.vi(3) + 3);
        cx.steps += 10;
        if cx.vs(9) <= 0 {
            break;
        }
    }
    // 840 iaddiu vi06, vi00, 423; 841 xgkick vi06; 843 xgkick vi05; 845 b 876, 846
    cx.set_vi(6, 423);
    kick(cx.m, 423, cx.k);
    let q = cx.vi(5) & 1023;
    kick(cx.m, q, cx.k);
    cx.steps += 7;
    Ok(Next::Loop)
}
