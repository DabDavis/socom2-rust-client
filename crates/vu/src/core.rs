//! VU1's machine as the product and the oracle share it: the registers ([`VuState`]), data and micro
//! memory ([`Vu1`]), what a launch did ([`RunResult`], [`GifPacket`]) and XGKICK's packet length walk.
//! [`Vu1::run`] runs a launch as the disc's microprograms written in Rust ([`crate::native`]).
//!
//! (lane vu1final) **The interpreter is the oracle, compiled only with the `oracle` feature**
//! ([`interp`]: a port of socom2-native-port's `platform/vu_core.inc`, itself a C port of EQOA's
//! vusim.py in its console mode, bit-exact with PCSX2 on 22,591 captured launches, held to the port bit
//! for bit on its recorded launches, `tests/replay.rs`). The product build links none of it: a launch
//! the native code refuses there panics with the refusal ([`crate::native`]'s gate), since nothing is
//! left to run it.

#[cfg(feature = "oracle")]
pub mod interp;
#[cfg(feature = "oracle")]
pub use interp::{Model, PlanInfo, R_ACC, R_CLIP, R_I, R_MAC, R_P, R_Q, R_STATUS, RegSet, Refusal, Snap, Snaps, TraceRow, Track};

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

/// VU1: its registers, data and micro memory, the native gate, and (with the `oracle` feature) the
/// interpreter's caches.
pub struct Vu1 {
    pub state: VuState,
    /// Data memory, 1024 quadwords as words (exactly 4096: `run` panics otherwise).
    pub mem: Vec<u32>,
    /// Micro memory, 2048 pairs as words (lower, upper; exactly 4096: `run` panics otherwise).
    pub micro: Vec<u32>,
    /// The model's constants (the port's by default).
    #[cfg(feature = "oracle")]
    pub model: Model,
    /// If set, each instruction pair's executions are counted here (2048 entries): coverage.
    #[cfg(feature = "oracle")]
    pub coverage: Option<Vec<u64>>,
    #[cfg(feature = "oracle")]
    r: interp::Timing,
    /// (lane vujit5) `r.ready` written since it was last zeroed (a run stepped pairs): a run through the
    /// compiled blocks alone never writes it, so the next launch's reset leaves its 1 KB alone
    #[cfg(feature = "oracle")]
    ready_dirty: bool,
    /// (lane vujit5) the run loop's guard, [`MAX_STEPS`] by default: a run ahead of its turn from a guess
    /// may loop where the true one does not, and is stopped sooner (runaway)
    #[cfg(feature = "oracle")]
    pub step_limit: u32,
    /// (lane vujit5) if set, VIF1's UNPACK writes into data memory are listed here (quadword, lanes x bit 0)
    pub wlog: Option<Vec<(u16, u8)>>,
    /// (lane vu1native) if set, a run goes pair by pair (the port's loop, no plans) and each pair's timing
    /// facts are appended here ([`TraceRow`]): `plan_dump`'s source. Slow; never on a product path.
    #[cfg(feature = "oracle")]
    pub trace: Option<Vec<TraceRow>>,
    /// (lane vu1clip) if set, a run goes pair by pair and, at each pair whose `pcs` entry is set, the state
    /// BEFORE that pair runs is appended to `taken` ([`Snap`]): the per-handler comparison's source (a
    /// native handler run from the snapshot at its entry, held to the snapshot at its exit). Slow; never on
    /// a product path.
    #[cfg(feature = "oracle")]
    pub snaps: Option<Snaps>,
    /// (lane vu1native) bumped whenever micro memory changes through [`Vu1::load_micro`] or is declared
    /// changed ([`Vu1::code_changed`]): the native gate's cache key ([`crate::native`])
    micro_gen: u64,
    /// (lane vu1native) the native gate ([`Vu1::set_native`]): `None` runs every launch interpreted (the
    /// oracle build only: the product's is always there)
    pub(crate) native: Option<Box<crate::native::Gate>>,
    #[cfg(feature = "oracle")]
    dec: Vec<interp::Op>,
    #[cfg(feature = "oracle")]
    plans: interp::Plans,
}

impl Default for Vu1 {
    fn default() -> Self {
        Self::new()
    }
}

/// XGKICK: the packet at quadword `q`, read now, appended to `kicks`.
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

