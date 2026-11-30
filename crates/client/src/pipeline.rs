//! A world's frame, end to end on this side: `pkt` builds the frame's per-visual packets (the
//! camera's Update and block, the pipe's walk, every VuUpdate, the alpha pass -- what op 15
//! covers), `pkt::vif::stream` walks each group's kicks into the VIF1 stream as the DMAC drains the
//! MFIFO, the pointer words are made concrete ([`Reloc`]), `vu::Vif1` feeds VU1, which runs the
//! game's own microcode and XGKICKs GIF packets onto PATH1, and `gs::Gs` takes them -- its kick
//! hook is where a GPU back end (`render::GpuGs`) draws. Around the world the GS environment zVid
//! sets each frame ([`crate::zvid`]): RenderWorld's FOGCOL and clear colour, zVid_Swap's buffer
//! swap, display registers and frame restore (set-up and clear sprite).
//!
//! What op 15 leaves out the frame leaves out too (its header): light maps, shadow casters, mesh
//! models (skinned characters), the grid's cells and their clutter, the LOD filter.
//!
//! Textures: [`TextureSource`] is the seam -- RenderWorld's FIFO texture commands (loads on PATH3,
//! signals that rewrite the selects the packets carry) at their places in the frame;
//! [`crate::textures::TexMgr`] runs the `texmgr` crate's CTexManager behind it. With
//! [`NoTextures`] a textured primitive samples whatever GS memory holds where its TEX0 points.

use crate::vu1init;
use crate::zvid::{self, ZVid};
use gamez::world::{Assets, World};
use gs::Gs;
use overlay::Overlays;
use pkt::frame::Selects;
use pkt::frame::{Frame, Rec};
use pkt::spr::{Ptr, Q, Word};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex};
use vu::{RunResult, Vif1, VifHost, Vu1, VuError};

/// The seam for CTexManager: the buffers RenderWorld names (`TexPhase[phase][i]`), a buffer's
/// load (the GIF quadwords its chain sends on PATH3, as the VIF1 interrupt's DMA on the GIF channel
/// sends them when the GS reaches the FIFO marker), its signal (`UpdateTextureSelects`: the selects
/// rewritten), and the selects as they stand. [`crate::textures::TexMgr`] is the texture manager's.
pub trait TextureSource {
    fn phase_buf(&self, phase: usize, i: usize) -> Option<usize>;
    fn load(&mut self, assets: &Assets, buf: usize) -> Vec<[u32; 4]>;
    fn signal(&mut self, assets: &Assets, buf: usize);
    fn selects(&self) -> Option<Rc<Selects>>;
    /// RenderWorld's alpha buffer for the frame (`SetDynTexList` with the alpha pass's list, the
    /// light map, the decal and particle lists -- this side's worlds have neither of the last two),
    /// before its load.
    fn frame_alpha(&mut self, _assets: &Assets, _buf: usize, _list: &[pkt::frame::AlphaTex]) {}
    /// A character set's own buffer set up before its load (`CGSTexBuffer::Setup` at
    /// `TexBufParams`: 0 (0, P0), 1 (P0, P1), 2 (P1, 1)).
    fn setup_set(&mut self, _buf: usize, _slot: u8) {}
    /// The manager itself, for what the world adds to it (the character sets).
    fn texmgr(&mut self) -> Option<&mut texmgr::TexManager> {
        None
    }
}

/// What a frame leaves for the next about the SEALs (`pkt::frame::Frame`'s `in_view`, `palettes`,
/// `lods`): seed `palettes` from each SEAL's pose (`gamez::chars::Seal::palette`).
#[derive(Clone, Debug, Default)]
pub struct CharState {
    pub in_view: std::collections::HashMap<usize, bool>,
    pub palettes: pkt::vif::Palettes,
    pub lods: std::collections::HashMap<usize, usize>,
    /// The clip word (`data_004B4E58`) the last frame left: the shadow pass reads it first.
    pub clip_word: u32,
}

/// No texture manager: no FIFO commands are sent, the selects are Read's (op 15's), and a textured
/// draw samples whatever GS memory holds where its TEX0 points.
pub struct NoTextures;
impl TextureSource for NoTextures {
    fn phase_buf(&self, _: usize, _: usize) -> Option<usize> {
        None
    }
    fn load(&mut self, _: &Assets, _: usize) -> Vec<[u32; 4]> {
        Vec::new()
    }
    fn signal(&mut self, _: &Assets, _: usize) {}
    fn selects(&self) -> Option<Rc<Selects>> {
        None
    }
}

/// A texture command FIFO_Load / FIFO_Signal queue (zrndr_pipe.cpp).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TexCmd {
    Load(usize),
    Signal(usize),
}

/// The VIF1 words of FIFO_Load's / FIFO_Signal's packet (`FifoPacket`): the cnt tag's upper half
/// (FLUSH, DIRECT 1), an empty GIF tag (NLOOP 0, EOP, PRE with PRIM 0 -- it writes PRIM), then
/// FLUSHA, two NOPs and a NOP with the interrupt bit, where the interrupt handler runs the command.
pub const FIFO_PACKET: [u32; 10] = [
    0x1100_0000,
    0x5000_0001,
    0x0000_8000,
    0x0000_4000,
    0,
    0,
    0x1300_0000,
    0,
    0,
    0x8000_0000,
];

/// Host pointers made concrete. The packets carry the port's (and the console's) addresses of
/// things this side holds as values: an archive's data, a texture's select block, the texture
/// object, a blend list's copy, the saved selects' static. Most reach VIF1 only as DMA `ref`
/// addresses, consumed by the walk; the rest are data words VU1 copies into its GIF packets, and
/// there -- measured disc-wide by tests/endtoend.rs, which runs every frame from two different
/// bases and finds which XGKICK words move: 69,756 words in 1.32 M packets -- every one lands in
/// a GIF tag's word 3 (REGS 8-15) of a tag with NREG <= 8, which the GIF never reads (`texture
/// this` in the select's tag: `m_gifSelect->u32[3] = this`). So any consistent addresses do. One
/// base per archive, per texture block and for the saved static; one value per texture and per
/// blend copy.
#[derive(Clone, Debug, Default)]
pub struct Reloc {
    pub base: HashMap<(u8, u32), u32>,
    /// The last base looked up (a run of pointers into one archive is common).
    last: Option<((u8, u32), u32)>,
    next: u32,
    start: u32,
    /// `Word::Unknown` words sent (see [`Pipeline::frame`]).
    pub unknown: u64,
}

impl Reloc {
    /// Bases handed out from `start` upward, 1 MiB apart (no archive or block is larger).
    pub fn with_base(start: u32) -> Reloc {
        Reloc {
            start,
            ..Default::default()
        }
    }

    fn key(p: &Ptr) -> ((u8, u32), u32) {
        match *p {
            Ptr::Mdl { mdl, pos } => ((0, mdl as u32), pos),
            Ptr::TexBlock { tex, off } => ((1, tex), off),
            Ptr::TexThis(t) => ((2, t), 0),
            Ptr::Blend { mdl, pos } => ((3, (mdl as u32) << 24 | pos), 0),
            Ptr::Saved(off) => ((4, 0), off),
            Ptr::Image(a) => ((5, 0), a),
            Ptr::Palette { seal, idx } => ((6, (seal as u32) << 16 | idx as u32), 0),
            Ptr::RenderMap { map, .. } => ((7, map as u32), 0),
        }
    }

    /// A word's value: a pointer by its base (made at first sight).
    ///
    /// `Word::Unknown` (the specular frame's 16 words a visual: `func_00307700` crosses with an
    /// `up` two of whose lanes are the EE stack's leftovers, which no data describes) is sent as
    /// 0 and counted: the picture from that visual on is this side's choice, not the game's, and
    /// the end-to-end check stops at the first such word.
    pub fn concrete(&mut self, w: Word) -> u32 {
        match w {
            Word::V(v) => v,
            Word::Unknown => {
                self.unknown += 1;
                0
            }
            Word::P(Ptr::Image(a)) => a,
            Word::P(p) => {
                let (k, off) = Reloc::key(&p);
                if let Some((lk, lb)) = self.last
                    && lk == k
                {
                    return lb.wrapping_add(off);
                }
                let start = if self.start == 0 { 0x0200_0000 } else { self.start };
                let b = match self.base.get(&k) {
                    Some(&b) => b,
                    None => {
                        let b = start + self.next * 0x10_0000;
                        self.next += 1;
                        self.base.insert(k, b);
                        b
                    }
                };
                self.last = Some((k, b));
                b.wrapping_add(off)
            }
        }
    }
}

/// What a frame did.
#[derive(Clone, Debug, Default)]
pub struct FrameStats {
    /// Kick groups fed (the camera block, each set-up and visual).
    pub groups: u32,
    pub vif_words: u64,
    pub launches: u32,
    pub xgkicks: u32,
    pub gif_qw: u64,
    pub vu_pairs: u64,
    pub direct_words: u64,
    /// Quadwords the texture loads sent on PATH3.
    pub tex_qw: u64,
    pub visuals: u32,
    pub alpha: u32,
    pub unknown_words: u64,
    /// The pipe's refusal, if it stopped there (the frame drawn up to it).
    pub refused: Option<String>,
    /// VU1 errors (the launch's packets up to it dropped).
    pub vu_errors: u32,
    /// (lane r1) geometry batches drawn by the native vertex path instead of VU1 (`NATIVE_VTX=1`)
    pub native_batches: u32,
    /// RenderWorld's return: the frame parity its character sets left (CCoreState::Tick's
    /// data_00408C08, which picks the HUD's second buffer TexPhase[13][it]).
    pub world_result: i32,
    /// Seconds in: the packet build, VIF+VU1, the GS (with its kick hook).
    pub t_pkt: f64,
    pub t_vu: f64,
    pub t_gs: f64,
}

/// Work run with the GS where the frames sent so far end ([`Pipeline::after_gs`]).
pub type GsCall = Box<dyn FnOnce(&mut Gs) + Send>;

/// The GS thread's work, in order ([`Pipeline::set_threaded`]).
enum Msg {
    Cmds(Vec<GsCmd>),
    Call(GsCall),
    /// A frame's last command: counted (`Worker::state`), the GS time with it.
    EndFrame,
}

/// The GS thread: where its work goes, the thread (which hands the GS back when the channel
/// closes), the frames it finished and the GS time of the last, the frames sent.
struct Worker {
    tx: std::sync::mpsc::Sender<Msg>,
    handle: std::thread::JoinHandle<AssertSend<Gs>>,
    state: Arc<(Mutex<(u64, f64)>, Condvar)>,
    frames: u64,
}

