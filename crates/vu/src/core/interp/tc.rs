//! A planned block compiled to threaded code: each [`Mop`] becomes a handler chosen when the plan
//! is made -- a function specialised by const generics on everything the Mop interpreter
//! (the old `run_mops`, which this replaces) decided per Mop at run time (the op, the operand source, where the result
//! goes, whether it defers, whether a VI write keeps its old value for a branch) -- and its fields,
//! the dest's lane mask resolved. The run is a loop of indirect calls with no decoding left. Each
//! handler is the Mop interpreter's arm, word for word: the same arithmetic (`float::hw` under the
//! run's MXCSR guard), the same order. Portable Rust (no code generated at run time): it runs
//! where the interpreter runs, wasm included.

use super::*;

/// What a block's handlers share: the machine and the Mop interpreter's locals.
pub(super) struct Ctx<'a> {
    pub st: &'a mut VuState,
    pub mem: &'a mut [u32; MEMQ * 4],
    pub r: &'a mut Timing,
    pub model: &'a Model,
    pub kicks: &'a mut Vec<GifPacket>,
    pub dec: &'a [Op; MICROP],
    pub c0: i32,
    pub target: i32,
    pub before: u16,
    pub pend: ([u32; 4], bool),
    pub saved: [u16; 4],
}

type H = fn(&mut Ctx, &Ti);

/// One compiled Mop: its handler, its fields, the dest's lanes.
#[derive(Clone, Copy)]
pub(super) struct Ti {
    h: H,
    lanes: [u32; 4],
    m: Mop,
}

/// The block's handlers in order; the branch target, or -1.
#[inline(always)]
pub(super) fn run(tis: &[Ti], cx: &mut Ctx) -> i32 {
    for t in tis {
        (t.h)(cx, t);
    }
    cx.target
}

/// (lane vujit5) [`run`] for a tracked run ([`Vu1::run_tracked`]): each Mop's data memory access and flag read
/// recorded in `k` before its handler runs (the handlers themselves stay as the untracked run has them).
pub(super) fn run_tracked(tis: &[Ti], cx: &mut Ctx, k: &mut Track) -> i32 {
    for t in tis {
        let m = &t.m;
        let vi = |r: u8| cx.st.vi[r as usize & 15];
        let lanes = (t.lanes[0] & 1 | (t.lanes[1] & 1) << 1 | (t.lanes[2] & 1) << 2 | (t.lanes[3] & 1) << 3) as u8;
        match m.kind {
            M_LQ => k.mread(qa(sx16(vi(m.a)) + m.imm) >> 2, lanes),
            M_SQ => k.mwrite(qa(sx16(vi(m.a)) + m.imm) >> 2, lanes),
            M_LQI if m.f != 0 => k.mread(qa(vi(m.a) as i32) >> 2, lanes),
            M_SQI => k.mwrite(qa(vi(m.a) as i32) >> 2, lanes),
            M_ILW => k.mread(qa(sx16(vi(m.a)) + m.imm) >> 2, 1 << (m.c & 3)),
            M_ILWR => k.mread(qa(vi(m.a) as i32) >> 2, 1 << (m.c & 3)),
            M_ISW => k.mwrite(qa(sx16(vi(m.a)) + m.imm) >> 2, lanes),
            M_ISWR => k.mwrite(qa(vi(m.a) as i32) >> 2, lanes),
            M_XGKICK => {
                // the length walk reads only quadwords of the packet it measures (at most MEMQ of them)
                let q = vi(m.a) & (MEMQ as u32 - 1);
                let n = (kick_length(cx.mem, q) as usize).min(MEMQ);
                for i in 0..n {
                    k.mread(q as usize + i, 15);
                }
            }
            M_FMAND | M_FMOR | M_FMEQ => {
                cx.r.cycle = cx.c0 + m.cyc;
                k.mac_read(cx.r.flag_src(true));
            }
            M_FCGET | M_FCAND | M_FCEQ | M_FCOR => {
                cx.r.cycle = cx.c0 + m.cyc;
                k.clip_read(cx.r.flag_src(false));
            }
            M_PAIR => {
                // a whole pair's memory access is not seen here
                let q = m.imm as usize & (MICROP - 1);
                if matches!(
                    cx.dec[q].lname,
                    L_LQ | L_SQ | L_LQI | L_LQD | L_SQI | L_SQD | L_ILW | L_ILWR | L_ISW | L_ISWR | L_XGKICK
                ) {
                    k.ok = false;
                }
            }
            _ => {}
        }
        (t.h)(cx, t);
    }
    cx.target
}

