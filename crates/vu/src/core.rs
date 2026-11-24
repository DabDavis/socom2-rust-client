//! VU1's micro mode, interpreted: a port of socom2-native-port's `platform/vu_core.inc` (itself a C
//! port of EQOA's vusim.py in its console mode, bit-exact with PCSX2 on 22,591 captured launches),
//! held to it bit for bit on the port's recorded launches (`tests/replay.rs`).
//!
//! The model: the data path is sequential (every VF/VI read-after-write stalls), and what is not
//! interlocked goes by cycle -- Q: DIV/SQRT 7, RSQRT 13; P: EFU latencies; MAC/clip flags visible
//! 4 cycles after the FMAC that set them; VI latency 1, 4 after ILW/ILWR; a conditional branch
//! reading a VI written in the previous few pairs sees its older value (analyzeBranchVI). Floats:
//! [`crate::float`]. The timing state starts afresh at every launch; only the registers, the
//! memories and the start pc carry a launch's input.

use crate::float as fl;
use crate::float::hw as fh;
use crate::tables::*;

mod tc;
mod track;
pub use track::{R_ACC, R_CLIP, R_I, R_MAC, R_P, R_Q, R_STATUS, RegSet, Refusal, Track};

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

/// A VI history entry (`struct vi_hist`), packed: bits 0-4 the VI written (0: none; VI0 is never
/// written), bit 5 whether the pair read flags, bits 8-15 its stall (clamped to 255: the reader
/// stops once the cycles reach 4), bits 16-31 the written VI's value before.
#[derive(Clone, Copy, Default)]
struct ViHist(u32);

impl ViHist {
    #[inline(always)]
    fn new(written: u32, before: u16, stall: i32, reads_flags: bool) -> Self {
        ViHist(written | (reads_flags as u32) << 5 | (stall.min(255) as u32) << 8 | (before as u32) << 16)
    }
    fn written(self) -> i32 {
        (self.0 & 31) as i32
    }
    fn reads_flags(self) -> bool {
        self.0 & 32 != 0
    }
    fn stall(self) -> i32 {
        ((self.0 >> 8) & 255) as i32
    }
    fn before(self) -> u16 {
        (self.0 >> 16) as u16
    }
}

/// Where a register's ready time lives in `Timing::ready`: VF r's component c at r * 4 + c, VI r
/// at 128 + r; 256 entries so a u8 index needs no bounds check. VF0's and VI0's are never written
/// (results to register 0 are dropped), so they read as ready.
const RDY_VI: usize = 128;

/// The timing state (`R`), afresh at each launch.
#[derive(Clone)]
struct Timing {
    cycle: i32,
    t: i32,
    /// The VF components' and VIs' ready times (`vfr`, `vir`), see [`RDY_VI`].
    ready: [i32; 256],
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
    /// Entries pushed, and the count when the history was last emptied (`nhist`: their
    /// difference, at most 8).
    hhead: u32,
    hbase: u32,
    was_branch: bool,
}

impl Default for Timing {
    fn default() -> Self {
        Timing {
            cycle: 0,
            t: 0,
            ready: [0; 256],
            qp: 0,
            pp: 0,
            q_next: 0,
            p_next: 0,
            mac: Default::default(),
            clip: Default::default(),
            nmac: 0,
            nclip: 0,
            mac0: 0,
            clip0: 0,
            hist: Default::default(),
            hhead: 0,
            hbase: 0,
            was_branch: false,
        }
    }
}

/// The error a pair raises, decided at decode; raised where the port raises it in the step.
const BAD_NONE: u8 = 0;
/// No upper entry, or no lower entry without the I bit ("bad op"): after the first cycle's tick.
const BAD_OP: u8 = 1;
/// An arithmetic upper op the interpreter lacks, with a component to compute: after the stall.
const BAD_UPPER: u8 = 2;
/// A lower op the interpreter lacks: after the upper op has run (MAC/clip already set).
const BAD_LOWER: u8 = 3;

/// The upper op's class.
const UC_NOP: u8 = 0;
const UC_ARITH: u8 = 1;
const UC_OUTER: u8 = 2; // OPMULA, OPMSUB
const UC_CVT: u8 = 3;
const UC_CLIP: u8 = 4;

/// An arithmetic upper op's second operand.
const BS_VF: u8 = 0;
const BS_BC: u8 = 1;
const BS_Q: u8 = 2;
const BS_I: u8 = 3;

/// A pair decoded once (`struct dec`, and every field the step extracts from the words): rebuilt
/// when its words change.
#[derive(Clone, Copy, Default)]
struct Op {
    low: u32,
    up: u32,
    valid: bool,
    bad: u8,
    ibit: bool,
    /// The hazards: the ready-time slots this pair waits for (every VF component and VI it
    /// reads, see [`RDY_VI`]), `nreads` of them.
    reads: [u8; 18],
    nreads: u8,
    /// Any of qlat, waitq, efu, waitp: the Q/P stall rules apply.
    qp_rules: bool,
    qlat: i32,
    efu: i32,
    waitq: bool,
    waitp: bool,
    rflags: bool,
    /// The VI result latency: 4 after ILW/ILWR, else 1.
    vilat: i32,
    // the upper op
    uclass: u8,
    uop: u8,
    ubs: u8,
    uacc: bool,
    /// MAC written (all but MAX/MINI).
    umac: bool,
    ud: u8,
    ufs: u8,
    uft: u8,
    ufd: u8,
    ubc: u8,
    uparam: u8,
    // the lower op: its name if executed (0: none, or a kind with nothing to do)
    lname: u8,
    lkind: u8,
    lt: u8,
    ls: u8,
    ldd: u8,
    ldest: u8,
    lfsf: u8,
    lftf: u8,
    /// The first component in the lower dest (0 if none): ILW/ILWR's word.
    lfirst: u8,
    imm11: i32,
    // ---- for the fast step ([`step_fast`]) ----
    /// Run by the generic [`step`] instead: an error, or an arithmetic upper op the interpreter
    /// lacks with no component to compute (it writes MAC and names a register, nothing else).
    slow: bool,
    /// The upper op's handler (`UH_*`).
    uh: u8,
    /// Where the upper result goes: `UW_*`, and the register for `UW_VF` (never 0).
    uwhere: u8,
    ureg: u8,
    /// The lower op's VF result is written: its register is not VF0 and not the upper op's.
    lvf_ok: bool,
    /// The ready times the pair sets ([`post`]): the VI the lower op writes (0: none; at
    /// `vilat`), the VF it writes and its lanes (0: none), the upper op's (`uwhere`/`ureg`/`ud`).
    wvi: u8,
    wlvf: u8,
    wlvf_mask: u8,
    /// Ends a block ([`Plan`]): a branch or a jump (its delay slot follows).
    branch: bool,
}

/// The fast step's upper handlers.
const UH_NOP: u8 = 0;
const UH_ADD: u8 = 1;
const UH_SUB: u8 = 2;
const UH_MUL: u8 = 3;
const UH_MADD: u8 = 4;
const UH_MSUB: u8 = 5;
const UH_MAX: u8 = 6;
const UH_MINI: u8 = 7;
const UH_CVT: u8 = 8;
const UH_CLIP: u8 = 9;
const UH_OUTER: u8 = 10;

/// Where an upper result is written.
const UW_NONE: u8 = 0;
const UW_ACC: u8 = 1;
const UW_VF: u8 = 2;

/// The lanes of a dest mask (x = 8 ... w = 1), as all-ones words.
const LANES: [[u32; 4]; 16] = {
    let mut t = [[0u32; 4]; 16];
    let mut m = 0;
    while m < 16 {
        let mut c = 0;
        while c < 4 {
            if m & (8 >> c) != 0 {
                t[m][c] = !0;
            }
            c += 1;
        }
        m += 1;
    }
    t
};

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

/// The lower ops the step implements.
fn lower_implemented(name: u8) -> bool {
    matches!(
        name,
        L_LQ | L_SQ
            | L_LQI
            | L_LQD
            | L_SQI
            | L_SQD
            | L_ILW
            | L_ILWR
            | L_ISW
            | L_ISWR
            | L_IADDIU
            | L_ISUBIU
            | L_IADDI
            | L_IADD
            | L_ISUB
            | L_IAND
            | L_IOR
            | L_MOVE
            | L_MR32
            | L_MFIR
            | L_MTIR
            | L_MFP
            | L_XTOP
            | L_XITOP
            | L_XGKICK
            | L_DIV
            | L_RSQRT
            | L_SQRT
            | L_WAITQ
            | L_WAITP
            | L_ELENG
            | L_ERLENG
            | L_FMAND
            | L_FMOR
            | L_FMEQ
            | L_FCGET
            | L_FCAND
            | L_FCEQ
            | L_FCOR
            | L_B
            | L_BAL
            | L_JR
            | L_JALR
            | L_IBEQ
            | L_IBNE
            | L_IBLTZ
            | L_IBGTZ
            | L_IBLEZ
            | L_IBGEZ
    )
}