/// What reaches the GS, in order, when it runs on a thread of its own ([`Pipeline::set_threaded`]).
enum GsCmd {
    /// An XGKICK: PATH1's parser set back, the packet on PATH1.
    Kick(Vec<[u32; 4]>),
    /// Words on a path (DIRECT on 2, a texture load on 3).
    Feed(u8, Vec<u32>),
    /// A texture load's quadwords on a path.
    FeedQ(u8, Vec<[u32; 4]>),
    /// (lane r1) A native draw (`Gs::native`): PRIM as the batch's GIF tag writes it, and the draw.
    Native(Option<u64>, gs::gs::NativeDraw),
}

impl GsCmd {
    fn apply(self, gs: &mut Gs) {
        match self {
            GsCmd::Kick(d) => {
                gs.path1_kick();
                gs.gif_feed(1, d.as_flattened());
            }
            GsCmd::Feed(p, w) => gs.gif_feed(p as usize, &w),
            GsCmd::FeedQ(p, q) => gs.gif_feed(p as usize, q.as_flattened()),
            GsCmd::Native(p, d) => gs.native(p, &d),
        }
    }
}

/// (lane vujit2) What reaches the VIF1/VU1 thread ([`Pipeline::set_vu_threaded`]), in order: words into VIF1, or
/// the GS thread's work handed on after what came before it.
enum VMsg {
    Words(Vec<u32>),
    Fwd(Msg),
}

/// The VIF1/VU1 thread: where its work goes, the thread (which hands VIF1 and VU1 back when the channel closes).
struct VuWorker {
    tx: std::sync::mpsc::Sender<VMsg>,
    handle: std::thread::JoinHandle<AssertSend<(Vif1, Vu1, Option<VuProf>)>>,
}

/// The GS a frame's VIF1 output goes to: the pipeline's own, or the queue to the thread that
/// holds it while a threaded frame runs.
enum Sink<'a> {
    Gs(&'a mut Gs),
    Queue(&'a mut Vec<GsCmd>),
}

/// XGKICK packets kept: each with its quadword address.
type Kicks = Vec<(u32, Vec<[u32; 4]>)>;

/// The GS moved to the GS thread and back. `Gs` is not `Send` only through its kick hook's type
/// (a boxed `FnMut` without the bound): [`Pipeline::set_threaded`]'s contract is that what the
/// hook captures may be used from that thread.
struct AssertSend<T>(T);
// SAFETY: see `Pipeline::set_threaded`.
unsafe impl<T> Send for AssertSend<T> {}

/// VIF1's outward side: XGKICKs onto PATH1 and DIRECT onto PATH2 of a GS, in the order they
/// happen; optionally the packets kept too.
struct ToGs<'a> {
    gs: Sink<'a>,
    keep: Option<&'a mut Kicks>,
    st: &'a mut FrameStats,
    t_gs: f64,
    /// (lane vujit4) `VU1_REPORT=N`: the VU1 thread's launches counted per program
    prof: Option<&'a mut VuProf>,
    /// (lane r1) `NATIVE_STATE_CHECK=1`: the native state model this feed is compared with, and a batch launch's
    /// command list until its first kick that is not tag 100's re-kick of the select (330) or tag 10's of the
    /// clipped polygon's GIF tag (423)
    native: Option<&'a mut crate::native::state::Model>,
    native_pending: Option<Vec<u32>>,
    native_pc: u32,
}

/// (lane vujit4) `VU1_REPORT=N` (the VU1 thread, `--play`): per program (start pair, its first words) the
/// launches, pairs, packets and time, printed every N frames; the VIF1 feed's whole time beside them.
#[derive(Default)]
struct VuProf {
    every: u64,
    frames: u64,
    feed_ns: u64,
    cur: Option<(u64, std::time::Instant)>,
    by: std::collections::HashMap<u64, [u64; 5]>,
    /// VU1_SPEC=1: each launch also run from the launch before it's starting registers and memory (with the
    /// VIF1 writes between) -- whether it would have given the same output a launch early. Per program: tried,
    /// equal.
    #[cfg(feature = "oracle")]
    spec: Option<Box<SpecExp>>,
}

#[cfg(feature = "oracle")]
struct SpecExp {
    vu: Vu1,
    /// (lane vujit5) chains: a launch at another pc than 873 after one at 873 starts one. The chain before's
    /// true start (registers, memory) and its true end memory.
    prev: Option<(vu::VuState, Vec<u32>, Vec<u32>)>,
    /// the chain being run: its guess (registers, memory), its true start, the true end so far
    cur: Option<(vu::VuState, Vec<u32>, vu::VuState, Vec<u32>)>,
    last: Option<(vu::VuState, Vec<u32>)>,
    spec_res: Vec<RunResult>,
    true_res: Vec<RunResult>,
    last_pc: u32,
    head_pc: u32,
    dead: bool,
    trk: vu::Track,
    why: std::collections::BTreeMap<String, u64>,
    by_frame: bool,
    frame_mark: bool,
    first_fail: Option<usize>,
    pairs_ok: u64,
    launch_ok: u64,
    /// per chain head pc: tried, committed and equal, committed and NOT equal, then the refusals (untracked,
    /// VF, VI, misc, memory read; ambiguous, unlisted write); launches, pairs committed
    by: std::collections::HashMap<u32, [u64; 12]>,
}

impl VuProf {
    fn new() -> Option<Self> {
        let every = std::env::var("VU1_REPORT").ok()?.parse().ok()?;
        // (lane vu1final) VU1_SPEC runs the interpreter (tracked runs): the oracle build's only
        #[cfg(feature = "oracle")]
        let spec = std::env::var_os("VU1_SPEC").map(|_| {
            Box::new(SpecExp {
                vu: Vu1::new(),
                prev: None,
                cur: None,
                last: None,
                spec_res: Vec::new(),
                true_res: Vec::new(),
                last_pc: 873,
                head_pc: 0,
                dead: false,
                trk: vu::Track::new(),
                why: Default::default(),
                by_frame: std::env::var("VU1_SPEC").is_ok_and(|v| v == "frame"),
                frame_mark: false,
                first_fail: None,
                pairs_ok: 0,
                launch_ok: 0,
                by: Default::default(),
            })
        });
        #[cfg(feature = "oracle")]
        return Some(VuProf { every, spec, ..Default::default() });
        #[cfg(not(feature = "oracle"))]
        Some(VuProf { every, ..Default::default() })
    }
    fn end_frame(&mut self) {
        self.frames += 1;
        #[cfg(feature = "oracle")]
        if let Some(sp) = self.spec.as_mut() {
            sp.frame_mark = true;
        }
        if self.frames % self.every != 0 {
            return;
        }
        let n = self.every as f64;
        let mut v: Vec<_> = self.by.iter().collect();
        v.sort_by_key(|e| std::cmp::Reverse(e.1[2]));
        let run: u64 = v.iter().map(|e| e.1[2]).sum();
        eprintln!(
            "[vu1] frames {}: per frame VIF1 feed {:.2} ms, VU1 runs {:.2} ms, launches {:.0}, pairs {:.0}",
            self.frames,
            self.feed_ns as f64 / n / 1e6,
            run as f64 / n / 1e6,
            v.iter().map(|e| e.1[0]).sum::<u64>() as f64 / n,
            v.iter().map(|e| e.1[1]).sum::<u64>() as f64 / n
        );
        for (k, c) in v.iter().take(16) {
            eprintln!(
                "[vu1]   pc {:4} key {:08x}: launches {:7.1} pairs {:9.0} ({:5.0}/launch) ms {:6.2} kicks {:6.1} qw {:7.0}",
                **k >> 32,
                **k as u32,
                c[0] as f64 / n,
                c[1] as f64 / n,
                c[1] as f64 / c[0].max(1) as f64,
                c[2] as f64 / n / 1e6,
                c[3] as f64 / n,
                c[4] as f64 / n
            );
        }
        #[cfg(feature = "oracle")]
        if let Some(sp) = self.spec.as_mut() {
            let mut v: Vec<_> = sp.by.iter().collect();
            v.sort();
            for (pc, c) in v {
                eprintln!(
                    "[vu1]   chain head {pc:4}: tried {} committed {} WRONG {}; refused: untracked {} vf {} vi {} misc {} mem {} ambiguous {} unlisted {}; launches {} pairs committed {}",
                    c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7], c[8], c[9], c[10], c[11]
                );
            }
            sp.by.clear();
            eprintln!("[vu1]   refused on: {:?}", sp.why);
            if sp.by_frame {
                eprintln!("[vu1]   frame mode: launches before the first refusal {} pairs {}", sp.launch_ok, sp.pairs_ok);
                (sp.launch_ok, sp.pairs_ok) = (0, 0);
            }
            sp.why.clear();
        }
        self.by.clear();
        self.feed_ns = 0;
    }
}

#[cfg(feature = "oracle")]
impl SpecExp {
    /// The chain ended: its tracked run from the guess checked against the truth.
    fn close(&mut self) {
        let (Some((gs, gm, ts, tm)), Some((ls, lm))) = (self.cur.take(), self.last.as_ref()) else {
            return;
        };
        let e = self.by.entry(self.head_pc).or_default();
        e[0] += 1;
        e[10] += self.true_res.len() as u64;
        if self.dead || self.spec_res.len() != self.true_res.len() {
            e[3] += 1;
            *self.why.entry(format!("dead after {} of {}", self.spec_res.len(), self.true_res.len())).or_default() += 1;
        } else {
            if !self.trk.ok {
                // what else would refuse it
                self.trk.ok = true;
                let v = self.trk.valid(&gs, &gm, &ts, &tm);
                self.trk.ok = false;
                *self.why.entry(format!("untracked, then {v:?}")).or_default() += 1;
            }
            let (mut cs, mut cm) = (ts, tm.clone());
            match self.trk.valid(&gs, &gm, &ts, &tm).and_then(|_| self.trk.commit(&gs, &gm, &self.vu.state, &self.vu.mem, &mut cs, &mut cm)) {
                Ok(()) => {
                    let same = self.spec_res == self.true_res && cs == *ls && cm == *lm;
                    e[if same { 1 } else { 2 }] += 1;
                    if same {
                        e[11] += self.true_res.iter().map(|r| r.steps as u64).sum::<u64>();
                    }
                }
                Err(f) => {
                    e[3 + f as usize] += 1;
                    // which read registers differed
                    let r = self.trk.r;
                    for k in 1..16 {
                        if r.vi >> k & 1 != 0 && gs.vi[k] != ts.vi[k] {
                            *self.why.entry(format!("vi{k}")).or_default() += 1;
                        }
                    }
                    let mv = |s: &vu::VuState| [s.acc[0], s.acc[1], s.acc[2], s.acc[3], s.q, s.p, s.i, s.mac, s.clip, s.status];
                    let (g, t) = (mv(&gs), mv(&ts));
                    for b in 0..10 {
                        if r.m >> b & 1 != 0 && g[b] != t[b] {
                            *self.why.entry(["accx", "accy", "accz", "accw", "q", "p", "i", "mac", "clip", "status"][b].into()).or_default() += 1;
                        }
                    }
                    let mut nq = 0;
                    for q in 0..1024 {
                        let m = self.trk.rd[q];
                        if (0..4).any(|c| m >> c & 1 != 0 && gm[q * 4 + c] != tm[q * 4 + c]) {
                            nq += 1;
                            *self.why.entry(format!("q{:04}", q & !7)).or_default() += 1;
                        }
                    }
                    let _ = nq;
                    for k in 1..32 {
                        for c in 0..4 {
                            if (r.vf >> (k * 4 + c)) & 1 != 0 && gs.vf[k][c] != ts.vf[k][c] {
                                *self.why.entry(format!("vf{k}")).or_default() += 1;
                            }
                        }
                    }
                }
            }
        }
        self.prev = Some((ts, tm, lm.clone()));
    }