#[inline(always)]
fn qa(base: i32) -> usize {
    ((base & (MEMQ as i32 - 1)) * 4) as usize
}
/// `memw` by the dest's lane mask (the lanes not written keep their words: the same memory).
#[inline(always)]
fn memw_l(mem: &mut [u32; MEMQ * 4], a: usize, lanes: &[u32; 4], v: &[u32; 4]) {
    let q: &mut [u32; 4] = (&mut mem[a..a + 4]).try_into().unwrap();
    *q = sel4(lanes, *v, *q);
}
#[inline(always)]
fn m4(m: &[u32; MEMQ * 4], a: usize) -> [u32; 4] {
    [m[a], m[a + 1], m[a + 2], m[a + 3]]
}

/// A VI written (`viw!`): `SAVE` keeps the old value in the slot a branch reads (`m.g`).
#[inline(always)]
fn viw<const SAVE: bool>(cx: &mut Ctx, t: &Ti, k: usize, v: u32) {
    let k = k & 15;
    if k != 0 {
        cx.before = cx.st.vi[k] as u16;
        cx.st.vi[k] = v & 0xFFFF;
        if SAVE {
            cx.saved[t.m.g as usize & 3] = cx.before;
        }
    }
}

#[inline(always)]
fn vfw(cx: &mut Ctx, t: &Ti, k: usize, v: [u32; 4]) {
    let k = k & 31;
    cx.st.vf[k] = sel4(&t.lanes, v, cx.st.vf[k]);
}

/// An upper op's result written: its MAC flags (`MAC`), into ACC or a VF (`W`).
#[inline(always)]
fn uwrite<const MAC: bool, const W: u8>(cx: &mut Ctx, t: &Ti, out: [u32; 4]) {
    if MAC {
        cx.st.mac = mac_of(&out, t.m.e as u32);
        let n = cx.r.nmac;
        cx.r.mac[n & (NFLAG - 1)] = FlagInst {
            vis: cx.c0 + t.m.cyc + cx.model.flag_delay,
            v: cx.st.mac,
        };
        cx.r.nmac += 1;
    }
    if W == UW_ACCF {
        cx.st.acc = out;
    } else if W == UW_VFF {
        cx.st.vf[t.m.g as usize & 31] = out;
    } else if W == UW_ACC {
        cx.st.acc = sel4(&t.lanes, out, cx.st.acc);
    } else if W == UW_VF {
        let k = t.m.g as usize & 31;
        cx.st.vf[k] = sel4(&t.lanes, out, cx.st.vf[k]);
    }
}

/// (lane vujit4) `UW_ACC` / `UW_VF` with every lane in the dest (xyzw): the result stored whole, no select.
const UW_ACCF: u8 = 3;
const UW_VFF: u8 = 4;
/// The write kind with the dest's lanes folded in (an undeferred write of all four: the `F` forms).
#[inline]
fn full_w(w: u8, e: u8, def: bool) -> u8 {
    match (w, e & 15, def) {
        (UW_ACC, 15, false) => UW_ACCF,
        (UW_VF, 15, false) => UW_VFF,
        _ => w,
    }
}

const OP_ADD: u8 = 0;
const OP_SUB: u8 = 1;
const OP_MUL: u8 = 2;
const OP_MADD: u8 = 3;
const OP_MSUB: u8 = 4;
const OP_MAX: u8 = 5;
const OP_MINI: u8 = 6;

/// M_UADD..M_UMINI: `OP`, the operand from `BS`, the result to `W`, deferred (`DEF`) or written.
fn up<const OP: u8, const BS: u8, const W: u8, const DEF: bool>(cx: &mut Ctx, t: &Ti) {
    let m = &t.m;
    let x = cx.st.vf[m.a as usize & 31];
    let y = match BS {
        BS_BC => [cx.st.vf[m.b as usize & 31][m.d as usize & 3]; 4],
        BS_Q => [cx.st.q; 4],
        BS_I => [cx.st.i; 4],
        _ => cx.st.vf[m.b as usize & 31],
    };
    let out = match OP {
        OP_ADD => fh::add4(x, y),
        OP_SUB => fh::sub4(x, y),
        OP_MUL => fh::mul4(x, y),
        OP_MADD => fh::madd4(cx.st.acc, x, y),
        OP_MSUB => fh::msub4(cx.st.acc, x, y),
        OP_MAX => std::array::from_fn(|k| fl::max(x[k], y[k])),
        _ => std::array::from_fn(|k| fl::min(x[k], y[k])),
    };
    let mac = OP < OP_MAX;
    if DEF {
        cx.pend = (out, mac);
    } else if mac {
        uwrite::<true, W>(cx, t, out);
    } else {
        uwrite::<false, W>(cx, t, out);
    }
}