impl Op {
    fn build(low: u32, up: u32) -> Op {
        let uw = up & 0x7FFF_FFFF;
        let mut d = Op {
            low,
            up,
            ibit: up >> 31 & 1 != 0,
            ..Default::default()
        };
        let ue = upper_entry(uw);
        let le = if d.ibit { None } else { lower_entry(low) };
        let lname = le.map_or(-1, |e| e.name as i32);
        // the VF reads (at most four), the VI reads (at most two)
        let (mut rreg, mut rmask, mut vireg) = ([0u8; 4], [0u8; 4], [0u8; 2]);
        let (mut nr, mut nvi) = (0usize, 0usize);
        let mut add_read = |_: &mut Op, r: u32, mask: u32| {
            if r != 0 && mask != 0 && nr < 4 {
                rreg[nr] = r as u8;
                rmask[nr] = mask as u8;
                nr += 1;
            }
        };
        if let Some(ue) = ue {
            let (dm, ft, fs, bc) = (destm(uw), (uw >> 16) & 31, (uw >> 11) & 31, uw & 3);
            match ue.kind {
                UK_BC | UK_ACCBC => {
                    add_read(&mut d, fs, dm);
                    add_read(&mut d, ft, cm(bc));
                }
                UK_Q | UK_I | UK_ACCQ | UK_ACCI | UK_CVT => add_read(&mut d, fs, dm),
                UK_FULL | UK_ACCFULL => {
                    if ue.op == U_OPMULA || ue.op == U_OPMSUB {
                        add_read(&mut d, fs, 0xE);
                        add_read(&mut d, ft, 0xE);
                    } else {
                        add_read(&mut d, fs, dm);
                        add_read(&mut d, ft, dm);
                    }
                }
                UK_CLIP => {
                    add_read(&mut d, fs, 0xE);
                    add_read(&mut d, ft, cm(3));
                }
                _ => {}
            }
            d.ud = dm as u8;
            d.uft = ft as u8;
            d.ufs = fs as u8;
            d.ufd = ((uw >> 6) & 31) as u8;
            d.ubc = bc as u8;
            d.uop = ue.op;
            d.uparam = ue.param;
            d.uclass = match ue.kind {
                UK_NOP => UC_NOP,
                UK_CVT => UC_CVT,
                UK_CLIP => UC_CLIP,
                _ if ue.op == U_OPMULA || ue.op == U_OPMSUB => UC_OUTER,
                _ => UC_ARITH,
            };
            d.ubs = match ue.kind {
                UK_BC | UK_ACCBC => BS_BC,
                UK_Q | UK_ACCQ => BS_Q,
                UK_I | UK_ACCI => BS_I,
                _ => BS_VF,
            };
            d.uacc = matches!(ue.kind, UK_ACCBC | UK_ACCQ | UK_ACCI | UK_ACCFULL);
            d.umac = ue.op != U_MAX && ue.op != U_MINI;
            if d.uclass == UC_ARITH && dm != 0 && !matches!(ue.op, U_ADD | U_SUB | U_MUL | U_MADD | U_MSUB | U_MAX | U_MINI) {
                d.bad = BAD_UPPER;
            }
        }
        if let Some(le) = le
            && le.kind != LK_NONE
        {
            let (t, sr, dm) = ((low >> 16) & 31, (low >> 11) & 31, destm(low));
            let (fsf, ftf) = ((low >> 21) & 3, (low >> 23) & 3);
            match le.kind {
                LK_SQ | LK_SQI | LK_SQD => add_read(&mut d, sr, dm),
                LK_MV => {
                    if le.name == L_MOVE {
                        add_read(&mut d, sr, dm);
                    } else {
                        let mut m = 0;
                        for c in 0..4 {
                            if has(dm, c) {
                                m |= cm(((c + 1) & 3) as u32);
                            }
                        }
                        add_read(&mut d, sr, m);
                    }
                }
                LK_DIV => {
                    add_read(&mut d, sr, cm(fsf));
                    add_read(&mut d, t, cm(ftf));
                }
                LK_SQRT => add_read(&mut d, t, cm(ftf)),
                LK_MTIR | LK_R1 | LK_EPF => add_read(&mut d, sr, cm(fsf)),
                LK_EP => add_read(&mut d, sr, dm),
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
                vireg[nvi] = a as u8;
                nvi += 1;
            }
            if n >= 2 && b != 0 {
                vireg[nvi] = b as u8;
                nvi += 1;
            }
            d.lname = le.name;
            d.lkind = le.kind;
            d.lt = t as u8;
            d.ls = sr as u8;
            d.ldd = ((low >> 6) & 31) as u8;
            d.ldest = dm as u8;
            d.lfsf = fsf as u8;
            d.lftf = ftf as u8;
            d.lfirst = (0..4).find(|&c| has(dm, c)).unwrap_or(0) as u8;
            d.imm11 = sext(low & 0x7FF, 11);
            if !lower_implemented(le.name) && d.bad == BAD_NONE {
                d.bad = BAD_LOWER;
            }
        }
        if ue.is_none() || !(d.ibit || le.is_some()) {
            d.bad = BAD_OP;
        }
        d.qlat = q_lat(lname);
        d.efu = if lname < 0 { 0 } else { efu_lat(lname) };
        let is = |n: u8| lname == n as i32;
        d.waitq = is(L_WAITQ);
        d.waitp = is(L_WAITP);
        d.rflags = [L_FMAND, L_FMEQ, L_FMOR, L_FCGET, L_FCAND, L_FCEQ, L_FCOR, L_FSAND, L_FSEQ, L_FSOR]
            .iter()
            .any(|&n| is(n));
        d.vilat = if is(L_ILW) || is(L_ILWR) { 4 } else { 1 };
        d.qp_rules = d.qlat != 0 || d.waitq || d.efu != 0 || d.waitp;
        for k in 0..nr {
            for c in 0..4 {
                if rmask[k] & (8 >> c) != 0 {
                    d.reads[d.nreads as usize] = rreg[k] * 4 + c;
                    d.nreads += 1;
                }
            }
        }
        for &v in &vireg[..nvi] {
            d.reads[d.nreads as usize] = (RDY_VI as u8) + v;
            d.nreads += 1;
        }
        // the fast step's view: the upper handler, where each result goes
        d.uh = match d.uclass {
            UC_NOP => UH_NOP,
            UC_CVT => UH_CVT,
            UC_CLIP => UH_CLIP,
            UC_OUTER => UH_OUTER,
            _ => match d.uop {
                U_ADD => UH_ADD,
                U_SUB => UH_SUB,
                U_MUL => UH_MUL,
                U_MADD => UH_MADD,
                U_MSUB => UH_MSUB,
                U_MAX => UH_MAX,
                U_MINI => UH_MINI,
                _ => {
                    d.slow = true; // BAD_UPPER, or no lanes (above)
                    UH_NOP
                }
            },
        };
        // the register the upper op names (the step's uw_reg: -1 none, 0 CLIP's)
        let uw_reg: i32 = match d.uclass {
            UC_NOP => -1,
            UC_CVT => d.uft as i32,
            UC_CLIP => 0,
            _ if d.uacc => -1,
            _ => d.ufd as i32,
        };
        let uacc = d.uclass != UC_NOP && d.uclass != UC_CVT && d.uclass != UC_CLIP && d.uacc;
        (d.uwhere, d.ureg) = if uacc {
            (UW_ACC, 0)
        } else if uw_reg > 0 {
            (UW_VF, uw_reg as u8)
        } else {
            (UW_NONE, 0)
        };
        d.lvf_ok = d.lt != 0 && !(uw_reg == d.lt as i32 && !uacc);
        // what the fast step's lower handlers write (step_fast's viw!/lvf!), for the ready times
        let (it, is_, id_) = (d.lt & 15, d.ls & 15, d.ldd & 15);
        d.wvi = match d.lname {
            L_LQI | L_LQD => is_,
            L_SQI | L_SQD | L_ILW | L_ILWR | L_IADDIU | L_ISUBIU | L_IADDI | L_MTIR | L_XTOP | L_XITOP | L_FMAND | L_FMOR | L_FMEQ
            | L_FCGET | L_BAL | L_JALR => it,
            L_IADD | L_ISUB | L_IAND | L_IOR => id_,
            L_FCAND | L_FCEQ | L_FCOR => 1,
            _ => 0,
        };
        if d.lvf_ok && matches!(d.lname, L_LQ | L_LQI | L_LQD | L_MOVE | L_MR32 | L_MFIR | L_MFP) {
            (d.wlvf, d.wlvf_mask) = (d.lt, d.ldest);
        }
        d.branch = matches!(
            d.lname,
            L_B | L_BAL | L_JR | L_JALR | L_IBEQ | L_IBNE | L_IBLTZ | L_IBGTZ | L_IBLEZ | L_IBGEZ
        );
        if d.bad != BAD_NONE {
            d.slow = true;
        }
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

/// The condition on VI values (each read as its low 16 bits, signed).
#[inline(always)]
fn cond_eval(b: &Branch, vi: &[u32; 16]) -> bool {
    let v = |r: usize| vi[r] as u16 as i16 as i32;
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
    /// A planted fault in the block plans ([`Vu1::run`]'s fast path, not the port's model): each
    /// plan's timing at its end forgets the ready time farthest ahead.
    pub plan_fault: bool,
}

impl Default for Model {
    fn default() -> Self {
        Model {
            vf_latency: 4,
            flag_delay: 4,
            round_nearest: false,
            plan_fault: false,
        }
    }
}

/// VU1: its registers, data and micro memory, and the interpreter's caches.
pub struct Vu1 {
    pub state: VuState,
    /// Data memory, 1024 quadwords as words (exactly 4096: `run` panics otherwise).
    pub mem: Vec<u32>,
    /// Micro memory, 2048 pairs as words (lower, upper; exactly 4096: `run` panics otherwise).
    pub micro: Vec<u32>,
    /// The model's constants (the port's by default).
    pub model: Model,
    /// If set, each instruction pair's executions are counted here (2048 entries): coverage.
    pub coverage: Option<Vec<u64>>,
    r: Timing,
    /// (lane vujit5) `r.ready` written since it was last zeroed (a run stepped pairs): a run through the
    /// compiled blocks alone never writes it, so the next launch's reset leaves its 1 KB alone
    ready_dirty: bool,
    /// (lane vujit5) the run loop's guard, [`MAX_STEPS`] by default: a run ahead of its turn from a guess
    /// may loop where the true one does not, and is stopped sooner (runaway)
    pub step_limit: u32,
    /// (lane vujit5) if set, VIF1's UNPACK writes into data memory are listed here (quadword, lanes x bit 0)
    pub wlog: Option<Vec<(u16, u8)>>,
    /// (lane vu1native) if set, a run goes pair by pair (the port's loop, no plans) and each pair's timing
    /// facts are appended here ([`TraceRow`]): `plan_dump`'s source. Slow; never on a product path.
    pub trace: Option<Vec<TraceRow>>,
    /// (lane vu1clip) if set, a run goes pair by pair and, at each pair whose `pcs` entry is set, the state
    /// BEFORE that pair runs is appended to `taken` ([`Snap`]): the per-handler comparison's source (a
    /// native handler run from the snapshot at its entry, held to the snapshot at its exit). Slow; never on
    /// a product path.
    pub snaps: Option<Snaps>,
    /// (lane vu1native) bumped whenever micro memory changes through [`Vu1::load_micro`] or is declared
    /// changed ([`Vu1::code_changed`]): the native gate's cache key ([`crate::native`])
    micro_gen: u64,
    /// (lane vu1native) the native gate ([`Vu1::set_native`]): `None` runs every launch interpreted
    pub(crate) native: Option<Box<crate::native::Gate>>,
    dec: Vec<Op>,
    plans: Plans,
}

/// (lane vu1clip) Where a run takes snapshots ([`Vu1::snaps`]) and the ones it took.
#[derive(Clone, Debug)]
pub struct Snaps {
    /// A flag per pair (2048): snapshot before it runs.
    pub pcs: Vec<bool>,
    pub taken: Vec<Snap>,
}

impl Snaps {
    pub fn at(pcs: &[u32]) -> Snaps {
        let mut v = vec![false; MICROP];
        for &p in pcs {
            v[p as usize & (MICROP - 1)] = true;
        }
        Snaps { pcs: v, taken: Vec::new() }
    }
}

/// (lane vu1clip) The machine before a pair ran, mid-launch: what a native handler starts from or must
/// end at. The timing a snapshot cannot carry is recorded beside it: Q's and P's latencies left (a DIV in
/// flight: `state.q` is still the old value).
#[derive(Clone, Debug)]
pub struct Snap {
    pub pc: u16,
    /// Pairs run so far in this launch.
    pub steps: u32,
    /// Kicks made so far in this launch.
    pub kicks: usize,
    pub qp: i32,
    pub pp: i32,
    pub state: VuState,
    pub mem: Vec<u32>,
}

/// (lane vu1native) One pair as a traced run met it ([`Vu1::trace`]): the timing facts native code encodes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TraceRow {
    /// The pair.
    pub pc: u16,
    /// Its issue cycle (after its stall), from the launch's start.
    pub cycle: i32,
    /// The cycles it stalled before issuing.
    pub stall: i32,
    /// The MAC instance its upper op pushed: the cycle it becomes visible to a flag read.
    pub mac_push: Option<i32>,
    /// The clip instance (CLIP) it pushed: likewise.
    pub clip_push: Option<i32>,
    /// A flag read (FMxxx: MAC, FCxxx: clip): the row of the pair whose instance it saw, or -1 for the
    /// launch's start value (the registers' MAC/CLIP carried in).
    pub flag_src: Option<isize>,
    /// Q's latency left when it issued: a Q read (an upper op's `q` broadcast) sees the OLD Q while
    /// this is above 0.
    pub q_pending: i32,
    /// P's likewise (MFP).
    pub p_pending: i32,
    /// Its upper op reads Q (an arithmetic op's `q` form).
    pub reads_q: bool,
    /// Its lower op reads P (MFP).
    pub reads_p: bool,
    /// A conditional branch: the VIs (a bit per register) it read as their value before a recent write
    /// (`analyzeBranchVI`), and the target it took (-1: fell through).
    pub branch: Option<(u16, i32)>,
}

impl Default for Vu1 {
    fn default() -> Self {
        Self::new()
    }
}

impl Timing {
    #[inline(always)]
    fn inc(&mut self, st: &mut VuState, x: i32) {
        if x <= 0 {
            return;
        }
        self.t += x;
        if self.qp != 0 {
            self.qp = if self.qp > x { self.qp - x } else { 0 };
            if self.qp == 0 {
                st.q = self.q_next;
            }
        }
        if self.pp != 0 {
            self.pp = if self.pp > x { self.pp - x } else { 0 };
            if self.pp == 0 {
                st.p = self.p_next;
            }
        }
    }

    /// `inc`'s count, without the registers: which of Q and P became visible.
    #[inline(always)]
    fn tick(&mut self, x: i32) -> u8 {
        if x <= 0 {
            return 0;
        }
        self.t += x;
        let mut ev = 0;
        if self.qp != 0 {
            self.qp = if self.qp > x { self.qp - x } else { 0 };
            if self.qp == 0 {
                ev |= EV_Q;
            }
        }
        if self.pp != 0 {
            self.pp = if self.pp > x { self.pp - x } else { 0 };
            if self.pp == 0 {
                ev |= EV_P;
            }
        }
        ev
    }

    /// (lane vujit5) The instance [`Timing::flag_get`] reads (its push count), or -1: the launch's start value.
    fn flag_src(&self, mac: bool) -> isize {
        let (f, n) = if mac { (&self.mac, self.nmac) } else { (&self.clip, self.nclip) };
        let (mut best, mut src) = (-1, -1isize);
        for k in n.saturating_sub(NFLAG)..n {
            let e = f[k & (NFLAG - 1)];
            if e.vis <= self.cycle && e.vis >= best {
                best = e.vis;
                src = k as isize;
            }
        }
        src
    }

    fn flag_get(&self, mac: bool) -> u32 {
        let (f, n, initial) = if mac {
            (&self.mac, self.nmac, self.mac0)
        } else {
            (&self.clip, self.nclip, self.clip0)
        };
        let mut best = -1;
        let mut val = initial;
        for k in n.saturating_sub(NFLAG)..n {
            let e = f[k & (NFLAG - 1)];
            if e.vis <= self.cycle && e.vis >= best {
                best = e.vis;
                val = e.v;
            }
        }
        val
    }

    #[inline]
    fn hist(&self, i: usize) -> ViHist {
        self.hist[(self.hhead.wrapping_sub(1 + i as u32)) as usize & 7]
    }

    /// `analyzeBranchVI`: a conditional branch reading a VI written in the last few pairs sees its
    /// older value. `vi`: the VI registers at issue (a conditional branch writes none).
    fn branch_vi_delay(&self, b: &Branch, stall: i32, jr: bool, vi: &[u32; 16]) -> i32 {
        if b.nregs == 0 || stall != 0 || jr || b.name == L_B || b.name == L_BAL {
            return b.target;
        }
        let mut vals = *vi;
        let mut delayed = false;
        let nhist = (self.hhead.wrapping_sub(self.hbase) as usize).min(8);
        for &reg in &b.regs[..b.nregs] {
            let (mut j, mut i, mut cyc) = (-1i32, 0usize, 0i32);
            while i < 4 && cyc < 4 && i < nhist {
                let h = self.hist(i);
                if h.written() == reg as i32 {
                    if h.reads_flags() {
                        break;
                    }
                    j = i as i32;
                } else if i == 0 {
                    break;
                }
                cyc += h.stall() + 1;
                i += 1;
            }
            if j >= 0 {
                vals[reg] = self.hist(j as usize).before() as u32;
                delayed = true;
            }
        }
        if !delayed {
            return b.target;
        }
        if cond_eval(b, &vals) { b.tgt } else { -1 }
    }

