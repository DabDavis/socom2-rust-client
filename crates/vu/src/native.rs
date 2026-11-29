//! (lane vu1native) The game's VU microprograms as hand-written Rust: each routine of the disc's VU0 and
//! VU1 microcode re-expressed over [`VuState`] and data memory, held launch for launch to the
//! interpreter ([`crate::core`]), which stays as the oracle (`docs/vu1-native-plan.md`).
//!
//! The contract a native launch keeps with the interpreter's ([`Vu1::run_interp`]):
//!
//! * the end registers, all of them ([`VuState`] compared whole: every VF and VI the routine writes,
//!   the dead ones, the link registers, ACC, Q, P, I, MAC as the last FMAC left it, CLIP, `tpc`);
//! * data memory, word for word; the end pc (the E bit's delay slot); the XGKICK packets, each read at
//!   its kick, in order;
//! * not the clocks: a native [`RunResult`]'s `cycle`, `t` and `steps` are 0 (nothing outside this crate
//!   reads them on a native path).
//!
//! The timing the interpreter models (Q's latency, the flag instances a FMAND sees, a branch reading
//! a VI's value from before a recent write) starts afresh at every launch, so on a given path through
//! a routine it is fixed: each routine encodes the decisions its pairs met, citing the pair, as
//! `vu --example plan_dump` prints them.
//!
//! Three gates, in order. With the `oracle` feature each is a fallback to the interpreter (never a
//! guess); in the product (no `oracle` feature, no interpreter) each is a panic ([`NO_ORACLE`] below):
//!
//! 1. **the image**: micro memory hashed ([`micro_hash`]) must be one native code was written for
//!    ([`Image`]); another disc, region or build refuses ([`Refusal::Image`]);
//! 2. **the launch**: the routine for its pc, and on VU1 every command handler its list names
//!    (pre-scanned, [`vu1::covers`]), must be native ([`Refusal::Entry`], [`Refusal::Handler`]);
//! 3. **the run**: a computed jump the native code does not know, or a runaway, refuses mid-launch;
//!    with the oracle the launch then runs again on the interpreter from its start (the oracle build
//!    keeps a copy of VU1's start while a launch is native; the product keeps none).
//!
//! (lane vu1final) **The product's refusal.** A launch the native code refuses in a build without the
//! interpreter panics (on the thread that ran it: the VU1 thread's panic reaches the frame that joins it)
//! with the refusal, the launch pc, the image hash, the registers at the launch's start and where the
//! refusal left them -- never a frame drawn from a launch that did not run. The product skips gate 2's
//! list pre-scan (every handler is native: the run itself refuses at a command that is not) and keeps no
//! copy of data memory, so after a mid-launch refusal memory is as the native code left it; to reproduce
//! one, run the same input on an `oracle` build with `VU_NATIVE_CHECK=1` (the refusal is counted there
//! and the interpreter's run stands). No launch of 140,000 recorded ones, nor any map or `--play` mission
//! measured, refuses.
//!
//! `VU_NATIVE_CHECK=1` runs the interpreter beside every native launch, on a copy of the start, and
//! panics at the first difference with both states ([`Gate`]). `tests/native_replay.rs` holds the
//! recorded launches and `tests/native_fuzz.rs` the game's own microcode on random inputs.

#[cfg(feature = "oracle")]
use crate::core::Snaps;
use crate::core::{GifPacket, MEMQ, RunResult, Vu1, VuError, VuState};
#[cfg(feature = "oracle")]
use std::collections::BTreeMap;

pub mod vu0;
pub mod vu1;

/// The micro memory images native code is written for, by [`micro_hash`] of the whole of `Vu1::micro`
/// (4096 words).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Image {
    /// r0001's `vu1_CodeSegment1` as zRndrInit leaves it (1,957 pairs, the rest zero): the
    /// recordings' and every map's image.
    Vu1R0001,
    /// r0001's `vu0_CodeSegment` as zMath_Init's MPGs load it (418 pairs) into an empty micro memory:
    /// `sim::body::Vu0`'s and `client::vu0fog`'s.
    Vu0R0001,
}