fn ucvt<const CV: u8, const W: u8, const DEF: bool>(cx: &mut Ctx, t: &Ti) {
    let x = cx.st.vf[t.m.a as usize & 31];
    let out: [u32; 4] = match CV {
        U_ABS => x.map(|v| v & 0x7FFF_FFFF),
        U_FTOI => fh::ftoi4(x, t.m.c as u32),
        _ => fh::itof4(x, t.m.c as u32),
    };
    if DEF {
        cx.pend = (out, false);
    } else {
        uwrite::<false, W>(cx, t, out);
    }
}

/// (lane vujit4) M_UOUTER: OPMULA (`MSUB` false) / OPMSUB, `exec`'s outer arm -- x, y, z of the dest (w left 0), the
/// scalar hardware ops, MAC as every FMAC op's.
fn outer<const MSUB: bool, const W: u8, const DEF: bool>(cx: &mut Ctx, t: &Ti) {
    const IDX: [[usize; 2]; 3] = [[1, 2], [2, 0], [0, 1]];
    let a = cx.st.vf[t.m.a as usize & 31];
    let b = cx.st.vf[t.m.b as usize & 31];
    let acc = cx.st.acc;
    let d = t.m.e as u32;
    let mut out = [0u32; 4];
    for c in 0..3 {
        if d & (8 >> c) != 0 {
            let p = fh::mul(a[IDX[c][0]], b[IDX[c][1]]);
            out[c] = if MSUB { fh::sub(acc[c], p) } else { p };
        }
    }
    if DEF {
        cx.pend = (out, true);
    } else {
        uwrite::<true, W>(cx, t, out);
    }
}

fn uwrite_pend<const W: u8>(cx: &mut Ctx, t: &Ti) {
    let (out, mac) = cx.pend;
    if mac {
        uwrite::<true, W>(cx, t, out);
    } else {
        uwrite::<false, W>(cx, t, out);
    }
}

