// FROZEN: vu::core as first written (commit b9f04b0, its decode cache and step as they were), the
// reference tests/fuzz.rs holds the interpreter to on random programs. Do not edit.
//! VU1's micro mode, interpreted: a port of socom2-native-port's `platform/vu_core.inc` (itself a C
//! port of EQOA's vusim.py in its console mode, bit-exact with PCSX2 on 22,591 captured launches),
//! held to it bit for bit on the port's recorded launches (`tests/replay.rs`).
//!
//! The model: the data path is sequential (every VF/VI read-after-write stalls), and what is not
//! interlocked goes by cycle -- Q: DIV/SQRT 7, RSQRT 13; P: EFU latencies; MAC/clip flags visible
//! 4 cycles after the FMAC that set them; VI latency 1, 4 after ILW/ILWR; a conditional branch
//! reading a VI written in the previous few pairs sees its older value (analyzeBranchVI). Floats:
//! `float_v0`. The timing state starts afresh at every launch; only the registers, the
//! memories and the start pc carry a launch's input.

use super::float_v0 as fl;
use vu::tables::*;

/// Data memory, in quadwords.
pub const MEMQ: usize = 1024;
/// Micro memory, in instruction pairs.
pub const MICROP: usize = 2048;
/// The run loop's guard: a launch that has not ended after this many pairs is stopped (as the
/// port's is, printing "runaway").
pub const MAX_STEPS: u32 = 2_000_000;

/// The registers as the port's interpreter keeps them (`struct vu_state`): floats as their bits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VuState {
    pub vf: [[u32; 4]; 32],
    pub vi: [u32; 16],
    pub acc: [u32; 4],
    pub q: u32,
    pub p: u32,
    pub i: u32,
    pub mac: u32,
    pub clip: u32,
    pub status: u32,
    pub top: u32,
    pub itop: u32,
    pub tpc: u32,
}

/// `struct vu_state`'s size in words.
pub const STATE_WORDS: usize = 157;

impl VuState {
    /// `vu1_reset`: everything zero but VF0.w, 1.0.
    pub fn reset() -> Self {
        let mut s = VuState::default();
        s.vf[0][3] = 0x3F80_0000;
        s
    }

    /// From `struct vu_state`'s words, in its order.
    pub fn from_words(w: &[u32; STATE_WORDS]) -> Self {
        let mut s = VuState::default();
        for r in 0..32 {
            s.vf[r].copy_from_slice(&w[r * 4..r * 4 + 4]);
        }
        s.vi.copy_from_slice(&w[128..144]);
        s.acc.copy_from_slice(&w[144..148]);
        [s.q, s.p, s.i, s.mac, s.clip, s.status, s.top, s.itop, s.tpc] = w[148..157].try_into().unwrap();
        s
    }

    pub fn to_words(&self) -> [u32; STATE_WORDS] {
        let mut w = [0u32; STATE_WORDS];
        for r in 0..32 {
            w[r * 4..r * 4 + 4].copy_from_slice(&self.vf[r]);
        }
        w[128..144].copy_from_slice(&self.vi);
        w[144..148].copy_from_slice(&self.acc);
        w[148..157].copy_from_slice(&[
            self.q,
            self.p,
            self.i,
            self.mac,
            self.clip,
            self.status,
            self.top,
            self.itop,
            self.tpc,
        ]);
        w
    }
}

/// A GIF packet as XGKICK handed it to PATH1: the quadword it started at and its quadwords, read
/// at the kick, up to its EOP tag's end (see [`kick_length`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GifPacket {
    pub qw: u32,
    pub data: Vec<[u32; 4]>,
}

/// What a launch did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunResult {
    /// The instruction pair it stopped at: the E bit's delay slot itself (the port's loop breaks
    /// before advancing), also left in `tpc` -- where an MSCNT resumes.
    pub end_pc: u32,
    /// The packets it XGKICKed, in order.
    pub kicks: Vec<GifPacket>,
    /// The core's clocks at the end: the issue cycle and the pipeline clock (`R.cycle`, `R.T`).
    pub cycle: u32,
    pub t: u32,
    /// Instruction pairs executed.
    pub steps: u32,
    /// Stopped by [`MAX_STEPS`], not by an E bit.
    pub runaway: bool,
}

/// A pair the port's interpreter aborts on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VuError {
    /// An undecodable pair ("bad op").
    BadOp { pc: u32, low: u32, up: u32 },
    /// A lower op the interpreter does not implement (the EFU's but ELENG/ERLENG, FSxxx, FCSET, R*).
    Lower { pc: u32, name: &'static str },
    /// An upper op the interpreter does not implement.
    Upper { pc: u32, op: u8 },
}

impl std::fmt::Display for VuError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VuError::BadOp { pc, low, up } => write!(f, "bad op at {pc}: {low:08x} {up:08x}"),
            VuError::Lower { pc, name } => write!(f, "lower op {name} at {pc}"),
            VuError::Upper { pc, op } => write!(f, "upper op {op} at {pc}"),
        }
    }
}

