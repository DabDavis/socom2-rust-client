//! (lane vu1native, N1) VU0's microcode ([`super::Image::Vu0R0001`], zMath_Init's `vu0_CodeSegment`: 418 pairs)
//! natively. The game calls it by `vcallms` at the stub table's pairs 0, 2 .. 16, each a `b` to its routine;
//! every routine is straight-line work on VF registers ending at an E bit, and only the box test (entry 6)
//! and the polygon's two halves (entries 2 and 4) branch. No routine touches data memory.
//!
//! **Timing.** The interpreter's model is sequential for registers (every read-after-write stalls), so on a
//! path only three things could depend on it: Q (each DIV/SQRT here is followed by WAITQ before Q is read
//! or the routine ends: Q is always the new value), a branch reading a VI from before a recent write (none
//! here: `plan_dump vu0` shows no delayed read), and the MAC instance a FMAND sees. `plan_dump vu0` (2,000+
//! random starts per entry) shows each FMAND seeing exactly the FMAC four pairs before it, on every path
//! met: that pair is cited at each read. The end MAC register is the last FMAC's flags on the path taken
//! (MAX/MINI and ITOF/FTOI write none; MULA/MADDA/OPMULA do).
//!
//! **Floats** are [`crate::float::hw`] under one [`hw::Rtz`] guard per launch (the port's MXCSR: toward
//! zero, FTZ, DAZ), the same functions the interpreter runs; nothing is simplified algebraically (`vf00 +
//! x` is computed, not taken as `x`: DAZ and -0 make them differ), and VF0 is read from the state.
//!
//! **Held by** `tests/native_fuzz.rs` (every entry on random registers with raw float patterns, and the
//! polygon's entry-2-then-4 sequence, against the interpreter: 1,000,000 launches equal, all 418 pairs reached),
//! `tests/native_plant.rs` (five planted faults, each caught), `VU_NATIVE_CHECK=1` on M51 `--play` (600 frames:
//! 8,990,996 launches of the simulation's and the fog's, all equal, none refused), and the sim crate's record
//! tests with native on (`sim::body::Vu0`).
//!
//! **Cost** (callgrind, instructions a launch with the gate, against the interpreter's `run`): fog 430 / 1,336,
//! polygon first edge 599 / 2,684, next edge 448 / 1,961, box test 984 / 4,893, `CQuat::Apply` 605 / 2,171,
//! plane 296 / 1,012, to world 501 / 1,469 (`examples/vu0_bench.rs`).

use super::Refusal;
use crate::core::VuState;
use crate::float as fl;
use crate::float::hw;

type V = [u32; 4];

const X: u32 = 8;
const Y: u32 = 4;
const Z: u32 = 2;
const W: u32 = 1;
const XYZ: u32 = 14;
const XYZW: u32 = 15;

/// The LOI immediates (the I bit's lower words).
const ONE: u32 = 0x3F80_0000;
const MINUS_ONE: u32 = 0xBF80_0000;
/// -1e-5 (pair 289) and 1e-5 (pair 342): the polygon's edge tolerances.
const MINUS_EPS: u32 = 0xB727_C5AC;
const EPS: u32 = 0x3727_C5AC;
/// -1.00001 (pair 295).
const MINUS_ONE_EPS: u32 = 0xBF80_0054;
/// 255.0 (pair 401): the fog's ceiling.
const F255: u32 = 0x437F_0000;

/// MAC's bits for a result on a dest (zero bits 3..0, sign bits 7..4, x first), as the interpreter's.
#[inline(always)]
fn mac_of(v: V, d: u32) -> u32 {
    fl::mac4(v) & (d | d << 4)
}

/// (negative controls) A planted fault, for `tests/native_fuzz.rs` to show the fuzz catches it: 0 none (the
/// default, and the only value outside that test); 1 the box test's first FMAND reads the FMAC before the
/// one 4 pairs back; 2 a `ibgtz` taken skips its delay slot's FMAC; 3 the end MAC is the FMAC before the
/// last; 4 the polygon edge's I-bit delay slot (357) skipped when its branch is taken; 5 `to_world` leaves the
/// DIV's Q unseen at the end. Read once a launch.
#[doc(hidden)]
pub static PLANT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// A launch's registers and the newest FMAC (its result and dest): the end MAC register.
struct M<'a> {
    s: &'a mut VuState,
    last: Option<(V, u32)>,
    prev: Option<(V, u32)>,
    plant: u8,
}