/// [`Image::Vu1R0001`]'s hash (the plan's §1.1: one value at every recorded launch and on all 34 maps).
pub const VU1_R0001: u64 = 0x54fd_066b_ea1f_baa1;
/// [`Image::Vu0R0001`]'s hash.
pub const VU0_R0001: u64 = 0x7f3f_b83a_b7d6_fb83;

/// FNV-1a over micro memory's words (each word one step, as the recordings' probe hashed them).
pub fn micro_hash(micro: &[u32]) -> u64 {
    micro
        .iter()
        .fold(0xcbf2_9ce4_8422_2325u64, |h, &w| (h ^ w as u64).wrapping_mul(0x0000_0100_0000_01b3))
}

/// The image a micro memory holds, if native code knows it.
pub fn image(micro: &[u32]) -> Result<Image, Refusal> {
    match micro_hash(micro) {
        VU1_R0001 => Ok(Image::Vu1R0001),
        VU0_R0001 => Ok(Image::Vu0R0001),
        h => Err(Refusal::Image(h)),
    }
}

/// Why a launch is not run natively (the interpreter runs it instead).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Refusal {
    /// Micro memory is not an image native code was written for: its hash.
    Image(u64),
    /// A launch pc this image's native code has no routine for (not one the game makes, or one not
    /// written yet).
    Entry { pc: u32 },
    /// A VU1 command (its jump-table target pc, `884 + tag`) whose handler is not native yet.
    Handler { target: u32 },
    /// A computed jump (`jr`) to a pc the native code does not know: from, to.
    Jump { from: u32, to: u32 },
    /// The command loop ran past its budget (the interpreter's runaway, [`crate::core::MAX_STEPS`]).
    Runaway,
}

/// What the gate did, for the reports.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Launches run natively.
    pub native: u64,
    /// Launches checked against the interpreter (`VU_NATIVE_CHECK=1`), all equal (a difference panics).
    pub checked: u64,
    /// Launches left to the interpreter, by reason.
    pub refused: std::collections::BTreeMap<Refusal, u64>,
}

/// The native gate a [`Vu1`] carries ([`Vu1::set_native`]): the image cached by micro memory's
/// generation when the caller promised micro memory changes only through `load_micro`
/// ([`Vu1::set_micro_trusted`]), hashed at every launch otherwise.
pub struct Gate {
    cached: Option<(u64, Result<Image, Refusal>)>,
    #[cfg(feature = "oracle")]
    check: bool,
    /// `VU_NATIVE_HANDLERS=1`: every VU1 launch at 873 runs on the interpreter pair by pair and each
    /// native handler it dispatched is compared ([`check_handlers`]); a difference panics.
    #[cfg(feature = "oracle")]
    pub handlers: Option<HandlerTally>,
    pub stats: Stats,
}

/// (lane vu1final) What the product says when asked for the interpreter it does not contain.
pub const NO_ORACLE: &str = "VU: this build has no interpreter (VU_NATIVE=0, VU_NATIVE_CHECK=1 and VU_NATIVE_HANDLERS=1 \
     need it): build with the `oracle` feature (the viewer: `cargo build --release -p viewer --features oracle`)";

impl Gate {
    pub fn new() -> Gate {
        #[cfg(not(feature = "oracle"))]
        for v in ["VU_NATIVE_CHECK", "VU_NATIVE_HANDLERS"] {
            if std::env::var(v).is_ok_and(|v| v == "1") {
                panic!("{NO_ORACLE}");
            }
        }
        Gate {
            cached: None,
            #[cfg(feature = "oracle")]
            check: std::env::var("VU_NATIVE_CHECK").is_ok_and(|v| v == "1"),
            #[cfg(feature = "oracle")]
            handlers: std::env::var("VU_NATIVE_HANDLERS")
                .is_ok_and(|v| v == "1")
                .then(HandlerTally::default),
            stats: Stats::default(),
        }
    }

    /// The image micro memory holds: cached by [`Vu1::micro_gen`] when micro memory changes only through
    /// [`Vu1::load_micro`] / [`Vu1::code_changed`] (always in the product; [`Vu1::set_micro_trusted`] with
    /// the oracle), hashed again otherwise.
    fn image(&mut self, vu: &Vu1) -> Result<Image, Refusal> {
        match self.cached {
            Some((g, img)) if vu.plans_trusted() && g == vu.micro_gen() => img,
            _ => {
                let img = image(&vu.micro);
                self.cached = Some((vu.micro_gen(), img));
                img
            }
        }
    }
}

