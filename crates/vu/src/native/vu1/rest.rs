//! (lane vu1rest, N4) The VU1 command handlers lanes N2 and N3 do not write: the registry of this lane's
//! handlers ([`handler`]), the helpers they share ([`M`]), and the small ones -- the light tints (92-98), the
//! decal unpack (70/72), the line strip's triangle list (80), the map passes' opening and closing words
//! (114/116), the restarts (0, 68), the no-op (74) and the colour fill of the line path (90). The map passes
//! are [`super::maps`], the skinned mesh [`super::skin`].
//!
//! **The jump table** (884-1004: 61 `b` entries, tag = 2k, every delay slot NOP/NOP), accounted entry by
//! entry:
//!
//! | tags | jump target | lane |
//! |---|---|---|
//! | 2, 4, 76, 78 | 1006, 1058, 1049, 1092 | N2 (`clip`) |
//! | 66 | 872 (the end) | N0 (`vu1::end`) |
//! | 6; 8-14; 16-22; 24-30; 32-38; 40-46; 84-88; 104-112 | 711; 447-492; 498-553; 648-704; 559-642; 752-863; 187-203; 356-407 | N3 |
//! | 64, 100 | 813 (`b 754`, into tag 40's body), 149 | N3 (written in its `pipe` beside tag 40) |
//! | 48/50 detail, 52/54 specular, 56/58 light map, 60/62 shadow map, 118/120 projected map | 1108/1142, 1234/1323, 1152/1147, 1392/1472, 1328/1387 | here ([`super::maps`]) |
//! | 114, 116 | 1101, 1104 | here |
//! | 82, 102 (and the MSCNT resume at 1656) | 1568, 1477 | here ([`super::skin`]) |
//! | 70, 72 | 244, 248 (into 233) | here |
//! | 80 | 255 | here |
//! | 90 | 206 (into 84's fill at 189) | here |
//! | 92, 94, 96, 98 | 155, 173, 177, 181 (into 158) | here |
//! | 0 | `b 0` (the object header again) | here: native only through the header's routine (lane N3), [`tail`] |
//! | 68 | `b 874` (XTOP, the cursor reset) | here |
//! | 74 | `b 876` (the next command) | here |
//!
//! Which tags the game builds (decomp `vis_vu.cpp`: `VuBatchProgram`, `VuMapPasses`, `VuUpdate`,
//! `VuBatchProgram_Decals`): 2, 4, 6, 8, 10, 12, 16, 18, 20, 24, 26, 28, 32, 34, 40, 42, 44, 48-62, 64, 66, 70,
//! 72, 76, 78, 82, 84, 86, 88, 92, 94, 96, 100, 102, 104, 112-120. Never built there: 0, 14, 22, 30, 36, 38,
//! 46, 68, 74, 80, 90, 98, 106, 108, 110 -- live table entries the r0001 EE never sends; the handlers here are
//! held by the fuzz only (`tests/native_rest.rs`) and say so.
//!
//! **Tails.** The map passes end in `jr vi06` to 752 (tag 40's body: the triangles kicked) or 847 (tag 42's:
//! the clipped polygon's strip), tag 0 in `b 0`. Those bodies are lane N3's; a pass runs its tail through
//! N3's handler of tag 40 or 42 (the jump-table pair 924/925 or 926/927, `b` and a NOP, counted by that
//! handler and not here): with N3's handlers in the registry (lane vu1pipe) the passes are native whole, and
//! tag 0 runs N3's header routine from pair 0 (`head::header`, ending the launch at the E bit); a `jr vi06`
//! to any other pc refuses ([`Refusal::Jump`]). [`run_body`] (a pass's body to its tail) stays for a check
//! that wants the body alone.
//!
//! **Conventions** (as lane N2's): every VF, VI, ACC lane, Q, P, I and MAC the pairs write is written, dead
//! ones included; MAC is the newest FMAC's (tracked in [`M`], written where a handler leaves); floats are
//! [`hw`]'s four-lane forms (the interpreter's own); a pair's upper and lower read before either writes;
//! the pairs are counted exactly (`Cx::steps`).

#![allow(clippy::needless_range_loop)]

use super::{Cx, Handler, Next, TABLE};
use crate::core::{MAX_STEPS, kick};
use crate::float as fl;
use crate::float::hw;
use crate::native::Refusal;

pub(super) type V = [u32; 4];

pub(super) const X: u32 = 8;
pub(super) const Y: u32 = 4;
pub(super) const Z: u32 = 2;
pub(super) const W: u32 = 1;
pub(super) const XY: u32 = 12;
pub(super) const YZ: u32 = 6;
pub(super) const ZW: u32 = 3;
pub(super) const XYW: u32 = 13;
pub(super) const XYZ: u32 = 14;
pub(super) const XYZW: u32 = 15;