impl M<'_> {
    #[inline(always)]
    fn vf(&self, r: usize) -> V {
        self.s.vf[r]
    }
    /// `vfR.c` broadcast (the `x`/`y`/`z`/`w` operand forms).
    #[inline(always)]
    fn bc(&self, r: usize, c: usize) -> V {
        [self.s.vf[r][c]; 4]
    }
    #[inline(always)]
    fn i(&self) -> V {
        [self.s.i; 4]
    }
    #[inline(always)]
    fn q(&self) -> V {
        [self.s.q; 4]
    }
    /// The lanes of `v` on dest `d` into VF `r` (never VF0), no flags (lower ops, MAX/MINI, ITOF/FTOI).
    #[inline(always)]
    #[allow(clippy::needless_range_loop)]
    fn put(&mut self, r: usize, d: u32, v: V) {
        debug_assert!(r != 0);
        for c in 0..4 {
            if d & (8 >> c) != 0 {
                self.s.vf[r][c] = v[c];
            }
        }
    }
    /// An FMAC's result into VF `r` on dest `d`: the newest MAC. Its flags, for a FMAND that reads them.
    #[inline(always)]
    fn fmac(&mut self, r: usize, d: u32, v: V) -> (V, u32) {
        self.put(r, d, v);
        self.prev = self.last;
        self.last = Some((v, d));
        (v, d)
    }
    /// An FMAC's result into ACC.
    #[inline(always)]
    #[allow(clippy::needless_range_loop)]
    fn acc(&mut self, d: u32, v: V) {
        for c in 0..4 {
            if d & (8 >> c) != 0 {
                self.s.acc[c] = v[c];
            }
        }
        self.prev = self.last;
        self.last = Some((v, d));
    }
    #[inline(always)]
    fn vi(&mut self, r: usize, v: u32) {
        self.s.vi[r] = v & 0xFFFF;
    }
    /// A VI as a conditional branch reads it: its low 16 bits, signed.
    #[inline(always)]
    fn vs(&self, r: usize) -> i32 {
        self.s.vi[r] as u16 as i16 as i32
    }
    /// The launch's end: MAC is the newest FMAC's.
    fn end(self, pc: u32) -> u32 {
        if let Some((v, d)) = if self.plant == 3 { self.prev } else { self.last } {
            self.s.mac = mac_of(v, d);
        }
        pc
    }
}

/// OPMULA's / OPMSUB's operands: (fs.yzx, ft.zxy) on lanes x, y, z.
#[inline(always)]
fn outer(fs: V, ft: V) -> (V, V) {
    ([fs[1], fs[2], fs[0], 0], [ft[2], ft[0], ft[1], 0])
}

/// MR32: the vector turned one lane (x <- y, y <- z, z <- w, w <- x).
#[inline(always)]
fn mr32(v: V) -> V {
    [v[1], v[2], v[3], v[0]]
}

#[inline(always)]
fn max4(a: V, b: V) -> V {
    std::array::from_fn(|c| fl::max(a[c], b[c]))
}

#[inline(always)]
fn min4(a: V, b: V) -> V {
    std::array::from_fn(|c| fl::min(a[c], b[c]))
}

/// Gate 2 for VU0: every stub-table entry is native.
pub fn covers(pc: u32) -> Result<(), Refusal> {
    match pc {
        0 | 2 | 4 | 6 | 8 | 10 | 12 | 14 | 16 => Ok(()),
        _ => Err(Refusal::Entry { pc }),
    }
}

/// A launch at a stub-table entry (`b` to the routine, its delay slot NOP/NOP): the end pc (its E bit's
/// delay slot, NOP/NOP in every routine).
pub fn launch(st: &mut VuState, pc: u32) -> Result<u32, Refusal> {
    covers(pc)?;
    let _rtz = hw::Rtz::new();
    let plant = PLANT.load(std::sync::atomic::Ordering::Relaxed);
    let mut m = M {
        s: st,
        last: None,
        prev: None,
        plant,
    };
    let end = match pc {
        0 => fog(&mut m),
        2 => poly_first(&mut m),
        4 => poly_edge(&mut m),
        6 => box_test(&mut m),
        8 => quat_matrix(&mut m),
        10 => quat_apply(&mut m),
        12 => matrix4(&mut m),
        14 => plane(&mut m),
        _ => to_world(&mut m),
    };
    Ok(m.end(end))
}

/// Entry 0 (pairs 401-416): the altitude fog of one point (`client::vu0fog`): vf20 the point (w an
/// integer), vf17/vf18 the camera's fog altitudes and scales; the answer in vf14.x as a 12.4 integer.
fn fog(m: &mut M) -> u32 {
    m.s.i = F255; // 401 (I bit)
    let t = hw::itof4(m.vf(20), 4); // 401 itof4.w vf20, vf20
    m.put(20, W, t);
    let t = hw::sub4(m.vf(20), m.vf(17)); // 402 sub.xyz vf22, vf20, vf17
    m.fmac(22, XYZ, t);
    let t = hw::mul4(m.vf(20), m.bc(18, 3)); // 403 mulw.w vf14, vf20, vf18w
    m.fmac(14, W, t);
    let t = hw::mul4(m.vf(22), m.vf(18)); // 404 mul.xyz vf26, vf22, vf18
    m.fmac(26, XYZ, t);
    let t = hw::add4(m.vf(14), m.bc(17, 3)); // 405 addw.w vf14, vf14, vf17w
    m.fmac(14, W, t);
    let t = hw::mul4(m.vf(0), m.bc(26, 0)); // 406 mulax.w acc, vf00, vf26x
    m.acc(W, t);
    let t = hw::madd4(m.s.acc, m.vf(0), m.bc(26, 1)); // 407 madday.w acc, vf00, vf26y
    m.acc(W, t);
    let t = hw::madd4(m.s.acc, m.vf(0), m.bc(26, 2)); // 408 maddz.w vf26, vf00, vf26z
    m.fmac(26, W, t);
    let t = min4(m.vf(14), m.i()); // 409 minii.w vf14, vf14, i
    m.put(14, W, t);
    let t = max4(m.vf(14), m.bc(0, 0)); // 410 maxx.w vf14, vf14, vf00x
    m.put(14, W, t);
    let t = min4(m.vf(26), m.bc(0, 3)); // 411 miniw.w vf26, vf26, vf00w
    m.put(26, W, t);
    let t = max4(m.vf(26), m.bc(0, 0)); // 412 maxx.w vf28, vf26, vf00x
    m.put(28, W, t);
    let t = hw::mul4(m.vf(14), m.bc(28, 3)); // 413 mulw.w vf14, vf14, vf28w
    m.fmac(14, W, t);
    let t = hw::add4(m.vf(0), m.bc(14, 3)); // 414 addw.x vf14, vf00, vf14w
    m.fmac(14, X, t);
    let t = hw::ftoi4(m.vf(14), 4); // 415 ftoi4.x vf14, vf14
    m.put(14, X, t);
    417 // 416 E, 417 its delay slot
}