#[cfg(feature = "oracle")]
impl Drop for Gate {
    /// Under `VU_NATIVE_CHECK=1`, what this gate checked (stderr): the live run's hold, counted.
    fn drop(&mut self) {
        if let Some(h) = self.handlers.as_ref().filter(|h| h.launches > 0) {
            eprintln!("[vu native] VU_NATIVE_HANDLERS: {}", h.summary());
        }
        if self.check && (self.stats.checked > 0 || !self.stats.refused.is_empty()) {
            eprintln!(
                "[vu native] VU_NATIVE_CHECK: {} launches native and equal to the interpreter; refused {:?}",
                self.stats.checked, self.stats.refused
            );
        }
    }
}

impl Default for Gate {
    fn default() -> Self {
        Self::new()
    }
}

/// A native launch's outcome on a state and memory: the end pc and the kicks.
pub fn launch(img: Image, st: &mut VuState, mem: &mut [u32], pc: u32, kicks: &mut Vec<GifPacket>) -> Result<u32, Refusal> {
    let mem: &mut [u32; MEMQ * 4] = mem.try_into().expect("data memory is 4096 words");
    let end = match img {
        Image::Vu0R0001 => vu0::launch(st, pc)?,
        Image::Vu1R0001 => vu1::launch(st, mem, pc, kicks)?,
    };
    st.tpc = end;
    Ok(end)
}

/// Whether a launch would be run natively from this start (gate 2), without running it.
pub fn covers(img: Image, st: &VuState, mem: &[u32], pc: u32) -> Result<(), Refusal> {
    match img {
        Image::Vu0R0001 => vu0::covers(pc),
        Image::Vu1R0001 => vu1::covers(st, mem, pc),
    }
}

/// (lane vu1final) The product's launch ([`Vu1::run`] without the `oracle` feature, compiled in every build so
/// the benches can measure it): the image (cached by [`Vu1::micro_gen`] through the gate when there is one),
/// then the launch native -- no list pre-scan (gate 2: every handler is native, the run itself refuses at one
/// that is not) and no copy of data memory (the oracle gate's 16 KB a launch, kept there for the interpreter's
/// rerun). A refusal comes back with the registers at the start when the launch had begun (memory is then as
/// the native code left it).
pub fn run_native(vu: &mut Vu1, pc: u32) -> Result<RunResult, (Refusal, Option<Box<VuState>>)> {
    let pc = pc & 2047;
    let img = match vu.native.take() {
        Some(mut gate) => {
            let img = gate.image(vu);
            vu.native = Some(gate);
            img
        }
        None => image(&vu.micro),
    };
    let img = img.map_err(|why| (why, None))?;
    let st0 = vu.state;
    let mut kicks = Vec::new();
    match launch(img, &mut vu.state, &mut vu.mem, pc, &mut kicks) {
        Ok(end) => {
            if let Some(g) = vu.native.as_mut() {
                g.stats.native += 1;
            }
            Ok(RunResult {
                end_pc: end,
                kicks,
                cycle: 0,
                t: 0,
                steps: 0,
                runaway: false,
            })
        }
        Err(why) => Err((why, Some(Box::new(st0)))),
    }
}

/// (lane vu1final) [`Vu1::run`] in the product: [`run_native`], or a panic with the refusal (no interpreter
/// to hand it to).
#[cfg(not(feature = "oracle"))]
pub(crate) fn run_product(vu: &mut Vu1, pc: u32) -> Result<RunResult, VuError> {
    run_native(vu, pc).or_else(|(why, st0)| refused(vu, pc & 2047, why, st0.as_deref()))
}

/// (lane vu1final) The product's refusal: a panic with what is known (see the module's doc).
#[cfg(not(feature = "oracle"))]
#[cold]
fn refused(vu: &Vu1, pc: u32, why: Refusal, start: Option<&VuState>) -> ! {
    let hash = micro_hash(&vu.micro);
    match start {
        None => panic!(
            "VU: the native code refused the launch at pc {pc}: {why:?} (micro memory hash {hash:#018x}); \
             the product has no interpreter to run it. Registers at the start: {}",
            show(&vu.state)
        ),
        Some(st0) => panic!(
            "VU: the native code refused the launch at pc {pc} mid-way: {why:?} (micro memory hash {hash:#018x}); \
             the product has no interpreter to run it. Registers at the start: {}\n registers at the refusal: {}",
            show(st0),
            show(&vu.state)
        ),
    }
}