    #[inline(always)]
    fn push_hist(&mut self, h: ViHist) {
        self.hist[self.hhead as usize & 7] = h;
        self.hhead = self.hhead.wrapping_add(1);
    }
}

#[inline(always)]
fn fmul<const NEAR: bool>(a: u32, b: u32) -> u32 {
    if NEAR {
        near(fl::clamp(a), fl::clamp(b), |x, y| x * y)
    } else {
        fh::mul(a, b)
    }
}
#[inline(always)]
fn fadd<const NEAR: bool>(a: u32, b: u32) -> u32 {
    if NEAR {
        near(fl::clamp(a), fl::clamp(b), |x, y| x + y)
    } else {
        fh::add(a, b)
    }
}
#[inline]
fn fdiv<const NEAR: bool>(a: u32, b: u32) -> u32 {
    if NEAR { fl::div(a, b) } else { fh::div(a, b) }
}

#[inline]
fn fsqrt<const NEAR: bool>(a: u32) -> u32 {
    if NEAR { fl::sqrt(a) } else { fh::sqrt(a) }
}

#[inline]
fn fftoi<const NEAR: bool>(a: u32, shift: u32) -> u32 {
    if NEAR { fl::ftoi(a, shift) } else { fh::ftoi(a, shift) }
}

#[inline(always)]
fn fsub<const NEAR: bool>(a: u32, b: u32) -> u32 {
    if NEAR {
        near(fl::clamp(a), fl::clamp(b), |x, y| x - y)
    } else {
        fh::sub(a, b)
    }
}

pub(crate) fn kick(mem: &[u32; MEMQ * 4], q: u32, kicks: &mut Vec<GifPacket>) {
    let n = kick_length(mem, q);
    let (qs, _) = mem.as_chunks::<4>();
    let q0 = q as usize & (MEMQ - 1);
    let data = if q0 + n as usize <= MEMQ {
        qs[q0..q0 + n as usize].to_vec()
    } else {
        (0..n).map(|k| qs[(q0 + k as usize) & (MEMQ - 1)]).collect()
    };
    kicks.push(GifPacket { qw: q, data });
}

#[inline(always)]
fn memw(mem: &mut [u32; MEMQ * 4], a: usize, d: u32, v: &[u32; 4]) {
    for c in 0..4 {
        if has(d, c) {
            mem[a + c] = v[c];
        }
    }
}

/// One pair (`step`): a branch target, or -1. `o` is the pair's decode; the order of every state
/// change, and of each error, is the port's.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn step<const NEAR: bool>(
    o: &Op,
    st: &mut VuState,
    mem: &mut [u32; MEMQ * 4],
    r: &mut Timing,
    model: &Model,
    pc: i32,
    kicks: &mut Vec<GifPacket>,
) -> Result<i32, VuError> {
    r.inc(st, 1);
    if o.bad == BAD_OP {
        return Err(VuError::BadOp {
            pc: pc as u32,
            low: o.low,
            up: o.up,
        });
    }
    // the stall: every VF/VI read waits for its register's result
    let mut stall = 0;
    for &k in o.reads.iter().take(o.nreads as usize) {
        stall = stall.max(r.ready[k as usize] - r.t);
    }
    let newp = o.efu != 0;
    if o.qp_rules {
        if (o.qlat != 0 || o.waitq) && r.qp > stall {
            stall = r.qp;
        }
        if newp && r.pp != 0 && r.pp - 1 > stall {
            stall = r.pp - 1;
        }
        if o.waitp && r.pp > stall {
            stall = r.pp;
        }
    }
    if stall > 0 {
        r.inc(st, stall);
        r.cycle += stall;
    }
    if newp && r.pp != 0 {
        st.p = r.p_next;
    }

    let q_now = st.q;
    let p_now = st.p;
    if o.ibit {
        st.i = o.low;
    }
    if o.bad == BAD_UPPER {
        return Err(VuError::Upper { pc: pc as u32, op: o.uop });
    }

    // ---- upper ----
    let (mut uw_reg, mut uw_acc, mut ud, mut uflag) = (-1i32, false, 0u32, 0u8);
    let mut uout = [0u32; 4];
    let mut uflagv = 0u32;
    if o.uclass != UC_NOP {
        let d = o.ud as u32;
        let (ft, fs) = (o.uft as usize & 31, o.ufs as usize & 31);
        let a = st.vf[fs];
        ud = d;
        match o.uclass {
            UC_CVT => {
                for c in 0..4 {
                    if has(d, c) {
                        uout[c] = match o.uop {
                            U_ABS => a[c] & 0x7FFF_FFFF,
                            U_FTOI => fftoi::<NEAR>(a[c], o.uparam as u32),
                            _ => fl::itof(a[c], o.uparam as u32),
                        };
                    }
                }
                uw_reg = ft as i32;
            }
            UC_CLIP => {
                let w = fl::cmp_value(st.vf[ft][3] & 0x7FFF_FFFF);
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
                st.clip = ((st.clip << 6) | bits) & 0xFF_FFFF;
                uflag = 2;
                uflagv = st.clip;
                uw_reg = 0;
                ud = 0;
            }
            _ => {
                let acc = st.acc;
                if o.uclass == UC_OUTER {
                    const IDX: [[usize; 2]; 3] = [[1, 2], [2, 0], [0, 1]];
                    let bb = st.vf[ft];
                    for c in 0..3 {
                        if has(d, c) {
                            let p = fmul::<NEAR>(a[IDX[c][0]], bb[IDX[c][1]]);
                            uout[c] = if o.uop == U_OPMULA { p } else { fsub::<NEAR>(acc[c], p) };
                        }
                    }
                } else {
                    let b: [u32; 4] = match o.ubs {
                        BS_BC => [st.vf[ft][o.ubc as usize & 3]; 4],
                        BS_Q => [q_now; 4],
                        BS_I => [st.i; 4],
                        _ => st.vf[ft],
                    };
                    macro_rules! lanes {
                        (|$x:ident, $y:ident, $c:ident| $e:expr) => {
                            for $c in 0..4 {
                                if has(d, $c) {
                                    let ($x, $y) = (a[$c], b[$c]);
                                    uout[$c] = $e;
                                }
                            }
                        };
                    }
                    match o.uop {
                        // four lanes at once (the dest's are kept: the others are never read)
                        U_ADD if !NEAR => uout = fh::add4(a, b),
                        U_SUB if !NEAR => uout = fh::sub4(a, b),
                        U_MUL if !NEAR => uout = fh::mul4(a, b),
                        U_MADD if !NEAR => uout = fh::madd4(acc, a, b),
                        U_MSUB if !NEAR => uout = fh::msub4(acc, a, b),
                        U_ADD => lanes!(|x, y, c| fadd::<NEAR>(x, y)),
                        U_SUB => lanes!(|x, y, c| fsub::<NEAR>(x, y)),
                        U_MUL => lanes!(|x, y, c| fmul::<NEAR>(x, y)),
                        U_MADD => lanes!(|x, y, c| fadd::<NEAR>(acc[c], fmul::<NEAR>(x, y))),
                        U_MSUB => lanes!(|x, y, c| fsub::<NEAR>(acc[c], fmul::<NEAR>(x, y))),
                        U_MAX => lanes!(|x, y, c| fl::max(x, y)),
                        _ => lanes!(|x, y, c| fl::min(x, y)), // MINI (any other op is BAD_UPPER, or has no lanes)
                    }
                }
                if o.umac {
                    let mut mm = 0u32;
                    for (c, &v) in uout.iter().enumerate() {
                        if has(d, c) {
                            let bit = 3 - c;
                            mm |= ((v & 0x7FFF_FFFF == 0) as u32) << bit;
                            mm |= (v >> 31) << (bit + 4);
                        }
                    }
                    st.mac = mm;
                    uflag = 1;
                    uflagv = mm;
                }
                if o.uacc {
                    uw_acc = true;
                } else {
                    uw_reg = o.ufd as i32;
                }
            }
        }
    }

    // ---- lower ----
    if o.bad == BAD_LOWER {
        return Err(VuError::Lower {
            pc: pc as u32,
            name: LOWER_NAMES[o.lname as usize],
        });
    }
    let mut br = Branch {
        target: -1,
        ..Default::default()
    };
    let (mut lvf, mut ld, mut viw) = (-1i32, 0u32, -1i32);
    let mut lvals = [0u32; 4];
    let mut viv = 0u32;
    if o.lname != 0 {
        let w = o.low;
        let (t, sr) = (o.lt as usize & 31, o.ls as usize & 31);
        let (it, is_, id_) = (t & 15, sr & 15, (o.ldd & 15) as i32);
        let d = o.ldest as u32;
        let (fsf, ftf) = (o.lfsf as usize & 3, o.lftf as usize & 3);
        let imm11 = o.imm11;
        let vi = &st.vi;
        let qa = |base: i32| ((base & (MEMQ as i32 - 1)) * 4) as usize;
        let first = o.lfirst as usize & 3;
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
        let m4 = |m: &[u32; MEMQ * 4], a: usize| [m[a], m[a + 1], m[a + 2], m[a + 3]];
        match o.lname {
            L_LQ => lvf!(t, m4(mem, qa(sx16(vi[is_]) + imm11))),
            L_SQ => memw(mem, qa(sx16(vi[it]) + imm11), d, &st.vf[sr]),
            L_LQI => {
                lvf!(t, m4(mem, qa(vi[is_] as i32)));
                viw!(is_, vi[is_].wrapping_add(1));
            }
            L_LQD => {
                let n = vi[is_].wrapping_sub(1) & 0xFFFF;
                lvf!(t, m4(mem, qa(n as i32)));
                viw!(is_, n);
            }
            L_SQI => {
                memw(mem, qa(vi[it] as i32), d, &st.vf[sr]);
                viw!(it, vi[it].wrapping_add(1));
            }
            L_SQD => {
                let n = vi[it].wrapping_sub(1) & 0xFFFF;
                memw(mem, qa(n as i32), d, &st.vf[sr]);
                viw!(it, n);
            }
            L_ILW => viw!(it, mem[qa(sx16(vi[is_]) + imm11) + first] & 0xFFFF),
            L_ILWR => viw!(it, mem[qa(vi[is_] as i32) + first] & 0xFFFF),
            L_ISW | L_ISWR => {
                let a = if o.lname == L_ISW {
                    qa(sx16(vi[is_]) + imm11)
                } else {
                    qa(vi[is_] as i32)
                };
                memw(mem, a, d, &[vi[it] & 0xFFFF; 4]);
            }
            L_IADDIU | L_ISUBIU => {
                let imm = ((w >> 10) & 0x7800) | (w & 0x7FF);
                viw!(
                    it,
                    if o.lname == L_IADDIU {
                        vi[is_].wrapping_add(imm)
                    } else {
                        vi[is_].wrapping_sub(imm)
                    }
                );
            }
            L_IADDI => viw!(it, vi[is_].wrapping_add(sext(o.ldd as u32, 5) as u32)),
            L_IADD => viw!(id_, vi[is_].wrapping_add(vi[it])),
            L_ISUB => viw!(id_, vi[is_].wrapping_sub(vi[it])),
            L_IAND => viw!(id_, vi[is_] & vi[it]),
            L_IOR => viw!(id_, vi[is_] | vi[it]),
            L_MOVE => lvf!(t, st.vf[sr]),
            L_MR32 => {
                let s = st.vf[sr];
                lvf!(t, [s[1], s[2], s[3], s[0]]);
            }
            L_MFIR => lvf!(t, [sx16(vi[is_]) as u32; 4]),
            L_MTIR => viw!(it, st.vf[sr][fsf] & 0xFFFF),
            L_MFP => lvf!(t, [p_now; 4]),
            L_XTOP => viw!(it, st.top),
            L_XITOP => viw!(it, st.itop),
            L_XGKICK => kick(mem, vi[is_] & (MEMQ as u32 - 1), kicks),
            L_DIV => r.q_next = fdiv::<NEAR>(st.vf[sr][fsf], st.vf[t][ftf]),
            L_RSQRT => r.q_next = fdiv::<NEAR>(st.vf[sr][fsf], fsqrt::<NEAR>(st.vf[t][ftf])),
            L_SQRT => r.q_next = fsqrt::<NEAR>(st.vf[t][ftf]),
            L_WAITQ | L_WAITP => {}
            L_ELENG | L_ERLENG => {
                let v = st.vf[sr];
                let (s0, s1, s2) = (fmul::<NEAR>(v[0], v[0]), fmul::<NEAR>(v[1], v[1]), fmul::<NEAR>(v[2], v[2]));
                let tot = fadd::<NEAR>(fadd::<NEAR>(s1, s0), s2);
                r.p_next = if o.lname == L_ELENG {
                    fsqrt::<NEAR>(tot)
                } else {
                    fdiv::<NEAR>(0x3F80_0000, fsqrt::<NEAR>(tot))
                };
            }
            L_FMAND | L_FMOR | L_FMEQ => {
                let mm = r.flag_get(true);
                viw!(
                    it,
                    match o.lname {
                        L_FMAND => mm & vi[is_],
                        L_FMOR => mm | vi[is_],
                        _ => (mm == (vi[is_] & 0xFFFF)) as u32,
                    }
                );
            }
            L_FCGET | L_FCAND | L_FCEQ | L_FCOR => {
                let cl = r.flag_get(false);
                let imm = w & 0xFF_FFFF;
                match o.lname {
                    L_FCGET => viw!(it, cl & 0xFFF),
                    L_FCAND => viw!(1, (cl & imm) != 0),
                    L_FCEQ => viw!(1, cl == imm),
                    _ => viw!(1, ((cl | imm) & 0xFF_FFFF) == 0xFF_FFFF),
                }
            }
            L_B | L_BAL => {
                br.isbranch = 1;
                br.target = pc + 1 + imm11;
                br.name = o.lname;
                if o.lname == L_BAL {
                    viw!(it, pc + 2);
                }
            }
            L_JR | L_JALR => {
                br.isbranch = 2;
                br.target = vi[is_] as i32;
                br.name = o.lname;
                if o.lname == L_JALR {
                    viw!(it, pc + 2);
                }
            }
            _ => {
                // IBEQ IBNE IBLTZ IBGTZ IBLEZ IBGEZ (every other name is BAD_LOWER)
                br.isbranch = 1;
                br.name = o.lname;
                br.it = it;
                br.is_ = is_;
                br.tgt = pc + 1 + imm11;
                if o.lkind == LK_IB2 {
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
                br.target = if cond_eval(&br, vi) { br.tgt } else { -1 };
            }
        }
    }

    // ---- writes: VI, the lower VF (unless the upper writes the same register), the upper ----
    let lat = model.vf_latency;
    let (mut written, mut before) = (0u32, 0u16);
    if viw > 0 {
        let k = viw as usize & 15;
        before = st.vi[k] as u16;
        st.vi[k] = viv & 0xFFFF;
        written = k as u32;
        r.ready[RDY_VI + k] = r.t + o.vilat;
    }
    if lvf > 0 && !(uw_reg == lvf && !uw_acc) {
        let k = lvf as usize & 31;
        for (c, &v) in lvals.iter().enumerate() {
            if has(ld, c) {
                st.vf[k][c] = v;
                r.ready[k * 4 + c] = r.t + lat;
            }
        }
    }
    if uw_acc {
        for (c, &v) in uout.iter().enumerate() {
            if has(ud, c) {
                st.acc[c] = v;
            }
        }
    } else if uw_reg > 0 {
        let k = uw_reg as usize & 31;
        for (c, &v) in uout.iter().enumerate() {
            if has(ud, c) {
                st.vf[k][c] = v;
                r.ready[k * 4 + c] = r.t + lat;
            }
        }
    }
    if uflag != 0 {
        let vis = r.cycle + model.flag_delay;
        if uflag == 1 {
            let n = r.nmac;
            r.mac[n & (NFLAG - 1)] = FlagInst { vis, v: uflagv };
            r.nmac += 1;
        } else {
            let n = r.nclip;
            r.clip[n & (NFLAG - 1)] = FlagInst { vis, v: uflagv };
            r.nclip += 1;
        }
    }
    if o.qlat != 0 {
        r.qp = o.qlat;
    }
    if newp {
        r.pp = o.efu;
    }
    r.was_branch = br.isbranch != 0;
    if br.isbranch != 0 {
        br.target = r.branch_vi_delay(&br, stall, br.isbranch == 2, &st.vi);
    }
    r.push_hist(ViHist::new(written, before, stall, o.rflags));
    r.cycle += 1;
    Ok(if br.isbranch != 0 { br.target } else { -1 })
}

/// `a` where the lanes are set, else `b`.
#[inline(always)]
fn sel4(lanes: &[u32; 4], a: [u32; 4], b: [u32; 4]) -> [u32; 4] {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: SSE2 (x86-64's baseline) on 16 plain bytes
    unsafe {
        use std::arch::x86_64::*;
        let t = |v: [u32; 4]| std::mem::transmute::<[u32; 4], __m128i>(v);
        let l = t(*lanes);
        std::mem::transmute::<__m128i, [u32; 4]>(_mm_or_si128(_mm_and_si128(l, t(a)), _mm_andnot_si128(l, t(b))))
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let l = lanes;
        [
            (a[0] & l[0]) | (b[0] & !l[0]),
            (a[1] & l[1]) | (b[1] & !l[1]),
            (a[2] & l[2]) | (b[2] & !l[2]),
            (a[3] & l[3]) | (b[3] & !l[3]),
        ]
    }
}

/// MAC from four results, the dest's lanes: zero (bits 3..0, x first) and sign (bits 7..4).
#[inline(always)]
fn mac_of(v: &[u32; 4], d: u32) -> u32 {
    fl::mac4(*v) & (d | d << 4)
}

/// Q became visible (`st.q = q_next`) in a pair's ticks.
const EV_Q: u8 = 1;
/// P became visible (`st.p = p_next`): in a tick, or an EFU op's issue over a pending P.
const EV_P: u8 = 2;
/// The pair's VI history entry is kept: a conditional branch later in its block may read it.
const EV_HIST: u8 = 4;

/// A pair's timing before it executes (the generic step's ticks and stall): the stall, and which
/// of Q and P became visible (the caller sets them: nothing here reads them).
#[inline(always)]
fn pre(o: &Op, r: &mut Timing) -> (i32, u8) {
    let mut ev = r.tick(1);
    let mut stall = 0;
    for &k in o.reads.iter().take(o.nreads as usize) {
        stall = stall.max(r.ready[k as usize] - r.t);
    }
    let newp = o.efu != 0;
    if o.qp_rules {
        if (o.qlat != 0 || o.waitq) && r.qp > stall {
            stall = r.qp;
        }
        if newp && r.pp != 0 && r.pp - 1 > stall {
            stall = r.pp - 1;
        }
        if o.waitp && r.pp > stall {
            stall = r.pp;
        }
    }
    if stall > 0 {
        ev |= r.tick(stall);
        r.cycle += stall;
    }
    if newp && r.pp != 0 {
        ev |= EV_P;
    }
    (stall, ev)
}

/// A pair's timing after it executes: the ready times of what it wrote, the Q/P latencies it
/// started, the cycle. All of it from the decode (`wvi`, `wlvf`, `uwhere`...): what a pair writes
/// does not depend on the data.
#[inline(always)]
fn post(o: &Op, r: &mut Timing, lat: i32) {
    if o.wvi != 0 {
        r.ready[RDY_VI + (o.wvi as usize & 15)] = r.t + o.vilat;
    }
    let rt = r.t + lat;
    if o.wlvf_mask != 0 {
        let k = o.wlvf as usize & 31;
        for c in 0..4 {
            if has(o.wlvf_mask as u32, c) {
                r.ready[k * 4 + c] = rt;
            }
        }
    }
    if o.uwhere == UW_VF {
        let k = o.ureg as usize & 31;
        for c in 0..4 {
            if has(o.ud as u32, c) {
                r.ready[k * 4 + c] = rt;
            }
        }
    }
    if o.qlat != 0 {
        r.qp = o.qlat;
    }
    if o.efu != 0 {
        r.pp = o.efu;
    }
    r.cycle += 1;
}

/// One pair, as [`step`] runs it, for every pair the decode did not mark `slow` (an error, the
/// odd upper op): [`pre`], the visibility it found, [`exec`], [`post`].
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn step_fast<const NEAR: bool>(
    o: &Op,
    st: &mut VuState,
    mem: &mut [u32; MEMQ * 4],
    r: &mut Timing,
    model: &Model,
    pc: i32,
    kicks: &mut Vec<GifPacket>,
) -> i32 {
    let (stall, ev) = pre(o, r);
    if ev & EV_Q != 0 {
        st.q = r.q_next;
    }
    if ev & EV_P != 0 {
        st.p = r.p_next;
    }
    let (target, h) = exec::<NEAR>(o, st, mem, r, model, pc, kicks, stall);
    r.was_branch = o.branch;
    r.push_hist(h);
    post(o, r, model.vf_latency);
    target
}

/// A pair's work but its timing (the generic step's order of state changes, with what the
/// decode settled -- handlers, where results go, which writes happen -- taken from `o`): the
/// registers, memory, packets, the flags it pushes (at `r.cycle`, the cycle after its stall) and
/// its VI history entry (with its `stall`). Results are written as the lower op makes them: the
/// VI write, the lower VF write (unless the upper op names the same register: `lvf_ok`), then the
/// upper's -- the lower op reads only VFs and VIs at issue, and no later part of the pair reads
/// what it wrote (a conditional branch writes no VI). A branch target, or -1.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn exec<const NEAR: bool>(
    o: &Op,
    st: &mut VuState,
    mem: &mut [u32; MEMQ * 4],
    r: &mut Timing,
    model: &Model,
    pc: i32,
    kicks: &mut Vec<GifPacket>,
    stall: i32,
) -> (i32, ViHist) {
    if o.ibit {
        st.i = o.low;
    }

    // ---- upper: computed, written after the lower op ----
    let d = o.ud as u32;
    let mut uout = [0u32; 4];
    let mut uflag = 0u8;
    if o.uh != UH_NOP {
        let (ft, fs) = (o.uft as usize & 31, o.ufs as usize & 31);
        let a = st.vf[fs];
        let b = || -> [u32; 4] {
            match o.ubs {
                BS_BC => [st.vf[ft][o.ubc as usize & 3]; 4],
                BS_Q => [st.q; 4],
                BS_I => [st.i; 4],
                _ => st.vf[ft],
            }
        };
        macro_rules! lanes {
            ($b:expr, |$x:ident, $y:ident, $c:ident| $e:expr) => {{
                let bb = $b;
                for $c in 0..4 {
                    if has(d, $c) {
                        let ($x, $y) = (a[$c], bb[$c]);
                        uout[$c] = $e;
                    }
                }
            }};
        }
        let acc = st.acc;
        match o.uh {
            UH_ADD if !NEAR => uout = fh::add4(a, b()),
            UH_SUB if !NEAR => uout = fh::sub4(a, b()),
            UH_MUL if !NEAR => uout = fh::mul4(a, b()),
            UH_MADD if !NEAR => uout = fh::madd4(acc, a, b()),
            UH_MSUB if !NEAR => uout = fh::msub4(acc, a, b()),
            UH_ADD => lanes!(b(), |x, y, c| fadd::<NEAR>(x, y)),
            UH_SUB => lanes!(b(), |x, y, c| fsub::<NEAR>(x, y)),
            UH_MUL => lanes!(b(), |x, y, c| fmul::<NEAR>(x, y)),
            UH_MADD => lanes!(b(), |x, y, c| fadd::<NEAR>(acc[c], fmul::<NEAR>(x, y))),
            UH_MSUB => lanes!(b(), |x, y, c| fsub::<NEAR>(acc[c], fmul::<NEAR>(x, y))),
            UH_MAX => lanes!(b(), |x, y, c| fl::max(x, y)),
            UH_MINI => lanes!(b(), |x, y, c| fl::min(x, y)),
            UH_CVT => {
                for c in 0..4 {
                    if has(d, c) {
                        uout[c] = match o.uop {
                            U_ABS => a[c] & 0x7FFF_FFFF,
                            U_FTOI => fftoi::<NEAR>(a[c], o.uparam as u32),
                            _ => fl::itof(a[c], o.uparam as u32),
                        };
                    }
                }
            }
            UH_CLIP => {
                let w = fl::cmp_value(st.vf[ft][3] & 0x7FFF_FFFF);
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
                st.clip = ((st.clip << 6) | bits) & 0xFF_FFFF;
                uflag = 2;
            }
            _ => {
                // UH_OUTER: OPMULA, OPMSUB
                const IDX: [[usize; 2]; 3] = [[1, 2], [2, 0], [0, 1]];
                let bb = st.vf[ft];
                for c in 0..3 {
                    if has(d, c) {
                        let p = fmul::<NEAR>(a[IDX[c][0]], bb[IDX[c][1]]);
                        uout[c] = if o.uop == U_OPMULA { p } else { fsub::<NEAR>(acc[c], p) };
                    }
                }
            }
        }
        if o.umac && o.uh != UH_CVT && o.uh != UH_CLIP {
            st.mac = mac_of(&uout, d);
            uflag = 1;
        }
    }

    // ---- lower: computed and written ----
    let mut target = -1i32;
    let mut isbranch = 0u8;
    let (mut written, mut before) = (0u32, 0u16);
    if o.lname != 0 {
        // the fields, read where an arm uses them (not all ahead of the dispatch)
        macro_rules! t {
            () => {
                (o.lt as usize & 31)
            };
        }
        macro_rules! sr {
            () => {
                (o.ls as usize & 31)
            };
        }
        macro_rules! it {
            () => {
                (o.lt as usize & 15)
            };
        }
        macro_rules! is_ {
            () => {
                (o.ls as usize & 15)
            };
        }
        macro_rules! id_ {
            () => {
                (o.ldd as usize & 15)
            };
        }
        macro_rules! vi {
            ($r:expr) => {
                st.vi[$r]
            };
        }
        let ld = o.ldest as u32;
        let w = o.low;
        let imm11 = o.imm11;
        let qa = |base: i32| ((base & (MEMQ as i32 - 1)) * 4) as usize;
        macro_rules! viw {
            ($r:expr, $v:expr) => {{
                let v = $v as u32;
                let k = $r as usize & 15;
                if k != 0 {
                    before = st.vi[k] as u16;
                    st.vi[k] = v & 0xFFFF;
                    written = k as u32;
                }
            }};
        }
        macro_rules! lvf {
            ($src:expr) => {{
                let v = $src;
                if o.lvf_ok {
                    let t = t!();
                    st.vf[t] = sel4(&LANES[ld as usize & 15], v, st.vf[t]);
                }
            }};
        }
        let m4 = |m: &[u32; MEMQ * 4], a: usize| [m[a], m[a + 1], m[a + 2], m[a + 3]];
        match o.lname {
            L_LQ => lvf!(m4(mem, qa(sx16(vi!(is_!())) + imm11))),
            L_SQ => memw(mem, qa(sx16(vi!(it!())) + imm11), ld, &st.vf[sr!()]),
            L_LQI => {
                lvf!(m4(mem, qa(vi!(is_!()) as i32)));
                viw!(is_!(), vi!(is_!()).wrapping_add(1));
            }
            L_LQD => {
                let n = vi!(is_!()).wrapping_sub(1) & 0xFFFF;
                lvf!(m4(mem, qa(n as i32)));
                viw!(is_!(), n);
            }
            L_SQI => {
                memw(mem, qa(vi!(it!()) as i32), ld, &st.vf[sr!()]);
                viw!(it!(), vi!(it!()).wrapping_add(1));
            }
            L_SQD => {
                let n = vi!(it!()).wrapping_sub(1) & 0xFFFF;
                memw(mem, qa(n as i32), ld, &st.vf[sr!()]);
                viw!(it!(), n);
            }
            L_ILW => viw!(it!(), mem[qa(sx16(vi!(is_!())) + imm11) + (o.lfirst as usize & 3)] & 0xFFFF),
            L_ILWR => viw!(it!(), mem[qa(vi!(is_!()) as i32) + (o.lfirst as usize & 3)] & 0xFFFF),
            L_ISW => memw(mem, qa(sx16(vi!(is_!())) + imm11), ld, &[vi!(it!()) & 0xFFFF; 4]),
            L_ISWR => memw(mem, qa(vi!(is_!()) as i32), ld, &[vi!(it!()) & 0xFFFF; 4]),
            L_IADDIU => viw!(it!(), vi!(is_!()).wrapping_add(((w >> 10) & 0x7800) | (w & 0x7FF))),
            L_ISUBIU => viw!(it!(), vi!(is_!()).wrapping_sub(((w >> 10) & 0x7800) | (w & 0x7FF))),
            L_IADDI => viw!(it!(), vi!(is_!()).wrapping_add(sext(o.ldd as u32, 5) as u32)),
            L_IADD => viw!(id_!(), vi!(is_!()).wrapping_add(vi!(it!()))),
            L_ISUB => viw!(id_!(), vi!(is_!()).wrapping_sub(vi!(it!()))),
            L_IAND => viw!(id_!(), vi!(is_!()) & vi!(it!())),
            L_IOR => viw!(id_!(), vi!(is_!()) | vi!(it!())),
            L_MOVE => lvf!(st.vf[sr!()]),
            L_MR32 => {
                let s = st.vf[sr!()];
                lvf!([s[1], s[2], s[3], s[0]]);
            }
            L_MFIR => lvf!([sx16(vi!(is_!())) as u32; 4]),
            L_MTIR => viw!(it!(), st.vf[sr!()][o.lfsf as usize & 3] & 0xFFFF),
            L_MFP => lvf!([st.p; 4]),
            L_XTOP => viw!(it!(), st.top),
            L_XITOP => viw!(it!(), st.itop),
            L_XGKICK => kick(mem, vi!(is_!()) & (MEMQ as u32 - 1), kicks),
            L_DIV => r.q_next = fdiv::<NEAR>(st.vf[sr!()][o.lfsf as usize & 3], st.vf[t!()][o.lftf as usize & 3]),
            L_RSQRT => r.q_next = fdiv::<NEAR>(st.vf[sr!()][o.lfsf as usize & 3], fsqrt::<NEAR>(st.vf[t!()][o.lftf as usize & 3])),
            L_SQRT => r.q_next = fsqrt::<NEAR>(st.vf[t!()][o.lftf as usize & 3]),
            L_WAITQ | L_WAITP => {}
            L_ELENG | L_ERLENG => {
                let v = st.vf[sr!()];
                let (s0, s1, s2) = (fmul::<NEAR>(v[0], v[0]), fmul::<NEAR>(v[1], v[1]), fmul::<NEAR>(v[2], v[2]));
                let tot = fadd::<NEAR>(fadd::<NEAR>(s1, s0), s2);
                r.p_next = if o.lname == L_ELENG {
                    fsqrt::<NEAR>(tot)
                } else {
                    fdiv::<NEAR>(0x3F80_0000, fsqrt::<NEAR>(tot))
                };
            }
            L_FMAND => viw!(it!(), r.flag_get(true) & vi!(is_!())),
            L_FMOR => viw!(it!(), r.flag_get(true) | vi!(is_!())),
            L_FMEQ => viw!(it!(), r.flag_get(true) == (vi!(is_!()) & 0xFFFF)),
            L_FCGET => viw!(it!(), r.flag_get(false) & 0xFFF),
            L_FCAND => viw!(1, (r.flag_get(false) & w & 0xFF_FFFF) != 0),
            L_FCEQ => viw!(1, r.flag_get(false) == w & 0xFF_FFFF),
            L_FCOR => viw!(1, ((r.flag_get(false) | w) & 0xFF_FFFF) == 0xFF_FFFF),
            L_B => {
                isbranch = 1;
                target = pc + 1 + imm11;
            }
            L_BAL => {
                isbranch = 1;
                target = pc + 1 + imm11;
                viw!(it!(), pc + 2);
            }
            L_JR => {
                isbranch = 2;
                target = vi!(is_!()) as i32;
            }
            L_JALR => {
                isbranch = 2;
                target = vi!(is_!()) as i32;
                viw!(it!(), pc + 2);
            }
            _ => {
                // IBEQ IBNE IBLTZ IBGTZ IBLEZ IBGEZ (every other name is slow)
                let mut br = Branch {
                    target: -1,
                    name: o.lname,
                    it: it!(),
                    is_: is_!(),
                    tgt: pc + 1 + imm11,
                    isbranch: 1,
                    ..Default::default()
                };
                if o.lkind == LK_IB2 {
                    if it!() != 0 {
                        br.regs[br.nregs] = it!();
                        br.nregs += 1;
                    }
                    if is_!() != 0 {
                        br.regs[br.nregs] = is_!();
                        br.nregs += 1;
                    }
                } else if is_!() != 0 {
                    br.regs[br.nregs] = is_!();
                    br.nregs += 1;
                }
                br.target = if cond_eval(&br, &st.vi) { br.tgt } else { -1 };
                isbranch = 1;
                target = r.branch_vi_delay(&br, stall, false, &st.vi);
            }
        }
    }

    // ---- the upper's writes ----
    if o.uwhere != UW_NONE {
        let l = &LANES[d as usize & 15];
        if o.uwhere == UW_ACC {
            st.acc = sel4(l, uout, st.acc);
        } else {
            let k = o.ureg as usize & 31;
            st.vf[k] = sel4(l, uout, st.vf[k]);
        }
    }
    if uflag != 0 {
        let vis = r.cycle + model.flag_delay;
        if uflag == 1 {
            let n = r.nmac;
            r.mac[n & (NFLAG - 1)] = FlagInst { vis, v: st.mac };
            r.nmac += 1;
        } else {
            let n = r.nclip;
            r.clip[n & (NFLAG - 1)] = FlagInst { vis, v: st.clip };
            r.nclip += 1;
        }
    }
    let _ = isbranch;
    (target, ViHist::new(written, before, stall, o.rflags))
}

/// A planned block's pairs, each doing only its work: the plan's visibility events and cycles in
/// place of the timing. `COV`: count each pair in `coverage`. The branch target, or -1.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn run_block<const NEAR: bool, const COV: bool>(
    pairs: &[PairPlan],
    start: usize,
    dec: &[Op; MICROP],
    st: &mut VuState,
    mem: &mut [u32; MEMQ * 4],
    r: &mut Timing,
    model: &Model,
    kicks: &mut Vec<GifPacket>,
    coverage: &mut [u64],
) -> i32 {
    let c0 = r.cycle;
    let mut target = -1;
    for (k, pp) in pairs.iter().enumerate() {
        let q = (start + k) & (MICROP - 1);
        if pp.ev & (EV_Q | EV_P) != 0 {
            if pp.ev & EV_Q != 0 {
                st.q = r.q_next;
            }
            if pp.ev & EV_P != 0 {
                st.p = r.p_next;
            }
        }
        r.cycle = c0 + pp.cyc;
        if COV {
            coverage[q] += 1;
        }
        let (t, h) = exec::<NEAR>(&dec[q], st, mem, r, model, q as i32, kicks, pp.stall);
        if pp.ev & EV_HIST != 0 {
            r.push_hist(h);
        }
        if t >= 0 {
            target = t;
        }
    }
    target
}