    fn before_launch(&mut self, vu: &mut Vu1, pc: u32) {
        let wlog = vu.wlog.as_mut().map(std::mem::take).unwrap_or_default();
        // VU1_SPEC=frame: a segment is a frame's launches
        let head = if self.by_frame { std::mem::take(&mut self.frame_mark) } else { pc != 873 && self.last_pc == 873 };
        self.last_pc = pc;
        if self.vu.micro != vu.micro {
            self.vu.micro.copy_from_slice(&vu.micro);
            self.vu.code_changed();
        }
        if head {
            self.close();
            self.spec_res.clear();
            self.true_res.clear();
            self.dead = false;
            self.trk.reset();
            self.head_pc = pc;
            self.first_fail = None;
            // the guess: the chain before's start, with what VIF1 wrote since it ended
            let Some((ps, pm, pa)) = self.prev.as_ref() else {
                self.prev = Some((vu.state, vu.mem.clone(), vu.mem.clone()));
                return;
            };
            let mut m = pm.clone();
            for (i, w) in m.iter_mut().enumerate() {
                if vu.mem[i] != pa[i] {
                    *w = vu.mem[i];
                }
            }
            let mut st = *ps;
            st.top = vu.state.top;
            st.itop = vu.state.itop;
            st.tpc = vu.state.tpc;
            self.vu.state = st;
            self.vu.mem.copy_from_slice(&m);
            self.cur = Some((st, m, vu.state, vu.mem.clone()));
        } else if self.cur.is_some() {
            if self.dead {
                return;
            }
            // a member: what VIF1 wrote since the launch before, written (and marked) on the copy
            let Some((_, lm)) = self.last.as_ref() else {
                return;
            };
            let _ = lm;
            for &(q, m) in &wlog {
                for c in 0..4 {
                    if m >> c & 1 != 0 {
                        let i = q as usize * 4 + c;
                        self.vu.mem[i] = vu.mem[i];
                        self.trk.mwrite_word(i);
                    }
                }
            }
            self.vu.state.top = vu.state.top;
            self.vu.state.itop = vu.state.itop;
        } else {
            return;
        }
        self.vu.model = vu.model;
        self.vu.step_limit = vu::core::MAX_STEPS;
        if self.by_frame {
            // each launch checked against the truth at its own start: the frame's launches commit in order up
            // to the first refused (pairs before it counted)
            if self.first_fail.is_none() {
                let g = (self.vu.state, self.vu.mem.clone());
                let mut t1 = vu::Track::new();
                let r = self.vu.run_tracked(pc, &mut t1);
                let ok = r.as_ref().is_ok_and(|r| !r.runaway)
                    && t1.valid(&g.0, &g.1, &vu.state, &vu.mem).is_ok();
                if ok {
                    self.pairs_ok += r.map(|r| r.steps as u64).unwrap_or(0);
                    self.launch_ok += 1;
                } else {
                    let v = t1.valid(&g.0, &g.1, &vu.state, &vu.mem);
                    *self.why.entry(format!("first refusal {v:?} at launch {}", self.spec_res.len() / 100 * 100)).or_default() += 1;
                    self.first_fail = Some(self.spec_res.len());
                }
            }
            self.spec_res.push(RunResult { end_pc: 0, kicks: Vec::new(), cycle: 0, t: 0, steps: 0, runaway: false });
            return;
        }
        match self.vu.run_tracked(pc, &mut self.trk) {
            Ok(r) if !r.runaway => self.spec_res.push(r),
            r => {
                self.dead = true;
                *self.why.entry(format!("died pc {pc}: {:?}", r.map(|r| r.steps))).or_default() += 1;
            }
        }
    }
}

