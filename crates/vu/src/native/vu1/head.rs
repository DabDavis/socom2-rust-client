//! (lane vu1pipe, N3) The object header natively: the launch at pc 0 (MSCAL), which the game makes once per
//! visual before the command loop's launch at 873 (`CVisual::VuObjectSetup`, decomp `vis_vu.cpp`). It reads
//! the header at TOP (`xtop vi01`): a flag word at +0.w and counts at +0.x/y/z, and does what the flags ask:
//!
//! * bit 1: the two GIF quadword blocks at +1..+8 copied to 330..337 and kicked from 423 and 330, and
//!   nothing else (8-34);
//! * bit 0: the camera (qw 4-7) times the model matrix (+1..+4) to vf01-04 (to qw 0-3), the light matrix
//!   (8-11) times it to vf13-16, the light vectors (+5..+11) moved to 30-36, the matrices at qw 16-19 / 20-23
//!   (or the header's own at +14.., +18.. when +0.x is non-zero) times it to vf05-08; then +0.y quadwords
//!   from the header copied to the list buffer at 400 (35-120);
//! * bit 3: the four quadwords at +1..+4 to 27, 38, 28, 29 (121-134);
//! * then +0.z quadwords copied to the command list at 340 (135-145), and the launch ends (`b 872`, the E
//!   bit).
//!
//! **Timing** (`vu --example plan_dump` on the three recordings: 25,000+ headers): no pair reads Q, P or the
//! flags, and no conditional branch reads a VI the pair before it wrote (`analyzeBranchVI` has nothing to
//! delay); the only stalls (135 on 134's store, none semantic) change no value. So the header is straight
//! code on the registers. The quirk the code keeps: 122 tests flag bit 3 in **vi05**, which the copy loop
//! (113-120) has turned into the list buffer's pointer when bit 0 and +0.y are set -- the game's own
//! behaviour, so bit 3 is then a bit of `400 + count`.
//!
//! Every register the pairs write is written (vf05-28 scratch included), MAC is the last FMAC's (76's
//! `maddw vf13`, or 108's), and the pairs are counted exactly ([`Cx::steps`]).

#![allow(clippy::needless_range_loop)]

use super::{Cx, LOOP, V, bc};
use crate::core::kick;
use crate::float::hw;

const XYZW: u32 = 15;

/// `mulax/madday/maddaz.xyzw acc` with `m0..m2` by `v`'s x/y/z, then `maddw.xyzw` with `m3` by `v.w`: ACC
/// after the third and the result (the four FMACs of a column-major matrix times a vector, as the pairs
/// make them: each rounded on its own).
#[inline(always)]
fn mat(m: [V; 4], v: V) -> (V, V) {
    let acc = hw::mul4(m[0], bc(v, 0));
    let acc = hw::madd4(acc, m[1], bc(v, 1));
    let acc = hw::madd4(acc, m[2], bc(v, 2));
    (acc, hw::madd4(acc, m[3], bc(v, 3)))
}

/// The header (0-148), ending at 873 (147 `b 872`, 148, 872 the E bit, 873 its delay slot).
pub fn header(cx: &mut Cx) -> u32 {
    cx.set_vi(1, cx.s.top); // 0 xtop vi01
    let flags = cx.ilw(1, 0, 3); // 1 ilw.w vi05, 0(vi01)
    cx.set_vi(5, flags);
    let v3 = cx.ilw(1, 0, 0); // 2 ilw.x vi03, 0(vi01)
    cx.set_vi(3, v3);
    cx.set_vi(8, 2); // 3
    cx.set_vi(9, cx.vi(5) & 2); // 4; 5 NOP/NOP; 6 ibeq vi09, vi00, 35; 7
    cx.steps += 8;
    if cx.vi(9) != 0 {
        gif_blocks(cx);
        cx.steps += 2; // 872, 873
        return LOOP;
    }
    cx.set_vi(8, 1); // 35
    cx.set_vi(9, cx.vi(5) & 1); // 36
    cx.set_vi(7, cx.vi(1) + 1); // 37; 38 ibeq vi09, vi00, 121; 39
    cx.steps += 5;
    let mut list = true;
    if cx.vi(9) != 0 {
        list = matrices(cx);
    }
    if list {
        // 121 iaddiu vi08, vi00, 8; 122 iand vi09, vi05, vi08; 123 ilw.z vi04, 0(vi01); 124 ibeq vi09, vi00,
        // 135; 125
        cx.set_vi(8, 8);
        cx.set_vi(9, cx.vi(5) & 8);
        let n = cx.ilw(1, 0, 2);
        cx.set_vi(4, n);
        cx.steps += 5;
        if cx.vi(9) != 0 {
            // 126-129 the four quadwords, 130 iaddiu vi07, vi01, 5, 131-134 to 27, 38, 28, 29
            let q: [V; 4] = std::array::from_fn(|k| cx.lq(1, 1 + k as i32));
            cx.s.vf[20..24].copy_from_slice(&q);
            cx.set_vi(7, cx.vi(1) + 5);
            for (k, a) in [27, 38, 28, 29].into_iter().enumerate() {
                cx.sq(0, a, XYZW, q[k]);
            }
            cx.steps += 9;
        }
        // 135 ibeq vi04, vi00, 146; 136 iadd vi08, vi00, vi07 (its delay slot)
        cx.set_vi(8, cx.vi(7));
        cx.steps += 2;
        if cx.vi(4) != 0 {
            // 137 iadd vi07, vi07, vi04; 138 iaddiu vi05, vi00, 340; the copy 139-145
            cx.set_vi(7, cx.vi(7) + cx.vi(4));
            cx.set_vi(5, 340);
            cx.steps += 2;
            copy(cx, 4);
        }
    }
    cx.steps += 5; // 146, 147 b 872, 148, 872, 873
    LOOP
}