/// A planned block's work as a list of small operations (Mop), each one thing with its fields
/// resolved: the visibility events, the common lower and upper ops on their own (a pair's NOP
/// halves gone; its lower op first when it writes no VF the upper op reads), the VI history
/// entries a branch reads, and every other pair whole ([`exec`]). Compiled to threaded code by [`tc`], held to
/// [`run_block`] (the same plan pair by pair) by the replay and the fuzz.
#[derive(Clone, Copy, Default)]
struct Mop {
    kind: u8,
    a: u8,
    b: u8,
    c: u8,
    d: u8,
    e: u8,
    f: u8,
    g: u8,
    /// An immediate (lower ops), or the pc (`M_PAIR`).
    imm: i32,
    /// The pair's cycle after its stall, from the block's start (flag pushes and reads).
    cyc: i32,
    /// The pair's stall (`M_PAIR`, `M_HIST`).
    stall: i32,
}

// whole pair: imm pc, a: keep its VI history entry
const M_PAIR: u8 = 0;
const M_EVQ: u8 = 1;
const M_EVP: u8 = 2;
// a VI history entry: a the VI written (0 none), b whether the pair reads flags
const M_HIST: u8 = 3;
// upper: a fs, b ft, c operand source (BS_*), d broadcast lane, e dest, f where (UW_*), g reg
const M_UADD: u8 = 10;
const M_USUB: u8 = 11;
const M_UMUL: u8 = 12;
const M_UMADD: u8 = 13;
const M_UMSUB: u8 = 14;
const M_UMAX: u8 = 15;
const M_UMINI: u8 = 16;
// lower: fields as noted
const M_LQ: u8 = 20; // a is, b t, e dest, imm
const M_SQ: u8 = 21; // a it, b s, e dest, imm
const M_LQI: u8 = 22; // a is, b t, e dest, f the VF written
const M_SQI: u8 = 23; // a it, b s, e dest
const M_ILW: u8 = 24; // a is, b it, c first, imm
const M_ILWR: u8 = 25; // a is, b it, c first
const M_ISW: u8 = 26; // a is, b it, e dest, imm
const M_ISWR: u8 = 27; // a is, b it, e dest
const M_IADDIU: u8 = 28; // a is, b it, imm
const M_ISUBIU: u8 = 29; // a is, b it, imm
const M_IADDI: u8 = 30; // a is, b it, imm
const M_IADD: u8 = 31; // a is, b it, c id
const M_ISUB: u8 = 32;
const M_IAND: u8 = 33;
const M_IOR: u8 = 34;
const M_MOVE: u8 = 35; // a s, b t, e dest
const M_MR32: u8 = 36; // a s, b t, e dest
const M_MFIR: u8 = 37; // a is, b t, e dest
const M_MTIR: u8 = 38; // a s, b it, c fsf
const M_XGKICK: u8 = 39; // a is
const M_DIV: u8 = 40; // a s, b t, c fsf, d ftf
// I bit: imm the lower word (into I, before the upper op reads it)
const M_LOI: u8 = 41;
// upper CVT (ABS/FTOI/ITOF): a fs, b op, c param, e dest, f where, g reg
const M_UCVT: u8 = 42;
// a deferred upper op's result written (its lower op wrote a VF it reads): e dest, f where, g
// reg, cyc
const M_UWRITE: u8 = 43;
// the MAC flag read (at the pair's cycle): a is, b it
const M_FMAND: u8 = 44;
const M_FMOR: u8 = 45;
const M_FMEQ: u8 = 46;
// the clip flag read: a is, b it, imm the lower word
const M_FCGET: u8 = 47;
const M_FCAND: u8 = 48;
const M_FCEQ: u8 = 49;
const M_FCOR: u8 = 50;
// branches: imm the target (pc + 1 + imm11), cyc pc + 2 (the link), a is, b it
const M_B: u8 = 51;
const M_BAL: u8 = 52;
const M_JR: u8 = 53;
const M_JALR: u8 = 54;
// a conditional branch: a is, b it, c the name, d two VIs read (LK_IB2), imm target, stall;
// f and g the VI history entries (most recent first) whose older value each VI read takes
// (`branch_vi_delay`, settled when planned: the block's history is its own), 255 none
const M_IB: u8 = 55;
/// (lane vujit4) OPMULA / OPMSUB (`c`: the op): the cross product's lanes x, y, z of the dest, as `exec`'s outer arm.
const M_UOUTER: u8 = 56;