impl std::error::Error for VuError {}

/// XGKICK's length walk (vu1.c's `xgkick`): tags from quadword `q` until one with EOP, each
/// followed by its data (PACKED nloop*nreg, REGLIST nloop*nreg/2 rounded up, IMAGE nloop
/// quadwords), stopping past 1024 quadwords. The length in quadwords.
pub fn kick_length(mem: &[u32], mut q: u32) -> u32 {
    let mut n = 0u32;
    loop {
        let t = &mem[(q as usize & (MEMQ - 1)) * 4..][..4];
        let nloop = t[0] & 0x7FFF;
        let eop = (t[0] >> 15) & 1;
        let flg = (t[1] >> 26) & 3;
        let mut nreg = (t[1] >> 28) & 15;
        if nreg == 0 {
            nreg = 16;
        }
        let data = match flg {
            0 => nloop * nreg,
            1 => (nloop * nreg).div_ceil(2),
            _ => nloop,
        };
        n = n.wrapping_add(1 + data);
        q = q.wrapping_add(1 + data);
        if eop != 0 || n > 1024 {
            return n;
        }
    }
}

const NFLAG: usize = 8;

#[derive(Clone, Copy, Default)]
struct FlagInst {
    vis: i32,
    v: u32,
}

#[derive(Clone, Copy, Default)]
struct ViHist {
    written: i32,
    before: u16,
    stall: i32,
    reads_flags: bool,
}

/// The timing state (`R`), afresh at each launch.
#[derive(Clone, Default)]
struct Timing {
    cycle: i32,
    t: i32,
    vfr: [[i32; 4]; 32],
    vir: [i32; 16],
    qp: i32,
    pp: i32,
    q_next: u32,
    p_next: u32,
    mac: [FlagInst; NFLAG],
    clip: [FlagInst; NFLAG],
    nmac: usize,
    nclip: usize,
    mac0: u32,
    clip0: u32,
    hist: [ViHist; 8],
    nhist: usize,
    hhead: usize,
    was_branch: bool,
}

/// A pair decoded once (`struct dec`): rebuilt when its words change.
#[derive(Clone, Copy, Default)]
struct Dec {
    low: u32,
    up: u32,
    ue: Option<UEnt>,
    le: Option<LEnt>,
    ibit: bool,
    lname: i32,
    valid: bool,
    nr: usize,
    rreg: [u8; 4],
    rmask: [u8; 4],
    nvi: usize,
    vireg: [u8; 2],
    qlat: i32,
    efu: i32,
    waitq: bool,
    waitp: bool,
    rflags: bool,
}

#[inline]
fn destm(w: u32) -> u32 {
    (w >> 21) & 15
}
#[inline]
fn has(d: u32, c: usize) -> bool {
    d & (8 >> c) != 0
}
#[inline]
fn cm(c: u32) -> u32 {
    8 >> c
}
#[inline]
fn sx16(v: u32) -> i32 {
    (v & 0xFFFF) as u16 as i16 as i32
}
#[inline]
fn sext(v: u32, bits: u32) -> i32 {
    let v = v & ((1u32 << bits) - 1);
    if v >> (bits - 1) != 0 { v as i32 - (1 << bits) } else { v as i32 }
}

fn upper_entry(w: u32) -> Option<UEnt> {
    let op = w & 0x3F;
    let e = if op >= 0x3C {
        VU_UPPER_T3[(((w >> 6) & 31) * 4 + (op & 3)) as usize]
    } else {
        VU_UPPER_MAIN[op as usize]
    };
    (e.op != 0).then_some(e)
}

fn lower_entry(w: u32) -> Option<LEnt> {
    if w == VU_LOWER_NOP {
        return Some(LEnt {
            name: L_INVALID,
            kind: LK_NONE,
        });
    }
    let op = w >> 25;
    let e = if op == 0x40 {
        let sub = w & 0x3F;
        if sub >= 0x3C {
            VU_LOWER_T3[((sub & 3) * 32 + ((w >> 6) & 31)) as usize]
        } else {
            VU_LOWER_OP[sub as usize]
        }
    } else {
        VU_LOWER_MAIN[op as usize]
    };
    (e.name != 0).then_some(e)
}

fn efu_lat(name: i32) -> i32 {
    match name as u8 {
        L_EATANXY | L_EATANXZ | L_EATAN => 54,
        L_EEXP => 44,
        L_ERLENG => 24,
        L_ELENG | L_ERSADD | L_ERSQRT => 18,
        L_ESADD => 11,
        L_ESIN => 29,
        L_ERCPR | L_ESQRT | L_ESUM => 12,
        _ => 0,
    }
}

fn q_lat(name: i32) -> i32 {
    if name < 0 {
        return 0;
    }
    match name as u8 {
        L_DIV | L_SQRT => 7,
        L_RSQRT => 13,
        _ => 0,
    }
}

impl Dec {
    fn add_read(&mut self, r: u32, mask: u32) {
        if r != 0 && mask != 0 && self.nr < 4 {
            self.rreg[self.nr] = r as u8;
            self.rmask[self.nr] = mask as u8;
            self.nr += 1;
        }
    }