/// Entry 10 (pairs 18-51): `CQuat::Apply` -- vf1 the quaternion, vf2 the point (w 0); the turned point in
/// vf3 (`sim::body::Vu0::apply`).
fn quat_apply(m: &mut M) -> u32 {
    m.s.i = ONE; // 18 (I bit)
    let t = hw::mul4(m.vf(1), m.vf(2)); // 18 mul.xyz vf05, vf01, vf02
    m.fmac(5, XYZ, t);
    let (t, r12) = (hw::add4(m.vf(1), m.bc(1, 3)), mr32(m.vf(1))); // 19 addw.w vf07, vf01, vf01w | mr32.xyzw vf12, vf01
    m.put(12, XYZW, r12);
    m.fmac(7, W, t);
    let (t, r15) = (hw::add4(m.vf(0), m.i()), mr32(m.vf(2))); // 20 addi.xyzw vf10, vf00, i | mr32.xyzw vf15, vf02
    m.put(15, XYZW, r15);
    m.fmac(10, XYZW, t);
    let t = hw::add4(m.vf(0), m.bc(2, 2)); // 21 addz.x vf13, vf00, vf02z
    m.fmac(13, X, t);
    let t = hw::add4(m.vf(0), m.bc(1, 2)); // 22 addz.x vf14, vf00, vf01z
    m.fmac(14, X, t);
    let t = hw::mul4(m.vf(7), m.bc(1, 3)); // 23 mulw.w vf11, vf07, vf01w
    m.fmac(11, W, t);
    let t = hw::mul4(m.vf(10), m.bc(5, 0)); // 24 mulax.w acc, vf10, vf05x
    m.acc(W, t);
    let t = hw::madd4(m.s.acc, m.vf(10), m.bc(5, 1)); // 25 madday.w acc, vf10, vf05y
    m.acc(W, t);
    let t = hw::madd4(m.s.acc, m.vf(10), m.bc(5, 2)); // 26 maddz.w vf06, vf10, vf05z
    m.fmac(6, W, t);
    let t = hw::sub4(m.vf(11), m.bc(0, 3)); // 27 subw.w vf11, vf11, vf00w
    m.fmac(11, W, t);
    let t = hw::add4(m.vf(0), m.bc(1, 0)); // 28 addx.z vf12, vf00, vf01x
    m.fmac(12, Z, t);
    let t = hw::add4(m.vf(0), m.bc(2, 0)); // 29 addx.z vf15, vf00, vf02x
    m.fmac(15, Z, t);
    let t = hw::add4(m.vf(0), m.bc(2, 0)); // 30 addx.y vf13, vf00, vf02x
    m.fmac(13, Y, t);
    let t = hw::add4(m.vf(0), m.bc(1, 0)); // 31 addx.y vf14, vf00, vf01x
    m.fmac(14, Y, t);
    let t = hw::mul4(m.vf(2), m.bc(11, 3)); // 32 mulw.xyz vf16, vf02, vf11w
    m.fmac(16, XYZ, t);
    let t = hw::mul4(m.vf(1), m.bc(6, 3)); // 33 mulw.xyz vf17, vf01, vf06w
    m.fmac(17, XYZ, t);
    let t = hw::add4(m.vf(0), m.bc(2, 1)); // 34 addy.z vf13, vf00, vf02y
    m.fmac(13, Z, t);
    let t = hw::add4(m.vf(0), m.bc(1, 1)); // 35 addy.z vf14, vf00, vf01y
    m.fmac(14, Z, t);
    let t = hw::mul4(m.vf(12), m.vf(13)); // 38 mul.xyz vf18, vf12, vf13
    m.fmac(18, XYZ, t);
    let t = hw::mul4(m.vf(14), m.vf(15)); // 39 mul.xyz vf19, vf14, vf15
    m.fmac(19, XYZ, t);
    let t = hw::add4(m.vf(16), m.vf(17)); // 40 add.xyz vf16, vf16, vf17
    m.fmac(16, XYZ, t);
    let t = hw::sub4(m.vf(18), m.vf(19)); // 42 sub.xyz vf18, vf18, vf19
    m.fmac(18, XYZ, t);
    let t = hw::mul4(m.vf(18), m.bc(7, 3)); // 46 mulw.xyz vf18, vf18, vf07w
    m.fmac(18, XYZ, t);
    let t = hw::add4(m.vf(16), m.vf(18)); // 50 add.xyz vf03, vf16, vf18
    m.fmac(3, XYZ, t);
    52 // 51 E, 52 its delay slot
}