/// 8-34 (flag bit 1): the GIF blocks. 8 iaddiu vi02, vi00, 330; 9 iaddiu vi06, vi00, 423; 10 xgkick vi06;
/// 12-27 +1..+8 to 330..337 (vf17, vf18, vf20, vf21 the last four); 31 xgkick vi02; 33 b 872, 34.
fn gif_blocks(cx: &mut Cx) {
    cx.set_vi(2, 330);
    cx.set_vi(6, 423);
    kick(cx.m, 423, cx.k);
    for half in 0..2 {
        let q: [V; 4] = std::array::from_fn(|k| cx.lq(1, 1 + 4 * half + k as i32));
        for (k, &v) in q.iter().enumerate() {
            cx.sq(2, 4 * half + k as i32, XYZW, v);
        }
        cx.s.vf[17] = q[0];
        cx.s.vf[18] = q[1];
        cx.s.vf[20] = q[2];
        cx.s.vf[21] = q[3];
    }
    kick(cx.m, 330, cx.k);
    cx.steps += 27; // 8-34
}

/// 40-120 (flag bit 0): the matrices, then +0.y quadwords copied to 400. False when the copy ends on an odd
/// count (117 `ibltz` to 146: the bit-3 and list blocks skipped); true otherwise (121 next).
fn matrices(cx: &mut Cx) -> bool {
    // 40-48: vf05/vf06 the header's +12/+13 (to 327/328), vf17 the model's first column, vf09-12 the camera
    let h12 = cx.lq(1, 12);
    let h13 = cx.lq(1, 13);
    let c0 = cx.lq(1, 1);
    let cam: [V; 4] = std::array::from_fn(|k| cx.lq(0, 4 + k as i32));
    cx.sq(0, 327, XYZW, h12);
    cx.sq(0, 328, XYZW, h13);
    // 49-51 ACC with the model's columns +1..+4 loaded beside (vf17-20)
    let model: [V; 4] = [c0, cx.lq(1, 2), cx.lq(1, 3), cx.lq(1, 4)];
    // 52 ibne vi03, vi00, 60; 53 iaddiu vi07, vi01, 14 (its delay slot)
    cx.set_vi(7, cx.vi(1) + 14);
    let own = cx.vi(3) != 0;
    // 54-57 / 60-63: vf21-24 the second matrix, qw 16-19, or the header's +14..+17 when +0.x is set
    let second: [V; 4] = std::array::from_fn(|k| if own { cx.lq(1, 14 + k as i32) } else { cx.lq(0, 16 + k as i32) });
    // vf01-04: the camera times the model (49-72), each column's ACC and result
    let mut acc = [0; 4];
    let mut m1 = [[0u32; 4]; 4];
    for k in 0..4 {
        (acc, m1[k]) = mat(cam, model[k]);
    }
    // 64-67: vf25-28 the light matrix, qw 8-11
    let light: [V; 4] = std::array::from_fn(|k| cx.lq(0, 8 + k as i32));
    // 73-76: vf01-04 to qw 0-3; vf13 the light times the model's first column
    for k in 0..4 {
        cx.sq(0, k as i32, XYZW, m1[k]);
    }
    // 77 ibne vi03, vi00, 85; 79-82 / 85-88: vf09-12 the third matrix, qw 20-23 or the header's +18..+21
    let third: [V; 4] = std::array::from_fn(|k| if own { cx.lq(1, 18 + k as i32) } else { cx.lq(0, 20 + k as i32) });
    let mut lm = [[0u32; 4]; 4];
    for k in 0..4 {
        (acc, lm[k]) = mat(light, model[k]); // 73-76, 79-82 / 85-88, 89-92, 93-96
    }
    // 89 iadd vi07, vi07, vi03
    cx.set_vi(7, cx.vi(7) + cx.vi(3));
    // 93-96: vf06-08 the header's +5..+7, vi11 the header's +0.y
    let h5: [V; 3] = std::array::from_fn(|k| cx.lq(1, 5 + k as i32));
    let n = cx.ilw(1, 0, 1);
    cx.set_vi(11, n);
    // 97-100: vf28, vf27, vf26, vf25 the header's +8..+11
    let h8: [V; 4] = std::array::from_fn(|k| cx.lq(1, 8 + k as i32));
    // 101-107: to 33, 30, 31, 32, 34, 35, 36
    cx.sq(0, 33, XYZW, h8[0]);
    cx.sq(0, 30, XYZW, h5[0]);
    cx.sq(0, 31, XYZW, h5[1]);
    cx.sq(0, 32, XYZW, h5[2]);
    cx.sq(0, 34, XYZW, h8[1]);
    cx.sq(0, 35, XYZW, h8[2]);
    cx.sq(0, 36, XYZW, h8[3]);
    // vf05-07: the second matrix times the model's first three columns (97-108)
    let mut sm = [[0u32; 4]; 3];
    for k in 0..3 {
        (acc, sm[k]) = mat(second, model[k]);
    }
    let s = &mut *cx.s;
    s.vf[1..5].copy_from_slice(&m1);
    s.vf[9..13].copy_from_slice(&third);
    s.vf[13..17].copy_from_slice(&lm);
    s.vf[17..21].copy_from_slice(&model);
    s.vf[21..25].copy_from_slice(&second);
    s.vf[25] = h8[3];
    s.vf[26] = h8[2];
    s.vf[27] = h8[1];
    s.vf[28] = h8[0];
    s.vf[5] = sm[0];
    s.vf[6] = sm[1];
    s.vf[7] = sm[2];
    s.vf[8] = second[3]; // 109 move.xyzw vf08, vf24
    s.acc = acc;
    cx.last = Some((sm[2], XYZW)); // 108's maddw
    // 40-109 on either path: 40-53, 54-59 or 60-63, 64-78, 79-84 or 85-88 (both 14 + 4 + 15 + ...)
    cx.steps += 14 + if own { 4 } else { 6 } + 15 + if own { 4 } else { 6 } + 21;
    // 110 ibeq vi11, vi00, 146; 111 iadd vi08, vi00, vi07 (its delay slot)
    cx.set_vi(8, cx.vi(7));
    cx.steps += 2;
    if cx.vi(11) == 0 {
        return false;
    }
    // 112 iadd vi07, vi07, vi11; 113 iaddiu vi05, vi00, 400; the copy 114-120
    cx.set_vi(7, cx.vi(7) + cx.vi(11));
    cx.set_vi(5, 400);
    cx.steps += 2;
    copy(cx, 11)
}

/// The two-at-a-time copy (114-120, 139-145): `lqi vf17, (vi08++)`, the count less 2, `lqi vf18, (vi08++)`,
/// `ibltz` out with `sqi vf17, (vi05++)` in its delay slot, `ibgtz` back with `sqi vf18, (vi05++)` in its.
/// False when it left by the `ibltz` (an odd count: to 146), true when by falling through.
fn copy(cx: &mut Cx, count: usize) -> bool {
    loop {
        let a = cx.lqi(8);
        cx.s.vf[17] = a;
        cx.set_vi(count, cx.vi(count).wrapping_sub(2));
        let b = cx.lqi(8);
        cx.s.vf[18] = b;
        cx.sqi(5, a);
        cx.steps += 5;
        if (cx.vi(count) as u16 as i16) < 0 {
            return false;
        }
        cx.sqi(5, b);
        cx.steps += 2;
        if (cx.vi(count) as u16 as i16) <= 0 {
            return true;
        }
    }
}