    fn build(low: u32, up: u32) -> Dec {
        let uw = up & 0x7FFF_FFFF;
        let mut d = Dec {
            low,
            up,
            ibit: up >> 31 & 1 != 0,
            ..Default::default()
        };
        d.ue = upper_entry(uw);
        d.le = if d.ibit { None } else { lower_entry(low) };
        d.lname = d.le.map_or(-1, |e| e.name as i32);
        if let Some(ue) = d.ue {
            let (dm, ft, fs, bc) = (destm(uw), (uw >> 16) & 31, (uw >> 11) & 31, uw & 3);
            match ue.kind {
                UK_BC | UK_ACCBC => {
                    d.add_read(fs, dm);
                    d.add_read(ft, cm(bc));
                }
                UK_Q | UK_I | UK_ACCQ | UK_ACCI | UK_CVT => d.add_read(fs, dm),
                UK_FULL | UK_ACCFULL => {
                    if ue.op == U_OPMULA || ue.op == U_OPMSUB {
                        d.add_read(fs, 0xE);
                        d.add_read(ft, 0xE);
                    } else {
                        d.add_read(fs, dm);
                        d.add_read(ft, dm);
                    }
                }
                UK_CLIP => {
                    d.add_read(fs, 0xE);
                    d.add_read(ft, cm(3));
                }
                _ => {}
            }
        }
        if let Some(le) = d.le
            && le.kind != LK_NONE
        {
            let (t, sr, dm) = ((low >> 16) & 31, (low >> 11) & 31, destm(low));
            let (fsf, ftf) = ((low >> 21) & 3, (low >> 23) & 3);
            match le.kind {
                LK_SQ | LK_SQI | LK_SQD => d.add_read(sr, dm),
                LK_MV => {
                    if le.name == L_MOVE {
                        d.add_read(sr, dm);
                    } else {
                        let mut m = 0;
                        for c in 0..4 {
                            if has(dm, c) {
                                m |= cm(((c + 1) & 3) as u32);
                            }
                        }
                        d.add_read(sr, m);
                    }
                }
                LK_DIV => {
                    d.add_read(sr, cm(fsf));
                    d.add_read(t, cm(ftf));
                }
                LK_SQRT => d.add_read(t, cm(ftf)),
                LK_MTIR | LK_R1 | LK_EPF => d.add_read(sr, cm(fsf)),
                LK_EP => d.add_read(sr, dm),
                _ => {}
            }
            // vi_reads
            let (it, is_) = ((low >> 16) & 15, (low >> 11) & 15);
            let (mut n, mut a, mut b) = (0, 0, 0);
            match le.kind {
                LK_LQ | LK_ILW | LK_IU15 | LK_IADDI | LK_LQI | LK_LQD | LK_MFIR | LK_FM | LK_IB1 | LK_JR | LK_JALR | LK_XGKICK => {
                    a = is_;
                    n = 1;
                }
                LK_SQ | LK_SQI | LK_SQD => {
                    a = it;
                    n = 1;
                }
                LK_I3 | LK_IB2 => {
                    a = is_;
                    b = it;
                    n = 2;
                }
                LK_ILWR => {
                    a = is_;
                    n = 1;
                }
                _ => {}
            }
            if le.name == L_ISW || le.name == L_ISWR {
                a = is_;
                b = it;
                n = 2;
            }
            if n >= 1 && a != 0 {
                d.vireg[d.nvi] = a as u8;
                d.nvi += 1;
            }
            if n >= 2 && b != 0 {
                d.vireg[d.nvi] = b as u8;
                d.nvi += 1;
            }
        }
        d.qlat = q_lat(d.lname);
        d.efu = if d.lname < 0 { 0 } else { efu_lat(d.lname) };
        let ln = d.lname;
        let is = |n: u8| ln == n as i32;
        d.waitq = is(L_WAITQ);
        d.waitp = is(L_WAITP);
        d.rflags = [L_FMAND, L_FMEQ, L_FMOR, L_FCGET, L_FCAND, L_FCEQ, L_FCOR, L_FSAND, L_FSEQ, L_FSOR]
            .iter()
            .any(|&n| is(n));
        d.valid = true;
        d
    }
}

/// A branch's result (`struct branch`).
#[derive(Clone, Copy, Default)]
struct Branch {
    target: i32,
    nregs: usize,
    regs: [usize; 2],
    name: u8,
    it: usize,
    is_: usize,
    tgt: i32,
    isbranch: u8,
}

fn cond_eval(b: &Branch, vi: &[u16; 16]) -> bool {
    let v = |r: usize| vi[r] as i16 as i32;
    match b.name {
        L_IBEQ => v(b.it) == v(b.is_),
        L_IBNE => v(b.it) != v(b.is_),
        L_IBLTZ => v(b.is_) < 0,
        L_IBGTZ => v(b.is_) > 0,
        L_IBLEZ => v(b.is_) <= 0,
        L_IBGEZ => v(b.is_) >= 0,
        _ => false,
    }
}