/// The jump-table entries (`884 + tag`) written here and in [`super::maps`] / [`super::skin`].
pub const TAG0: u32 = TABLE;
pub const TAG68: u32 = TABLE + 68;
pub const TAG70: u32 = TABLE + 70;
pub const TAG72: u32 = TABLE + 72;
pub const TAG74: u32 = TABLE + 74;
pub const TAG80: u32 = TABLE + 80;
pub const TAG90: u32 = TABLE + 90;
pub const TAG92: u32 = TABLE + 92;
pub const TAG94: u32 = TABLE + 94;
pub const TAG96: u32 = TABLE + 96;
pub const TAG98: u32 = TABLE + 98;
pub const TAG114: u32 = TABLE + 114;
pub const TAG116: u32 = TABLE + 116;

/// A handler's body to its tail, registered at `BODY + target` (never a pc the dispatch forms: it masks to
/// micro memory's 2048 pairs) for the per-handler check ([`run_body`]).
pub const BODY: u32 = 0x1000;

/// (negative controls) A planted fault, for `tests/native_plant.rs`: 0 none (the default, and the only value
/// outside that test); 1 the specular pass's FMAND (1291) reads the MAC of 1286 rather than 1287's; 2 the
/// specular pass's `addx.w | mr32.w` on vf27 (1260) keeps the lower's result; 3 the skinned mesh's first
/// path (1595) reads I before 1590's LOI; 4 the shadow pass's MINI on vf31 (1450) dropped; 5 tag 80's
/// strip-to-list loop skips 311's step (the third offset the second's). Read where it bites.
#[doc(hidden)]
pub static PLANT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub(super) fn plant() -> u8 {
    PLANT.load(std::sync::atomic::Ordering::Relaxed)
}

/// This lane's handlers by jump-table target (and the skinned mesh's continuation at [`super::SKIN`], the
/// code an MSCNT resumes at), and the pass bodies at `BODY + target`.
pub(super) fn handler(target: u32) -> Option<Handler> {
    use super::{maps, skin};
    Some(match target {
        TAG0 => tag0,
        TAG68 => tag68,
        TAG70 => tag70,
        TAG72 => tag72,
        TAG74 => tag74,
        TAG80 => tag80,
        TAG90 => tag90,
        TAG92 => tag92,
        TAG94 => tag94,
        TAG96 => tag96,
        TAG98 => tag98,
        TAG114 => tag114,
        TAG116 => tag116,
        skin::TAG82 => skin::tag82,
        skin::TAG102 => skin::tag102,
        super::SKIN => skin::resume,
        maps::TAG48 => maps::tag48,
        maps::TAG50 => maps::tag50,
        maps::TAG52 => maps::tag52,
        maps::TAG54 => maps::tag54,
        maps::TAG56 => maps::tag56,
        maps::TAG58 => maps::tag58,
        maps::TAG60 => maps::tag60,
        maps::TAG62 => maps::tag62,
        maps::TAG118 => maps::tag118,
        maps::TAG120 => maps::tag120,
        t if t == BODY + TAG0 => body0,
        t if t >= BODY => return maps::body(t - BODY),
        _ => return None,
    })
}

/// Whether `target` (a jump-table target, or [`super::SKIN`]) is this lane's.
pub fn is_rest(target: u32) -> bool {
    target < BODY && handler(target).is_some()
}

/// The pc a handler's last jump leaves for when that is not the dispatch (876) or the end: a map pass's
/// `jr vi06` (752 or 847, fixed per tag) or tag 0's `b 0`.
pub fn tail_of(target: u32) -> Option<u32> {
    use super::maps::*;
    match target {
        TAG0 => Some(0),
        TAG48 | TAG52 | TAG56 | TAG60 | TAG118 => Some(752),
        TAG50 | TAG54 | TAG58 | TAG62 | TAG120 => Some(847),
        _ => None,
    }
}

/// The jump-table target whose handler runs the code at a tail pc (its table pair, `b` and a NOP, uncounted).
fn tail_target(pc: u32) -> Option<u32> {
    match pc {
        752 => Some(TABLE + 40),
        847 => Some(TABLE + 42),
        _ => None,
    }
}

/// Whether the code at a tail pc has a native handler (lane N3's tags 40 and 42; the header for 0).
pub fn tail_native(pc: u32) -> bool {
    pc == super::HEAD || tail_target(pc).is_some_and(|t| super::handler(t).is_some())
}