fn pair(cx: &mut Ctx, t: &Ti) {
    let m = &t.m;
    let q = m.imm as usize & (MICROP - 1);
    cx.r.cycle = cx.c0 + m.cyc;
    let (tg, h) = exec::<false>(&cx.dec[q], cx.st, cx.mem, cx.r, cx.model, q as i32, cx.kicks, m.stall);
    if m.a != 0 {
        cx.r.push_hist(h);
    }
    if tg >= 0 {
        cx.target = tg;
    }
}
fn evq(cx: &mut Ctx, _: &Ti) {
    cx.st.q = cx.r.q_next;
}
fn evp(cx: &mut Ctx, _: &Ti) {
    cx.st.p = cx.r.p_next;
}
fn hist(cx: &mut Ctx, t: &Ti) {
    let k = t.m.a as u32;
    cx.r.push_hist(ViHist::new(k, if k != 0 { cx.before } else { 0 }, t.m.stall, t.m.b != 0));
}
fn lq(cx: &mut Ctx, t: &Ti) {
    let v = m4(cx.mem, qa(sx16(cx.st.vi[t.m.a as usize & 15]) + t.m.imm));
    vfw(cx, t, t.m.b as usize, v);
}
/// (lane vujit4) `lq` / `sq` with every lane in the dest: the quadword moved whole.
fn lq_f(cx: &mut Ctx, t: &Ti) {
    let v = m4(cx.mem, qa(sx16(cx.st.vi[t.m.a as usize & 15]) + t.m.imm));
    cx.st.vf[t.m.b as usize & 31] = v;
}
fn sq_f(cx: &mut Ctx, t: &Ti) {
    let a = qa(sx16(cx.st.vi[t.m.a as usize & 15]) + t.m.imm);
    let v = cx.st.vf[t.m.b as usize & 31];
    let q: &mut [u32; 4] = (&mut cx.mem[a..a + 4]).try_into().unwrap();
    *q = v;
}
fn sq(cx: &mut Ctx, t: &Ti) {
    let a = qa(sx16(cx.st.vi[t.m.a as usize & 15]) + t.m.imm);
    let v = cx.st.vf[t.m.b as usize & 31];
    memw_l(cx.mem, a, &t.lanes, &v);
}
fn lqi<const SAVE: bool>(cx: &mut Ctx, t: &Ti) {
    let base = cx.st.vi[t.m.a as usize & 15];
    if t.m.f != 0 {
        let v = m4(cx.mem, qa(base as i32));
        vfw(cx, t, t.m.b as usize, v);
    }
    viw::<SAVE>(cx, t, t.m.a as usize, base.wrapping_add(1));
}
fn sqi<const SAVE: bool>(cx: &mut Ctx, t: &Ti) {
    let base = cx.st.vi[t.m.a as usize & 15];
    let v = cx.st.vf[t.m.b as usize & 31];
    memw_l(cx.mem, qa(base as i32), &t.lanes, &v);
    viw::<SAVE>(cx, t, t.m.a as usize, base.wrapping_add(1));
}
fn ilw<const SAVE: bool>(cx: &mut Ctx, t: &Ti) {
    let v = cx.mem[qa(sx16(cx.st.vi[t.m.a as usize & 15]) + t.m.imm) + (t.m.c as usize & 3)] & 0xFFFF;
    viw::<SAVE>(cx, t, t.m.b as usize, v);
}
fn ilwr<const SAVE: bool>(cx: &mut Ctx, t: &Ti) {
    let v = cx.mem[qa(cx.st.vi[t.m.a as usize & 15] as i32) + (t.m.c as usize & 3)] & 0xFFFF;
    viw::<SAVE>(cx, t, t.m.b as usize, v);
}
fn isw(cx: &mut Ctx, t: &Ti) {
    let a = qa(sx16(cx.st.vi[t.m.a as usize & 15]) + t.m.imm);
    let v = cx.st.vi[t.m.b as usize & 15] & 0xFFFF;
    memw_l(cx.mem, a, &t.lanes, &[v; 4]);
}
fn iswr(cx: &mut Ctx, t: &Ti) {
    let a = qa(cx.st.vi[t.m.a as usize & 15] as i32);
    let v = cx.st.vi[t.m.b as usize & 15] & 0xFFFF;
    memw_l(cx.mem, a, &t.lanes, &[v; 4]);
}
const I_ADDI: u8 = 0; // IADDIU, IADDI: is + imm into it
const I_SUBI: u8 = 1;
const I_ADD: u8 = 2; // is op it into id
const I_SUB: u8 = 3;
const I_AND: u8 = 4;
const I_OR: u8 = 5;
fn ialu<const K: u8, const SAVE: bool>(cx: &mut Ctx, t: &Ti) {
    let m = &t.m;
    let s = cx.st.vi[m.a as usize & 15];
    match K {
        I_ADDI => viw::<SAVE>(cx, t, m.b as usize, s.wrapping_add(m.imm as u32)),
        I_SUBI => viw::<SAVE>(cx, t, m.b as usize, s.wrapping_sub(m.imm as u32)),
        _ => {
            let u = cx.st.vi[m.b as usize & 15];
            let v = match K {
                I_ADD => s.wrapping_add(u),
                I_SUB => s.wrapping_sub(u),
                I_AND => s & u,
                _ => s | u,
            };
            viw::<SAVE>(cx, t, m.c as usize, v);
        }
    }
}
fn mov(cx: &mut Ctx, t: &Ti) {
    let v = cx.st.vf[t.m.a as usize & 31];
    vfw(cx, t, t.m.b as usize, v);
}
fn mr32(cx: &mut Ctx, t: &Ti) {
    let s = cx.st.vf[t.m.a as usize & 31];
    vfw(cx, t, t.m.b as usize, [s[1], s[2], s[3], s[0]]);
}
fn mfir(cx: &mut Ctx, t: &Ti) {
    let v = sx16(cx.st.vi[t.m.a as usize & 15]) as u32;
    vfw(cx, t, t.m.b as usize, [v; 4]);
}
fn mtir<const SAVE: bool>(cx: &mut Ctx, t: &Ti) {
    let v = cx.st.vf[t.m.a as usize & 31][t.m.c as usize & 3] & 0xFFFF;
    viw::<SAVE>(cx, t, t.m.b as usize, v);
}
fn xgkick(cx: &mut Ctx, t: &Ti) {
    kick(cx.mem, cx.st.vi[t.m.a as usize & 15] & (MEMQ as u32 - 1), cx.kicks);
}
fn div(cx: &mut Ctx, t: &Ti) {
    let m = &t.m;
    cx.r.q_next = fh::div(
        cx.st.vf[m.a as usize & 31][m.c as usize & 3],
        cx.st.vf[m.b as usize & 31][m.d as usize & 3],
    );
}
fn loi(cx: &mut Ctx, t: &Ti) {
    cx.st.i = t.m.imm as u32;
}
fn fmac<const K: u8, const SAVE: bool>(cx: &mut Ctx, t: &Ti) {
    cx.r.cycle = cx.c0 + t.m.cyc;
    let mm = cx.r.flag_get(true);
    let s = cx.st.vi[t.m.a as usize & 15];
    let v = match K {
        M_FMAND => mm & s,
        M_FMOR => mm | s,
        _ => (mm == (s & 0xFFFF)) as u32,
    };
    viw::<SAVE>(cx, t, t.m.b as usize, v);
}
fn fclip<const K: u8, const SAVE: bool>(cx: &mut Ctx, t: &Ti) {
    cx.r.cycle = cx.c0 + t.m.cyc;
    let cl = cx.r.flag_get(false);
    let w = t.m.imm as u32;
    match K {
        M_FCGET => viw::<SAVE>(cx, t, t.m.b as usize, cl & 0xFFF),
        M_FCAND => viw::<SAVE>(cx, t, 1, ((cl & w & 0xFF_FFFF) != 0) as u32),
        M_FCEQ => viw::<SAVE>(cx, t, 1, (cl == w & 0xFF_FFFF) as u32),
        _ => viw::<SAVE>(cx, t, 1, (((cl | w) & 0xFF_FFFF) == 0xFF_FFFF) as u32),
    }
}
fn b(cx: &mut Ctx, t: &Ti) {
    cx.target = t.m.imm;
}
fn bal<const SAVE: bool>(cx: &mut Ctx, t: &Ti) {
    cx.target = t.m.imm;
    viw::<SAVE>(cx, t, t.m.b as usize, t.m.cyc as u32);
}
fn jr(cx: &mut Ctx, t: &Ti) {
    cx.target = cx.st.vi[t.m.a as usize & 15] as i32;
}
fn jalr<const SAVE: bool>(cx: &mut Ctx, t: &Ti) {
    cx.target = cx.st.vi[t.m.a as usize & 15] as i32;
    viw::<SAVE>(cx, t, t.m.b as usize, t.m.cyc as u32);
}
/// M_IB reading the current VIs (no delayed read settled by the plan).
fn ib_now(cx: &mut Ctx, t: &Ti) {
    let br = Branch {
        name: t.m.c,
        it: t.m.b as usize & 15,
        is_: t.m.a as usize & 15,
        ..Default::default()
    };
    if cond_eval(&br, &cx.st.vi) {
        cx.target = t.m.imm;
    }
}
/// M_IB with its delayed VI reads, as the Mop interpreter's last arm.
fn ib_hist(cx: &mut Ctx, t: &Ti) {
    let m = &t.m;
    let br = Branch {
        name: m.c,
        it: m.b as usize & 15,
        is_: m.a as usize & 15,
        ..Default::default()
    };
    let mut vals = cx.st.vi;
    let (mut regs, mut n) = ([0usize; 2], 0);
    if m.d != 0 && br.it != 0 {
        regs[n] = br.it;
        n += 1;
    }
    if br.is_ != 0 {
        regs[n] = br.is_;
        n += 1;
    }
    for (k, &j) in [m.f, m.g].iter().enumerate().take(n) {
        if j != 255 {
            vals[regs[k]] = if m.e != 0 {
                cx.saved[(j as usize + 1) & 3]
            } else {
                cx.r.hist(j as usize).before()
            } as u32;
        }
    }
    if cond_eval(&br, &vals) {
        cx.target = m.imm;
    }
}