/// The model's constants, changeable for the negative controls only (`tests/replay.rs` plants a
/// change and requires the replay to catch it): the defaults are the port's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Model {
    /// The VF result latency (4).
    pub vf_latency: i32,
    /// When MAC/clip flags become visible, in cycles after the FMAC that set them (4).
    pub flag_delay: i32,
    /// A planted rounding change: round results to nearest instead of toward zero.
    pub round_nearest: bool,
}

impl Default for Model {
    fn default() -> Self {
        Model {
            vf_latency: 4,
            flag_delay: 4,
            round_nearest: false,
        }
    }
}

/// VU1: its registers, data and micro memory, and the interpreter's caches.
pub struct Vu1 {
    pub state: VuState,
    /// Data memory, 1024 quadwords as words.
    pub mem: Vec<u32>,
    /// Micro memory, 2048 pairs as words (lower, upper).
    pub micro: Vec<u32>,
    /// The model's constants (the port's by default).
    pub model: Model,
    /// If set, each instruction pair's executions are counted here (2048 entries): coverage.
    pub coverage: Option<Vec<u64>>,
    r: Timing,
    dec: Vec<Dec>,
}

impl Default for Vu1 {
    fn default() -> Self {
        Self::new()
    }
}

impl Vu1 {
    pub fn new() -> Self {
        Vu1 {
            state: VuState::reset(),
            mem: vec![0; MEMQ * 4],
            micro: vec![0; MICROP * 2],
            model: Model::default(),
            coverage: None,
            r: Timing::default(),
            dec: vec![Dec::default(); MICROP],
        }
    }

    /// Micro memory written (an MPG): the words at a byte address.
    pub fn load_micro(&mut self, byte_addr: u32, words: &[u32]) {
        for (k, &w) in words.iter().enumerate() {
            let a = ((byte_addr as usize / 4) + k) & (MICROP * 2 - 1);
            self.micro[a] = w;
            self.dec[a / 2].valid = false;
        }
    }

    /// The decoded pairs dropped (they are also checked against their words at every step), e.g.
    /// after `micro` was written directly.
    pub fn code_changed(&mut self) {
        for d in &mut self.dec {
            d.valid = false;
        }
    }