/// [`Vu1::run`]'s native path: `None` when the interpreter must run it (refused, the reason counted).
#[cfg(feature = "oracle")]
pub(crate) fn try_run(vu: &mut Vu1, pc: u32) -> Option<Result<RunResult, VuError>> {
    let pc = pc & 2047;
    let mut gate = vu.native.take()?;
    let r = gated(vu, &mut gate, pc);
    vu.native = Some(gate);
    r
}

#[cfg(feature = "oracle")]
fn gated(vu: &mut Vu1, gate: &mut Gate, pc: u32) -> Option<Result<RunResult, VuError>> {
    let img = gate.image(vu);
    let refuse = |gate: &mut Gate, why: Refusal| {
        *gate.stats.refused.entry(why).or_default() += 1;
        None
    };
    let img = match img {
        Ok(i) => i,
        Err(why) => return refuse(gate, why),
    };
    if img == Image::Vu1R0001
        && (pc == vu1::LOOP && vu1::names_native(&vu.mem) || pc == vu1::SKIN && vu1::native_targets().contains(&vu1::SKIN))
        && let Some(t) = gate.handlers.as_mut()
    {
        let wrong = t.wrong();
        let r = check_handlers(vu, pc, t);
        if t.launches.is_power_of_two() || t.launches % 20_000 == 0 {
            eprintln!("[vu native] VU_NATIVE_HANDLERS: {}", t.summary());
        }
        if t.wrong() != wrong {
            panic!(
                "VU_NATIVE_HANDLERS: a native handler differs from the interpreter: {}",
                t.first.last().unwrap()
            );
        }
        return Some(r);
    }
    if let Err(why) = covers(img, &vu.state, &vu.mem, pc) {
        return refuse(gate, why);
    }
    if gate.check {
        let st0 = vu.state;
        let (mut st, mut mem, mut kicks) = (st0, vu.mem.clone(), Vec::new());
        let n = launch(img, &mut st, &mut mem, pc, &mut kicks);
        let want = vu.run_interp(pc);
        let end = match n {
            Ok(e) => e,
            Err(why) => {
                // refused mid-way (gate 3): the interpreter's run from the start is the answer
                *gate.stats.refused.entry(why).or_default() += 1;
                return Some(want);
            }
        };
        if let Some(d) = difference(&want, &vu.state, &vu.mem, end, &kicks, &st, &mem) {
            panic!(
                "VU_NATIVE_CHECK: {img:?} launch at pc {pc}: native differs from the interpreter: {d}\n start {}\n interpreter {}\n native {}",
                show(&st0),
                show(&vu.state),
                show(&st)
            );
        }
        gate.stats.native += 1;
        gate.stats.checked += 1;
        return Some(want);
    }
    let mut kicks = Vec::new();
    let r = match img {
        Image::Vu0R0001 => launch(img, &mut vu.state, &mut vu.mem, pc, &mut kicks),
        Image::Vu1R0001 => {
            // a mid-launch refusal (gate 3) puts the start back for the interpreter
            let (st0, mem0) = (vu.state, vu.mem.clone());
            let r = launch(img, &mut vu.state, &mut vu.mem, pc, &mut kicks);
            if r.is_err() {
                vu.state = st0;
                vu.mem.copy_from_slice(&mem0);
            }
            r
        }
    };
    match r {
        Ok(end) => {
            gate.stats.native += 1;
            Some(Ok(RunResult {
                end_pc: end,
                kicks,
                cycle: 0,
                t: 0,
                steps: 0,
                runaway: false,
            }))
        }
        Err(why) => refuse(gate, why),
    }
}