/// Entry 8 (pairs 53-81): a quaternion (vf1) to rotation rows in vf2-vf4 (not called by the client: held by
/// the fuzz only).
fn quat_matrix(m: &mut M) -> u32 {
    let t = hw::add4(m.vf(1), m.vf(1)); // 53 add.xyz vf05, vf01, vf01
    m.fmac(5, XYZ, t);
    let t = hw::add4(m.vf(0), m.bc(0, 3)); // 55 addaw.xyz acc, vf00, vf00w
    m.acc(XYZ, t);
    let (t, r7) = (hw::mul4(m.vf(1), m.vf(5)), mr32(m.vf(5))); // 57 mul.xyz vf06, vf01, vf05 | mr32.xy vf07, vf05
    m.put(7, X | Y, r7);
    m.fmac(6, XYZ, t);
    let t = hw::add4(m.vf(0), m.bc(5, 0)); // 58 addx.z vf07, vf00, vf05x
    m.fmac(7, Z, t);
    m.s.i = MINUS_ONE; // 59 (I bit)
    let t = hw::mul4(m.vf(5), m.bc(1, 3)); // 59 mulw.xyz vf08, vf05, vf01w
    m.fmac(8, XYZ, t);
    let t = hw::mul4(m.vf(6), m.i()); // 61 muli.xyz vf06, vf06, i
    m.fmac(6, XYZ, t);
    let t = hw::mul4(m.vf(7), m.vf(5)); // 62 mul.xyz vf09, vf07, vf05
    m.fmac(9, XYZ, t);
    let t = hw::add4(m.vf(6), m.bc(6, 2)); // 63 addz.y vf02, vf06, vf06z
    m.fmac(2, Y, t);
    let t = hw::add4(m.vf(9), m.bc(8, 1)); // 64 addy.x vf12, vf09, vf08y
    m.fmac(12, X, t);
    let t = hw::add4(m.vf(6), m.bc(6, 2)); // 65 addz.x vf03, vf06, vf06z
    m.fmac(3, X, t);
    let t = hw::add4(m.vf(8), m.bc(9, 0)); // 67 addx.z vf02, vf08, vf09x
    m.fmac(2, Z, t);
    let t = hw::add4(m.vf(0), m.bc(0, 3)); // 69 addw.xyz vf10, vf00, vf00w
    m.fmac(10, XYZ, t);
    let t = hw::add4(m.vf(8), m.bc(9, 2)); // 70 addz.y vf12, vf08, vf09z
    m.fmac(12, Y, t);
    let r2 = mr32(m.vf(2)); // 71 mr32.xy vf02, vf02
    m.put(2, X | Y, r2);
    let t = hw::add4(m.vf(6), m.bc(6, 0)); // 72 addx.y vf04, vf06, vf06x
    m.fmac(4, Y, t);
    let t = hw::sub4(m.vf(9), m.bc(8, 2)); // 73 subz.x vf03, vf09, vf08z
    m.fmac(3, X, t);
    let t = hw::add4(m.vf(0), m.bc(12, 1)); // 74 addy.x vf03, vf00, vf12y
    m.fmac(3, X, t);
    let t = hw::madd4(m.s.acc, m.vf(10), m.bc(4, 1)); // 75 maddy.z vf04, vf10, vf04y
    m.fmac(4, Z, t);
    let t = hw::madd4(m.s.acc, m.vf(10), m.bc(2, 0)); // 76 maddx.x vf02, vf10, vf02x
    m.fmac(2, X, t);
    let t = hw::madd4(m.s.acc, m.vf(10), m.bc(3, 0)); // 77 maddx.y vf03, vf10, vf03x
    m.fmac(3, Y, t);
    let t = hw::sub4(m.vf(9), m.bc(8, 1)); // 78 suby.z vf02, vf09, vf08y
    m.fmac(2, Z, t);
    let t = hw::sub4(m.vf(9), m.bc(8, 0)); // 79 subx.y vf04, vf09, vf08x
    m.fmac(4, Y, t);
    let t = hw::add4(m.vf(0), m.bc(12, 0)); // 80 addx.z vf03, vf00, vf12x
    m.fmac(3, Z, t);
    82 // 81 E, 82 its delay slot
}

/// Entry 12 (pairs 380-399): four rows vf8-vf11 through the matrix vf4-vf7 into vf12-vf15 (not called by the
/// client: held by the fuzz only).
fn matrix4(m: &mut M) -> u32 {
    // 380-383, 384-387, 388-391, 392-395: mulax/madday/maddaz.xyzw acc, maddw.xyzw vfD, vf07, vfSw
    for (src, dst) in [(8, 12), (9, 13), (10, 14), (11, 15)] {
        let t = hw::mul4(m.vf(4), m.bc(src, 0));
        m.acc(XYZW, t);
        let t = hw::madd4(m.s.acc, m.vf(5), m.bc(src, 1));
        m.acc(XYZW, t);
        let t = hw::madd4(m.s.acc, m.vf(6), m.bc(src, 2));
        m.acc(XYZW, t);
        let t = hw::madd4(m.s.acc, m.vf(7), m.bc(src, 3));
        m.fmac(dst, XYZW, t);
    }
    400 // 399 E, 400 its delay slot
}