/// A handler's jump to `pc` (`from` the jumping pair): the code there run by its own native handler, or a
/// refusal ([`Refusal::Jump`]) while there is none.
pub(super) fn tail(cx: &mut Cx, from: u32, pc: u32) -> Result<Next, Refusal> {
    if pc == super::HEAD {
        // (lane vu1pipe) tag 0's `b 0`: the header's routine from pair 0, which ends the launch at its E bit
        return Ok(Next::End(super::head::header(cx)));
    }
    let h = tail_target(pc).and_then(super::handler).ok_or(Refusal::Jump { from, to: pc })?;
    // that handler counts its jump-table pair (`b`, NOP/NOP), which this jump did not run
    cx.steps -= 2;
    h(cx)
}

/// A handler's body run to its tail (the per-handler check's entry while the tail is not native): the tail
/// pc, or the refusal, and the pairs run.
pub fn run_body(
    target: u32,
    st: &mut crate::core::VuState,
    mem: &mut [u32; crate::core::MEMQ * 4],
    kicks: &mut Vec<crate::core::GifPacket>,
) -> Option<(Result<u32, Refusal>, u64)> {
    let tpc = st.tpc;
    let (r, steps) = super::run_handler(BODY + target, st, mem, kicks)?;
    st.tpc = tpc;
    Some((
        r.and_then(|n| match n {
            Next::End(pc) => Ok(pc),
            Next::Loop => Err(Refusal::Jump { from: target, to: 876 }),
        }),
        steps,
    ))
}

// ---------------------------------------------------------------------------------------------------
// the helpers

#[inline(always)]
pub(super) fn bc(v: V, c: usize) -> V {
    [v[c]; 4]
}