#[cfg(feature = "oracle")]
/// The first difference between the interpreter's launch and a native one, described; `None` if equal.
pub fn difference(
    want: &Result<RunResult, VuError>,
    st_want: &VuState,
    mem_want: &[u32],
    end: u32,
    kicks: &[GifPacket],
    st: &VuState,
    mem: &[u32],
) -> Option<String> {
    let w = match want {
        Ok(w) if !w.runaway => w,
        Ok(_) => return Some("the interpreter ran away".into()),
        Err(e) => return Some(format!("the interpreter stopped: {e}")),
    };
    if w.end_pc != end {
        return Some(format!("end pc {} (native {end})", w.end_pc));
    }
    if st_want != st {
        return Some(format!("registers: {}", reg_diff(st_want, st)));
    }
    if let Some(k) = mem_want.iter().zip(mem).position(|(a, b)| a != b) {
        return Some(format!(
            "data memory first at word {k} (qw {}): {:#010x} (native {:#010x})",
            k / 4,
            mem_want[k],
            mem[k]
        ));
    }
    if w.kicks.len() != kicks.len() {
        return Some(format!("{} kicks (native {})", w.kicks.len(), kicks.len()));
    }
    if let Some(k) = w.kicks.iter().zip(kicks).position(|(a, b)| a != b) {
        return Some(format!(
            "kick {k}: at qw {} of {} qw (native at {} of {})",
            w.kicks[k].qw,
            w.kicks[k].data.len(),
            kicks[k].qw,
            kicks[k].data.len()
        ));
    }
    None
}

#[cfg(feature = "oracle")]
/// The registers that differ, as `name want/native`.
pub fn reg_diff(a: &VuState, b: &VuState) -> String {
    let mut out = Vec::new();
    for r in 0..32 {
        if a.vf[r] != b.vf[r] {
            out.push(format!("vf{r} {:08x?}/{:08x?}", a.vf[r], b.vf[r]));
        }
    }
    for r in 0..16 {
        if a.vi[r] != b.vi[r] {
            out.push(format!("vi{r} {:#x}/{:#x}", a.vi[r], b.vi[r]));
        }
    }
    if a.acc != b.acc {
        out.push(format!("acc {:08x?}/{:08x?}", a.acc, b.acc));
    }
    for (n, x, y) in [
        ("q", a.q, b.q),
        ("p", a.p, b.p),
        ("i", a.i, b.i),
        ("mac", a.mac, b.mac),
        ("clip", a.clip, b.clip),
        ("status", a.status, b.status),
        ("top", a.top, b.top),
        ("itop", a.itop, b.itop),
        ("tpc", a.tpc, b.tpc),
    ] {
        if x != y {
            out.push(format!("{n} {x:#x}/{y:#x}"));
        }
    }
    out.join(", ")
}

/// A state, compactly (the non-zero registers).
pub fn show(s: &VuState) -> String {
    let mut out = Vec::new();
    for r in 1..32 {
        if s.vf[r] != [0; 4] {
            out.push(format!("vf{r} {:08x?}", s.vf[r]));
        }
    }
    for r in 1..16 {
        if s.vi[r] != 0 {
            out.push(format!("vi{r} {:#x}", s.vi[r]));
        }
    }
    out.push(format!(
        "acc {:08x?} q {:#x} p {:#x} i {:#x} mac {:#x} clip {:#x} status {:#x} top {:#x} itop {:#x} tpc {}",
        s.acc, s.q, s.p, s.i, s.mac, s.clip, s.status, s.top, s.itop, s.tpc
    ));
    out.join(", ")
}