/// Entry 14 (pairs 279-286): `LoadPlaneVU0` -- the plane's normal through the points vf4, vf5, vf6:
/// vf3 = (vf6 - vf5) x (vf4 - vf5), by OPMULA/OPMSUB.
fn plane(m: &mut M) -> u32 {
    let t = hw::sub4(m.vf(4), m.vf(5)); // 279 sub.xyz vf07, vf04, vf05
    m.fmac(7, XYZ, t);
    let t = hw::sub4(m.vf(6), m.vf(5)); // 280 sub.xyz vf08, vf06, vf05
    m.fmac(8, XYZ, t);
    let (a, b) = outer(m.vf(8), m.vf(7)); // 284 opmula.xyz acc, vf08, vf07
    let t = hw::mul4(a, b);
    m.acc(XYZ, t);
    let (a, b) = outer(m.vf(7), m.vf(8)); // 285 opmsub.xyz vf03, vf07, vf08
    let t = hw::msub4(m.s.acc, a, b);
    m.fmac(3, XYZ, t);
    287 // 286 E, 287 its delay slot
}

/// Entry 16 (pairs 364-378): the hit to the world (`sim::collide` to_world) -- the normal vf26 normalised
/// through the matrix vf4-vf7 (SQRT, then 1/len by DIV), the point vf27 transformed.
fn to_world(m: &mut M) -> u32 {
    let t = hw::mul4(m.vf(26), m.vf(26)); // 364 mul.xyz vf28, vf26, vf26
    m.fmac(28, XYZ, t);
    let t = hw::add4(m.vf(28), m.bc(28, 1)); // 365 addy.x vf28, vf28, vf28y
    m.fmac(28, X, t);
    let t = hw::add4(m.vf(28), m.bc(28, 2)); // 366 addz.x vf28, vf28, vf28z
    m.fmac(28, X, t);
    let q = hw::sqrt(m.vf(28)[0]); // 367 sqrt q, vf28x
    let t = hw::mul4(m.vf(4), m.bc(26, 0)); // 368 mulax.xyz acc, vf04, vf26x
    m.acc(XYZ, t);
    let t = hw::madd4(m.s.acc, m.vf(5), m.bc(26, 1)); // 369 madday.xyz acc, vf05, vf26y
    m.acc(XYZ, t);
    m.s.q = q; // 370 waitq: the SQRT's result visible
    let t = hw::madd4(m.s.acc, m.vf(6), m.bc(26, 2)); // 370 maddz.xyz vf26, vf06, vf26z
    m.fmac(26, XYZ, t);
    let t = hw::add4(m.vf(0), m.q()); // 371 addq.x vf28, vf00, q
    m.fmac(28, X, t);
    let t = hw::mul4(m.vf(4), m.bc(27, 0)); // 372 mulax.xyzw acc, vf04, vf27x
    m.acc(XYZW, t);
    let t = hw::madd4(m.s.acc, m.vf(5), m.bc(27, 1)); // 373 madday.xyzw acc, vf05, vf27y
    m.acc(XYZW, t);
    let t = hw::madd4(m.s.acc, m.vf(6), m.bc(27, 2)); // 374 maddaz.xyzw acc, vf06, vf27z
    m.acc(XYZW, t);
    // 375 maddw.xyzw vf27, vf07, vf00w | div q, vf00w, vf28x (each reads before either writes)
    let q = hw::div(m.vf(0)[3], m.vf(28)[0]);
    let t = hw::madd4(m.s.acc, m.vf(7), m.bc(0, 3));
    m.fmac(27, XYZW, t);
    if m.plant != 5 {
        m.s.q = q; // 376 waitq
    }
    let t = hw::mul4(m.vf(26), m.q()); // 377 mulq.xyz vf26, vf26, q
    m.fmac(26, XYZ, t);
    379 // 378 E, 379 its delay slot
}