impl VifHost for ToGs<'_> {
    fn before_launch(&mut self, vu: &mut Vu1, pc: u32) {
        if crate::native::mesh::check::on() {
            crate::native::mesh::check::check_before(&vu.mem, vu.state.top, pc);
        }
        if crate::native::vertex::check::on() {
            crate::native::vertex::check::before(vu, pc);
        }
        self.native_pc = pc;
        if pc == 873 && self.native.is_some() {
            self.native_pending = Some((0..24).map(|i| vu.mem[(340 + i) * 4] & 0xFFFF).take_while(|&t| t != 66).collect());
        }
        if let Some(p) = self.prof.as_mut() {
            let a = (pc as usize & 2047) * 2;
            let k = vu.micro[a..a + 4].iter().fold(0x811c_9dc5u32, |h, &w| (h ^ w).wrapping_mul(0x0100_0193));
            #[cfg(feature = "oracle")]
            if let Some(sp) = p.spec.as_mut() {
                sp.before_launch(vu, pc);
            }
            p.cur = Some((((pc as u64) << 32) | k as u64, std::time::Instant::now()));
        }
    }
    fn after_launch(&mut self, _vu: &mut Vu1, r: Result<RunResult, VuError>) {
        if crate::native::mesh::check::on() {
            crate::native::mesh::check::check_after(&_vu.mem);
        }
        if let Some(p) = self.prof.as_mut()
            && let (Some((k, t0)), Ok(r)) = (p.cur.take(), r.as_ref())
        {
            if std::env::var("VU1_SEQ").ok().and_then(|s| s.parse::<u64>().ok()) == Some(p.frames) {
                eprintln!("[seq] {} {} {} vi {:?}", k >> 32, r.steps, r.end_pc, &_vu.state.vi[1..]);
            }
            let e = p.by.entry(k).or_default();
            e[0] += 1;
            e[1] += r.steps as u64;
            e[2] += t0.elapsed().as_nanos() as u64;
            e[3] += r.kicks.len() as u64;
            e[4] += r.kicks.iter().map(|k| k.data.len() as u64).sum::<u64>();
        }
        #[cfg(feature = "oracle")]
        if let Some(sp) = self.prof.as_mut().and_then(|p| p.spec.as_mut())
            && let Ok(r) = r.as_ref()
        {
            sp.true_res.push(r.clone());
            sp.last = Some((_vu.state, _vu.mem.clone()));
        }
        self.st.launches += 1;
        let r = match r {
            Ok(r) => r,
            Err(_) => {
                self.st.vu_errors += 1;
                return;
            }
        };
        self.st.vu_pairs += r.steps as u64;
        if crate::native::vertex::check::on() {
            let k: Vec<(u32, Vec<[u32; 4]>)> = r.kicks.iter().map(|p| (p.qw, p.data.clone())).collect();
            crate::native::vertex::check::after(&k);
        }
        let t = std::time::Instant::now();
        for p in &r.kicks {
            self.st.xgkicks += 1;
            self.st.gif_qw += p.data.len() as u64;
        }
        match &mut self.gs {
            Sink::Gs(gs) => {
                if self.native_pc == 0
                    && let Some(m) = self.native.as_mut()
                {
                    let k: Vec<(u32, Vec<u32>)> = r.kicks.iter().map(|p| (p.qw, p.data.as_flattened().to_vec())).collect();
                    m.compare_header(&k);
                }
                for p in &r.kicks {
                    // (lane r1) NATIVE_STATE_CHECK=1: the batch's state where its triangles start
                    if p.qw != 330
                        && p.qw != 423
                        && let (Some(list), Some(m)) = (self.native_pending.take(), self.native.as_mut())
                    {
                        m.compare(&gs.regs, &list);
                    }
                    gs.path1_kick();
                    gs.gif_feed(1, p.data.as_flattened());
                }
                if self.native_pending.take().is_some()
                    && let Some(m) = self.native.as_mut()
                {
                    m.skip();
                }
                self.t_gs += t.elapsed().as_secs_f64();
                if let Some(k) = self.keep.as_mut() {
                    k.extend(r.kicks.into_iter().map(|p| (p.qw, p.data)));
                }
            }
            Sink::Queue(q) => match self.keep.as_mut() {
                Some(k) => {
                    for p in r.kicks {
                        q.push(GsCmd::Kick(p.data.clone()));
                        k.push((p.qw, p.data));
                    }
                }
                None => q.extend(r.kicks.into_iter().map(|p| GsCmd::Kick(p.data))),
            },
        }
    }
    fn skip_launch(&mut self, vu: &mut Vu1, pc: u32) -> bool {
        // (lane r1) a geometry batch (an MSCNT at 873) drawn without VU1: by the native renderer (`native::vertex::gpu_on`)
        // (render's vs_native; the clip path clipped on the CPU first; a detail layer drawn again with its scale
        // after its select), NATIVE_VTX=1 by the CPU path (native::vertex::launch: every kick VU1 makes, bit for
        // bit). The GS gets what VU1 would have sent it, in order, the native draws in the triangles' places.
        let (gpu, cpu) = (crate::native::vertex::gpu_on(), crate::native::vertex::on());
        // a geometry batch (873), or a skinned mesh's launch after its last bone (1656 with the bone's flag bit 2:
        // the bones themselves run on VU1, into the blend buffer)
        let skin = pc == 1656 && vu.state.vi[5] & 4 != 0;
        if !(pc == 873 || skin) || !(gpu || cpu) {
            return false;
        }
        use crate::native::vertex as nv;
        let list = nv::read_list(&vu.mem);
        let first = list.first().map_or(0, |c| c[0] & 0xFFFF);
        let top = vu.state.top;
        let b = if skin { crate::native::mesh::skin_batch(&vu.mem, &vu.state.vi, top) } else { crate::native::mesh::batch_with(&vu.mem, top, first) };
        let Ok(b) = b else {
            return false;
        };
        let o = nv::Obj::from_vu1(vu);
        let prim_of = |g: [u32; 4]| ((g[1] >> 14) & 1 != 0).then(|| (((g[1] as u64) << 32 | g[0] as u64) >> 47) & 0x7FF);
        enum Item {
            Kick(Vec<[u32; 4]>),
            Draw(Option<u64>, gs::gs::NativeDraw),
        }
        let mut items: Vec<Item> = vec![];
        // qw 39.w as the launch leaves it (VU1 memory keeps it for later launches), and (lane lines) vi08 (a later
        // line batch's clipper reads it)
        let all_after;
        let mut vi8_after = o.vi8;
        if gpu && b.kind == crate::native::mesh::Kind::Tris {
            let Ok(mut obj) = nv::gpu_obj(&b, &list, &o) else { return false };
            if list.iter().any(|c| c[0] & 0xFFFF == 64) {
                // tag 64's colour scale and bias: vf20 as tag 8 left it (the back-face flags as tag 6 wrote them)
                let back = list.iter().any(|c| c[0] & 0xFFFF == 6);
                let flags: Vec<u32> = if back {
                    let _rtz = vu::float::hw::Rtz::new();
                    nv::back_flags(&b, &o)
                } else {
                    b.tris.iter().map(|t| t.flags).collect()
                };
                obj[5] = nv::lens64(&b, &vu.mem, &flags, back);
            }
            let Ok(passes) = nv::pass_draws(&list, o.all) else { return false };
            let mem_kick = |at: u32| -> Vec<[u32; 4]> {
                let n = vu::kick_length(&vu.mem, at);
                (0..n).map(|i| { let a = ((at + i) % 1024) as usize * 4; [vu.mem[a], vu.mem[a + 1], vu.mem[a + 2], vu.mem[a + 3]] }).collect()
            };
            if list.iter().any(|c| c[0] & 0xFFFF == 2) {
                // the clip path: each draw's polygons chosen on the CPU (39.w as each polygon's commands leave it)
                let Ok((state, draws, seq, all, v8)) = nv::gpu_clip(&b, &list, &o, &vu.mem) else { return false };
                all_after = all;
                vi8_after = v8;
                if !passes.is_empty() {
                    // VU1's order, by groups of polygons none of which overlaps another (gpu_clip): the
                    // group's strips (after the polygon's state kicks), then each pass's select and strips
                    let mut obj0 = obj.clone();
                    obj0[17][2] = 1;
                    for g in &seq {
                        for &(k, first, n) in g {
                            if k == 0 {
                                items.extend(state.iter().cloned().map(Item::Kick));
                            } else {
                                items.extend(passes[k - 1].0.iter().map(|&s| Item::Kick(mem_kick(s))));
                            }
                            items.push(Item::Kick(mem_kick(423)));
                            let w = &draws[k].0[(first as usize * 3 * nv::VERT_WORDS)..((first + n) as usize * 3 * nv::VERT_WORDS)];
                            let ob = if k == 0 { obj0.clone() } else { nv::with_pass(&obj0, &passes[k - 1].1, 1) };
                            items.push(Item::Draw(prim_of(b.gif0), gs::gs::NativeDraw { key: 0, verts: Some(std::sync::Arc::new(w.to_vec())), tris: n, obj: std::sync::Arc::new(ob), idx: None }));
                        }
                    }
                    // a pass none of whose polygons drew still kicks its select (per polygon left by the clip)
                    for (k, (sels, _, _)) in passes.iter().enumerate() {
                        if draws[k + 1].1 == 0 && !state.is_empty() {
                            items.extend(sels.iter().map(|&s| Item::Kick(mem_kick(s))));
                        }
                    }
                } else {
                items.extend(state.into_iter().map(Item::Kick));
                let draw = |words: &Vec<u32>, tris: u32, obj: Vec<[u32; 4]>| {
                    (tris > 0).then(|| {
                        let d = gs::gs::NativeDraw { key: 0, verts: Some(std::sync::Arc::new(words.clone())), tris, obj: std::sync::Arc::new(obj), idx: None };
                        Item::Draw(prim_of(b.gif0), d)
                    })
                };
                // (the polygons' words are flagged drawn: 39.w is not the shader's to test here)
                let mut obj0 = obj.clone();
                obj0[17][2] = 1;
                items.extend(draw(&draws[0].0, draws[0].1, obj0.clone()));
                for ((sels, p, _), (words, tris)) in passes.iter().zip(&draws[1..]) {
                    let sel_kicks: Vec<_> = sels.iter().map(|&s| mem_kick(s)).collect();
                    items.extend(sel_kicks.into_iter().map(Item::Kick));
                    if *tris > 0 {
                        items.push(Item::Kick(mem_kick(423)));
                    }
                    items.extend(draw(words, *tris, nv::with_pass(&obj0, p, 1)));
                }
                }
            } else {
                // the state kicks before the first triangle (tag 100's re-kick)
                for c in nv::commands(&list).iter().take_while(|c| c.0 != 8) {
                    match c.0 {
                        100 => items.push(Item::Kick(mem_kick(330))),
                        104 | 112 | 82 | 102 | 6 => {}
                        _ => return false,
                    }
                }
                // the whole list's 39.w (114/116 after the triangles); vi08 1 after tag 6
                all_after = nv::all_after(&list, o.all);
                if list.iter().any(|c| c[0] & 0xFFFF == 6) {
                    vi8_after = 1;
                }
                // tag 64 (the shadow map's render) kicks behind qw 26's GIF tag
                let gif = if list.iter().any(|c| c[0] & 0xFFFF == 64) {
                    [vu.mem[104], vu.mem[105], vu.mem[106], vu.mem[107]]
                } else {
                    b.gif
                };
                // one record a vertex, each draw its drawn triangles' indices (the back-face test and 39.w on the CPU;
                // the shader's flag test then passes every one)
                let back = list.iter().any(|c| c[0] & 0xFFFF == 6);
                let (words, flags) = nv::gpu_vertices(&b, &o, back, None);
                let words = std::sync::Arc::new(words);
                let mut idx_for: Vec<(u32, std::sync::Arc<Vec<u32>>)> = vec![];
                let mut indices = |all: u32| {
                    let a = all & 0xFFFF;
                    if let Some((_, v)) = idx_for.iter().find(|x| x.0 == a) {
                        return v.clone();
                    }
                    let v = std::sync::Arc::new(nv::drawn_indices(&b, &flags, a));
                    idx_for.push((a, v.clone()));
                    v
                };
                let draw = |words: &std::sync::Arc<Vec<u32>>, idx: std::sync::Arc<Vec<u32>>, obj: Vec<[u32; 4]>| {
                    let tris = (idx.len() / 3) as u32;
                    (tris > 0).then(|| Item::Draw(prim_of(gif), gs::gs::NativeDraw { key: 0, verts: Some(words.clone()), tris, obj: std::sync::Arc::new(obj), idx: Some(idx) }))
                };
                items.extend(draw(&words, indices(o.all), obj.clone()));
                for (sels, p, all) in &passes {
                    items.extend(sels.iter().map(|&s| Item::Kick(mem_kick(s))));
                    if let nv::PassDraw::Map(t, data) = p {
                        // a specular or shadow map: its STQ and colour from the CPU (mode 3)
                        let w = std::sync::Arc::new(nv::gpu_vertices(&b, &o, back, Some((*t, &nv::map_data(data)))).0);
                        items.extend(draw(&w, indices(*all), nv::with_pass(&obj, p, *all)));
                    } else {
                        items.extend(draw(&words, indices(*all), nv::with_pass(&obj, p, *all)));
                    }
                }
            }
        } else {
            // the CPU path; and the line batches in both (their kicks to the GS, which draws lines)
            match nv::launch_all(&b, &list, &o, &vu.mem) {
                Ok((k, false, a, v8)) => {
                    all_after = a;
                    vi8_after = v8;
                    items.extend(k.into_iter().map(|k| Item::Kick(k.2)));
                }
                _ => return false,
            }
        }
        // every run ends at 873 (the E bit's delay slot): the next MSCNT resumes there; 39.w as the list left it
        vu.state.tpc = 873;
        vu.mem[39 * 4 + 3] = all_after;
        vu.state.vi[8] = vi8_after;
        self.st.launches += 1;
        self.st.native_batches += 1;
        match &mut self.gs {
            Sink::Gs(gs) => {
                for it in &items {
                    match it {
                        Item::Kick(k) => {
                            gs.path1_kick();
                            gs.gif_feed(1, k.as_flattened());
                        }
                        Item::Draw(p, d) => gs.native(*p, d),
                    }
                }
            }
            Sink::Queue(qu) => {
                for it in items {
                    qu.push(match it {
                        Item::Kick(k) => GsCmd::Kick(k),
                        Item::Draw(p, d) => GsCmd::Native(p, d),
                    });
                }
            }
        }
        true
    }
    fn direct(&mut self, words: &[u32]) {
        self.st.direct_words += words.len() as u64;
        match &mut self.gs {
            Sink::Gs(gs) => gs.gif_feed(2, words),
            Sink::Queue(q) => q.push(GsCmd::Feed(2, words.to_vec())),
        }
    }
}

/// The frame's kick groups in the order the port feeds them (op 15's record order): the camera
/// block, then each drawn visual's set-up (the lights' packet) and its kicks, each translucent
/// visual's likewise; up to a refusal.
pub fn groups<'f>(fr: &'f Frame, block: &'f [Vec<Q>]) -> (Vec<&'f [Vec<Q>]>, Option<String>) {
    let (g, why, _) = groups_split(fr, block);
    (g, why)
}

/// [`groups`], and where the alpha pass's groups start.
pub fn groups_split<'f>(fr: &'f Frame, block: &'f [Vec<Q>]) -> (Vec<&'f [Vec<Q>]>, Option<String>, usize) {
    let mut g: Vec<&[Vec<Q>]> = vec![block];
    let mut alpha = None;
    for r in &fr.recs {
        match r {
            Rec::Visual {
                setup, kicks, state: 1, ..
            } => {
                if let Some(s) = setup {
                    g.push(&s.kicks);
                }
                g.push(kicks);
            }
            Rec::Alpha { setup, kicks, .. } => {
                alpha.get_or_insert(g.len());
                g.push(setup);
                g.push(kicks);
            }
            Rec::Refused(why) => {
                let n = g.len();
                return (g, Some(why.clone()), alpha.unwrap_or(n));
            }
            _ => {}
        }
    }
    let n = g.len();
    (g, None, alpha.unwrap_or(n))
}