/// The lanes of `v` on dest `d` over `into`.
#[inline(always)]
pub(super) fn put(into: &mut V, d: u32, v: V) {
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

/// A VI as an address base or a signed compare (`sx16`).
#[inline(always)]
pub(super) fn sx(v: u32) -> i32 {
    v as u16 as i16 as i32
}

/// OPMULA's / OPMSUB's operands: (fs.yzx, ft.zxy) on lanes x, y, z.
#[inline(always)]
pub(super) fn outer(fs: V, ft: V) -> (V, V) {
    ([fs[1], fs[2], fs[0], 0], [ft[2], ft[0], ft[1], 0])
}

/// MR32: the vector turned one lane (x <- y, y <- z, z <- w, w <- x).
#[inline(always)]
pub(super) fn mr32(v: V) -> V {
    [v[1], v[2], v[3], v[0]]
}

#[inline(always)]
pub(super) fn max4(a: V, b: V) -> V {
    std::array::from_fn(|c| fl::max(a[c], b[c]))
}

#[inline(always)]
pub(super) fn min4(a: V, b: V) -> V {
    std::array::from_fn(|c| fl::min(a[c], b[c]))
}

/// ERLENG's P: 1 / sqrt(x^2 + y^2 + z^2), summed y + x first, as the interpreter's.
#[inline]
pub(super) fn erleng(v: V) -> u32 {
    let (s0, s1, s2) = (hw::mul(v[0], v[0]), hw::mul(v[1], v[1]), hw::mul(v[2], v[2]));
    let tot = hw::add(hw::add(s1, s0), s2);
    hw::div(0x3F80_0000, hw::sqrt(tot))
}

/// A handler's machine: the launch's [`Cx`] and the newest FMAC (its result and dest), the MAC register
/// written once where the handler leaves ([`M::done`]).
pub(super) struct M<'c, 'a> {
    pub cx: &'c mut Cx<'a>,
    last: Option<(V, u32)>,
}

impl<'c, 'a> M<'c, 'a> {
    #[inline(always)]
    pub fn new(cx: &'c mut Cx<'a>) -> Self {
        M { cx, last: None }
    }
    /// `n` pairs run.
    #[inline(always)]
    pub fn n(&mut self, n: u64) {
        self.cx.steps += n;
    }
    #[inline(always)]
    pub fn vi(&self, r: usize) -> u32 {
        self.cx.s.vi[r]
    }
    /// A VI as a conditional branch or an address reads it: signed.
    #[inline(always)]
    pub fn vs(&self, r: usize) -> i32 {
        sx(self.cx.s.vi[r])
    }
    #[inline(always)]
    pub fn svi(&mut self, r: usize, v: u32) {
        debug_assert!(r != 0);
        self.cx.s.vi[r] = v & 0xFFFF;
    }
    #[inline(always)]
    pub fn vf(&self, r: usize) -> V {
        self.cx.s.vf[r]
    }
    #[inline(always)]
    pub fn acc(&self) -> V {
        self.cx.s.acc
    }
    #[inline(always)]
    pub fn i(&self) -> V {
        [self.cx.s.i; 4]
    }
    #[inline(always)]
    pub fn q(&self) -> V {
        [self.cx.s.q; 4]
    }
    /// The lanes of `v` on dest `d` into VF `r`, no flags (lower ops, MAX/MINI, ITOF/FTOI).
    #[inline(always)]
    pub fn put(&mut self, r: usize, d: u32, v: V) {
        debug_assert!(r != 0);
        put(&mut self.cx.s.vf[r], d, v);
    }
    /// An FMAC's result into VF `r` on dest `d`: the newest MAC.
    #[inline(always)]
    pub fn fm(&mut self, r: usize, d: u32, v: V) {
        self.put(r, d, v);
        self.last = Some((v, d));
    }
    /// An FMAC's result into ACC on dest `d`: the newest MAC.
    #[inline(always)]
    pub fn fa(&mut self, d: u32, v: V) {
        put(&mut self.cx.s.acc, d, v);
        self.last = Some((v, d));
    }
    /// The MAC an FMAND reads when it is the newest FMAC's (the pairs say which, per site).
    #[inline(always)]
    pub fn mac_now(&self) -> u32 {
        match self.last {
            Some((v, d)) => mac_of(v, d),
            None => self.cx.s.mac,
        }
    }
    /// `ilw.c vit, imm(vis)`.
    #[inline(always)]
    pub fn ilw(&self, base: usize, imm: i32, c: usize) -> u32 {
        self.cx.m[qa(sx(self.cx.s.vi[base]) + imm) + c] & 0xFFFF
    }
    /// `ilwr.c vit, (vis)`.
    #[inline(always)]
    pub fn ilwr(&self, base: usize, c: usize) -> u32 {
        self.cx.m[qa(self.cx.s.vi[base] as i32) + c] & 0xFFFF
    }
    /// `isw.c vit, imm(vis)` (one lane).
    #[inline(always)]
    pub fn isw(&mut self, base: usize, imm: i32, c: usize, v: u32) {
        let a = qa(sx(self.cx.s.vi[base]) + imm);
        self.cx.m[a + c] = v & 0xFFFF;
    }
    /// A quadword (`lq`).
    #[inline(always)]
    pub fn lq(&self, base: usize, imm: i32) -> V {
        let a = qa(sx(self.cx.s.vi[base]) + imm);
        [self.cx.m[a], self.cx.m[a + 1], self.cx.m[a + 2], self.cx.m[a + 3]]
    }
    /// `lq.dest vfR, imm(vis)`.
    #[inline(always)]
    pub fn lqd(&mut self, r: usize, d: u32, base: usize, imm: i32) {
        let v = self.lq(base, imm);
        self.put(r, d, v);
    }
    /// `sq.dest`.
    #[inline(always)]
    pub fn sq(&mut self, base: usize, imm: i32, d: u32, v: V) {
        let a = qa(sx(self.cx.s.vi[base]) + imm);
        for c in 0..4 {
            if d & (8 >> c) != 0 {
                self.cx.m[a + c] = v[c];
            }
        }
    }
    /// `sq.dest vfR, imm(vis)`.
    #[inline(always)]
    pub fn sqr(&mut self, r: usize, d: u32, base: usize, imm: i32) {
        let v = self.vf(r);
        self.sq(base, imm, d, v);
    }
    /// `lqi.xyzw vfR, (vi++)`.
    #[inline(always)]
    pub fn lqi(&mut self, r: usize, vi: usize) {
        let a = qa(self.cx.s.vi[vi] as i32);
        let v = [self.cx.m[a], self.cx.m[a + 1], self.cx.m[a + 2], self.cx.m[a + 3]];
        self.put(r, XYZW, v);
        self.svi(vi, self.vi(vi) + 1);
    }
    /// `mfir.dest vfR, vis`.
    #[inline(always)]
    pub fn mfir(&mut self, r: usize, d: u32, vi: usize) {
        let v = self.vs(vi) as u32;
        self.put(r, d, [v; 4]);
    }
    /// `xgkick vis`: the packet read now, appended.
    #[inline(always)]
    pub fn kick(&mut self, vi: usize) {
        let q = self.cx.s.vi[vi] & (crate::core::MEMQ as u32 - 1);
        kick(self.cx.m, q, self.cx.k);
    }
    /// The interpreter's runaway (a loop's count wrapped, say): refused.
    #[inline(always)]
    pub fn over(&self) -> Result<(), Refusal> {
        if self.cx.steps > MAX_STEPS as u64 {
            Err(Refusal::Runaway)
        } else {
            Ok(())
        }
    }
    /// The handler leaves: MAC as the newest FMAC left it.
    #[inline(always)]
    pub fn done(&mut self) {
        if let Some((v, d)) = self.last.take() {
            self.cx.s.mac = mac_of(v, d);
        }
    }
    /// The handler leaves for the next command (`b 876` and its delay slot, counted by the caller).
    #[inline(always)]
    pub fn next(mut self) -> Result<Next, Refusal> {
        self.done();
        Ok(Next::Loop)
    }
}

/// MAC's bits for a result on a dest (zero bits 3..0, sign bits 7..4, x first), as the interpreter's.
#[inline(always)]
pub(super) fn mac_of(v: V, d: u32) -> u32 {
    fl::mac4(v) & (d | d << 4)
}

// ---------------------------------------------------------------------------------------------------
// 0, 68, 74: the restarts and the no-op (fuzz-held only: the r0001 EE builds none of them)

/// Tag 0 (884 `b 0`, 885): the object header again, from pc 0 -- the header's routine (lane N3), reached as
/// a jump. Fuzz-held only.
pub fn tag0(cx: &mut Cx) -> Result<Next, Refusal> {
    cx.steps += 2;
    tail(cx, 884, 0)
}

/// Tag 0's body: its jump-table pair, to pc 0.
fn body0(cx: &mut Cx) -> Result<Next, Refusal> {
    cx.steps += 2;
    Ok(Next::End(0))
}

/// Tag 68 (952 `b 874`, 953): 874 `xtop vi01`, 875 `iaddiu vi14, vi00, 0` -- the batch base re-read and the
/// list's cursor back to its first command. Fuzz-held only.
pub fn tag68(cx: &mut Cx) -> Result<Next, Refusal> {
    cx.s.vi[1] = cx.s.top & 0xFFFF;
    cx.s.vi[14] = 0;
    cx.steps += 4;
    Ok(Next::Loop)
}

/// Tag 74 (958 `b 876`, 959): the next command. Fuzz-held only.
pub fn tag74(cx: &mut Cx) -> Result<Next, Refusal> {
    cx.steps += 2;
    Ok(Next::Loop)
}

// ---------------------------------------------------------------------------------------------------
// 114, 116: the map passes' opening and closing commands (VuMapPasses)

/// Tag 114 (998 `b 1101`): 1101 `isw.w vi00, 39(vi00)` (39.w = 0: the passes' flag the strip kick reads at
/// 849), 1102 `b 876`, 1103.
pub fn tag114(cx: &mut Cx) -> Result<Next, Refusal> {
    let mut m = M::new(cx);
    m.isw(0, 39, 3, 0);
    m.n(5);
    m.next()
}

/// Tag 116 (1000 `b 1104`): 1104 `iaddiu vi03, vi00, 2`, 1105 `isw.w vi03, 39(vi00)`, 1106 `b 876`, 1107.
pub fn tag116(cx: &mut Cx) -> Result<Next, Refusal> {
    let mut m = M::new(cx);
    m.svi(3, 2);
    m.isw(0, 39, 3, 2);
    m.n(6);
    m.next()
}

// ---------------------------------------------------------------------------------------------------
// 92-98: the light tint (`data_004B4A68`), per vertex colour through the tint at qw 328

/// Tag 92 (976 `b 155`): 155 `iaddiu vi03, vi01, 4`, 156 `iaddiu vi04, vi00, 40`, 157 `ilw.z vi09, 2(vi01)`
/// (the batch's vertex count); the vertices at 40. Fuzz-held only (no sample sets the tint flag).
pub fn tag92(cx: &mut Cx) -> Result<Next, Refusal> {
    let mut m = M::new(cx);
    m.svi(3, m.vi(1) + 4);
    m.svi(4, 40);
    let v = m.ilw(1, 2, 2);
    m.svi(9, v);
    m.n(5);
    tint(m)
}

/// Tag 94 (978 `b 173`): 173 `iaddi vi03, vi08, 0`, 174 `iaddiu vi04, vi00, 150`, 175 `b 158`, 176 `iaddiu
/// vi09, vi10, 0` -- the clipped polygon (vi08, vi10 vertices) at 150. Fuzz-held only.
pub fn tag94(cx: &mut Cx) -> Result<Next, Refusal> {
    let mut m = M::new(cx);
    m.svi(3, m.vi(8));
    m.svi(4, 150);
    m.svi(9, m.vi(10));
    m.n(6);
    tint(m)
}

/// Tag 96 (980 `b 177`): 177 `iaddiu vi03, vi00, 40`, 178 `iaddiu vi04, vi00, 150`, 179 `b 158`, 180
/// `iaddi vi09, vi00, 2` -- the line clipper's segment at 150. Fuzz-held only.
pub fn tag96(cx: &mut Cx) -> Result<Next, Refusal> {
    let mut m = M::new(cx);
    m.svi(3, 40);
    m.svi(4, 150);
    m.svi(9, 2);
    m.n(6);
    tint(m)
}

/// Tag 98 (982 `b 181`): 181 `ilw.x vi10, 1(vi01)`, 182 `iaddiu vi03, vi01, 2`, 183 `iaddiu vi04, vi00, 40`,
/// 184 `iaddiu vi11, vi00, 32767`, 185 `b 158`, 186 `iand vi09, vi10, vi11` -- the line strip's count.
/// Fuzz-held only (never built).
pub fn tag98(cx: &mut Cx) -> Result<Next, Refusal> {
    let mut m = M::new(cx);
    let v = m.ilw(1, 1, 0);
    m.svi(10, v);
    m.svi(3, m.vi(1) + 2);
    m.svi(4, 40);
    m.svi(11, 32767);
    m.svi(9, m.vi(10) & m.vi(11));
    m.n(8);
    tint(m)
}

/// 158-172: per vertex (vi04 + 1, three quadwords a vertex), the colour (vf20) through the tint row vf29 (qw
/// 328): ACC = vf29 * c.x + vf29 * c.y + vf29 * c.z, the colour = ACC + vf29 * vf29.w, stored back.
fn tint(mut m: M) -> Result<Next, Refusal> {
    m.lqd(20, XYZW, 4, 1); // 158 lq vf20, 1(vi04)
    m.lqd(29, XYZW, 0, 328); // 159 lq vf29, 328(vi00); 160-162 NOP/NOP
    m.n(5);
    loop {
        let t = m.vf(29);
        let a = hw::mul4(t, bc(m.vf(20), 0)); // 163 mulax.xyz acc, vf29, vf20x | iaddi vi04, vi04, 3
        m.fa(XYZ, a);
        m.svi(4, m.vi(4) + 3);
        let a = hw::madd4(m.acc(), t, bc(m.vf(20), 1)); // 164 madday.xyz acc, vf29, vf20y
        m.fa(XYZ, a);
        let a = hw::madd4(m.acc(), t, bc(m.vf(20), 2)); // 165 maddaz.xyz acc, vf29, vf20z | lq vf20, 1(vi04)
        let l = m.lq(4, 1);
        m.fa(XYZ, a);
        m.put(20, XYZW, l);
        let r = hw::madd4(m.acc(), t, bc(t, 3)); // 166 maddw.xyz vf24, vf29, vf29w
        m.fm(24, XYZ, r);
        m.svi(9, m.vi(9).wrapping_sub(1)); // 167 isubiu vi09, vi09, 1; 168
        m.sqr(24, XYZ, 4, -2); // 169 ibne vi09, vi00, 163; 170 sq.xyz vf24, -2(vi04) (its delay slot)
        m.n(8);
        if m.vi(9) == 0 {
            break;
        }
    }
    m.n(2); // 171 b 876, 172
    m.next()
}

// ---------------------------------------------------------------------------------------------------
// 90: the line path's colour fill (84's body at 189 on the strip's vertices)

/// Tag 90 (974 `b 206`): 206 `ilw.x vi10, 1(vi01)`, 207, 208 `iaddiu vi04, vi00, 41`, 209 `iaddiu vi11, vi00,
/// 32767`, 210 `b 189`, 211 `iand vi09, vi10, vi11`; then 189-199: the colour at qw 327 into three vertices
/// a step (+1, +4, +7 of vi04), vi09 counting down by three while positive. Fuzz-held only (never built).
pub fn tag90(cx: &mut Cx) -> Result<Next, Refusal> {
    let mut m = M::new(cx);
    let v = m.ilw(1, 1, 0);
    m.svi(10, v);
    m.svi(4, 41);
    m.svi(11, 32767);
    m.svi(9, m.vi(10) & m.vi(11));
    m.n(8);
    m.lqd(28, XYZW, 0, 327); // 189 lq vf28, 327(vi00); 190, 191
    m.n(3);
    loop {
        m.svi(9, m.vi(9).wrapping_sub(3)); // 192 iaddi vi09, vi09, -3
        m.sqr(28, XYZW, 4, 1); // 193-195
        m.sqr(28, XYZW, 4, 4);
        m.sqr(28, XYZW, 4, 7);
        m.svi(4, m.vi(4) + 9); // 196 ibgtz vi09, 192; 197 iaddi vi04, vi04, 9 (its delay slot)
        m.n(6);
        if m.vs(9) <= 0 {
            break;
        }
    }
    m.n(2); // 198 b 876, 199
    m.next()
}

// ---------------------------------------------------------------------------------------------------
// 70, 72: the decal batch's packed vertices to floats

/// Tag 70 (954 `b 244`): 244 `iaddiu vi03, vi01, 6`, 245 `ilw.z vi09, 2(vi01)`, 246 `b 233`, 247 -- a decal
/// batch's (`VuBatchProgram_Decals`, a visual not a mesh). Fuzz-held only (no sample drew a decal).
pub fn tag70(cx: &mut Cx) -> Result<Next, Refusal> {
    let mut m = M::new(cx);
    m.svi(3, m.vi(1) + 6);
    let v = m.ilw(1, 2, 2);
    m.svi(9, v);
    m.n(6);
    itof_words(m)
}

/// Tag 72 (956 `b 248`): 248 `ilw.x vi09, 1(vi01)`, 249 `iaddiu vi03, vi01, 4`, 250 `iaddiu vi11, vi00,
/// 32767`, 251, 252 `iand vi09, vi09, vi11`, 253 `b 233`, 254 -- the line batch's (`m_1c != 3`), its count
/// the strip's low 15 bits.
pub fn tag72(cx: &mut Cx) -> Result<Next, Refusal> {
    let mut m = M::new(cx);
    let v = m.ilw(1, 1, 0);
    m.svi(9, v);
    m.svi(3, m.vi(1) + 4);
    m.svi(11, 32767);
    m.svi(9, m.vi(9) & m.vi(11));
    m.n(9);
    itof_words(m)
}

/// 233-243: per vertex (vi03, three quadwords a step) its first quadword ITOF0'd in place; vi09 counting
/// down while positive.
fn itof_words(mut m: M) -> Result<Next, Refusal> {
    m.lqd(20, XYZW, 3, 0); // 233 lq vf20, 0(vi03); 234-236
    m.n(4);
    loop {
        let f = hw::itof4(m.vf(20), 0); // 237 itof0.xyzw vf24, vf20 | isubiu vi09, vi09, 1
        m.put(24, XYZW, f);
        m.svi(9, m.vi(9).wrapping_sub(1));
        m.lqd(20, XYZW, 3, 3); // 238 lq vf20, 3(vi03)
        m.svi(3, m.vi(3) + 3); // 239
        m.sqr(24, XYZW, 3, -3); // 240 ibgtz vi09, 237; 241 sq vf24, -3(vi03) (its delay slot)
        m.n(5);
        if m.vs(9) <= 0 {
            break;
        }
    }
    m.n(2); // 242 b 876, 243
    m.next()
}

// ---------------------------------------------------------------------------------------------------
// 80: a line strip's batch rebuilt as a triangle list with face normals

/// Tag 80 (964 `b 255`, 255-354): the strip's count (+1.x, low 15 bits) divided by 3 (DIV, ITOF/FTOI: the
/// triangles), the batch's vertices moved up three quadwords from the end (the room for the list's
/// header), a triangle list (+2: the offset, its count .w) written after them -- three vertex offsets and a
/// flag word 1 a triangle -- and per triangle the face's normal (the cross product of two edges, FTOI15) in
/// the record's second quadword. Fuzz-held only (never built by the r0001 EE).
pub fn tag80(cx: &mut Cx) -> Result<Next, Refusal> {
    let mut m = M::new(cx);
    m.n(2);
    let v = m.ilw(1, 1, 0); // 255 ilw.x vi10, 1(vi01); 256
    m.svi(10, v);
    m.svi(11, 32767); // 257
    m.cx.s.i = 0x4040_0000; // 258 loi 3.0
    m.svi(10, m.vi(10) & m.vi(11)); // 259; 260
    m.mfir(20, Z, 10); // 261 mfir.z vf20, vi10
    let r = hw::add4(m.vf(0), m.i()); // 262 addi.x vf18, vf00, i | mfir.x vf17, vi10
    m.mfir(17, X, 10);
    m.fm(18, X, r);
    m.mfir(19, X, 10); // 263; 264, 265
    let f = hw::itof4(m.vf(17), 0); // 266 itof0.x vf17, vf17
    m.put(17, X, f);
    let f = hw::itof4(m.vf(19), 0); // 267 itof0.x vf19, vf19; 268, 269
    m.put(19, X, f);
    m.cx.s.q = hw::div(m.vf(17)[0], m.vf(18)[0]); // 270 div q, vf17x, vf18x
    let r = hw::mul4(m.vf(19), m.i()); // 271 muli.x vf19, vf19, i | waitq
    m.fm(19, X, r);
    let r = hw::add4(m.vf(0), m.q()); // 272 addq.x vf18, vf00, q; 273-275
    m.fm(18, X, r);
    let f = hw::ftoi4(m.vf(18), 0); // 276 ftoi0.x vf18, vf18
    m.put(18, X, f);
    let f = hw::ftoi4(m.vf(19), 0); // 277 ftoi0.x vf19, vf19; 278, 279
    m.put(19, X, f);
    m.svi(9, m.vf(18)[0]); // 280 mtir vi09, vf18x
    m.svi(3, m.vf(19)[0]); // 281 mtir vi03, vf19x; 282, 283
    m.mfir(20, W, 9); // 284 mfir.w vf20, vi09
    m.svi(4, m.vi(3) + 2); // 285 iaddiu vi04, vi03, 2
    m.mfir(20, X, 4); // 286 mfir.x vf20, vi04
    m.svi(2, m.vi(1) + m.vi(4)); // 287 iadd vi02, vi01, vi04
    m.svi(2, m.vi(2).wrapping_sub(1)); // 288 iaddi vi02, vi02, -1
    m.n(34);
    // 289-300: the vertices moved up three quadwords, from the last down (vi10 of them)
    loop {
        m.lqd(28, XYZW, 2, -1); // 289-291
        m.lqd(29, XYZW, 2, -2);
        m.lqd(30, XYZW, 2, -3);
        m.sqr(28, XYZW, 2, 0); // 292; 293-295
        m.sqr(29, XYZW, 2, -1);
        m.sqr(30, XYZW, 2, -2);
        m.svi(2, m.vi(2).wrapping_sub(3)); // 296
        m.svi(10, m.vi(10).wrapping_sub(1)); // 297; 298; 299 ibne vi10, vi00, 289; 300
        m.n(12);
        if m.vi(10) == 0 {
            break;
        }
    }
    m.sqr(20, XYZW, 1, 2); // 301 sq.xyzw vf20, 2(vi01): the list's offset (.x) and count (.w)
    m.svi(2, m.vi(1) + m.vi(4)); // 302
    m.svi(4, 0); // 303
    m.svi(11, 0); // 304
    m.svi(6, 1); // 305
    m.n(5);
    // 306-323: the records, vi09 of them: offsets 0, 3, 6 (then 9, 12, 15 ...) and the flag word 1
    loop {
        let v = m.vi(11);
        m.isw(2, 0, 0, v); // 306 isw.x vi11, 0(vi02)
        m.svi(11, m.vi(11) + 3); // 307; 308, 309
        let v = m.vi(11);
        m.isw(2, 0, 1, v); // 310
        if plant() != 5 {
            m.svi(11, m.vi(11) + 3); // 311; 312, 313
        }
        let v = m.vi(11);
        m.isw(2, 0, 2, v); // 314
        m.svi(11, m.vi(11) + 3); // 315; 316, 317
        let v = m.vi(6);
        m.isw(2, 0, 3, v); // 318 isw.w vi06, 0(vi02)
        m.svi(2, m.vi(2) + 2); // 319
        m.svi(9, m.vi(9).wrapping_sub(1)); // 320
        m.svi(4, m.vi(4) + 1); // 321; 322 ibne vi09, vi00, 306; 323
        m.n(18);
        if m.vi(9) == 0 {
            break;
        }
    }
    let v = m.ilw(1, 2, 0); // 324 ilw.x vi04, 2(vi01); 325-327
    m.svi(4, v);
    m.svi(2, m.vi(4) + m.vi(1)); // 328 iadd vi02, vi04, vi01
    let v = m.ilw(1, 1, 0); // 329 ilw.x vi10, 1(vi01); 330
    m.svi(10, v);
    m.svi(3, m.vi(1) + 4); // 331
    m.svi(11, 32767); // 332
    m.svi(9, m.vi(10) & m.vi(11)); // 333; 334
    m.n(11);
    // 335-353: per triangle (three vertices, nine quadwords), its normal into the record's second quadword
    loop {
        m.lqd(26, XYZW, 3, 0); // 335; 336-338
        m.lqd(28, XYZW, 3, 3);
        m.lqd(29, XYZW, 3, 6);
        let r = hw::sub4(m.vf(26), m.vf(28)); // 339 sub.xyz vf26, vf26, vf28
        m.fm(26, XYZ, r);
        let r = hw::sub4(m.vf(29), m.vf(28)); // 340 sub.xyz vf28, vf29, vf28; 341-343
        m.fm(28, XYZ, r);
        let (a, b) = outer(m.vf(28), m.vf(26)); // 344 opmula.xyz acc, vf28, vf26
        let r = hw::mul4(a, b);
        m.fa(XYZ, r);
        let (a, b) = outer(m.vf(26), m.vf(28)); // 345 opmsub.xyz vf29, vf26, vf28; 346-348
        let r = hw::msub4(m.acc(), a, b);
        m.fm(29, XYZ, r);
        let f = hw::ftoi4(m.vf(29), 15); // 349 ftoi15.xyz vf29, vf29 | iaddiu vi03, vi03, 9
        m.put(29, XYZ, f);
        m.svi(3, m.vi(3) + 9);
        m.svi(9, m.vi(9).wrapping_sub(3)); // 350
        m.svi(2, m.vi(2) + 2); // 351
        m.sqr(29, XYZW, 2, -1); // 352 ibgtz vi09, 335; 353 sq.xyzw vf29, -1(vi02) (its delay slot)
        m.n(19);
        if m.vs(9) <= 0 {
            break;
        }
        m.over()?;
    }
    m.n(2); // 354 b 876, 355
    m.next()
}