/// Entry 2 (pairs 288-334): `CDIPoly::GetIntersect`'s first edge -- the segment vf1 (tip) / vf2 (tail, w the
/// back-face mask) against the plane through vf4 with normal vf3: the hit in vf29 (w 0 when the segment
/// misses or faces away), the edge vf5 - vf4 crossed with the normal in vf8 for entry 4. Branches:
/// 317 (no sign change between the ends: miss), 319 (both ends behind), 321 (the mask refuses the side).
fn poly_first(m: &mut M) -> u32 {
    let t = hw::sub4(m.vf(5), m.vf(4)); // 288 sub.xyz vf07, vf05, vf04
    m.fmac(7, XYZ, t);
    m.s.i = MINUS_EPS; // 289 (I bit)
    let t = hw::add4(m.vf(0), m.vf(4)); // 289 add.xyz vf06, vf00, vf04
    m.fmac(6, XYZ, t);
    let t = hw::sub4(m.vf(2), m.vf(4)); // 290 sub.xyz vf26, vf02, vf04
    m.fmac(26, XYZ, t);
    let t = hw::sub4(m.vf(1), m.vf(4)); // 291 sub.xyz vf27, vf01, vf04
    m.fmac(27, XYZ, t);
    let t = hw::add4(m.vf(0), m.i()); // 292 addi.xyz vf29, vf00, i
    m.fmac(29, XYZ, t);
    let t = hw::mul4(m.vf(26), m.vf(3)); // 294 mul.xyz vf26, vf26, vf03
    m.fmac(26, XYZ, t);
    m.s.i = MINUS_ONE_EPS; // 295 (I bit)
    let t = hw::mul4(m.vf(27), m.vf(3)); // 295 mul.xyz vf27, vf27, vf03
    m.fmac(27, XYZ, t);
    let v = m.vf(2)[3]; // 297 mtir vi11, vf02w
    m.vi(11, v);
    let t = hw::mul4(m.vf(0), m.bc(26, 0)); // 298 mulax.w acc, vf00, vf26x
    m.acc(W, t);
    let t = hw::madd4(m.s.acc, m.vf(0), m.bc(26, 1)); // 299 madday.w acc, vf00, vf26y
    m.acc(W, t);
    let t = hw::madd4(m.s.acc, m.vf(0), m.bc(26, 2)); // 300 maddz.w vf30, vf00, vf26z
    m.fmac(30, W, t);
    let t = hw::mul4(m.vf(0), m.bc(27, 0)); // 301 mulax.w acc, vf00, vf27x
    m.acc(W, t);
    let t = hw::madd4(m.s.acc, m.vf(0), m.bc(27, 1)); // 302 madday.w acc, vf00, vf27y
    m.acc(W, t);
    let t = hw::madd4(m.s.acc, m.vf(0), m.bc(27, 2)); // 303 maddz.w vf31, vf00, vf27z
    m.fmac(31, W, t);
    let (a, b) = outer(m.vf(3), m.vf(7)); // 304 opmula.xyz acc, vf03, vf07
    let t = hw::mul4(a, b);
    m.acc(XYZ, t);
    let (a, b) = outer(m.vf(7), m.vf(3)); // 305 opmsub.xyz vf08, vf07, vf03
    let t = hw::msub4(m.s.acc, a, b);
    m.fmac(8, XYZ, t);
    let t = hw::add4(m.vf(0), m.i()); // 306 addi.w vf29, vf00, i
    m.fmac(29, W, t);
    let t = hw::add4(m.vf(0), m.bc(30, 3)); // 307 addw.z vf31, vf00, vf30w
    m.fmac(31, Z, t);
    m.vi(5, 48); // 308 iaddiu vi05, vi00, 48
    let t = hw::sub4(m.vf(31), m.vf(29)); // 311 sub.zw vf29, vf31, vf29
    let f311 = m.fmac(29, Z | W, t);
    let v = mac_of(f311.0, f311.1) & m.s.vi[5]; // 315 fmand vi02, vi05: 311's MAC (4 pairs)
    m.vi(2, v);
    let t = hw::sub4(m.vf(31), m.bc(31, 3)); // 317 subw.z vf29, vf31, vf31w | ibeq vi02, vi00, 333
    m.fmac(29, Z, t);
    let taken = m.vs(2) == m.vs(0);
    let v = m.s.vi[2].wrapping_sub(m.s.vi[11]); // 318 (delay slot) isub vi06, vi02, vi11
    m.vi(6, v);
    // 319 ibeq vi02, vi05, 333; 321 ibeq vi06, vi00, 333 (their delay slots NOP/NOP)
    if taken || m.vs(2) == m.vs(5) || m.vs(6) == m.vs(0) {
        let w = m.vf(0)[0]; // 333 mr32.w vf29, vf00
        m.put(29, W, [0, 0, 0, w]);
        return 335; // 334 E, 335 its delay slot
    }
    // 323 addx.w vf29, vf00, vf00x | div q, vf31z, vf29z
    let q = hw::div(m.vf(31)[2], m.vf(29)[2]);
    let t = hw::add4(m.vf(0), m.bc(0, 0));
    m.fmac(29, W, t);
    let t = hw::sub4(m.vf(1), m.vf(2)); // 327 sub.xyz vf29, vf01, vf02
    m.fmac(29, XYZ, t);
    m.s.q = q; // 328 waitq
    let t = hw::mul4(m.vf(29), m.q()); // 329 mulq.xyz vf29, vf29, q
    m.fmac(29, XYZ, t);
    let t = hw::add4(m.vf(29), m.vf(2)); // 330 add.xyz vf29, vf29, vf02
    m.fmac(29, XYZ, t);
    332 // 331 E, 332 its delay slot
}