/// A lower Mop that writes a VI (its `viw!`).
fn writes_vi(kind: u8) -> bool {
    matches!(
        kind,
        M_LQI
            | M_SQI
            | M_ILW
            | M_ILWR
            | M_IADDIU
            | M_ISUBIU
            | M_IADDI
            | M_IADD
            | M_ISUB
            | M_IAND
            | M_IOR
            | M_MTIR
            | M_FMAND
            | M_FMOR
            | M_FMEQ
            | M_FCGET
            | M_FCAND
            | M_FCEQ
            | M_FCOR
    )
}

/// The pair at `pc` (decoded `o`, planned `pp`) as Mops, appended to `out`.
fn compile_pair(o: &Op, pp: &PairPlan, pc: usize, out: &mut Vec<Mop>) {
    // Q's and P's visibility first, whatever the pair becomes
    if pp.ev & EV_Q != 0 {
        out.push(Mop {
            kind: M_EVQ,
            ..Default::default()
        });
    }
    if pp.ev & EV_P != 0 {
        out.push(Mop {
            kind: M_EVP,
            ..Default::default()
        });
    }
    let whole = |out: &mut Vec<Mop>| {
        out.push(Mop {
            kind: M_PAIR,
            a: (pp.ev & EV_HIST != 0) as u8,
            imm: pc as i32,
            cyc: pp.cyc,
            stall: pp.stall,
            ..Default::default()
        })
    };
    // the upper op on its own: the arithmetic ones
    let um = match o.uh {
        UH_NOP => Some(None),
        UH_CVT => Some(Some(M_UCVT)),
        UH_ADD => Some(Some(M_UADD)),
        UH_SUB => Some(Some(M_USUB)),
        UH_MUL => Some(Some(M_UMUL)),
        UH_MADD => Some(Some(M_UMADD)),
        UH_MSUB => Some(Some(M_UMSUB)),
        UH_MAX => Some(Some(M_UMAX)),
        UH_MINI => Some(Some(M_UMINI)),
        UH_OUTER => Some(Some(M_UOUTER)),
        _ => None,
    };
    let (is_, it, id_) = (o.ls & 15, o.lt & 15, o.ldd & 15);
    let lo = |kind: u8, a: u8, b: u8, c: u8, imm: i32| Mop {
        kind,
        a,
        b,
        c,
        e: o.ldest,
        imm,
        cyc: pp.cyc,
        ..Default::default()
    };
    // the lower op on its own (Some(None): nothing to do), and the VF it writes (0: none)
    let lm: Option<(Option<Mop>, u8)> = match o.lname {
        0 => Some((None, 0)),
        L_LQ if o.lvf_ok => Some((Some(lo(M_LQ, is_, o.lt, 0, o.imm11)), o.lt)),
        L_LQ => Some((None, 0)),
        L_SQ => Some((Some(lo(M_SQ, it, o.ls, 0, o.imm11)), 0)),
        L_LQI => Some((
            Some(Mop {
                f: o.lvf_ok as u8,
                ..lo(M_LQI, is_, o.lt, 0, 0)
            }),
            if o.lvf_ok { o.lt } else { 0 },
        )),
        L_SQI => Some((Some(lo(M_SQI, it, o.ls, 0, 0)), 0)),
        L_ILW => Some((Some(lo(M_ILW, is_, it, o.lfirst, o.imm11)), 0)),
        L_ILWR => Some((Some(lo(M_ILWR, is_, it, o.lfirst, 0)), 0)),
        L_ISW => Some((Some(lo(M_ISW, is_, it, 0, o.imm11)), 0)),
        L_ISWR => Some((Some(lo(M_ISWR, is_, it, 0, 0)), 0)),
        L_IADDIU | L_ISUBIU => {
            let imm = (((o.low >> 10) & 0x7800) | (o.low & 0x7FF)) as i32;
            Some((Some(lo(if o.lname == L_IADDIU { M_IADDIU } else { M_ISUBIU }, is_, it, 0, imm)), 0))
        }
        L_IADDI => Some((Some(lo(M_IADDI, is_, it, 0, sext(o.ldd as u32, 5))), 0)),
        L_IADD => Some((Some(lo(M_IADD, is_, it, id_, 0)), 0)),
        L_ISUB => Some((Some(lo(M_ISUB, is_, it, id_, 0)), 0)),
        L_IAND => Some((Some(lo(M_IAND, is_, it, id_, 0)), 0)),
        L_IOR => Some((Some(lo(M_IOR, is_, it, id_, 0)), 0)),
        L_MOVE | L_MR32 | L_MFIR if !o.lvf_ok => Some((None, 0)),
        L_MOVE => Some((Some(lo(M_MOVE, o.ls, o.lt, 0, 0)), o.lt)),
        L_MR32 => Some((Some(lo(M_MR32, o.ls, o.lt, 0, 0)), o.lt)),
        L_MFIR => Some((Some(lo(M_MFIR, is_, o.lt, 0, 0)), o.lt)),
        L_MTIR => Some((Some(lo(M_MTIR, o.ls, it, o.lfsf, 0)), 0)),
        L_XGKICK => Some((Some(lo(M_XGKICK, is_, 0, 0, 0)), 0)),
        L_DIV => Some((
            Some(Mop {
                d: o.lftf,
                ..lo(M_DIV, o.ls, o.lt, o.lfsf, 0)
            }),
            0,
        )),
        L_FMAND => Some((Some(lo(M_FMAND, is_, it, 0, 0)), 0)),
        L_FMOR => Some((Some(lo(M_FMOR, is_, it, 0, 0)), 0)),
        L_FMEQ => Some((Some(lo(M_FMEQ, is_, it, 0, 0)), 0)),
        L_FCGET => Some((Some(lo(M_FCGET, is_, it, 0, o.low as i32)), 0)),
        L_FCAND => Some((Some(lo(M_FCAND, is_, it, 0, o.low as i32)), 0)),
        L_FCEQ => Some((Some(lo(M_FCEQ, is_, it, 0, o.low as i32)), 0)),
        L_FCOR => Some((Some(lo(M_FCOR, is_, it, 0, o.low as i32)), 0)),
        L_B | L_BAL | L_JR | L_JALR => {
            let kind = match o.lname {
                L_B => M_B,
                L_BAL => M_BAL,
                L_JR => M_JR,
                _ => M_JALR,
            };
            Some((
                Some(Mop {
                    cyc: pc as i32 + 2,
                    ..lo(kind, is_, it, 0, pc as i32 + 1 + o.imm11)
                }),
                0,
            ))
        }
        L_IBEQ | L_IBNE | L_IBLTZ | L_IBGTZ | L_IBLEZ | L_IBGEZ => Some((
            Some(Mop {
                d: (o.lkind == LK_IB2) as u8,
                e: 0, // the history, until the plan finds its slots
                f: 255,
                g: 255,
                stall: pp.stall,
                ..lo(M_IB, is_, it, o.lname, pc as i32 + 1 + o.imm11)
            }),
            0,
        )),
        // (lane vujit4) exec's arm does nothing: the wait is the plan's stall
        L_WAITQ | L_WAITP => Some((None, 0)),
        _ if o.ibit => Some((None, 0)),
        _ => None,
    };
    let (Some(um), Some((lm, lvf))) = (um, lm) else {
        return whole(out);
    };
    if o.ibit {
        // the immediate into I first (the upper op may read it); the lower word is no op
        out.push(Mop {
            kind: M_LOI,
            imm: o.low as i32,
            ..Default::default()
        });
    }
    // the lower op goes first, unless it writes a VF the upper op reads: then the upper op's
    // result is made first and written after the lower op's (`M_UWRITE`)
    let defer = um.is_some() && lvf != 0 && (lvf == o.ufs || lvf == o.uft);
    let upper = um.map(|kind| {
        if kind == M_UOUTER {
            Mop {
                kind,
                a: o.ufs,
                b: o.uft,
                c: o.uop,
                e: o.ud,
                f: o.uwhere,
                g: o.ureg,
                cyc: pp.cyc,
                imm: defer as i32,
                ..Default::default()
            }
        } else if kind == M_UCVT {
            Mop {
                kind,
                a: o.ufs,
                b: o.uop,
                c: o.uparam,
                e: o.ud,
                f: o.uwhere,
                g: o.ureg,
                cyc: pp.cyc,
                imm: defer as i32,
                ..Default::default()
            }
        } else {
            Mop {
                kind,
                a: o.ufs,
                b: o.uft,
                c: o.ubs,
                d: o.ubc,
                e: o.ud,
                f: o.uwhere,
                g: o.ureg,
                cyc: pp.cyc,
                imm: defer as i32,
                ..Default::default()
            }
        }
    });
    if defer {
        let u = upper.unwrap();
        out.push(u);
        if let Some(m) = lm {
            out.push(m);
        }
        out.push(Mop { kind: M_UWRITE, ..u });
    } else {
        if let Some(m) = lm {
            out.push(m);
        }
        if let Some(u) = upper {
            out.push(u);
        }
    }
    if pp.ev & EV_HIST != 0 {
        out.push(Mop {
            kind: M_HIST,
            a: o.wvi,
            b: o.rflags as u8,
            stall: pp.stall,
            ..Default::default()
        });
    }
}