    /// Data memory as bytes (little-endian), e.g. to compare.
    pub fn mem_bytes(&self) -> Vec<u8> {
        self.mem.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    // ---- the timing helpers ----

    #[inline]
    fn inc(&mut self, x: i32) {
        if x <= 0 {
            return;
        }
        let r = &mut self.r;
        r.t += x;
        if r.qp != 0 {
            r.qp = if r.qp > x { r.qp - x } else { 0 };
            if r.qp == 0 {
                self.state.q = r.q_next;
            }
        }
        if r.pp != 0 {
            r.pp = if r.pp > x { r.pp - x } else { 0 };
            if r.pp == 0 {
                self.state.p = r.p_next;
            }
        }
    }
    #[inline]
    fn vf_pending(&self, r: usize, c: usize) -> i32 {
        (self.r.vfr[r][c] - self.r.t).max(0)
    }
    #[inline]
    fn vi_pending(&self, r: usize) -> i32 {
        (self.r.vir[r] - self.r.t).max(0)
    }

    fn flag_get(&self, mac: bool) -> u32 {
        let (f, n, initial) = if mac {
            (&self.r.mac, self.r.nmac, self.r.mac0)
        } else {
            (&self.r.clip, self.r.nclip, self.r.clip0)
        };
        let mut best = -1;
        let mut val = initial;
        for k in n.saturating_sub(NFLAG)..n {
            let e = f[k & (NFLAG - 1)];
            if e.vis <= self.r.cycle && e.vis >= best {
                best = e.vis;
                val = e.v;
            }
        }
        val
    }

    fn hist(&self, i: usize) -> ViHist {
        self.r.hist[(self.r.hhead.wrapping_sub(1 + i)) & 7]
    }

    fn branch_vi_delay(&self, b: &Branch, stall: i32, jr: bool, at_issue: &[u16; 16]) -> i32 {
        if b.nregs == 0 || stall != 0 || jr || b.name == L_B || b.name == L_BAL {
            return b.target;
        }
        let mut vals = *at_issue;
        let mut delayed = false;
        for &reg in &b.regs[..b.nregs] {
            let (mut j, mut i, mut cyc) = (-1i32, 0usize, 0i32);
            while i < 4 && cyc < 4 && i < self.r.nhist {
                let h = self.hist(i);
                if h.written == reg as i32 {
                    if h.reads_flags {
                        break;
                    }
                    j = i as i32;
                } else if i == 0 {
                    break;
                }
                cyc += h.stall + 1;
                i += 1;
            }
            if j >= 0 {
                vals[reg] = self.hist(j as usize).before;
                delayed = true;
            }
        }
        if !delayed {
            return b.target;
        }
        if cond_eval(b, &vals) { b.tgt } else { -1 }
    }

    fn push_hist(&mut self, before: u16, written: i32, stall: i32, rf: bool) {
        let r = &mut self.r;
        r.hist[r.hhead & 7] = ViHist {
            written,
            before,
            stall,
            reads_flags: rf,
        };
        r.hhead += 1;
        if r.nhist < 8 {
            r.nhist += 1;
        }
    }

    #[inline]
    fn fmul(&self, a: u32, b: u32) -> u32 {
        if self.model.round_nearest {
            near(fl::clamp(a), fl::clamp(b), |x, y| x * y)
        } else {
            fl::mul(a, b)
        }
    }
    #[inline]
    fn fadd(&self, a: u32, b: u32) -> u32 {
        if self.model.round_nearest {
            near(fl::clamp(a), fl::clamp(b), |x, y| x + y)
        } else {
            fl::add(a, b)
        }
    }
    #[inline]
    fn fsub(&self, a: u32, b: u32) -> u32 {
        if self.model.round_nearest {
            near(fl::clamp(a), fl::clamp(b), |x, y| x - y)
        } else {
            fl::sub(a, b)
        }
    }

    fn kick(&self, q: u32, kicks: &mut Vec<GifPacket>) {
        let n = kick_length(&self.mem, q);
        let data = (0..n)
            .map(|k| {
                let a = ((q + k) as usize & (MEMQ - 1)) * 4;
                [self.mem[a], self.mem[a + 1], self.mem[a + 2], self.mem[a + 3]]
            })
            .collect();
        kicks.push(GifPacket { qw: q, data });
    }

    /// One pair (`step`): a branch target, or -1.
    fn step(&mut self, pc: i32, low: u32, up: u32, kicks: &mut Vec<GifPacket>) -> Result<i32, VuError> {
        let slot = pc as usize & (MICROP - 1);
        let dc = {
            let d = &self.dec[slot];
            if !d.valid || d.low != low || d.up != up {
                self.dec[slot] = Dec::build(low, up);
            }
            self.dec[slot]
        };
        let uw = up & 0x7FFF_FFFF;
        let ibit = dc.ibit;
        let lname = dc.lname;
        self.inc(1);
        let ue = match dc.ue {
            Some(e) if ibit || dc.le.is_some() => e,
            _ => return Err(VuError::BadOp { pc: pc as u32, low, up }),
        };
        let mut stall = 0;
        for k in 0..dc.nr {
            for c in 0..4 {
                if dc.rmask[k] & (8 >> c) != 0 {
                    stall = stall.max(self.vf_pending(dc.rreg[k] as usize, c));
                }
            }
        }
        for k in 0..dc.nvi {
            stall = stall.max(self.vi_pending(dc.vireg[k] as usize));
        }
        if (dc.qlat != 0 || dc.waitq) && self.r.qp > stall {
            stall = self.r.qp;
        }
        let newp = dc.efu != 0;
        if newp && self.r.pp != 0 && self.r.pp - 1 > stall {
            stall = self.r.pp - 1;
        }
        if dc.waitp && self.r.pp > stall {
            stall = self.r.pp;
        }
        self.inc(stall);
        if newp && self.r.pp != 0 {
            self.state.p = self.r.p_next;
        }
        self.r.cycle += stall;

        let mut vi_before = [0u16; 16];
        for (k, v) in vi_before.iter_mut().enumerate() {
            *v = self.state.vi[k] as u16;
        }
        let q_now = self.state.q;
        let p_now = self.state.p;
        if ibit {
            self.state.i = low;
        }

        // ---- upper ----
        let (mut uw_reg, mut uw_acc, mut ud, mut uflag) = (-1i32, false, 0u32, 0u8);
        let mut uout = [0u32; 4];
        let mut uflagv = 0u32;
        if ue.kind != UK_NOP {
            let (d, ft, fs, fd, bc) = (
                destm(uw),
                ((uw >> 16) & 31) as usize,
                ((uw >> 11) & 31) as usize,
                (uw >> 6) & 31,
                (uw & 3) as usize,
            );
            let a = self.state.vf[fs];
            let (kind, op) = (ue.kind, ue.op);
            ud = d;
            let b: [u32; 4] = match kind {
                UK_BC | UK_ACCBC => [self.state.vf[ft][bc]; 4],
                UK_Q | UK_ACCQ => [q_now; 4],
                UK_I | UK_ACCI => [self.state.i; 4],
                _ => self.state.vf[ft],
            };
            if kind == UK_CVT {
                for c in 0..4 {
                    if has(d, c) {
                        uout[c] = match op {
                            U_ABS => a[c] & 0x7FFF_FFFF,
                            U_FTOI => fl::ftoi(a[c], ue.param as u32),
                            _ => fl::itof(a[c], ue.param as u32),
                        };
                    }
                }
                uw_reg = ft as i32;
            } else if kind == UK_CLIP {
                let w = fl::cmp_value(self.state.vf[ft][3] & 0x7FFF_FFFF);
                let mut bits = 0u32;
                for (c, &ac) in a.iter().take(3).enumerate() {
                    let x = fl::cmp_value(ac);
                    if x > w {
                        bits |= 1 << (2 * c);
                    }
                    if x < -w {
                        bits |= 1 << (2 * c + 1);
                    }
                }
                self.state.clip = ((self.state.clip << 6) | bits) & 0xFF_FFFF;
                uflag = 2;
                uflagv = self.state.clip;
                uw_reg = 0;
                ud = 0;
            } else {
                let is_acc = matches!(kind, UK_ACCBC | UK_ACCQ | UK_ACCI | UK_ACCFULL);
                let acc = self.state.acc;
                if op == U_OPMULA || op == U_OPMSUB {
                    const IDX: [[usize; 2]; 3] = [[1, 2], [2, 0], [0, 1]];
                    let bb = self.state.vf[ft];
                    for c in 0..3 {
                        if !has(d, c) {
                            continue;
                        }
                        let p = self.fmul(a[IDX[c][0]], bb[IDX[c][1]]);
                        uout[c] = if op == U_OPMULA { p } else { self.fsub(acc[c], p) };
                    }
                } else {
                    for c in 0..4 {
                        if !has(d, c) {
                            continue;
                        }
                        let (x, y) = (a[c], b[c]);
                        uout[c] = match op {
                            U_ADD => self.fadd(x, y),
                            U_SUB => self.fsub(x, y),
                            U_MUL => self.fmul(x, y),
                            U_MADD => self.fadd(acc[c], self.fmul(x, y)),
                            U_MSUB => self.fsub(acc[c], self.fmul(x, y)),
                            U_MAX => fl::max(x, y),
                            U_MINI => fl::min(x, y),
                            _ => return Err(VuError::Upper { pc: pc as u32, op }),
                        };
                    }
                }
                if op != U_MAX && op != U_MINI {
                    let mut mm = 0u32;
                    for (c, &o) in uout.iter().enumerate() {
                        let bit = 3 - c;
                        if !has(d, c) {
                            continue;
                        }
                        if o & 0x7FFF_FFFF == 0 {
                            mm |= 1 << bit;
                        }
                        if o >> 31 != 0 {
                            mm |= 1 << (bit + 4);
                        }
                    }
                    self.state.mac = mm;
                    uflag = 1;
                    uflagv = mm;
                }
                if is_acc {
                    uw_acc = true;
                } else {
                    uw_reg = fd as i32;
                }
            }
        }

        // ---- lower ----
        let mut br = Branch {
            target: -1,
            ..Default::default()
        };
        let (mut lvf, mut ld, mut viw) = (-1i32, 0u32, -1i32);
        let mut lvals = [0u32; 4];
        let mut viv = 0u32;
        let rf = dc.rflags;
        if let Some(le) = dc.le
            && le.kind != LK_NONE
        {
            let w = low;
            let (t, sr, dd) = (((w >> 16) & 31) as usize, ((w >> 11) & 31) as usize, (w >> 6) & 31);
            let (it, is_, id_) = (t & 15, sr & 15, (dd & 15) as i32);
            let d = destm(w);
            let (fsf, ftf) = (((w >> 21) & 3) as usize, ((w >> 23) & 3) as usize);
            let imm11 = sext(w & 0x7FF, 11);
            let vi = self.state.vi;
            let qa = |base: i32| ((base & (MEMQ as i32 - 1)) * 4) as usize;
            let first = || (0..4).find(|&c| has(d, c)).unwrap_or(0);
            macro_rules! viw {
                ($r:expr, $v:expr) => {{
                    viw = $r as i32;
                    viv = $v as u32;
                }};
            }
            macro_rules! lvf {
                ($r:expr, $src:expr) => {{
                    lvf = $r as i32;
                    ld = d;
                    lvals = $src;
                }};
            }
            let m4 = |m: &[u32], a: usize| [m[a], m[a + 1], m[a + 2], m[a + 3]];
            match le.name {
                L_LQ => lvf!(t, m4(&self.mem, qa(sx16(vi[is_]) + imm11))),
                L_SQ => {
                    let a = qa(sx16(vi[it]) + imm11);
                    self.memw(a, d, sr);
                }
                L_LQI => {
                    lvf!(t, m4(&self.mem, qa(vi[is_] as i32)));
                    viw!(is_, vi[is_].wrapping_add(1));
                }
                L_LQD => {
                    let n = vi[is_].wrapping_sub(1) & 0xFFFF;
                    lvf!(t, m4(&self.mem, qa(n as i32)));
                    viw!(is_, n);
                }
                L_SQI => {
                    let a = qa(vi[it] as i32);
                    self.memw(a, d, sr);
                    viw!(it, vi[it].wrapping_add(1));
                }
                L_SQD => {
                    let n = vi[it].wrapping_sub(1) & 0xFFFF;
                    self.memw(qa(n as i32), d, sr);
                    viw!(it, n);
                }
                L_ILW => {
                    let a = qa(sx16(vi[is_]) + imm11);
                    viw!(it, self.mem[a + first()] & 0xFFFF);
                }
                L_ILWR => {
                    let a = qa(vi[is_] as i32);
                    viw!(it, self.mem[a + first()] & 0xFFFF);
                }
                L_ISW | L_ISWR => {
                    let a = if le.name == L_ISW {
                        qa(sx16(vi[is_]) + imm11)
                    } else {
                        qa(vi[is_] as i32)
                    };
                    for c in 0..4 {
                        if has(d, c) {
                            self.mem[a + c] = vi[it] & 0xFFFF;
                        }
                    }
                }
                L_IADDIU | L_ISUBIU => {
                    let imm = ((w >> 10) & 0x7800) | (w & 0x7FF);
                    viw!(
                        it,
                        if le.name == L_IADDIU {
                            vi[is_].wrapping_add(imm)
                        } else {
                            vi[is_].wrapping_sub(imm)
                        }
                    );
                }
                L_IADDI => viw!(it, vi[is_].wrapping_add(sext(dd, 5) as u32)),
                L_IADD => viw!(id_, vi[is_].wrapping_add(vi[it])),
                L_ISUB => viw!(id_, vi[is_].wrapping_sub(vi[it])),
                L_IAND => viw!(id_, vi[is_] & vi[it]),
                L_IOR => viw!(id_, vi[is_] | vi[it]),
                L_MOVE => lvf!(t, self.state.vf[sr]),
                L_MR32 => {
                    let s = self.state.vf[sr];
                    lvf!(t, [s[1], s[2], s[3], s[0]]);
                }
                L_MFIR => lvf!(t, [sx16(vi[is_]) as u32; 4]),
                L_MTIR => viw!(it, self.state.vf[sr][fsf] & 0xFFFF),
                L_MFP => lvf!(t, [p_now; 4]),
                L_XTOP => viw!(it, self.state.top),
                L_XITOP => viw!(it, self.state.itop),
                L_XGKICK => self.kick(vi[is_] & (MEMQ as u32 - 1), kicks),
                L_DIV => self.r.q_next = fl::div(self.state.vf[sr][fsf], self.state.vf[t][ftf]),
                L_RSQRT => self.r.q_next = fl::div(self.state.vf[sr][fsf], fl::sqrt(self.state.vf[t][ftf])),
                L_SQRT => self.r.q_next = fl::sqrt(self.state.vf[t][ftf]),
                L_WAITQ | L_WAITP => {}
                L_ELENG | L_ERLENG => {
                    let v = self.state.vf[sr];
                    let (s0, s1, s2) = (self.fmul(v[0], v[0]), self.fmul(v[1], v[1]), self.fmul(v[2], v[2]));
                    let tot = self.fadd(self.fadd(s1, s0), s2);
                    self.r.p_next = if le.name == L_ELENG {
                        fl::sqrt(tot)
                    } else {
                        fl::div(0x3F80_0000, fl::sqrt(tot))
                    };
                }
                L_FMAND | L_FMOR | L_FMEQ => {
                    let mm = self.flag_get(true);
                    viw!(
                        it,
                        match le.name {
                            L_FMAND => mm & vi[is_],
                            L_FMOR => mm | vi[is_],
                            _ => (mm == (vi[is_] & 0xFFFF)) as u32,
                        }
                    );
                }
                L_FCGET | L_FCAND | L_FCEQ | L_FCOR => {
                    let cl = self.flag_get(false);
                    let imm = w & 0xFF_FFFF;
                    match le.name {
                        L_FCGET => viw!(it, cl & 0xFFF),
                        L_FCAND => viw!(1, (cl & imm) != 0),
                        L_FCEQ => viw!(1, cl == imm),
                        _ => viw!(1, ((cl | imm) & 0xFF_FFFF) == 0xFF_FFFF),
                    }
                }
                L_B | L_BAL => {
                    br.isbranch = 1;
                    br.target = pc + 1 + imm11;
                    br.name = le.name;
                    if le.name == L_BAL {
                        viw!(it, pc + 2);
                    }
                }
                L_JR | L_JALR => {
                    br.isbranch = 2;
                    br.target = vi[is_] as i32;
                    br.name = le.name;
                    if le.name == L_JALR {
                        viw!(it, pc + 2);
                    }
                }
                L_IBEQ | L_IBNE | L_IBLTZ | L_IBGTZ | L_IBLEZ | L_IBGEZ => {
                    br.isbranch = 1;
                    br.name = le.name;
                    br.it = it;
                    br.is_ = is_;
                    br.tgt = pc + 1 + imm11;
                    if le.kind == LK_IB2 {
                        if it != 0 {
                            br.regs[br.nregs] = it;
                            br.nregs += 1;
                        }
                        if is_ != 0 {
                            br.regs[br.nregs] = is_;
                            br.nregs += 1;
                        }
                    } else if is_ != 0 {
                        br.regs[br.nregs] = is_;
                        br.nregs += 1;
                    }
                    br.target = if cond_eval(&br, &vi_before) { br.tgt } else { -1 };
                }
                name => {
                    return Err(VuError::Lower {
                        pc: pc as u32,
                        name: LOWER_NAMES[name as usize],
                    });
                }
            }
        }

        // ---- writes: VI, the lower VF (unless the upper writes the same register), the upper ----
        let lat = self.model.vf_latency;
        let mut written = -1;
        if viw > 0 {
            let r = viw as usize;
            self.state.vi[r] = viv & 0xFFFF;
            written = viw;
            self.r.vir[r] = self.r.t + if lname == L_ILW as i32 || lname == L_ILWR as i32 { 4 } else { 1 };
        }
        if lvf > 0 && !(uw_reg == lvf && !uw_acc) {
            let r = lvf as usize;
            for (c, &v) in lvals.iter().enumerate() {
                if has(ld, c) {
                    self.state.vf[r][c] = v;
                    self.r.vfr[r][c] = self.r.t + lat;
                }
            }
        }
        if uw_acc {
            for (c, &v) in uout.iter().enumerate() {
                if has(ud, c) {
                    self.state.acc[c] = v;
                }
            }
        } else if uw_reg > 0 {
            let r = uw_reg as usize;
            for (c, &v) in uout.iter().enumerate() {
                if has(ud, c) {
                    self.state.vf[r][c] = v;
                    self.r.vfr[r][c] = self.r.t + lat;
                }
            }
        }
        let vis = self.r.cycle + self.model.flag_delay;
        if uflag == 1 {
            let n = self.r.nmac;
            self.r.mac[n & (NFLAG - 1)] = FlagInst { vis, v: uflagv };
            self.r.nmac += 1;
        } else if uflag == 2 {
            let n = self.r.nclip;
            self.r.clip[n & (NFLAG - 1)] = FlagInst { vis, v: uflagv };
            self.r.nclip += 1;
        }
        if dc.qlat != 0 {
            self.r.qp = dc.qlat;
        }
        if newp {
            self.r.pp = dc.efu;
        }
        self.r.was_branch = br.isbranch != 0;
        if br.isbranch != 0 {
            br.target = self.branch_vi_delay(&br, stall, br.isbranch == 2, &vi_before);
        }
        let before = if written > 0 { vi_before[written as usize] } else { 0 };
        self.push_hist(before, written, stall, rf);
        self.r.cycle += 1;
        Ok(if br.isbranch != 0 { br.target } else { -1 })
    }

    #[inline]
    fn memw(&mut self, a: usize, d: u32, sr: usize) {
        for c in 0..4 {
            if has(d, c) {
                self.mem[a + c] = self.state.vf[sr][c];
            }
        }
    }

    /// A launch from instruction pair `pc` to its E bit's delay slot (`run`): the timing state
    /// afresh, Q/P/MAC/clip carried in from the registers. `tpc` is left at the pc it stopped at.
    pub fn run(&mut self, pc: u32) -> Result<RunResult, VuError> {
        self.r = Timing {
            q_next: self.state.q,
            p_next: self.state.p,
            mac0: self.state.mac,
            clip0: self.state.clip,
            ..Default::default()
        };
        let mut kicks = Vec::new();
        let mut pc = (pc as usize & (MICROP - 1)) as i32;
        let (mut branch_to, mut in_delay_next, mut end_after) = (-1i32, false, false);
        let mut steps = 0u32;
        let mut runaway = false;
        loop {
            let low = self.micro[pc as usize * 2];
            let up = self.micro[pc as usize * 2 + 1];
            let mut nxt = pc + 1;
            let in_delay = in_delay_next;
            steps += 1;
            if steps > MAX_STEPS {
                runaway = true;
                break;
            }
            in_delay_next = false;
            if let Some(c) = &mut self.coverage {
                c[pc as usize] += 1;
            }
            if branch_to >= 0 {
                nxt = branch_to;
                branch_to = -1;
            }
            let nb = self.step(pc, low, up, &mut kicks)?;
            if in_delay {
                self.r.nhist = 0; // a microVU block starts after every delay slot
            }
            if self.r.was_branch {
                in_delay_next = true;
            }
            if nb >= 0 {
                branch_to = nb;
            }
            if end_after {
                break;
            }
            if up >> 30 & 1 != 0 {
                end_after = true;
            }
            pc = nxt & (MICROP as i32 - 1);
        }
        self.state.tpc = pc as u32;
        Ok(RunResult {
            end_pc: pc as u32,
            kicks,
            cycle: self.r.cycle as u32,
            t: self.r.t as u32,
            steps: steps.min(MAX_STEPS),
            runaway,
        })
    }
}

/// The planted rounding change (a negative control): the op rounded to nearest by the host.
fn near(a: u32, b: u32, f: impl Fn(f32, f32) -> f32) -> u32 {
    let z = |u: u32| {
        if fl::fzero(u) {
            f32::from_bits(u & 0x8000_0000)
        } else {
            f32::from_bits(u)
        }
    };
    let r = f(z(a), z(b)).to_bits();
    if (r >> 23) & 0xFF == 0xFF {
        (r & 0x8000_0000) | fl::FMAX
    } else if fl::fzero(r) {
        r & 0x8000_0000
    } else {
        r
    }
}
