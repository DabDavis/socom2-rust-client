//! (lane r1, R1b) The GS state a batch draws with, without VU1: a register-only GS fed with what a frame sends
//! the GS other than VU1's triangles, with VIF1 replaying the frame's own words (`Vif1::no_run`):
//! - PATH2 (VIF1's DIRECT words) and PATH3 (the texture loads);
//! - every launch at pc 0 (the object headers and the texture selects) RUN by the native VU1 as the game runs it
//!   (`vu::native::vu1::head`, ~150 pairs): its kicks (a select's: the GIF at 423, then +1..+8 copied to
//!   330..337 and kicked) to the model's GS, and the command list it copies to 340 kept;
//! - no geometry batch (an MSCNT resuming at 873) run: only the kicks its list makes before the triangles, in
//!   list order -- tag 10's of the clipped polygon's GIF tag (423), tag 100's re-kick of the select (330).
//!
//! What the map passes (114-120) kick after the triangles is not modelled: the next batch's tag 100 restores the
//! select before its own triangles, which is why the state still agrees.
//!
//! `NATIVE_STATE_CHECK=1` (the pipeline on one thread: `VIEW_THREADS=0`; `NATIVE_STATE_LISTS=1` prints the
//! first differing batches' command lists) holds it: the same words go through
//! this model first, which queues its registers at each geometry batch's launch; the exact path compares its
//! GS's own registers -- as every earlier kick, VU1's included, left them -- just before the batch's first kick
//! that is neither 330 nor 423 (where its triangles start), register by register, and drops the queued entry of
//! a batch that kicked nothing (every triangle culled). Each header launch's kicks are compared too. A register that differs is state VU1's programs send
//! that this model does not -- counted per register ([`report`]), never patched over.

use gs::gs::{Gs, Regs};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;
use vu::{Vif1, VifHost, Vu1};

pub fn on() -> bool {
    static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *V.get_or_init(|| std::env::var_os("NATIVE_STATE_CHECK").is_some_and(|v| v != "0"))
}

/// The registers a draw's context reads (both contexts where there are two), by name.
fn state(r: &Regs) -> Vec<(&'static str, u64)> {
    let mut v = vec![
        ("prmode", r.prmode),
        ("prmodecont", r.prmodecont),
        ("texclut", r.texclut),
        ("texa", r.texa),
        ("fogcol", r.fogcol),
        ("dimx", r.dimx),
        ("dthe", r.dthe),
        ("colclamp", r.colclamp),
        ("pabe", r.pabe),
    ];
    for (c, n) in [(0usize, "_1"), (1, "_2")] {
        let _ = n;
        let pick: [(&'static str, u64); 10] = [
            (["tex0_1", "tex0_2"][c], r.tex0[c]),
            (["tex1_1", "tex1_2"][c], r.tex1[c]),
            (["clamp_1", "clamp_2"][c], r.clamp[c]),
            (["xyoffset_1", "xyoffset_2"][c], r.xyoffset[c]),
            (["scissor_1", "scissor_2"][c], r.scissor[c]),
            (["alpha_1", "alpha_2"][c], r.alpha[c]),
            (["test_1", "test_2"][c], r.test[c]),
            (["fba_1", "fba_2"][c], r.fba[c]),
            (["frame_1", "frame_2"][c], r.frame[c]),
            (["zbuf_1", "zbuf_2"][c], r.zbuf[c]),
        ];
        v.extend(pick);
    }
    v
}

/// The native model: VIF1 with no runs, its VU1 memory, a register-only GS, the queued snapshots.
pub struct Model {
    vif: Vif1,
    vu: Vu1,
    gs: Gs,
    queue: VecDeque<Vec<(&'static str, u64)>>,
    last_list: Vec<u32>,
    /// each header launch's kicks (address, words), for the exact path's to be compared with
    hkicks: VecDeque<Vec<(u32, Vec<u32>)>>,
    hk_equal: u64,
    hk_differ: u64,
}

struct Host<'a> {
    gs: &'a mut Gs,
    queue: &'a mut VecDeque<Vec<(&'static str, u64)>>,
    hkicks: &'a mut VecDeque<Vec<(u32, Vec<u32>)>>,
}

fn kick(gs: &mut Gs, mem: &[u32], at: u32) {
    let n = vu::kick_length(mem, at);
    let words: Vec<u32> = (0..n).flat_map(|i| (0..4).map(move |k| ((at + i) % 1024 * 4 + k) as usize)).map(|i| mem[i]).collect();
    gs.gif_feed(1, &words);
}

impl VifHost for Host<'_> {
    fn before_launch(&mut self, vu: &mut Vu1, pc: u32) {
        if pc == 0 {
            // the object header and the texture selects (pc 0): run as the game runs it -- the native VU1, ~150
            // pairs -- its kicks (a select's 423 and 330) to the model's GS, the command list it copies to 340 kept
            if let Ok(r) = vu.run(0) {
                self.hkicks.push_back(r.kicks.iter().map(|k| (k.qw, k.data.as_flattened().to_vec())).collect());
                for k in &r.kicks {
                    self.gs.path1_kick();
                    self.gs.gif_feed(1, k.data.as_flattened());
                }
            }
        } else if pc == 873 {
            // a geometry batch, no VU1 run: the kicks its list makes before the triangles, in order -- tag 10's of the
            // clipped polygon's GIF tag (423), tag 100's re-kick of the select (330)
            // (the list walked as VU1 walks it: a detail pass's inline data is not a command)
            let list = super::vertex::commands(&super::vertex::read_list(&vu.mem));
            let draw = |t: &u32| matches!(t, 40 | 42 | 44 | 64);
            for t in list.iter().map(|c| c.0).take_while(|t| !draw(t)) {
                match t {
                    10 => kick(self.gs, &vu.mem, 423),
                    100 => kick(self.gs, &vu.mem, 330),
                    _ => {}
                }
            }
            self.queue.push_back(state(&self.gs.regs));
        }
        // every live run ends at 873 (the E bit's delay slot): the next MSCNT resumes there
        vu.state.tpc = 873;
    }
    fn direct(&mut self, words: &[u32]) {
        self.gs.gif_feed(2, words);
    }
}