/// Entry 4 (pairs 336-362): `CDIPoly::GetIntersect`'s next edge, on what entry 2 (or the last entry 4) left
/// (vf29 the hit, vf6 the last point, vf8 the last edge's cross, vf30.w, vi02 entry 2's sign bits): the hit's
/// side of the edge vf4 -> vf5 by the sign of a dot product (350 FMAND reads 346's MAC), the miss marked by
/// vf29.w = 0; vf3 (the normal) negated by vi02's z sign.
fn poly_edge(m: &mut M) -> u32 {
    let t = hw::sub4(m.vf(29), m.vf(6)); // 336 sub.xyz vf25, vf29, vf06
    m.fmac(25, XYZ, t);
    let t = hw::add4(m.vf(0), m.bc(30, 3)); // 338 addw.x vf30, vf00, vf30w
    m.fmac(30, X, t);
    let t = hw::mul4(m.vf(25), m.vf(8)); // 340 mul.xyz vf25, vf25, vf08
    m.fmac(25, XYZ, t);
    let t = hw::sub4(m.vf(5), m.vf(4)); // 341 sub.xyz vf07, vf05, vf04
    m.fmac(7, XYZ, t);
    m.s.i = EPS; // 342 (I bit)
    let t = hw::add4(m.vf(0), m.vf(5)); // 342 add.xyz vf06, vf00, vf05
    m.fmac(6, XYZ, t);
    let t = hw::mul4(m.vf(0), m.i()); // 343 mulai.w acc, vf00, i
    m.acc(W, t);
    let t = hw::madd4(m.s.acc, m.vf(0), m.bc(25, 0)); // 344 maddax.w acc, vf00, vf25x
    m.acc(W, t);
    let t = hw::madd4(m.s.acc, m.vf(0), m.bc(25, 1)); // 345 madday.w acc, vf00, vf25y
    m.acc(W, t);
    let t = hw::madd4(m.s.acc, m.vf(0), m.bc(25, 2)); // 346 maddz.w vf31, vf00, vf25z
    let f346 = m.fmac(31, W, t);
    m.vi(5, 16); // 348 iaddiu vi05, vi00, 16
    let v = mac_of(f346.0, f346.1) & m.s.vi[5]; // 350 fmand vi06, vi05: 346's MAC (4 pairs)
    m.vi(6, v);
    let (a, b) = outer(m.vf(3), m.vf(7)); // 351 opmula.xyz acc, vf03, vf07
    let t = hw::mul4(a, b);
    m.acc(XYZ, t);
    let (a, b) = outer(m.vf(7), m.vf(3)); // 352 opmsub.xyz vf08, vf07, vf03 | ibne vi06, vi00, 361
    let t = hw::msub4(m.s.acc, a, b);
    m.fmac(8, XYZ, t);
    let taken = m.vs(6) != m.vs(0);
    m.vi(5, 32); // 353 (delay slot) iaddiu vi05, vi00, 32
    if taken {
        let w = m.vf(0)[0]; // 361 mr32.w vf29, vf00
        m.put(29, W, [0, 0, 0, w]);
        return 363; // 362 E, 363 its delay slot
    }
    let v = m.s.vi[2] & m.s.vi[5]; // 354 iand vi02, vi02, vi05
    m.vi(2, v);
    let t = hw::add4(m.vf(0), m.bc(0, 0)); // 356 addx.w vf29, vf00, vf00x | ibeq vi02, vi00, 359
    m.fmac(29, W, t);
    let taken = m.vs(2) == m.vs(0);
    if !(taken && m.plant == 4) {
        m.s.i = MINUS_ONE; // 357 (delay slot, I bit)
    }
    if !taken {
        let t = hw::mul4(m.vf(3), m.i()); // 358 muli.xyz vf03, vf03, i
        m.fmac(3, XYZ, t);
    }
    360 // 359 E, 360 its delay slot
}

/// One face of the box test (entry 6): the slab's plane hit, then the hit tested against the face's two
/// other axes. Pairs for face A (100-121, the others alike at +29/30): DIV and WAITQ, `mulq`, the normal
/// reset, the hit point, the first bound's sign test (FMAND reads the `sub` four pairs before), the
/// second's in the branch's delay slot, and the face's normal axis set. `Some(end)` on a hit.
struct Face {
    /// The VI mask the face is skipped by (`iaddiu vi10` in the delay slot before it; vi09 & it & vi04|05).
    skip: u32,
    /// vi05's sign bits (the far faces) instead of vi04's (the near).
    far: bool,
    /// The numerator's component (vf07 for the near faces, vf06 for the far) and the denominator's (vf05).
    c: usize,
    /// The bound test's FMAND mask (`iaddiu vi06`).
    bound: u32,
}

/// The box test's faces in the microcode's order: A 98-121, B 127-150, C 157-180, D 187-210, E 217-240,
/// F 247-270.
const FACES: [Face; 6] = [
    Face {
        skip: 64,
        far: false,
        c: 1,
        bound: 160,
    },
    Face {
        skip: 32,
        far: false,
        c: 2,
        bound: 192,
    },
    Face {
        skip: 128,
        far: false,
        c: 0,
        bound: 96,
    },
    Face {
        skip: 32,
        far: true,
        c: 2,
        bound: 192,
    },
    Face {
        skip: 128,
        far: true,
        c: 0,
        bound: 96,
    },
    Face {
        skip: 64,
        far: true,
        c: 1,
        bound: 160,
    },
];