macro_rules! pick_w {
    ($f:ident, $($c:expr),* ; $w:expr, $def:expr) => {
        match ($w, $def) {
            (UW_ACC, false) => $f::<$($c,)* UW_ACC, false> as H,
            (UW_ACC, true) => $f::<$($c,)* UW_ACC, true> as H,
            (UW_VF, false) => $f::<$($c,)* UW_VF, false> as H,
            (UW_VF, true) => $f::<$($c,)* UW_VF, true> as H,
            (UW_ACCF, _) => $f::<$($c,)* UW_ACCF, false> as H,
            (UW_VFF, _) => $f::<$($c,)* UW_VFF, false> as H,
            (_, false) => $f::<$($c,)* UW_NONE, false> as H,
            (_, true) => $f::<$($c,)* UW_NONE, true> as H,
        }
    };
}
macro_rules! pick_up {
    ($op:expr, $bs:expr, $w:expr, $def:expr) => {
        match $bs {
            BS_BC => pick_w!(up, $op, BS_BC; $w, $def),
            BS_Q => pick_w!(up, $op, BS_Q; $w, $def),
            BS_I => pick_w!(up, $op, BS_I; $w, $def),
            _ => pick_w!(up, $op, BS_VF; $w, $def),
        }
    };
}
macro_rules! save {
    ($f:ident, $s:expr) => {
        if $s { $f::<true> as H } else { $f::<false> as H }
    };
    ($f:ident, $k:expr, $s:expr) => {
        if $s { $f::<{ $k }, true> as H } else { $f::<{ $k }, false> as H }
    };
}