/// The most ready times ahead a block's start may carry and still be planned.
const SIG_MAX: usize = 40;
/// The longest block planned (pairs, its delay slot among them).
const BLOCK_MAX: usize = 512;
/// The most plans per block start (one per timing it was entered with).
const VARIANTS_MAX: usize = 16;

/// The timing between pairs as the next pair sees it, relative to the pipeline clock: every ready
/// time still ahead (its slot, how far ahead) and Q's and P's latencies left. Two block starts
/// with the same `Sig` run their block with the same stalls (nothing the timing reads depends on
/// the data): [`Plan`].
#[derive(Clone, Copy)]
struct Sig {
    qp: u8,
    pp: u8,
    n: u8,
    e: [[u8; 2]; SIG_MAX],
}

impl PartialEq for Sig {
    fn eq(&self, o: &Sig) -> bool {
        // (lane vujit5) by hand: the slice compare was a memcmp call even for the empty Sig of every launch's start
        self.qp == o.qp && self.pp == o.pp && self.n == o.n && (0..self.n as usize).all(|k| self.e[k] == o.e[k])
    }
}

impl Sig {
    const NONE: Sig = Sig {
        qp: 0,
        pp: 0,
        n: 0,
        e: [[0; 2]; SIG_MAX],
    };

    /// The timing's ready times ahead and its Q/P latencies, taken out of `r` (the slots ahead
    /// set back to 0, so the array holds no time ahead of `r.t`), or None (and `r` untouched)
    /// when they do not fit.
    fn take(r: &mut Timing) -> Option<Sig> {
        if !(0..=255).contains(&r.qp) || !(0..=255).contains(&r.pp) {
            return None;
        }
        let mut s = Sig {
            qp: r.qp as u8,
            pp: r.pp as u8,
            ..Sig::NONE
        };
        for k in 0..RDY_VI + 16 {
            let ahead = r.ready[k] - r.t;
            if ahead > 0 {
                if s.n as usize == SIG_MAX || ahead > 255 {
                    return None;
                }
                s.e[s.n as usize] = [k as u8, ahead as u8];
                s.n += 1;
            }
        }
        for e in &s.e[..s.n as usize] {
            r.ready[e[0] as usize] = 0;
        }
        Some(s)
    }

    /// Back into `r`, whose ready array holds no time ahead of `r.t`.
    fn put(&self, r: &mut Timing) {
        for e in &self.e[..self.n as usize] {
            r.ready[e[0] as usize] = r.t + e[1] as i32;
        }
        r.qp = self.qp as i32;
        r.pp = self.pp as i32;
    }
}

/// A pair's timing in a plan: its stall, the cycle after it (from the block's start), and which
/// of Q and P became visible before it ran.
#[derive(Clone, Copy)]
struct PairPlan {
    stall: i32,
    cyc: i32,
    ev: u8,
}

/// A block -- the pairs from `start` to the delay slot of its first branch, or to the pair after
/// an E bit (the run's last) -- planned for one timing at its start (`sig`): each pair's stall and
/// visibility events, and the timing at its end. Blocks start where the VI history is empty
/// (after a delay slot, or at a launch's start), so a pair's stall and the history entries a
/// branch reads are the same each time the block runs from `sig`; the data never enters.
struct Plan {
    start: u16,
    len: u16,
    /// The run its words were last checked against the decode in (micro memory does not change
    /// during a run).
    checked: u32,
    off: u32,
    /// Its Mops: `mops[moff..moff + mlen]` in [`Plans`].
    moff: u32,
    mlen: u32,
    sig: Sig,
    exit: Sig,
    dt: i32,
    dcycle: i32,
    /// The run ends at the block's last pair.
    ends: bool,
    /// The plans run next, by start pc (plan index + 1; 0: none): their `sig` is this `exit`.
    succ: [(u16, u32); 2],
    /// (lane vujit5) its registers read and written, for a tracked run
    sum: track::RegSum,
}

/// The plans, kept across launches: dropped when the code changes (`load_micro`,
/// `code_changed`, a pair's words found changed) or the model's VF latency does.
struct Plans {
    /// Runs begun (plans' `checked`).
    run: u32,
    lat: i32,
    fault: bool,
    plans: Vec<Plan>,
    pool: Vec<PairPlan>,
    mops: Vec<Mop>,
    /// The Mops compiled ([`tc`]), index for index.
    tis: Vec<tc::Ti>,
    by_pc: Vec<Vec<u32>>,
    /// Dropped, to be cleared at the next run (`load_micro` comes a word at a time).
    stale: bool,
    /// (lane vujit4) [`Vu1::set_micro_trusted`]: `run` moves only when the plans are cleared.
    trusted: bool,
    /// Block starts that cannot be planned (a slow pair, a branch in a delay slot, an E bit on a
    /// branch, its delay slot or before a branch, a block past BLOCK_MAX): run by steps.
    unplannable: Vec<bool>,
    /// (lane vujit5) by start pc, the plan (index + 1; 0: none yet) entered with the empty Sig
    entry: Vec<u32>,
}

impl Plans {
    fn new() -> Self {
        Plans {
            run: 0,
            lat: 4,
            fault: false,
            plans: Vec::new(),
            pool: Vec::new(),
            mops: Vec::new(),
            tis: Vec::new(),
            by_pc: vec![Vec::new(); MICROP],
            stale: false,
            trusted: false,
            unplannable: vec![false; MICROP],
            entry: vec![0; MICROP],
        }
    }

    /// Ready for a run with VF latency `lat` (and the planted fault or not): cleared if dropped or
    /// planned for another.
    fn ready_for(&mut self, lat: i32, fault: bool) {
        // (trusted: a plan checked once stays checked until the plans are cleared, which moves `run`)
        if !self.trusted || self.run == 0 {
            self.run = self.run.wrapping_add(1).max(1);
        }
        if self.stale || self.lat != lat || self.fault != fault {
            self.run = self.run.wrapping_add(1).max(1);
            self.clear();
            self.stale = false;
            self.lat = lat;
            self.fault = fault;
        }
    }

    fn clear(&mut self) {
        if !self.plans.is_empty() {
            self.plans.clear();
            self.pool.clear();
            self.mops.clear();
            self.tis.clear();
            for v in &mut self.by_pc {
                v.clear();
            }
            self.entry.fill(0);
        }
        self.unplannable.iter_mut().for_each(|u| *u = false);
    }

    /// The plan for a block start entered with `sig`: found, or made (None: not plannable).
    fn get(&mut self, start: usize, sig: &Sig, dec: &mut [Op; MICROP], micro: &[u32; MICROP * 2]) -> Option<u32> {
        for &id in &self.by_pc[start] {
            if self.plans[id as usize].sig == *sig {
                return Some(id);
            }
        }
        if self.unplannable[start] || self.by_pc[start].len() >= VARIANTS_MAX {
            return None;
        }
        let id = self.make(start, sig, dec, micro);
        if id.is_none() {
            self.unplannable[start] = true;
        }
        id
    }