#[derive(Default)]
struct Counts {
    batches: u64,
    equal: u64,
    differ: BTreeMap<&'static str, u64>,
    unmatched: u64,
    undrawn: u64,
    first: BTreeMap<&'static str, String>,
}
static COUNTS: Mutex<Option<Counts>> = Mutex::new(None);
static HK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static HK_EQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static HK_UNMATCHED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl Model {
    /// The model starting from the exact path's VIF1, VU1 and GS registers as they stand (the start-up's: 423's
    /// tag, zVid's COLCLAMP/PRMODECONT/TEXA).
    pub fn new(vif: &Vif1, vu: &Vu1, regs: &Regs) -> Model {
        let mut v = Vu1::new();
        v.mem.copy_from_slice(&vu.mem);
        v.micro.copy_from_slice(&vu.micro);
        v.code_changed();
        v.set_native(true);
        v.state = vu.state;
        let mut f = vif.clone();
        f.no_run = true;
        let mut gs = Gs::new();
        gs.regs = regs.clone();
        Model {
            vif: f,
            vu: v,
            gs,
            queue: VecDeque::new(),
            last_list: vec![],
            hkicks: VecDeque::new(),
            hk_equal: 0,
            hk_differ: 0,
        }
    }
    /// A feed's words, ahead of the exact path's.
    pub fn feed(&mut self, words: &[u32]) {
        let mut h = Host {
            gs: &mut self.gs,
            queue: &mut self.queue,
            hkicks: &mut self.hkicks,
        };
        self.vif.feed(words, &mut self.vu, &mut h);
    }
    /// PATH3's quadwords (the texture loads), as the exact path's GS gets them.
    pub fn path3(&mut self, words: &[u32]) {
        self.gs.gif_feed(3, words);
    }
    /// A batch launch of the exact path's that kicked nothing past its select (every triangle culled): its queued
    /// state dropped unseen.
    pub fn skip(&mut self) {
        self.queue.pop_front();
        COUNTS.lock().unwrap().get_or_insert_with(Counts::default).undrawn += 1;
    }

    /// At the exact path's header launch (pc 0): its kicks against the model's.
    pub fn compare_header(&mut self, kicks: &[(u32, Vec<u32>)]) {
        let Some(ours) = self.hkicks.pop_front() else {
            HK_UNMATCHED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return;
        };
        HK.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if ours == kicks {
            HK_EQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            self.hk_equal += 1;
        } else {
            self.hk_differ += 1;
            if self.hk_differ <= 3 {
                let f = |k: &[(u32, Vec<u32>)]| k.iter().map(|(a, w)| format!("@{a} {} qw {:08x?}", w.len() / 4, &w[..w.len().min(8)])).collect::<Vec<_>>();
                eprintln!("[native] header launch {} kicks differ: native {:?} exact {:?}", self.hk_equal + self.hk_differ, f(&ours), f(kicks));
            }
        }
    }
    pub fn header_counts(&self) -> (u64, u64) {
        (self.hk_equal, self.hk_differ)
    }

    /// At the exact path's batch launch: its GS's registers against the model's queued ones (`list`: the exact
    /// VU1's command list, for the report).
    pub fn compare(&mut self, exact: &Regs, list: &[u32]) {
        let prev = std::mem::replace(&mut self.last_list, list.to_vec());
        let mut g = COUNTS.lock().unwrap();
        let c = g.get_or_insert_with(Counts::default);
        c.batches += 1;
        let Some(ours) = self.queue.pop_front() else {
            c.unmatched += 1;
            return;
        };
        let theirs = state(exact);
        let mut same = true;
        for ((n, a), (_, b)) in ours.iter().zip(&theirs) {
            if a != b {
                if same && c.batches - c.equal <= 6 && std::env::var_os("NATIVE_STATE_LISTS").is_some() {
                    eprintln!("[native] batch {} differs ({n} native {a:#x} exact {b:#x}): previous list {prev:?}, this list {list:?}", c.batches);
                }
                same = false;
                *c.differ.entry(n).or_default() += 1;
                c.first.entry(n).or_insert_with(|| format!("batch {}: native {a:#x}, exact {b:#x}", c.batches));
            }
        }
        if same {
            c.equal += 1;
        }
    }
}

/// The counts since the start, printed (stderr).
pub fn report() {
    if !on() {
        return;
    }
    let g = COUNTS.lock().unwrap();
    let Some(c) = g.as_ref() else { return };
    eprintln!(
        "[native] state check: {} batches drawn, {} with every state register equal, {} unmatched; {} batches drew nothing",
        c.batches, c.equal, c.unmatched, c.undrawn
    );
    let o = std::sync::atomic::Ordering::Relaxed;
    eprintln!("[native] header launches: {} compared, {} with equal kicks, {} unmatched", HK.load(o), HK_EQ.load(o), HK_UNMATCHED.load(o));
    for (n, k) in &c.differ {
        eprintln!("[native]   {n:<12} differs at {k} batches (first: {})", c.first[n]);
    }
}