/// The engine's renderer state across frames.
pub struct Pipeline {
    /// (lane r1) `NATIVE_STATE_CHECK=1`'s model (made at the first one-thread feed)
    native_state: Option<Box<crate::native::state::Model>>,
    pub vif: Vif1,
    pub vu: Vu1,
    pub gs: Gs,
    pub zvid: ZVid,
    pub reloc: Reloc,
    /// op 15's flags for the pipe's walk: 1 drop what the FOV test puts all outside (RenderNode
    /// does), 2 the landmarks too. Both by default.
    pub walk_flags: u32,
    pub textures: Box<dyn TextureSource>,
    /// Keep every XGKICK packet of the last frame (for checks).
    pub keep_kicks: bool,
    pub kicks: Vec<(u32, Vec<[u32; 4]>)>,
    /// With `keep_kicks`: per group fed, where its XGKICKs start in `kicks` and whether its
    /// stream held a word this side cannot know.
    pub group_marks: Vec<(usize, bool)>,
    /// The selects the groups being fed read (the texture manager's after its last signal).
    selects: Option<Rc<Selects>>,
    /// Refusals and errors of the texture manager, counted.
    pub tex_refused: u64,
    /// The OVL1 image (the z-write packets a frame's `ref`s read).
    image: Rc<overlay::Overlay>,
    /// With `keep_kicks`, RenderWorld frames: each kick's first XGKICK in `kicks`.
    pub kick_marks: Vec<usize>,
    /// With `keep_kicks`, the last RenderWorld's op 17 trace (kind, kick, name).
    pub last_trace: Vec<(u8, usize, Option<Vec<u8>>)>,
    /// The last RenderWorld's rendered nodes (their m_frameRendered set), by name.
    pub rendered: Vec<Vec<u8>>,
    /// (lane aibody) how many RenderWorld walks have run, and whether the last one was refused (its `rendered` then
    /// a partial list): CNode::Rendered(2)'s stamps for the next frame's UpdateLODFlags.
    pub renders: u64,
    pub rendered_refused: Option<String>,
    /// Told the index of each RenderWorld kick before it is fed (a probe: which kick -- and by op
    /// 17's trace which node -- draws a pixel).
    pub kick_probe: Option<Box<dyn FnMut(usize)>>,
    /// `world_frame` runs the GS on a thread of its own ([`Pipeline::set_threaded`]).
    threaded: bool,
    /// While a GS thread runs: the GS's commands not yet sent, where they go, the thread.
    queue: Vec<GsCmd>,
    out: Option<std::sync::mpsc::Sender<Msg>>,
    worker: Option<Worker>,
    /// (lane vujit2) VIF1 and VU1 on a thread of their own too ([`Pipeline::set_vu_threaded`]), and that thread.
    vu_threaded: bool,
    vu_worker: Option<VuWorker>,
    /// (lane vu1native) `VU1_REPORT`'s profile between VU1 threads: a thread ended by a `settle()` hands it back
    /// and the next takes it on, so a report counts every frame however often the thread was restarted (it
    /// was made afresh per thread: a frame that settled printed only its last spawn's launches).
    vu_prof: Option<VuProf>,
    /// The archives' quadwords the VIF walk reads, kept across frames (`pkt::vif::Reads`: tied
    /// to one world; [`Pipeline::forget_reads`] if a world's archives are changed in place).
    reads: pkt::vif::Reads,
    /// The SEALs' state across frames.
    pub chars: CharState,
    /// `CPipe::m_doUI`: the front end's (translucent visuals drawn at once; [`pkt::frame::Frame::do_ui`]).
    pub do_ui: bool,
    /// `CCamera::m_landmark_far_plane` as `GetLandmarkFarPlane` left it (`None`: the constructor's
    /// 300, which RenderWorld's frames otherwise keep).
    pub landmark_far: Option<f32>,
    /// The frame's palette matrices for the VIF walk.
    palettes: pkt::vif::Palettes,
    /// The particle buffer the next RenderWorld draws (tick state: the caller's) and VU0's
    /// altitude-fog program its sprites run.
    pub particles: Vec<pkt::frame::PElem>,
    /// The world's clutter animation (pkt::frame::clutter), handed to each RenderWorld and back.
    pub clutter: pkt::frame::clutter::Manager,
    pub fog_prog: Option<Box<dyn pkt::frame::FogProgram + Send>>,
    /// The character sets' visible counts the next RenderWorld takes ([`pkt::frame::Frame::set_visible`]).
    pub set_visible: Option<Vec<i32>>,
}

impl Pipeline {
    /// The engine's start-up as far as VU1 and the GS go: zRndrInit (VU1's fill and microcode),
    /// zVid's initcode on PATH3, and the first frame's restore (st_core's first `zVid_Swap(false,
    /// true)`: the clear colour still the image's, black).
    pub fn new(ovl: &Overlays) -> Result<Pipeline, String> {
        let mut gs = Gs::new();
        let (vif, mut vu) = vu1init::start(ovl, &mut vu::NoHost).map_err(|e| format!("VU1's start-up: {e:?}"))?;
        // (lane vu1pipe) VU1 native: a launch runs as hand-written Rust when the image is r0001's and every
        // handler its list names is native (the header, the clip path, the common pipeline); any other (the
        // skinned mesh's 82/102 and its continuation at 1656, the map passes, the decals) runs on the
        // interpreter, the oracle. VU_NATIVE=0 the control; VU_NATIVE_CHECK=1 runs both and panics at a
        // difference; VU_NATIVE_HANDLERS=1 holds each native handler of an interpreted launch.
        vu.set_native(true);
        let zvid = ZVid::new(ovl).ok_or("zVid's packets are not in the image")?;
        gs.gif_feed(3, &zvid.init_packet());
        let mut p = Pipeline {
            vif,
            vu,
            gs,
            zvid,
            reloc: Reloc::default(),
            walk_flags: 3,
            textures: Box::new(NoTextures),
            keep_kicks: false,
            kicks: Vec::new(),
            group_marks: Vec::new(),
            selects: None,
            tex_refused: 0,
            image: Rc::new(ovl.ftscore.clone()),
            kick_marks: Vec::new(),
            last_trace: Vec::new(),
            rendered: Vec::new(),
            renders: 0,
            rendered_refused: None,
            kick_probe: None,
            native_state: None,
            threaded: false,
            queue: Vec::new(),
            out: None,
            worker: None,
            vu_threaded: false,
            vu_worker: None,
            vu_prof: None,
            reads: Default::default(),
            chars: CharState::default(),
            do_ui: false,
            landmark_far: None,
            palettes: Default::default(),
            particles: Vec::new(),
            clutter: Default::default(),
            set_visible: None,
            fog_prog: crate::vu0fog::Vu0Fog::new(ovl).map(|f| Box::new(f) as Box<dyn pkt::frame::FogProgram + Send>),
        };
        let w = p.zvid.swap(false, true);
        let mut st = FrameStats::default();
        p.feed(&w, &mut st);
        Ok(p)
    }

    /// The archive reads kept across frames dropped (a world's archives changed in place; another
    /// world drops them by itself).
    pub fn forget_reads(&mut self) {
        self.reads.clear();
    }

    /// `world_frame` with the GS (and its kick hook: the GPU back end) on a thread of its own,
    /// fed in order through a queue while this thread builds the packets and runs VIF1/VU1, and
    /// left running when `world_frame` returns: the next frame is built while the GS finishes
    /// this one (one frame ahead at most). The GS sees exactly the words, in exactly the order,
    /// the single thread gives it. While the thread runs `self.gs` is a stand-in: reach the GS
    /// through [`Pipeline::after_gs`], or [`Pipeline::settle`] first (`frame`, `set_textures`,
    /// `feed_group` and dropping the pipeline settle by themselves).
    ///
    /// # Safety
    /// `Gs` is moved to that thread and `gs.kick_hook` called there: whatever the hook captures
    /// must be safe to use from another thread (`Arc<Mutex<..>>`, not `Rc<RefCell<..>>`).
    pub unsafe fn set_threaded(&mut self, on: bool) {
        if !on {
            self.settle();
        }
        self.threaded = on;
    }

    /// (lane vujit2) With [`Pipeline::set_threaded`], VIF1 and VU1 on a thread of their own as well, between this
    /// thread and the GS's: this thread builds the packets and walks their streams, that one runs VIF1/VU1 and
    /// hands each XGKICK on to the GS thread, in the order the single thread feeds them. While it runs,
    /// `FrameStats`' VIF/VU counts (launches, XGKICKs, quadwords, pairs, DIRECT words, VU errors) and times are
    /// not counted; `keep_kicks` or a `kick_probe` keep VIF1/VU1 on this thread (their packets are read here).
    /// [`Pipeline::settle`] brings VIF1/VU1 back with the GS.
    ///
    /// # Safety
    /// As [`Pipeline::set_threaded`]'s.
    pub unsafe fn set_vu_threaded(&mut self, on: bool) {
        self.settle();
        self.vu_threaded = on;
    }

    /// Work for the GS thread after everything sent so far: through the VIF1/VU1 thread when it runs.
    fn to_gs(&mut self, m: Msg) {
        if let Some(v) = &self.vu_worker {
            let _ = v.tx.send(VMsg::Fwd(m));
        } else if let Some(w) = &self.worker {
            let _ = w.tx.send(m);
        }
    }

    /// A frame's end to the GS thread (counted: [`Pipeline::wait_gs`]).
    fn end_frame(&mut self) {
        self.send();
        self.to_gs(Msg::EndFrame);
        if let Some(w) = self.worker.as_mut() {
            w.frames += 1;
        }
    }

    /// Until the GS thread has finished all but the last frame sent (one frame in flight at most).
    fn wait_gs(&self) {
        let _t = ptimes::Span::new(ptimes::MAIN_WAIT_GS);
        if let Some(w) = &self.worker {
            let n = w.frames.saturating_sub(1);
            let (m, cv) = &*w.state;
            let mut g = m.lock().unwrap();
            // (a thread that ended -- a panic -- is joined by `settle`, which raises it)
            while g.0 < n && !w.handle.is_finished() && !self.vu_worker.as_ref().is_some_and(|v| v.handle.is_finished()) {
                g = cv.wait_timeout(g, std::time::Duration::from_millis(50)).unwrap().0;
            }
        }
    }

    fn feed(&mut self, words: &[u32], st: &mut FrameStats) -> f64 {
        if let Some(v) = &self.vu_worker {
            let _ = v.tx.send(VMsg::Words(words.to_vec()));
            return 0.0;
        }
        // (lane r1) NATIVE_STATE_CHECK=1 (one thread): the native state model takes the words first
        if crate::native::state::on() && self.out.is_none() && self.native_state.is_none() {
            self.native_state = Some(Box::new(crate::native::state::Model::new(&self.vif, &self.vu, &self.gs.regs)));
        }
        let keep = if self.keep_kicks { Some(&mut self.kicks) } else { None };
        let sink = if self.out.is_some() {
            Sink::Queue(&mut self.queue)
        } else {
            Sink::Gs(&mut self.gs)
        };
        let native = match self.native_state.as_deref_mut() {
            Some(m) if self.out.is_none() => {
                m.feed(words);
                Some(m)
            }
            _ => None,
        };
        let mut h = ToGs {
            gs: sink,
            keep,
            st,
            t_gs: 0.0,
            prof: None,
            native,
            native_pending: None,
            native_pc: 0,
        };
        self.vif.feed(words, &mut self.vu, &mut h);
        let t = h.t_gs;
        self.send();
        t
    }