    fn make(&mut self, start: usize, sig: &Sig, dec: &mut [Op; MICROP], micro: &[u32; MICROP * 2]) -> Option<u32> {
        let decoded = |dec: &mut [Op; MICROP], p: usize| -> Op {
            let (low, up) = (micro[p * 2], micro[p * 2 + 1]);
            let o = &mut dec[p];
            if !o.valid || o.low != low || o.up != up {
                *o = Op::build(low, up);
            }
            *o
        };
        // the block
        let mut len = 0usize;
        let ends;
        let mut p = start;
        loop {
            let o = decoded(dec, p);
            let e = o.up >> 30 & 1 != 0;
            if o.slow || len + 2 > BLOCK_MAX {
                return None;
            }
            len += 1;
            if o.branch || e {
                if o.branch && e {
                    return None;
                }
                let d = decoded(dec, (p + 1) & (MICROP - 1));
                // the delay slot (or the pair after the E bit) is the block's last: not a branch,
                // and no E bit of its own in a delay slot (the run would end one pair later)
                if d.slow || d.branch || (o.branch && d.up >> 30 & 1 != 0) {
                    return None;
                }
                len += 1;
                ends = e;
                break;
            }
            p = (p + 1) & (MICROP - 1);
        }
        // its timing, from sig: the step's own pre and post
        let mut r = Timing {
            t: 1 << 20,
            ..Default::default()
        };
        sig.put(&mut r);
        let off = self.pool.len() as u32;
        for k in 0..len {
            let o = &dec[(start + k) & (MICROP - 1)];
            let (stall, ev) = pre(o, &mut r);
            self.pool.push(PairPlan { stall, cyc: r.cycle, ev });
            post(o, &mut r, self.lat);
        }
        // the VI history a conditional branch reads (`branch_vi_delay`): at most the four pairs
        // before it, and none when it reads no VI or stalled
        if len >= 2 {
            let kb = len - 2;
            let b = &dec[(start + kb) & (MICROP - 1)];
            let conditional = matches!(b.lname, L_IBEQ | L_IBNE | L_IBLTZ | L_IBGTZ | L_IBLEZ | L_IBGEZ);
            if !ends && conditional && self.pool[off as usize + kb].stall == 0 {
                for k in kb.saturating_sub(4)..kb {
                    self.pool[off as usize + k].ev |= EV_HIST;
                }
            }
        }
        let Some(mut exit) = Sig::take(&mut r) else {
            self.pool.truncate(off as usize);
            return None;
        };
        if self.fault && exit.n > 0 {
            // the planted fault: the ready time farthest ahead forgotten
            let far = (0..exit.n as usize).max_by_key(|&k| exit.e[k][1]).unwrap();
            exit.e.copy_within(far + 1..exit.n as usize, far);
            exit.n -= 1;
        }
        let moff = self.mops.len() as u32;
        // each pair's first Mop (and the end)
        let mut pm = Vec::with_capacity(len + 1);
        for k in 0..len {
            let q = (start + k) & (MICROP - 1);
            pm.push(self.mops.len());
            compile_pair(&dec[q], &self.pool[off as usize + k], q, &mut self.mops);
        }
        pm.push(self.mops.len());
        // a conditional branch's delayed VI reads (`branch_vi_delay`), from the block's own history:
        // the pairs before it flagged EV_HIST, most recent first, each with its VI written,
        // whether it read flags and its stall -- all the plan's
        if len >= 2 {
            let kb = len - 2;
            let st = self.pool[off as usize + kb].stall;
            if let Some(m) = self.mops[moff as usize..].iter_mut().find(|m| m.kind == M_IB)
                && st == 0
            {
                let (it, is_) = (m.b as usize & 15, m.a as usize & 15);
                let (mut regs, mut n) = ([0usize; 2], 0);
                if m.d != 0 && it != 0 {
                    regs[n] = it;
                    n += 1;
                }
                if is_ != 0 {
                    regs[n] = is_;
                    n += 1;
                }
                let hist: Vec<usize> = (kb.saturating_sub(4)..kb).rev().collect();
                let nhist = hist.len();
                let mut js = [255u8; 2];
                for (k, &reg) in regs[..n].iter().enumerate() {
                    let (mut j, mut i, mut cyc) = (-1i32, 0usize, 0i32);
                    while i < 4 && cyc < 4 && i < nhist {
                        let p = (start + hist[i]) & (MICROP - 1);
                        let (o, pst) = (&dec[p], self.pool[off as usize + hist[i]].stall);
                        if o.wvi as usize == reg {
                            if o.rflags {
                                break;
                            }
                            j = i as i32;
                        } else if i == 0 {
                            break;
                        }
                        cyc += pst.min(255) + 1;
                        i += 1;
                    }
                    if j >= 0 {
                        js[k] = j as u8;
                    }
                }
                (m.f, m.g) = (js[0], js[1]);
                // the history itself is read only here: when every pair of it is made of Mops, the
                // VI-writing one keeps its old value in a slot (`g`: entry + 1) and the entries go
                let window = &hist[..nhist];
                let whole = window.iter().any(|&k| self.mops[pm[k]..pm[k + 1]].iter().any(|m| m.kind == M_PAIR));
                if !whole && nhist > 0 {
                    for (i, &k) in window.iter().enumerate() {
                        for m in &mut self.mops[pm[k]..pm[k + 1]] {
                            if writes_vi(m.kind) {
                                m.g = i as u8 + 1;
                            }
                        }
                    }
                    if let Some(m) = self.mops[moff as usize..].iter_mut().find(|m| m.kind == M_IB) {
                        m.e = 1; // read the slots
                    }
                    let (lo, hi) = (pm[window[nhist - 1]], pm[window[0] + 1]);
                    let mut k = 0;
                    self.mops.retain(|m| {
                        let keep = !(k >= lo && k < hi && m.kind == M_HIST);
                        k += 1;
                        keep
                    });
                }
            }
        }
        let mlen = self.mops.len() as u32 - moff;
        self.tis.truncate(moff as usize);
        tc::compile(&self.mops[moff as usize..], &mut self.tis);
        let sum = track::block(dec, start, &self.pool[off as usize..off as usize + len]);
        let id = self.plans.len() as u32;
        self.plans.push(Plan {
            start: start as u16,
            len: len as u16,
            off,
            moff,
            mlen,
            checked: 0,
            sig: *sig,
            exit,
            dt: r.t - (1 << 20),
            dcycle: r.cycle,
            ends,
            succ: [(0, 0); 2],
            sum,
        });
        self.by_pc[start].push(id);
        Some(id)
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
            ready_dirty: false,
            step_limit: MAX_STEPS,
            wlog: None,
            trace: None,
            snaps: None,
            micro_gen: 0,
            native: None,
            dec: vec![Op::default(); MICROP],
            plans: Plans::new(),
        }
    }

    /// Micro memory written (an MPG): the words at a byte address.
    pub fn load_micro(&mut self, byte_addr: u32, words: &[u32]) {
        for (k, &w) in words.iter().enumerate() {
            let a = ((byte_addr as usize / 4) + k) & (MICROP * 2 - 1);
            // (lane vujit4) the same word again changes nothing: the decode and the plans stay
            if self.micro[a] == w {
                continue;
            }
            self.micro[a] = w;
            self.dec[a / 2].valid = false;
            self.plans.stale = true;
            self.micro_gen = self.micro_gen.wrapping_add(1);
        }
    }

    /// (lane vu1native) Micro memory's generation: moves whenever it changed through [`Vu1::load_micro`] or
    /// [`Vu1::code_changed`].
    pub fn micro_gen(&self) -> u64 {
        self.micro_gen
    }

    /// (lane vu1native) Native launches on or off ([`crate::native`]): with it on, [`Vu1::run`] runs a
    /// launch as hand-written Rust when micro memory is an image native code was written for (its hash,
    /// [`crate::native::micro_hash`]) and every routine the launch needs is native; otherwise (and for a
    /// tracked, traced, coverage or planted-model run) the interpreter. `VU_NATIVE_CHECK=1` in the
    /// environment (read here) runs the interpreter beside every native launch and panics on the first
    /// difference with both states. `VU_NATIVE=0` keeps it off.
    pub fn set_native(&mut self, on: bool) {
        let off = std::env::var("VU_NATIVE").is_ok_and(|v| v == "0");
        self.native = (on && !off).then(|| Box::new(crate::native::Gate::new()));
    }

    /// (lane vu1native) The native gate's counts so far ([`Vu1::set_native`]), if it is on.
    pub fn native_stats(&self) -> Option<crate::native::Stats> {
        self.native.as_ref().map(|g| g.stats.clone())
    }

    /// (lane vujit4) The caller's promise that micro memory changes only through [`Vu1::load_micro`] or with
    /// [`Vu1::code_changed`] after it: a run then does not check its plans' pairs against the words again (each
    /// run otherwise does, once per block: for a launch of a few pairs, as much as running them).
    pub fn set_micro_trusted(&mut self, on: bool) {
        self.plans.trusted = on;
    }

    /// Whether [`Vu1::set_micro_trusted`] is on.
    pub fn plans_trusted(&self) -> bool {
        self.plans.trusted
    }

    /// The decoded pairs dropped (they are also checked against their words at every step), e.g.
    /// after `micro` was written directly.
    pub fn code_changed(&mut self) {
        for d in &mut self.dec {
            d.valid = false;
        }
        self.plans.stale = true;
        self.micro_gen = self.micro_gen.wrapping_add(1);
    }

    /// Data memory as bytes (little-endian), e.g. to compare.
    pub fn mem_bytes(&self) -> Vec<u8> {
        self.mem.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    /// A launch from instruction pair `pc` to its E bit's delay slot (`run`): the timing state
    /// afresh, Q/P/MAC/clip carried in from the registers. `tpc` is left at the pc it stopped at.
    pub fn run(&mut self, pc: u32) -> Result<RunResult, VuError> {
        if self.native.is_some()
            && self.coverage.is_none()
            && self.trace.is_none()
            && self.snaps.is_none()
            && self.model == Model::default()
            && let Some(r) = crate::native::try_run(self, pc)
        {
            return r;
        }
        self.run_interp(pc)
    }

    /// (lane vu1native) [`Vu1::run`] on the interpreter whatever the native gate says: the oracle.
    pub fn run_interp(&mut self, pc: u32) -> Result<RunResult, VuError> {
        if self.model.round_nearest {
            self.run_as::<true>(pc, None)
        } else {
            self.run_as::<false>(pc, None)
        }
    }

    /// (lane vujit5) [`Vu1::run`] with its read and write sets added to `trk` ([`Track`]): data memory by
    /// the word, registers by the blocks run. A run that leaves the compiled blocks (a pair stepped, the
    /// coverage or the planted rounding) clears `trk.ok`.
    pub fn run_tracked(&mut self, pc: u32, trk: &mut Track) -> Result<RunResult, VuError> {
        if self.model.round_nearest {
            self.run_as::<true>(pc, Some(trk))
        } else {
            self.run_as::<false>(pc, Some(trk))
        }
    }

    /// The run: block by block where a block can be planned ([`Plan`]: its pairs' timing known
    /// from the timing it starts with, so each pair only does its work), pair by pair otherwise
    /// (the step's own timing, every pair the port's loop). Between the two the timing changes
    /// form: in blocks it is a [`Sig`] (the ready array then holds no time ahead of the clock),
    /// by pairs the ready array itself.
    fn run_as<const NEAR: bool>(&mut self, pc: u32, mut trk: Option<&mut Track>) -> Result<RunResult, VuError> {
        // the port's MXCSR for the run (the arithmetic is the host unit's, `float::hw`); the
        // planted round-to-nearest control keeps the host's own and the software forms
        let _rtz = (!NEAR).then(fh::Rtz::new);
        let Vu1 {
            state,
            mem,
            micro,
            model,
            coverage,
            r,
            ready_dirty,
            step_limit,
            dec,
            plans,
            trace,
            snaps,
            ..
        } = self;
        // (lane vu1native) a traced run goes by pairs throughout: no plan, no block start taken
        let stepping = trace.is_some() || snaps.is_some();
        let max_steps = *step_limit;
        let mem: &mut [u32; MEMQ * 4] = mem.as_mut_slice().try_into().expect("data memory is 4096 words");
        let micro: &[u32; MICROP * 2] = micro.as_slice().try_into().expect("micro memory is 4096 words");
        let dec: &mut [Op; MICROP] = dec.as_mut_slice().try_into().expect("the decode cache");
        let model = *model;
        plans.ready_for(model.vf_latency, model.plan_fault);
        if *ready_dirty {
            r.ready = [0; 256];
            *ready_dirty = false;
        }
        // the rest afresh (the flag instances and the VI history are read only below their counts)
        r.cycle = 0;
        r.t = 0;
        r.qp = 0;
        r.pp = 0;
        r.q_next = state.q;
        r.p_next = state.p;
        r.nmac = 0;
        r.nclip = 0;
        r.mac0 = state.mac;
        r.clip0 = state.clip;
        r.hhead = 0;
        r.hbase = 0;
        r.was_branch = false;
        if let Some(k) = trk.as_deref_mut() {
            k.launch_start();
        }
        let mut kicks = Vec::new();
        let mut pc = (pc as usize & (MICROP - 1)) as i32;
        let mut steps = 0u32;
        let mut runaway = false;
        // the timing: the exit of the plan just run (`prev`), or a Sig of its own (`sig`), or
        // neither (in the ready array)
        let mut sig = (!stepping).then_some(Sig::NONE);
        let mut prev: Option<u32> = None;
        // (lane vu1native) a traced run's push rows: the MAC and clip instances by push count
        let (mut mac_rows, mut clip_rows) = (Vec::<isize>::new(), Vec::<isize>::new());
        'run: loop {
            // ---- a block start: by plan ----
            if prev.is_some() || sig.is_some() {
                let p = pc as usize;
                let cached = prev.and_then(|id| {
                    plans.plans[id as usize]
                        .succ
                        .iter()
                        .find(|e| e.1 != 0 && e.0 as usize == p)
                        .map(|e| e.1 - 1)
                });
                let id = match cached {
                    Some(id) => Some(id),
                    None => {
                        let s = match prev {
                            Some(from) => plans.plans[from as usize].exit,
                            None => sig.unwrap(),
                        };
                        // (lane vujit5) the plans entered with no timing ahead (every launch's first) by pc
                        let empty = s.n == 0 && s.qp == 0 && s.pp == 0;
                        let id = match plans.entry[p] {
                            e if empty && e != 0 => Some(e - 1),
                            _ => {
                                let id = plans.get(p, &s, dec, micro);
                                if let (true, Some(id)) = (empty, id) {
                                    plans.entry[p] = id + 1;
                                }
                                id
                            }
                        };
                        if let (Some(from), Some(id)) = (prev, id) {
                            let succ = &mut plans.plans[from as usize].succ;
                            let slot = if succ[0].1 == 0 { 0 } else { 1 };
                            succ[slot] = (p as u16, id + 1);
                        }
                        id
                    }
                };
                if let Some(id) = id {
                    let Plans {
                        plans: all,
                        pool,
                        tis,
                        run,
                        ..
                    } = &mut *plans;
                    let plan = &mut all[id as usize];
                    let (start, len) = (plan.start as usize, plan.len as usize);
                    let fresh = plan.checked == *run
                        || (0..len).all(|k| {
                            let q = (start + k) & (MICROP - 1);
                            let o = &dec[q];
                            o.valid && o.low == micro[q * 2] && o.up == micro[q * 2 + 1]
                        });
                    if !fresh {
                        // the code changed under the plans: drop them (the timing taken out of
                        // the plan that made it first), step this block
                        if let Some(from) = prev.take() {
                            sig = Some(plans.plans[from as usize].exit);
                        }
                        plans.clear();
                    } else if steps as usize + len <= max_steps as usize {
                        if coverage.is_none() && !NEAR {
                            // the compiled blocks, chained: while the next block's plan is the one
                            // cached for this exit and already checked in this run, it runs here
                            // (the general path above makes, finds and checks the others)
                            let mut cx = tc::Ctx {
                                st: state,
                                mem,
                                c0: 0,
                                r,
                                model: &model,
                                kicks: &mut kicks,
                                dec,
                                target: -1,
                                before: 0,
                                pend: ([0; 4], false),
                                saved: [0; 4],
                            };
                            let mut id = id;
                            loop {
                                let plan = &mut all[id as usize];
                                plan.checked = *run;
                                let (start, len) = (plan.start as usize, plan.len as usize);
                                steps += len as u32;
                                let (c0, t0) = (cx.r.cycle, cx.r.t);
                                cx.c0 = c0;
                                cx.target = -1;
                                cx.before = 0;
                                cx.pend = ([0; 4], false);
                                cx.saved = [0; 4];
                                let tis = &tis[plan.moff as usize..(plan.moff + plan.mlen) as usize];
                                let target = match trk.as_deref_mut() {
                                    None => tc::run(tis, &mut cx),
                                    Some(k) => {
                                        k.fold(&plan.sum);
                                        tc::run_tracked(tis, &mut cx, k)
                                    }
                                };
                                let r = &mut *cx.r;
                                r.t = t0 + plan.dt;
                                r.cycle = c0 + plan.dcycle;
                                r.qp = plan.exit.qp as i32;
                                r.pp = plan.exit.pp as i32;
                                r.hbase = r.hhead; // a microVU block starts after every delay slot
                                let last = ((start + len - 1) & (MICROP - 1)) as i32;
                                if plan.ends {
                                    pc = last;
                                    break 'run;
                                }
                                pc = if target >= 0 { target } else { last + 1 } & (MICROP as i32 - 1);
                                sig = None;
                                prev = Some(id);
                                let p = pc as usize;
                                let next = plan.succ.iter().find(|e| e.1 != 0 && e.0 as usize == p).map(|e| e.1 - 1);
                                match next {
                                    Some(n)
                                        if all[n as usize].checked == *run
                                            && steps as usize + all[n as usize].len as usize <= max_steps as usize =>
                                    {
                                        id = n
                                    }
                                    _ => continue 'run,
                                }
                            }
                        }
                        plan.checked = *run;
                        steps += len as u32;
                        if let Some(k) = trk.as_deref_mut() {
                            k.ok = false;
                        }
                        let (c0, t0) = (r.cycle, r.t);
                        let pairs = &pool[plan.off as usize..plan.off as usize + len];
                        let target = match coverage {
                            None if !NEAR => unreachable!(),
                            None => run_block::<NEAR, false>(pairs, start, dec, state, mem, r, &model, &mut kicks, &mut []),
                            Some(c) => run_block::<NEAR, true>(pairs, start, dec, state, mem, r, &model, &mut kicks, c),
                        };
                        r.t = t0 + plan.dt;
                        r.cycle = c0 + plan.dcycle;
                        r.qp = plan.exit.qp as i32;
                        r.pp = plan.exit.pp as i32;
                        r.hbase = r.hhead; // a microVU block starts after every delay slot
                        let last = ((start + len - 1) & (MICROP - 1)) as i32;
                        if plan.ends {
                            pc = last;
                            break 'run;
                        }
                        pc = if target >= 0 { target } else { last + 1 } & (MICROP as i32 - 1);
                        sig = None;
                        prev = Some(id);
                        continue 'run;
                    }
                }
                // by pairs from here: the timing back into the ready array
                match prev {
                    Some(from) => plans.plans[from as usize].exit.put(r),
                    None => sig.unwrap().put(r),
                }
                prev = None;
            }

            // ---- by pairs, the port's loop, to the next block start ----
            *ready_dirty = true;
            if let Some(k) = trk.as_deref_mut() {
                k.ok = false;
            }
            let (mut branch_to, mut in_delay_next, mut end_after) = (-1i32, false, false);
            loop {
                let p = pc as usize & (MICROP - 1);
                let low = micro[p * 2];
                let up = micro[p * 2 + 1];
                let mut nxt = pc + 1;
                let in_delay = in_delay_next;
                if let Some(sn) = snaps.as_mut()
                    && sn.pcs[p]
                {
                    sn.taken.push(Snap {
                        pc: p as u16,
                        steps,
                        kicks: kicks.len(),
                        qp: r.qp,
                        pp: r.pp,
                        state: *state,
                        mem: mem.to_vec(),
                    });
                }
                steps += 1;
                if steps > max_steps {
                    runaway = true;
                    break 'run;
                }
                in_delay_next = false;
                if let Some(c) = coverage {
                    c[p] += 1;
                }
                if branch_to >= 0 {
                    nxt = branch_to;
                    branch_to = -1;
                }
                let o = &mut dec[p];
                if !o.valid || o.low != low || o.up != up {
                    *o = Op::build(low, up);
                }
                // (lazily: the copy is the traced run's alone)
                let before = if trace.is_some() {
                    Some(TraceBefore {
                        cycle: r.cycle,
                        nmac: r.nmac,
                        nclip: r.nclip,
                        qp: r.qp,
                        pp: r.pp,
                        mac: r.mac,
                        clip: r.clip,
                    })
                } else {
                    None
                };
                let nb = if o.slow {
                    step::<NEAR>(o, state, mem, r, &model, pc, &mut kicks)?
                } else {
                    step_fast::<NEAR>(o, state, mem, r, &model, pc, &mut kicks)
                };
                if let (Some(tr), Some(b)) = (trace.as_mut(), before) {
                    let row = tr.len() as isize;
                    tr.push(trace_row(o, r, p, &b, nb, &mut mac_rows, &mut clip_rows, row));
                }
                if in_delay {
                    r.hbase = r.hhead; // a microVU block starts after every delay slot
                }
                if r.was_branch {
                    in_delay_next = true;
                }
                if nb >= 0 {
                    branch_to = nb;
                }
                if end_after {
                    break 'run;
                }
                if up >> 30 & 1 != 0 {
                    end_after = true;
                }
                pc = nxt & (MICROP as i32 - 1);
                // a block start: after a delay slot that is no branch itself, the run going on
                if in_delay && !in_delay_next && branch_to < 0 && !end_after && !stepping {
                    sig = Sig::take(r);
                    continue 'run;
                }
            }
        }
        state.tpc = pc as u32;
        if let Some(k) = trk.as_deref_mut() {
            k.launch_end(r.nclip);
        }
        Ok(RunResult {
            end_pc: pc as u32,
            kicks,
            cycle: r.cycle as u32,
            t: r.t as u32,
            steps: steps.min(max_steps),
            runaway,
        })
    }
}