/// Entry 6 (pairs 83-277): `CBBox::GetIntersect` -- the segment vf1 -> vf2 against the box vf3 (min) / vf4
/// (max, w the back-face mask): the hit in vf10 (w 1.0 on a hit, else as left), the face's normal in vf30.
fn box_test(m: &mut M) -> u32 {
    m.s.i = MINUS_ONE; // 83 (I bit)
    let (t, v9) = (hw::add4(m.vf(0), m.i()), m.vf(4)[3]); // 84 addi.w vf10, vf00, i | mtir vi09, vf04w
    m.vi(9, v9);
    m.fmac(10, W, t);
    let t = hw::sub4(m.vf(2), m.vf(4)); // 85 sub.xyz vf07, vf02, vf04
    let f85 = m.fmac(7, XYZ, t);
    let f85 = if m.plant == 1 { m.prev.unwrap() } else { f85 };
    m.vi(2, 224); // 86 iaddiu vi02, vi00, 224
    m.s.i = ONE; // 88 (I bit)
    let v = mac_of(f85.0, f85.1) & m.s.vi[2]; // 89 fmand vi04, vi02: 85's MAC
    m.vi(4, v);
    let t = hw::sub4(m.vf(3), m.vf(2)); // 90 sub.xyz vf06, vf03, vf02
    let f90 = m.fmac(6, XYZ, t);
    m.vi(10, 64); // 91 iaddiu vi10, vi00, 64
    let v = m.s.vi[9] & m.s.vi[10]; // 93 iand vi06, vi09, vi10
    m.vi(6, v);
    let v = mac_of(f90.0, f90.1) & m.s.vi[2]; // 94 fmand vi05, vi02: 90's MAC
    m.vi(5, v);
    let t = hw::sub4(m.vf(1), m.vf(3)); // 95 sub.xyz vf08, vf01, vf03
    m.fmac(8, XYZ, t);
    let t = hw::sub4(m.vf(1), m.vf(4)); // 96 sub.xyz vf09, vf01, vf04 | iand vi06, vi06, vi04
    let v = m.s.vi[6] & m.s.vi[4];
    m.vi(6, v);
    m.fmac(9, XYZ, t);
    let t = hw::sub4(m.vf(1), m.vf(2)); // 97 sub.xyz vf05, vf01, vf02
    m.fmac(5, XYZ, t);
    for (k, f) in FACES.iter().enumerate() {
        if k > 0 {
            // the delay slot before the face (122, 151, 181, 211, 241): iaddiu vi10, vi00, skip; then
            // iand vi06, vi09, vi10; iand vi06, vi06, vi04|05
            m.vi(10, f.skip);
            let v = m.s.vi[9] & m.s.vi[10];
            m.vi(6, v);
            let v = m.s.vi[6] & m.s.vi[if f.far { 5 } else { 4 }];
            m.vi(6, v);
        }
        // ibne vi06, vi00, <next face> (its delay slot NOP/NOP)
        if m.vs(6) != m.vs(0) {
            continue;
        }
        if let Some(end) = face(m, f) {
            return end;
        }
    }
    278 // 276 (all six missed), 277 E, 278 its delay slot
}

/// A face's body (face A's pairs cited; B-F alike): `Some(278)` on a hit (274-277).
fn face(m: &mut M, f: &Face) -> Option<u32> {
    let num = m.vf(if f.far { 6 } else { 7 })[f.c];
    m.s.q = hw::div(num, m.vf(5)[f.c]); // 100 div q, vf07y, vf05y; 101 waitq
    let t = hw::mul4(m.vf(5), m.q()); // 102 mulq.xyz vf10, vf05, q
    m.fmac(10, XYZ, t);
    let t = hw::add4(m.vf(0), m.bc(0, 0)); // 103 addx.xyz vf30, vf00, vf00x
    m.fmac(30, XYZ, t);
    // 106 sub.xyz vf10, vf02, vf10 (the far faces: add)
    let t = if f.far {
        hw::add4(m.vf(2), m.vf(10))
    } else {
        hw::sub4(m.vf(2), m.vf(10))
    };
    m.fmac(10, XYZ, t);
    let axis = 8 >> f.c;
    // 107 addw.y vf30, vf00, vf00w (the far faces: subw)
    let t = if f.far {
        hw::sub4(m.vf(0), m.bc(0, 3))
    } else {
        hw::add4(m.vf(0), m.bc(0, 3))
    };
    m.fmac(30, axis, t);
    let t = hw::sub4(m.vf(10), m.vf(3)); // 110 sub.xyz vf11, vf10, vf03
    let lo = m.fmac(11, XYZ, t);
    m.vi(6, f.bound); // 111 iaddiu vi06, vi00, 160
    let v = mac_of(lo.0, lo.1) & m.s.vi[6]; // 114 fmand vi07, vi06: 110's MAC
    m.vi(7, v);
    let below = m.vs(7) > 0; // 115 ibgtz vi07, <next face>
    if below && m.plant == 2 {
        return None;
    }
    let t = hw::sub4(m.vf(4), m.vf(10)); // 116 (delay slot) sub.xyz vf11, vf04, vf10
    let hi = m.fmac(11, XYZ, t);
    if below {
        return None;
    }
    let t = hw::add4(m.vf(0), m.bc(0, 0)); // 117 addx.xyz vf30, vf00, vf00x
    m.fmac(30, XYZ, t);
    let v = mac_of(hi.0, hi.1) & m.s.vi[6]; // 120 fmand vi07, vi06: 116's MAC
    m.vi(7, v);
    // 121 addi.y vf30, vf00, i (the far faces: subi) | ibeq vi07, vi00, 274
    let t = if f.far {
        hw::sub4(m.vf(0), m.i())
    } else {
        hw::add4(m.vf(0), m.i())
    };
    m.fmac(30, axis, t);
    if m.vs(7) != m.vs(0) {
        return None; // falls through to the next face (face F: 271, 272 b 276, 273)
    }
    // 274 (I bit) loi 1.0; 275 addi.w vf10, vf10, i; 276; 277 E -- the delay slot before 274 is the next
    // face's `iaddiu vi10` (face F's, 271, is NOP/NOP)
    if let Some(next) = next_skip(f) {
        m.vi(10, next);
    }
    m.s.i = ONE;
    let t = hw::add4(m.vf(10), m.i());
    m.fmac(10, W, t);
    Some(278)
}

/// The `iaddiu vi10` in the delay slot of a face's `ibeq` (the next face's skip mask), none after face F.
fn next_skip(f: &Face) -> Option<u32> {
    let k = FACES.iter().position(|g| std::ptr::eq(g, f))?;
    FACES.get(k + 1).map(|g| g.skip)
}