    /// The queued GS commands to the GS thread (a threaded frame).
    fn send(&mut self) {
        if let Some(tx) = &self.out
            && !self.queue.is_empty()
        {
            let _ = tx.send(Msg::Cmds(std::mem::take(&mut self.queue)));
        }
    }

    /// A texture load's quadwords on PATH3 (to the GS thread in a threaded frame).
    fn path3(&mut self, q: Vec<[u32; 4]>) {
        if self.vu_worker.is_some() {
            self.to_gs(Msg::Cmds(vec![GsCmd::FeedQ(3, q)]));
        } else if self.out.is_some() {
            self.queue.push(GsCmd::FeedQ(3, q));
            self.send();
        } else {
            if let Some(m) = self.native_state.as_deref_mut() {
                m.path3(q.as_flattened());
            }
            self.gs.gif_feed(3, q.as_flattened());
        }
    }

    /// One frame: the camera `matrix` (rows; the node's m_matrix), its horizontal FOV in degrees
    /// (<= 0 the map's), the regions it may see (0 the outdoors alone). RenderWorld's FOGCOL and
    /// clear colour, the textures' uploads, the world's packets through VIF1/VU1 into the GS, then
    /// zVid_Swap(true, true): the drawn buffer displayed and the next one restored and cleared.
    pub fn frame(&mut self, world: &World, assets: &Assets, matrix: &[f32; 16], hfov: f32, regions: u32) -> FrameStats {
        self.settle();
        let mut st = FrameStats::default();
        self.kicks.clear();
        self.group_marks.clear();
        let t0 = std::time::Instant::now();
        // RenderWorld signals the world's buffer (TexPhase[0][0]) right after the camera block:
        // its selects rewritten to where the previous frame's end loaded it. The EE builds the
        // frame's packets on from there, so the frame is built with them.
        let p0 = self.textures.phase_buf(0, 0);
        if let Some(b) = p0 {
            self.textures.signal(assets, b);
        }
        self.selects = self.textures.selects();
        let sel = self.selects.clone();
        let mut fr = match Frame::new(world, assets, matrix, hfov, regions) {
            Ok(f) => f,
            Err(why) => {
                st.refused = Some(why);
                return st;
            }
        };
        fr.selects = sel.as_deref();
        let (block, _, _) = fr.render(self.walk_flags, 0, -1);
        st.t_pkt = t0.elapsed().as_secs_f64();
        // RenderWorld's prelude, GS side: the fog colour as FOGCOL and the next clear's colour
        let rgb = zvid::fog_rgb(fr.cam.fog_color(), fr.st.lens);
        let fogcol = (rgb[2] as u64) << 16 | (rgb[0] as u64 | (rgb[1] as u64) << 8);
        let t1 = std::time::Instant::now();
        let w = zvid::set_gs_reg(61, fogcol);
        let mut t_gs = self.feed(&w, &mut st);
        st.t_gs += t1.elapsed().as_secs_f64();
        self.zvid.clear_color(rgb);
        let (gr, refused, alpha_at) = groups_split(&fr, &block);
        st.refused = refused;
        for r in &fr.recs {
            match r {
                Rec::Visual { state: 1, .. } => st.visuals += 1,
                Rec::Alpha { .. } => st.alpha += 1,
                _ => {}
            }
        }
        let t2 = std::time::Instant::now();
        let before = self.reloc.unknown;
        let ng = gr.len();
        for (i, g) in gr.into_iter().enumerate() {
            if i == 1
                && let Some(b) = p0
            {
                t_gs += self.fifo(TexCmd::Signal(b), assets, &mut st, false);
            }
            if i == alpha_at {
                t_gs += self.before_alpha(assets, &mut st);
            }
            t_gs += self.feed_group(world, assets, g, &mut st);
        }
        if alpha_at >= ng {
            t_gs += self.before_alpha(assets, &mut st);
        }
        // CCoreState::Tick after RenderWorld (no HUD): FIFO_Load(TexPhase[0][0]) for the next frame
        if let Some(b) = p0 {
            t_gs += self.fifo(TexCmd::Load(b), assets, &mut st, true);
        }
        st.unknown_words = self.reloc.unknown - before;
        let w = self.zvid.swap(true, true);
        t_gs += self.feed(&w, &mut st);
        st.t_vu = t2.elapsed().as_secs_f64() - t_gs;
        st.t_gs += t_gs;
        st
    }

    /// One frame as RenderWorld draws it whole (`pkt::frame::Frame::render_world`, op 17): the
    /// camera `matrix`, its horizontal FOV (<= 0 the map's), the regions it may see. The world
    /// buffer's selects taken before the build (the EE builds ahead of the GS reaching the frame's
    /// first signal: at steady state its placement is the last frame's); the frame's kicks fed in
    /// order, each FIFO texture command acted on where its marker is (a load's chain on PATH3, the
    /// alpha buffer given the frame's list first; a signal's selects); then CCoreState::Tick's load
    /// of the world buffer for the next frame and zVid_Swap(true, true).
    pub fn world_frame(&mut self, world: &World, assets: &Assets, matrix: &[f32; 16], hfov: f32, regions: u32) -> FrameStats {
        if !self.threaded {
            return self.world_frame_on(world, assets, matrix, hfov, regions);
        }
        self.start_worker();
        // at most one frame ahead of the GS: the last frame's GS work done before this one's
        // packets go out (the previous frame's may still be under way while they are built)
        self.wait_gs();
        let mut st = self.world_frame_on(world, assets, matrix, hfov, regions);
        self.end_frame();
        let w = self.worker.as_ref().unwrap();
        // the GS's time is its thread's: the last frame it finished
        st.t_gs = w.state.0.lock().unwrap().1;
        st.t_vu = st.t_vu.max(0.0);
        st
    }

    fn start_worker(&mut self) {
        if self.worker.is_some() {
            return;
        }
        let mut stand_in = Gs::new();
        // (read by callers between their calls: the stand-in answers as the GS would)
        stand_in.rasterize = self.gs.rasterize;
        let gs = AssertSend(std::mem::replace(&mut self.gs, stand_in));
        let (tx, rx) = std::sync::mpsc::channel::<Msg>();
        let state: Arc<(Mutex<(u64, f64)>, Condvar)> = Default::default();
        let st2 = state.clone();
        let handle = std::thread::Builder::new()
            .name("gs".into())
            .spawn(move || {
                let mut gs = gs;
                let mut t_gs = 0.0;
                let dbg = std::env::var_os("PIPE_DEBUG").is_some();
                let mut by = [0f64; 4];
                let mut nby = [0u64; 4];
                loop {
                    let t_idle = std::time::Instant::now();
                    let Ok(m) = rx.recv() else { break };
                    ptimes::add(ptimes::GS_IDLE, t_idle);
                    let t_busy = std::time::Instant::now();
                    let call = matches!(m, Msg::Call(_));
                    match m {
                        Msg::Cmds(batch) => {
                            let t = std::time::Instant::now();
                            for c in batch {
                                if dbg {
                                    let k = match c {
                                        GsCmd::Kick(_) => 0,
                                        GsCmd::Feed(..) => 1,
                                        GsCmd::FeedQ(..) => 2,
                                        GsCmd::Native(..) => 3,
                                    };
                                    let t = std::time::Instant::now();
                                    c.apply(&mut gs.0);
                                    by[k] += t.elapsed().as_secs_f64();
                                    nby[k] += 1;
                                } else {
                                    c.apply(&mut gs.0);
                                }
                            }
                            t_gs += t.elapsed().as_secs_f64();
                        }
                        Msg::Call(f) => f(&mut gs.0),
                        Msg::EndFrame => {
                            if dbg {
                                eprintln!(
                                    "[pipeline] GS thread: XGKICKs {:.2} ms ({}), DIRECT {:.2} ms ({}), texture loads {:.2} ms ({}), native draws {:.2} ms ({})",
                                    by[0] * 1e3,
                                    nby[0],
                                    by[1] * 1e3,
                                    nby[1],
                                    by[2] * 1e3,
                                    nby[2],
                                    by[3] * 1e3,
                                    nby[3]
                                );
                                by = [0.0; 4];
                                nby = [0; 4];
                            }
                            let (m, cv) = &*st2;
                            let mut g = m.lock().unwrap();
                            g.0 += 1;
                            g.1 = t_gs;
                            t_gs = 0.0;
                            cv.notify_all();
                        }
                    }
                    ptimes::add(if call { ptimes::GS_CALLS } else { ptimes::GS_BUSY }, t_busy);
                }
                gs
            })
            .expect("the GS thread");
        if self.vu_threaded && !self.keep_kicks && self.kick_probe.is_none() {
            let prof0 = self.vu_prof.take();
            let vv = AssertSend((std::mem::take(&mut self.vif), std::mem::replace(&mut self.vu, Vu1::new()), prof0));
            let (vtx, vrx) = std::sync::mpsc::channel::<VMsg>();
            let gtx = tx.clone();
            let vh = std::thread::Builder::new()
                .name("vu1".into())
                .spawn(move || {
                    let vv = vv;
                    let (mut vif, mut vu, prof0) = vv.0;
                    // (lane vujit4) on this thread micro memory changes only by VIF1's MPGs (load_micro)
                    vu.set_micro_trusted(true);
                    let (mut q, mut st) = (Vec::new(), FrameStats::default());
                    // (lane vu1native) the profile the last thread handed back, else a new one
                    let mut prof = prof0.or_else(VuProf::new);
                    #[cfg(feature = "oracle")]
                    if prof.as_ref().is_some_and(|p| p.spec.is_some()) && vu.wlog.is_none() {
                        vu.wlog = Some(Vec::new());
                    }
                    // VU1_DUMP=path (with VU1_REPORT): micro memory and each pair's executions (the coverage
                    // run: block by block, not compiled) written at each report
                    // (lane vu1final) the coverage is the interpreter's: the oracle build's only
                    #[cfg(feature = "oracle")]
                    let dump = std::env::var("VU1_DUMP").ok().filter(|_| prof.is_some());
                    #[cfg(feature = "oracle")]
                    if dump.is_some() && vu.coverage.is_none() {
                        vu.coverage = Some(vec![0; 2048]);
                    }
                    loop {
                        let t_idle = std::time::Instant::now();
                        let Ok(m) = vrx.recv() else { break };
                        ptimes::add(ptimes::VU_IDLE, t_idle);
                        let t_busy = std::time::Instant::now();
                        match m {
                            VMsg::Words(w) => {
                                let t0 = prof.is_some().then(std::time::Instant::now);
                                let mut h = ToGs {
                                    gs: Sink::Queue(&mut q),
                                    keep: None,
                                    st: &mut st,
                                    t_gs: 0.0,
                                    prof: prof.as_mut(),
                                    native: None,
                                    native_pending: None,
                                    native_pc: 0,
                                };
                                vif.feed(&w, &mut vu, &mut h);
                                if let (Some(p), Some(t0)) = (prof.as_mut(), t0) {
                                    p.feed_ns += t0.elapsed().as_nanos() as u64;
                                }
                                if !q.is_empty() {
                                    let _ = gtx.send(Msg::Cmds(std::mem::take(&mut q)));
                                }
                            }
                            VMsg::Fwd(m) => {
                                if let (Some(p), Msg::EndFrame) = (prof.as_mut(), &m) {
                                    p.end_frame();
                                    #[cfg(feature = "oracle")]
                                    if let (Some(d), Some(c)) = (&dump, vu.coverage.as_ref())
                                        && p.frames % p.every == 0
                                    {
                                        let mb: Vec<u8> = vu.micro.iter().flat_map(|w| w.to_le_bytes()).collect();
                                        let cb: Vec<u8> = c.iter().flat_map(|w| w.to_le_bytes()).collect();
                                        let _ = std::fs::write(format!("{d}.{}.micro", p.frames), mb);
                                        let _ = std::fs::write(format!("{d}.{}.cov", p.frames), cb);
                                    }
                                }
                                let _ = gtx.send(m);
                            }
                        }
                        ptimes::add(ptimes::VU_BUSY, t_busy);
                    }
                    vu.set_micro_trusted(false);
                    AssertSend((vif, vu, prof))
                })
                .expect("the VU1 thread");
            self.vu_worker = Some(VuWorker { tx: vtx, handle: vh });
        }
        self.worker = Some(Worker {
            tx: tx.clone(),
            handle,
            state,
            frames: 0,
        });
        self.out = Some(tx);
    }