/// (lane vu1native) A block plan as [`Vu1::plans`] lists it: the block, the timing it was entered with and
/// left with (ready times still ahead, Q's and P's latencies left), and each pair's stall, cycle after it
/// (from the block's start) and whether Q (bit 0) or P (bit 1) became visible before it ran.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanInfo {
    pub start: u16,
    pub len: u16,
    /// Entered with: (ready times ahead, Q latency, P latency).
    pub sig: (u8, u8, u8),
    /// Left with, likewise.
    pub exit: (u8, u8, u8),
    pub dt: i32,
    pub dcycle: i32,
    pub ends: bool,
    /// (stall, cycle after, events) per pair.
    pub pairs: Vec<(i32, i32, u8)>,
}

impl Vu1 {
    /// (lane vu1native) Every block plan made so far (`plan_dump`), and the block starts found unplannable.
    pub fn plans(&self) -> (Vec<PlanInfo>, Vec<usize>) {
        let ps = &self.plans;
        let v = ps
            .plans
            .iter()
            .map(|p| PlanInfo {
                start: p.start,
                len: p.len,
                sig: (p.sig.n, p.sig.qp, p.sig.pp),
                exit: (p.exit.n, p.exit.qp, p.exit.pp),
                dt: p.dt,
                dcycle: p.dcycle,
                ends: p.ends,
                pairs: ps.pool[p.off as usize..p.off as usize + p.len as usize]
                    .iter()
                    .map(|x| (x.stall, x.cyc, x.ev & (EV_Q | EV_P)))
                    .collect(),
            })
            .collect();
        let u = ps.unplannable.iter().enumerate().filter(|e| *e.1).map(|e| e.0).collect();
        (v, u)
    }
}

/// (lane vu1native) The timing as a traced pair found it.
struct TraceBefore {
    cycle: i32,
    nmac: usize,
    nclip: usize,
    qp: i32,
    pp: i32,
    mac: [FlagInst; NFLAG],
    clip: [FlagInst; NFLAG],
}

/// (lane vu1native) A traced pair's [`TraceRow`], from the timing before (`b`) and after its step: the
/// flag read and the delayed branch reads settled as [`Timing::flag_get`] and
/// [`Timing::branch_vi_delay`] settle them.
#[allow(clippy::too_many_arguments)]
fn trace_row(
    o: &Op,
    r: &Timing,
    pc: usize,
    b: &TraceBefore,
    nb: i32,
    mac_rows: &mut Vec<isize>,
    clip_rows: &mut Vec<isize>,
    row: isize,
) -> TraceRow {
    let stall = r.cycle - b.cycle - 1;
    let issue = b.cycle + stall;
    let left = |x: i32| if x > 0 { (x - 1 - stall).max(0) } else { 0 };
    let mut t = TraceRow {
        pc: pc as u16,
        cycle: issue,
        stall,
        q_pending: left(b.qp),
        p_pending: left(b.pp),
        reads_q: o.uclass == UC_ARITH && o.ubs == BS_Q,
        reads_p: o.lname == L_MFP,
        ..Default::default()
    };
    let mac = matches!(o.lname, L_FMAND | L_FMOR | L_FMEQ);
    let clip = matches!(o.lname, L_FCGET | L_FCAND | L_FCEQ | L_FCOR);
    if mac || clip {
        let (f, n, rows) = if mac { (&b.mac, b.nmac, &*mac_rows) } else { (&b.clip, b.nclip, &*clip_rows) };
        let (mut best, mut src) = (-1, -1isize);
        for k in n.saturating_sub(NFLAG)..n {
            let e = f[k & (NFLAG - 1)];
            if e.vis <= issue && e.vis >= best {
                best = e.vis;
                src = rows[k];
            }
        }
        t.flag_src = Some(src);
    }
    if r.nmac > b.nmac {
        t.mac_push = Some(r.mac[(r.nmac - 1) & (NFLAG - 1)].vis);
        mac_rows.push(row);
    }
    if r.nclip > b.nclip {
        t.clip_push = Some(r.clip[(r.nclip - 1) & (NFLAG - 1)].vis);
        clip_rows.push(row);
    }
    if matches!(o.lname, L_IBEQ | L_IBNE | L_IBLTZ | L_IBGTZ | L_IBLEZ | L_IBGEZ) {
        let (it, is_) = (o.lt as usize & 15, o.ls as usize & 15);
        let mut regs = Vec::new();
        if o.lkind == LK_IB2 && it != 0 {
            regs.push(it);
        }
        if is_ != 0 {
            regs.push(is_);
        }
        let mut mask = 0u16;
        if stall == 0 {
            // the history before this pair's own entry (pushed last): hist(i + 1) now
            let nhist = (r.hhead.wrapping_sub(1).wrapping_sub(r.hbase) as usize).min(8);
            for &reg in &regs {
                let (mut j, mut i, mut cyc) = (-1i32, 0usize, 0i32);
                while i < 4 && cyc < 4 && i < nhist {
                    let h = r.hist(i + 1);
                    if h.written() == reg as i32 {
                        if h.reads_flags() {
                            break;
                        }
                        j = i as i32;
                    } else if i == 0 {
                        break;
                    }
                    cyc += h.stall() + 1;
                    i += 1;
                }
                if j >= 0 {
                    mask |= 1 << reg;
                }
            }
        }
        t.branch = Some((mask, nb));
    }
    t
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