/// The handler for a Mop as the plan left it.
fn handler(m: &Mop) -> H {
    let def = m.imm != 0;
    let s = m.g != 0; // a VI-writing Mop keeps its old value for the branch
    let fw = full_w(m.f, m.e, def);
    match m.kind {
        M_PAIR => pair,
        M_EVQ => evq,
        M_EVP => evp,
        M_HIST => hist,
        M_UADD => pick_up!(OP_ADD, m.c, fw, def),
        M_USUB => pick_up!(OP_SUB, m.c, fw, def),
        M_UMUL => pick_up!(OP_MUL, m.c, fw, def),
        M_UMADD => pick_up!(OP_MADD, m.c, fw, def),
        M_UMSUB => pick_up!(OP_MSUB, m.c, fw, def),
        M_UMAX => pick_up!(OP_MAX, m.c, fw, def),
        M_UMINI => pick_up!(OP_MINI, m.c, fw, def),
        M_LQ if m.e & 15 == 15 => lq_f,
        M_SQ if m.e & 15 == 15 => sq_f,
        M_LQ => lq,
        M_SQ => sq,
        M_LQI => save!(lqi, s),
        M_SQI => save!(sqi, s),
        M_ILW => save!(ilw, s),
        M_ILWR => save!(ilwr, s),
        M_ISW => isw,
        M_ISWR => iswr,
        M_IADDIU | M_IADDI => save!(ialu, I_ADDI, s),
        M_ISUBIU => save!(ialu, I_SUBI, s),
        M_IADD => save!(ialu, I_ADD, s),
        M_ISUB => save!(ialu, I_SUB, s),
        M_IAND => save!(ialu, I_AND, s),
        M_IOR => save!(ialu, I_OR, s),
        M_MOVE => mov,
        M_MR32 => mr32,
        M_MFIR => mfir,
        M_MTIR => save!(mtir, s),
        M_XGKICK => xgkick,
        M_DIV => div,
        M_LOI => loi,
        M_UOUTER if m.c == U_OPMULA => pick_w!(outer, false; fw, def),
        M_UOUTER => pick_w!(outer, true; fw, def),
        M_UCVT => match m.b {
            U_ABS => pick_w!(ucvt, U_ABS; fw, def),
            U_FTOI => pick_w!(ucvt, U_FTOI; fw, def),
            _ => pick_w!(ucvt, U_ITOF; fw, def),
        },
        M_UWRITE => match full_w(m.f, m.e, false) {
            UW_ACCF => uwrite_pend::<UW_ACCF>,
            UW_VFF => uwrite_pend::<UW_VFF>,
            UW_ACC => uwrite_pend::<UW_ACC>,
            UW_VF => uwrite_pend::<UW_VF>,
            _ => uwrite_pend::<UW_NONE>,
        },
        M_FMAND => save!(fmac, M_FMAND, s),
        M_FMOR => save!(fmac, M_FMOR, s),
        M_FMEQ => save!(fmac, M_FMEQ, s),
        M_FCGET => save!(fclip, M_FCGET, s),
        M_FCAND => save!(fclip, M_FCAND, s),
        M_FCEQ => save!(fclip, M_FCEQ, s),
        M_FCOR => save!(fclip, M_FCOR, s),
        M_B => b,
        M_BAL => save!(bal, s),
        M_JR => jr,
        M_JALR => save!(jalr, s),
        _ if m.f == 255 && m.g == 255 => ib_now,
        _ => ib_hist,
    }
}

/// A block's Mops compiled.
pub(super) fn compile(mops: &[Mop], out: &mut Vec<Ti>) {
    out.extend(mops.iter().map(|m| Ti {
        h: handler(m),
        lanes: LANES[m.e as usize & 15],
        m: *m,
    }));
}