    /// The GS back from its thread ([`Pipeline::set_threaded`]): everything sent to it done, the
    /// thread ended, `self.gs` the GS again. Anything that reads or writes `gs` (or what its kick
    /// hook shares) outside [`Pipeline::after_gs`] calls this first; the next threaded frame
    /// starts the thread again. Nothing to do when no thread runs.
    pub fn settle(&mut self) {
        // VIF1/VU1 first: everything they were sent handed on to the GS thread before it is closed
        if let Some(v) = self.vu_worker.take() {
            drop(v.tx);
            let vv = v.handle.join().unwrap_or_else(|e| std::panic::resume_unwind(e));
            (self.vif, self.vu, self.vu_prof) = vv.0;
        }
        if let Some(w) = self.worker.take() {
            self.out = None;
            drop(w.tx);
            let gs = w.handle.join().unwrap_or_else(|e| std::panic::resume_unwind(e));
            self.gs = gs.0;
        }
    }

    /// `f` run with the GS where the frames sent so far end: on the GS thread after them in a
    /// threaded pipeline (a presenter shows the frame there while this thread builds the next),
    /// at once otherwise.
    pub fn after_gs(&mut self, f: GsCall) {
        match &self.worker {
            Some(_) => self.to_gs(Msg::Call(f)),
            None => f(&mut self.gs),
        }
    }

    fn world_frame_on(&mut self, world: &World, assets: &Assets, matrix: &[f32; 16], hfov: f32, regions: u32) -> FrameStats {
        let mut st = self.render_world_on(world, assets, matrix, hfov, regions);
        let t = std::time::Instant::now();
        let mut t_gs = 0.0;
        if let Some(b) = self.textures.phase_buf(0, 0) {
            t_gs += self.fifo(TexCmd::Load(b), assets, &mut st, true);
        }
        let w = self.zvid.swap(true, true);
        t_gs += self.feed(&w, &mut st);
        st.t_vu += t.elapsed().as_secs_f64() - t_gs;
        st.t_gs += t_gs;
        st
    }

    /// `CPipe::RenderWorld` alone (no tick's load after it, no swap), on this thread: the frame's
    /// kicks with their FIFO texture commands at their markers. The front end's frame
    /// (`CMenuState::Tick`) puts its own around it: [`Pipeline::fifo_load_phase0`] before, the
    /// 2D walks ([`Pipeline::feed_vif`], [`Pipeline::feed_path3`]) and [`Pipeline::swap`].
    ///
    /// In a threaded pipeline ([`Pipeline::set_threaded`]) these calls queue to the GS thread as
    /// `world_frame` does, the frame ending at [`Pipeline::swap`]'s flip: RenderWorld waits until
    /// the GS has finished all but the last frame sent (one frame in flight at most).
    pub fn render_world(&mut self, world: &World, assets: &Assets, matrix: &[f32; 16], hfov: f32, regions: u32) -> FrameStats {
        if self.queued() {
            self.wait_gs();
        }
        self.render_world_on(world, assets, matrix, hfov, regions)
    }

    /// The GS side of a mission call: in a threaded pipeline the GS thread started (if it is not
    /// running) and true -- the call queues to it; else the GS settled here.
    fn queued(&mut self) -> bool {
        if self.threaded {
            self.start_worker();
            true
        } else {
            self.settle();
            false
        }
    }

    /// `thePipe.FIFO_Load(TexPhase[0] buffer)`: its packet through VIF1, the chain on PATH3.
    pub fn fifo_load_phase0(&mut self, assets: &Assets) -> FrameStats {
        self.queued();
        let mut st = FrameStats::default();
        if let Some(b) = self.textures.phase_buf(0, 0) {
            self.fifo(TexCmd::Load(b), assets, &mut st, true);
        }
        st
    }

    /// FIFO_Load / FIFO_Signal of a phase's buffer (TexPhase[p][i]) outside RenderWorld: the
    /// HUD's (CCoreState::Tick).
    pub fn fifo_phase(&mut self, assets: &Assets, p: usize, i: usize, load: bool) -> FrameStats {
        self.queued();
        let mut st = FrameStats::default();
        if let Some(b) = self.textures.phase_buf(p, i) {
            self.fifo(if load { TexCmd::Load(b) } else { TexCmd::Signal(b) }, assets, &mut st, true);
        }
        st
    }