impl Vu1 {
    pub fn new() -> Self {
        Vu1 {
            state: VuState::reset(),
            mem: vec![0; MEMQ * 4],
            micro: vec![0; MICROP * 2],
            #[cfg(feature = "oracle")]
            model: Model::default(),
            #[cfg(feature = "oracle")]
            coverage: None,
            #[cfg(feature = "oracle")]
            r: interp::Timing::default(),
            #[cfg(feature = "oracle")]
            ready_dirty: false,
            #[cfg(feature = "oracle")]
            step_limit: MAX_STEPS,
            wlog: None,
            #[cfg(feature = "oracle")]
            trace: None,
            #[cfg(feature = "oracle")]
            snaps: None,
            micro_gen: 0,
            // the product has no interpreter: its gate is always on
            #[cfg(feature = "oracle")]
            native: None,
            #[cfg(not(feature = "oracle"))]
            native: Some(Box::new(crate::native::Gate::new())),
            #[cfg(feature = "oracle")]
            dec: vec![interp::Op::default(); MICROP],
            #[cfg(feature = "oracle")]
            plans: interp::Plans::new(),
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
            #[cfg(feature = "oracle")]
            {
                self.dec[a / 2].valid = false;
                self.plans.stale = true;
            }
            self.micro_gen = self.micro_gen.wrapping_add(1);
        }
    }

    /// (lane vu1native) Micro memory's generation: moves whenever it changed through [`Vu1::load_micro`] or
    /// [`Vu1::code_changed`].
    pub fn micro_gen(&self) -> u64 {
        self.micro_gen
    }

    /// (lane vu1native) Native launches on or off ([`crate::native`]).
    ///
    /// With the `oracle` feature: with it on, [`Vu1::run`] runs a launch as hand-written Rust when micro
    /// memory is an image native code was written for (its hash, [`crate::native::micro_hash`]) and every
    /// routine the launch needs is native; otherwise (and for a tracked, traced, coverage or planted-model
    /// run) the interpreter. `VU_NATIVE_CHECK=1` in the environment (read here) runs the interpreter beside
    /// every native launch and panics on the first difference with both states. `VU_NATIVE=0` keeps it off.
    ///
    /// (lane vu1final) In the product (no `oracle` feature) the gate is always on and this only checks the
    /// request: `on == false`, or `VU_NATIVE=0` in the environment, asks for an interpreter the build does
    /// not contain, and panics saying so.
    pub fn set_native(&mut self, on: bool) {
        let off = std::env::var("VU_NATIVE").is_ok_and(|v| v == "0");
        #[cfg(feature = "oracle")]
        {
            self.native = (on && !off).then(|| Box::new(crate::native::Gate::new()));
        }
        #[cfg(not(feature = "oracle"))]
        if !on || off {
            panic!("{}", crate::native::NO_ORACLE);
        }
    }

    /// (lane vu1native) The native gate's counts so far ([`Vu1::set_native`]), if it is on.
    pub fn native_stats(&self) -> Option<crate::native::Stats> {
        self.native.as_ref().map(|g| g.stats.clone())
    }

    /// (lane vujit4) The caller's promise that micro memory changes only through [`Vu1::load_micro`] or with
    /// [`Vu1::code_changed`] after it: a run then does not check its plans' pairs against the words again (each
    /// run otherwise does, once per block: for a launch of a few pairs, as much as running them).
    /// (lane vu1final) The native gate caches the image by [`Vu1::micro_gen`] while this is on (it re-hashes
    /// micro memory at every launch otherwise). In the product it is always on (this call changes nothing):
    /// nothing there writes `micro` but [`Vu1::load_micro`].
    pub fn set_micro_trusted(&mut self, on: bool) {
        #[cfg(feature = "oracle")]
        {
            self.plans.trusted = on;
        }
        let _ = on;
    }

    /// Whether [`Vu1::set_micro_trusted`] is on (always, in the product).
    pub fn plans_trusted(&self) -> bool {
        #[cfg(feature = "oracle")]
        return self.plans.trusted;
        #[cfg(not(feature = "oracle"))]
        true
    }

    /// The decoded pairs dropped (they are also checked against their words at every step), e.g.
    /// after `micro` was written directly.
    pub fn code_changed(&mut self) {
        #[cfg(feature = "oracle")]
        {
            for d in &mut self.dec {
                d.valid = false;
            }
            self.plans.stale = true;
        }
        self.micro_gen = self.micro_gen.wrapping_add(1);
    }

    /// Data memory as bytes (little-endian), e.g. to compare.
    pub fn mem_bytes(&self) -> Vec<u8> {
        self.mem.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    /// A launch from instruction pair `pc` to its E bit's delay slot (`run`): the timing state
    /// afresh, Q/P/MAC/clip carried in from the registers. `tpc` is left at the pc it stopped at.
    ///
    /// (lane vu1final) In the product: native, always; a launch the native code refuses panics with the
    /// refusal ([`crate::native`]). With the `oracle` feature: native where [`Vu1::set_native`]'s gate takes
    /// it, the interpreter otherwise.
    #[cfg(not(feature = "oracle"))]
    pub fn run(&mut self, pc: u32) -> Result<RunResult, VuError> {
        crate::native::run_product(self, pc)
    }

    /// See above (the oracle build's).
    #[cfg(feature = "oracle")]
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
}