/// A DMA chain of VIF MPGs (a tag quadword's lower half, then VIF codes: NOPs and MPGs) loaded into
/// micro memory as VIF0 would, as `sim::body::Vu0` loads zMath_Init's `vu0_CodeSegment`: the pairs
/// loaded. `chain` starts at the tag; reading stops at the tag's quadword count or the first other code.
pub fn load_mpg_chain(vu: &mut Vu1, chain: &[u8]) -> u32 {
    let w = |a: usize| chain.get(a..a + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    let Some(tag) = w(0) else { return 0 };
    let end = (16 + (tag & 0xFFFF) as usize * 16).min(chain.len());
    let (mut p, mut loaded) = (8usize, 0u32);
    while p < end {
        let Some(c) = w(p) else { break };
        match (c >> 24) & 0x7F {
            0 => p += 4,
            0x4A => {
                let num = match (c >> 16) & 0xFF {
                    0 => 256,
                    n => n,
                };
                let Some(b) = chain.get(p + 4..p + 4 + num as usize * 8) else {
                    break;
                };
                let words: Vec<u32> = b.chunks(4).map(|x| u32::from_le_bytes(x.try_into().unwrap())).collect();
                vu.load_micro((c & 0xFFFF) * 8, &words);
                loaded += num;
                p += 4 + num as usize * 8;
            }
            _ => break,
        }
    }
    loaded
}

/// `vu0_CodeSegment` in r0001's FTSCore (the port's symbol): the address `load_mpg_chain` reads VU0's
/// microcode from.
pub const VU0_CODE: u32 = 0x3D7540;

#[cfg(feature = "oracle")]
/// (lane vu1clip) What the per-handler comparison met, by jump-table target (`884 + tag`).
#[derive(Clone, Debug, Default)]
pub struct HandlerTally {
    /// Invocations whose exit (registers, memory, kicks, where it left and the pairs run) was the
    /// interpreter's.
    pub equal: BTreeMap<u32, u64>,
    /// Invocations that differed.
    pub wrong_by: BTreeMap<u32, u64>,
    /// (lane vu1rest) Of `equal`, the invocations compared only to their tail (a map pass's `jr vi06` to
    /// 752/847 while the code there is not native: the body to the jump).
    pub to_tail: BTreeMap<u32, u64>,
    /// Invocations not compared, by reason (a timing a snapshot cannot carry, a runaway, a native refusal).
    pub unproven: BTreeMap<String, u64>,
    /// The first differences, described.
    pub first: Vec<String>,
    /// Launches run.
    pub launches: u64,
}

#[cfg(feature = "oracle")]
impl HandlerTally {
    pub fn wrong(&self) -> u64 {
        self.wrong_by.values().sum()
    }
    pub fn summary(&self) -> String {
        let name = |t: &u32| match *t {
            vu1::SKIN => "pc 1656".to_string(),
            t => format!("tag {}", t as i32 - vu1::TABLE as i32),
        };
        let eq: Vec<String> = self
            .equal
            .iter()
            .map(|(t, n)| match self.to_tail.get(t) {
                Some(b) => format!("{} {n} ({b} to the tail)", name(t)),
                None => format!("{} {n}", name(t)),
            })
            .collect();
        let wr: Vec<String> = self.wrong_by.iter().map(|(t, n)| format!("{} {n}", name(t))).collect();
        format!(
            "{} launches; handler invocations equal: [{}]; wrong: [{}]; not compared: {:?}",
            self.launches,
            eq.join(", "),
            wr.join(", "),
            self.unproven
        )
    }
}

/// (lane vu1clip) A VU1 launch on the interpreter, pair by pair, with every native handler it dispatches
/// compared: the machine snapshotted at the handler's jump-table entry is run through the native handler
/// ([`vu1::run_handler`]) and held to the interpreter's at the handler's exit (the next pass through 876,
/// or the launch's end): every register, data memory, the kicks it made, where it left and the number of
/// pairs it ran. The launch's result is the interpreter's (`vu` is left as the interpreter left it).
/// Handlers entered with Q or P still in flight are not compared (the snapshot shows the old value).
/// (lane vu1rest) A handler whose last jump leads to code with no native handler yet (a map pass's `jr vi06`
/// into tag 40's or 42's body, tag 0's `b 0`) is compared at that jump instead ([`vu1::rest::run_body`], the
/// snapshot at the tail pc; counted in `to_tail`); a launch at 1656 compares its continuation
/// (`handler(SKIN)`) from the launch's start.
#[cfg(feature = "oracle")]
pub fn check_handlers(vu: &mut Vu1, pc: u32, t: &mut HandlerTally) -> Result<RunResult, VuError> {
    let mut at = vu1::native_targets();
    at.push(876);
    // (lane vu1rest) the tails a pass leaves for (752, 847: tags 40's and 42's bodies; 0: the header), where
    // a pass whose tail is not native is compared
    at.extend([0, 752, 847]);
    vu.snaps = Some(Snaps::at(&at));
    let res = vu.run_interp(pc);
    let snaps = vu.snaps.take().map(|s| s.taken).unwrap_or_default();
    t.launches += 1;
    let Ok(r) = &res else { return res };
    for (i, e) in snaps.iter().enumerate() {
        let target = e.pc as u32;
        // an entry: a native handler's jump-table target (or the continuation at 1656, a launch's start)
        if matches!(target, 0 | 752 | 847 | 876) || (target == vu1::SKIN && i != 0) {
            continue;
        }
        // a handler whose last jump leads to code not native yet is compared to that jump
        let tail = vu1::rest::tail_of(target).filter(|&p| !vu1::rest::tail_native(p));
        let mut unproven = |why: &str| {
            *t.unproven
                .entry(match target {
                    vu1::SKIN => format!("pc 1656: {why}"),
                    t => format!("tag {}: {why}", t as i32 - vu1::TABLE as i32),
                })
                .or_default() += 1
        };
        if e.qp != 0 || e.pp != 0 {
            unproven("Q or P in flight at entry");
            continue;
        }
        // its exit: the next pass through 876 (or its tail), none when the launch ended inside it
        let exit = snaps[i + 1..].iter().find(|x| x.pc as u32 == tail.unwrap_or(876));
        if exit.is_none() && r.runaway {
            unproven("the interpreter ran away");
            continue;
        }
        if let Some(x) = exit
            && (x.qp != 0 || x.pp != 0)
        {
            unproven("Q or P in flight at exit");
            continue;
        }
        let (mut st, mut mem, mut kicks) = (e.state, e.mem.clone(), Vec::new());
        let memr: &mut [u32; MEMQ * 4] = mem.as_mut_slice().try_into().unwrap();
        let (got, steps) = match tail {
            Some(_) => {
                let (r, n) = vu1::rest::run_body(target, &mut st, memr, &mut kicks).expect("a pass");
                (r.map(vu1::Next::End), n)
            }
            None => vu1::run_handler(target, &mut st, memr, &mut kicks).expect("a native target"),
        };
        if tail.is_some() && exit.is_none() {
            unproven("the interpreter never reached the tail");
            continue;
        }
        let (want_next, want_st, want_mem, want_kicks, want_steps) = match exit {
            Some(x) if tail.is_some() => (
                vu1::Next::End(x.pc as u32),
                &x.state,
                &x.mem[..],
                &r.kicks[e.kicks..x.kicks],
                x.steps as u64 - e.steps as u64,
            ),
            Some(x) => (
                vu1::Next::Loop,
                &x.state,
                &x.mem[..],
                &r.kicks[e.kicks..x.kicks],
                x.steps as u64 - e.steps as u64,
            ),
            None => (
                vu1::Next::End(r.end_pc),
                &vu.state,
                &vu.mem[..],
                &r.kicks[e.kicks..],
                r.steps as u64 - e.steps as u64,
            ),
        };
        let bad = match got {
            Err(why) => {
                unproven(&format!("native refused {why:?}"));
                continue;
            }
            Ok(n) if n != want_next => Some(format!("left by {n:?} (interpreter {want_next:?})")),
            Ok(_) if st != *want_st => Some(format!("registers: {}", reg_diff(want_st, &st))),
            Ok(_) if mem[..] != *want_mem => {
                let k = want_mem.iter().zip(&mem).position(|(a, b)| a != b).unwrap();
                Some(format!(
                    "data memory first at qw {} word {}: {:#010x} (native {:#010x})",
                    k / 4,
                    k % 4,
                    want_mem[k],
                    mem[k]
                ))
            }
            Ok(_) if kicks[..] != *want_kicks => Some(format!("kicks: {} (interpreter {})", kicks.len(), want_kicks.len())),
            Ok(_) if steps != want_steps => Some(format!("pairs run {steps} (interpreter {want_steps})")),
            Ok(_) => None,
        };
        match bad {
            None => {
                *t.equal.entry(target).or_default() += 1;
                if tail.is_some() {
                    *t.to_tail.entry(target).or_default() += 1;
                }
            }
            Some(b) => {
                *t.wrong_by.entry(target).or_default() += 1;
                if t.first.len() < 8 {
                    t.first.push(format!(
                        "tag {} at launch step {}: {b}\n    entry {}",
                        target as i32 - vu1::TABLE as i32,
                        e.steps,
                        show(&e.state)
                    ));
                }
            }
        }
    }
    res
}