    /// `zVid_ZTestOnWriteSet(on)` outside RenderWorld (`CVisual::AlphaEnable`, CCoreState::Tick's
    /// around the HUD): one DMA reference of two quadwords to the image's packet (ZON_WRITEON /
    /// ZON_WRITEOFF), FLUSH and DIRECT 2.
    pub fn ztest_on_write(&mut self, on: bool) -> FrameStats {
        let at = if on { pkt::frame::ZON_WRITEON } else { pkt::frame::ZON_WRITEOFF };
        let mut w = vec![0x1100_0000, 0x5000_0002];
        for k in 0..2 {
            let q = self.image.at(at + 16 * k, 16).map(|b| b.to_vec()).unwrap_or_default();
            w.extend(q.chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())));
        }
        self.feed_vif(&w)
    }

    /// Words into VIF1 (a 2D kick's DMA tags' upper halves and their quadwords), on this thread.
    pub fn feed_vif(&mut self, words: &[u32]) -> FrameStats {
        self.queued();
        let mut st = FrameStats::default();
        st.vif_words = words.len() as u64;
        self.feed(words, &mut st);
        st
    }

    /// A load's GIF quadwords on PATH3 (`sceDmaSend` on the GIF channel), on this thread.
    pub fn feed_path3(&mut self, q: Vec<[u32; 4]>) {
        self.queued();
        self.path3(q);
    }

    /// `zVid_Swap(flip, restore)`: the privileged registers and the restore's packets.
    pub fn swap(&mut self, flip: bool, restore: bool) {
        let q = self.queued();
        let w = self.zvid.swap(flip, restore);
        let mut st = FrameStats::default();
        self.feed(&w, &mut st);
        // a flip ends a threaded frame (the GS's time with it)
        if q && flip {
            self.end_frame();
        }
    }

    fn render_world_on(&mut self, world: &World, assets: &Assets, matrix: &[f32; 16], hfov: f32, regions: u32) -> FrameStats {
        let mut st = FrameStats::default();
        self.kicks.clear();
        self.group_marks.clear();
        self.kick_marks.clear();
        let t0 = std::time::Instant::now();
        let p0 = self.textures.phase_buf(0, 0);
        if let Some(b) = p0 {
            self.textures.signal(assets, b);
        }
        self.selects = self.textures.selects();
        let sel = self.selects.clone();
        let mut fr = match Frame::new(world, assets, matrix, hfov, regions) {
            Ok(f) => f,
            Err(why) => {
                st.refused = Some(why);
                return st;
            }
        };
        fr.selects = sel.as_deref();
        fr.do_ui = self.do_ui;
        if let Some(f) = self.landmark_far {
            // the camera's GetLandmarkFarPlane (the menu's start-up): Update again with it
            fr.cam.landmark_far = f;
            fr.cam.update();
            fr.cam.set_camera_regions(regions);
        }
        fr.in_view = std::mem::take(&mut self.chars.in_view);
        fr.palettes = std::mem::take(&mut self.chars.palettes);
        fr.lods = std::mem::take(&mut self.chars.lods);
        fr.st.clip_word = self.chars.clip_word;
        fr.particles = std::mem::take(&mut self.particles);
        fr.clutter = std::mem::take(&mut self.clutter);
        fr.fog_prog = self.fog_prog.take();
        fr.set_visible = self.set_visible.take();
        let wf = fr.render_world();
        self.clutter = std::mem::take(&mut fr.clutter);
        self.fog_prog = fr.fog_prog.take();
        self.chars.clip_word = wf.clip_word;
        self.chars.in_view = wf.in_view.clone();
        self.chars.palettes = wf.palettes.clone();
        self.chars.lods = wf.lods.clone();
        self.palettes = wf.palettes.clone();
        st.t_pkt = t0.elapsed().as_secs_f64();
        st.refused = wf.refused.clone();
        st.world_result = wf.result;
        self.rendered = wf.rendered.clone();
        self.renders += 1;
        self.rendered_refused = wf.refused.clone();
        if self.keep_kicks {
            self.last_trace = wf.trace.clone();
        }
        st.visuals = wf.trace.iter().filter(|e| e.0 == 6).count() as u32;
        st.alpha = wf.trace.iter().filter(|e| e.0 == 7).count() as u32 - st.visuals;
        // the next restore's clear colour: RenderWorld's fog colour
        let rgb = zvid::fog_rgb(fr.cam.fog_color(), fr.st.lens);
        self.zvid.clear_color(rgb);
        let t2 = std::time::Instant::now();
        let mut t_gs = 0.0;
        let mut at = 0;
        let img = self.image.clone();
        // framecode as zVid holds it (patched in place: zVid_FrameRestore's reference reads it)
        let fc = self.zvid.framecode.clone();
        let read = |a: u32| {
            if (zvid::FRAMECODE..zvid::FRAMECODE + 16 * fc.len() as u32).contains(&a) && a % 16 == 0 {
                return Some(fc[((a - zvid::FRAMECODE) / 16) as usize]);
            }
            img.at(a, 16)
                .map(|b| std::array::from_fn(|i| u32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap())))
        };
        let mut cmds = wf.cmds.iter().peekable();
        while at < wf.kicks.len() {
            let end = cmds.peek().map(|c| c.1 + 1).unwrap_or(wf.kicks.len());
            for k in at..end {
                if self.keep_kicks {
                    self.kick_marks.push(self.kicks.len());
                }
                if let Some(p) = self.kick_probe.as_mut() {
                    p(k);
                }
                t_gs += self.feed_kicks(world, assets, &wf.kicks[k..k + 1], &read, &mut st);
            }
            at = end;
            if let Some(&&(c, _)) = cmds.peek() {
                cmds.next();
                let t = std::time::Instant::now();
                match c {
                    pkt::frame::TexCmd::LoadSet(b, slot) => {
                        self.textures.setup_set(b, slot);
                        let q = self.textures.load(assets, b);
                        st.tex_qw += q.len() as u64;
                        self.path3(q);
                    }
                    pkt::frame::TexCmd::SignalSet(b) => {
                        self.textures.signal(assets, b);
                        self.selects = self.textures.selects();
                    }
                    pkt::frame::TexCmd::Load(p, i) => {
                        if let Some(b) = self.textures.phase_buf(p, i) {
                            if p == 11 {
                                self.textures.frame_alpha(assets, b, &wf.alpha_textures);
                            }
                            let q = self.textures.load(assets, b);
                            if std::env::var_os("MSTART_TEXCMD").is_some() {
                                let dbps: Vec<String> = q
                                    .iter()
                                    .filter(|w| w[2] == 0x50)
                                    .take(400)
                                    .map(|w| format!("{:x}", w[1] & 0x3FFF))
                                    .collect();
                                eprintln!(
                                    "[texcmd] Load({p}, {i}) buffer {b}: {} quadwords; BITBLTBUF {} {:?}",
                                    q.len(),
                                    dbps.len(),
                                    &dbps[..dbps.len().min(6)]
                                );
                            }
                            st.tex_qw += q.len() as u64;
                            self.path3(q);
                        }
                    }
                    pkt::frame::TexCmd::Signal(p, i) => {
                        if (p, i) != (0, 0)
                            && let Some(b) = self.textures.phase_buf(p, i)
                        {
                            self.textures.signal(assets, b);
                            self.selects = self.textures.selects();
                        }
                    }
                }
                t_gs += t.elapsed().as_secs_f64();
            }
        }
        st.t_vu = t2.elapsed().as_secs_f64() - t_gs;
        st.t_gs += t_gs;
        st
    }

    /// Kicks walked into their VIF1 stream (the image read for its own addresses), pointers made
    /// concrete, fed.
    fn feed_kicks(&mut self, world: &World, assets: &Assets, k: &[Vec<Q>], img: pkt::vif::Image, st: &mut FrameStats) -> f64 {
        st.groups += 1;
        let pal = (!self.palettes.is_empty()).then_some(&self.palettes);
        let Ok(stream) = pkt::vif::stream_cached_pal(world, assets, k, self.selects.as_deref(), Some(img), &mut self.reads, pal) else {
            return 0.0;
        };
        let words: Vec<u32> = stream.iter().map(|w| self.reloc.concrete(*w)).collect();
        st.vif_words += words.len() as u64;
        self.feed(&words, st)
    }

    /// RenderWorld between the world and the alpha pass, with no character sets (the frame has
    /// none: op 15's walk draws no meshes) and no common set or delayed node: `frame ^= 1` (now
    /// 1), FIFO_Load of the common buffer TexPhase[2][0], of the alpha buffer TexPhase[11][1] (its
    /// dynamic list the frame's alpha textures, light map, overlay and decals: none are modelled,
    /// so its list is the one LoadWorld's Flush left, empty), of HUD1 TexPhase[12][0]; then
    /// FIFO_Signal of the alpha buffer.
    fn before_alpha(&mut self, assets: &Assets, st: &mut FrameStats) -> f64 {
        let mut t = 0.0;
        for (ph, i) in [(2, 0), (11, 1), (12, 0)] {
            if let Some(b) = self.textures.phase_buf(ph, i) {
                t += self.fifo(TexCmd::Load(b), assets, st, true);
            }
        }
        if let Some(b) = self.textures.phase_buf(11, 1) {
            t += self.fifo(TexCmd::Signal(b), assets, st, true);
        }
        t
    }

    /// A FIFO texture command: its packet through VIF1 (the empty GIF tag's PRIM write), then
    /// what the interrupt does at its marker -- a load's chain on PATH3, a signal's selects.
    /// `apply`: a signal's selects taken for the groups fed after it (the frame-start signal's
    /// were taken before the frame was built).
    fn fifo(&mut self, c: TexCmd, assets: &Assets, st: &mut FrameStats, apply: bool) -> f64 {
        let t = std::time::Instant::now();
        self.feed(&FIFO_PACKET, st);
        match c {
            TexCmd::Load(b) => {
                let q = self.textures.load(assets, b);
                st.tex_qw += q.len() as u64;
                self.path3(q);
            }
            TexCmd::Signal(b) => {
                if apply {
                    self.textures.signal(assets, b);
                    self.selects = self.textures.selects();
                }
            }
        }
        t.elapsed().as_secs_f64()
    }

    /// The texture manager installed, and the world's buffer loaded as the tick before the
    /// first frame leaves it (CCoreState::Tick ends each frame with FIFO_Load(TexPhase[0][0])).
    pub fn set_textures(&mut self, src: Box<dyn TextureSource>, assets: &Assets) {
        self.settle();
        self.textures = src;
        if let Some(b) = self.textures.phase_buf(0, 0) {
            let mut st = FrameStats::default();
            self.fifo(TexCmd::Load(b), assets, &mut st, true);
        }
    }

    /// One kick group (`groups`' order) walked into its VIF1 stream, its pointers made
    /// concrete, fed to VIF1/VU1 and the GS. The seconds the GS took.
    pub fn feed_group(&mut self, world: &World, assets: &Assets, g: &[Vec<Q>], st: &mut FrameStats) -> f64 {
        self.settle();
        st.groups += 1;
        let Ok(stream) = pkt::vif::stream_sel(world, assets, g, self.selects.as_deref()) else {
            // a tag or address the walk does not take: the port's walk refuses it too (op 15's
            // status -1/-2) and feeds nothing
            if self.keep_kicks {
                self.group_marks.push((self.kicks.len(), false));
            }
            return 0.0;
        };
        if self.keep_kicks {
            self.group_marks.push((self.kicks.len(), stream.contains(&Word::Unknown)));
        }
        let words: Vec<u32> = stream.iter().map(|w| self.reloc.concrete(*w)).collect();
        st.vif_words += words.len() as u64;
        self.feed(&words, st)
    }

    /// The displayed frame's rectangle (DISPFB2/DISPLAY2 as the swap left them).
    pub fn display(&self) -> Option<gs::display::DisplayRect> {
        gs::display::rect(&self.zvid.privr)
    }
}

impl Drop for Pipeline {
    /// The GS (and its kick hook) back on this thread before they are dropped.
    fn drop(&mut self) {
        self.settle();
    }
}

/// (lane r0) `PIPE_TIMES=1`: where the threaded pipeline's threads spend a frame -- each worker's time waiting for
/// work and busy on it, the caller's waits -- summed for [`ptimes::report`]. Wall-clock, cheap enough to leave on.
pub mod ptimes {
    use std::sync::atomic::{AtomicU64, Ordering};
    pub const GS_IDLE: usize = 0;
    pub const GS_BUSY: usize = 1;
    /// the GS thread's `after_gs` calls (a presenter, the post sample's peek, a flush and poll)
    pub const GS_CALLS: usize = 2;
    pub const VU_IDLE: usize = 3;
    pub const VU_BUSY: usize = 4;
    /// the caller in `wait_gs` (one frame in flight)
    pub const MAIN_WAIT_GS: usize = 5;
    /// the caller's own spans, named by the caller (`add_named`)
    pub const USER0: usize = 6;
    pub const N: usize = 14;
    const NAMES: [&str; 6] = [
        "GS thread idle",
        "GS thread busy (commands)",
        "GS thread busy (after_gs calls)",
        "VU1 thread idle",
        "VU1 thread busy",
        "caller waiting in wait_gs",
    ];
    static T: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];
    static USER: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());

    pub fn on() -> bool {
        static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *V.get_or_init(|| std::env::var_os("PIPE_TIMES").is_some_and(|v| v != "0"))
    }
    pub fn add(k: usize, since: std::time::Instant) {
        if on() {
            T[k].fetch_add(since.elapsed().as_nanos() as u64, Ordering::Relaxed);
        }
    }
    /// a caller's span under `name` (up to 8 names)
    pub fn add_named(name: &'static str, since: std::time::Instant) {
        if !on() {
            return;
        }
        let mut u = USER.lock().unwrap();
        let i = match u.iter().position(|&n| n == name) {
            Some(i) => i,
            None if u.len() < N - USER0 => {
                u.push(name);
                u.len() - 1
            }
            None => return,
        };
        drop(u);
        T[USER0 + i].fetch_add(since.elapsed().as_nanos() as u64, Ordering::Relaxed);
    }
    pub struct Span(usize, std::time::Instant);
    impl Span {
        pub fn new(k: usize) -> Span {
            Span(k, std::time::Instant::now())
        }
    }
    impl Drop for Span {
        fn drop(&mut self) {
            add(self.0, self.1);
        }
    }
    /// The sums per frame over `frames`, printed (stderr) and cleared.
    pub fn report(frames: u64) {
        if !on() {
            return;
        }
        let n = frames.max(1) as f64;
        for (k, name) in NAMES.iter().enumerate() {
            eprintln!(
                "[pipe] {name:<34} {:>8.2} ms a frame",
                T[k].swap(0, Ordering::Relaxed) as f64 / n * 1e-6
            );
        }
        for (i, name) in USER.lock().unwrap().iter().enumerate() {
            eprintln!(
                "[pipe] caller: {name:<26} {:>8.2} ms a frame",
                T[USER0 + i].swap(0, Ordering::Relaxed) as f64 / n * 1e-6
            );
        }
    }
}
