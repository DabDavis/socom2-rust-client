//! The mission's ZAnim (lane M9): `ui::exec`'s interpreter over the mission's sets -- the map's
//! `MZANIM.ZAR` ("mission") and `RUN/CZANIM.ZAR` ("common"), loaded and started as
//! `CMission::ZAnimLoad` / `CMission::Start` do -- on the world's nodes ([`MHost`]: the world tree,
//! its models, the anims' instances), run each frame with the scheduler's dT and held to the port's
//! `[fe] C` record (`PLAT_ZANIM_TRACE=4`) line for line.
//!
//! What this side does not run yet is the record's, and counted as such ([`Stats::fed`]): a command
//! type no handler here models (the AI's command set -- GOTO, ANIMATE, HOLD, INSTATE ...; the
//! HUD's, the camera's) takes its result from the record's line for the same anim, sequence,
//! offset and type (and, where the record has its `[fe] R` line, the dT it left and the record's
//! bytes as the tick wrote them); an anim the game's code activates (not a script's
//! CALL_ANIMATION: LoadLensFx, the SEALs' ripples, the camera's lens effects) is activated when the
//! record first ticks it; a valve the game's code sets is set where the record's `[fe] v` lines
//! show it (records made before those lines: never). A line that differs in anim, sequence,
//! offset or type is a divergence: the run stops there and says so.
//!
//! Computed: the core commands (`ui::exec`), and here IRIS_EFFECT ([`PipeEffect`]: the pipe's
//! post effect, whose tick [`PipeEffect::tick`] is CPipeEffect::Tick), PARTICLE_SOURCE and WIND
//! (lane M10), and ai::INREGION (lane M11: CTRegion::Tick over `sim::aimap`'s regions, the
//! entities' m_mapLoc by CAiMaps::GetLocation from the record's census -- [`Census`]).

use std::collections::BTreeMap;

use gamez::node::Node;
use ui::exec::{self, Host, NodeId, Zanim};
pub use crate::mzfree::Free;

/// (lane n37) entity_tick's priority: the free walk's band ends below it ([`Mission::late_band`]).
pub const LATE_PRIORITY: f32 = 4.6;

/// Where a node of the host's table is.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    /// In the world's tree: the child indices from the world's root (empty: the world).
    World(Vec<usize>),
    /// A model of the assets (`CWorld::GetModel`): its library and index.
    Model((usize, usize)),
    /// An anim's instance not (yet) in the world: the loose node `k`, then the path below it.
    Loose(usize, Vec<usize>),
    /// A node of the game's this side has no tree for (the camera): its name.
    Named(Vec<u8>),
}

/// The host's node table and the instances it made.
#[derive(Clone, Debug, Default)]
pub struct Nodes {
    pub places: Vec<Place>,
    pub loose: Vec<Option<Node>>,
    /// World children this side added (an instance's root: the viewer gives each its grid cells).
    pub added: Vec<usize>,
    /// The nodes the game's code places each frame and this side does not (`Named`): their
    /// matrices, fed.
    pub named: BTreeMap<Vec<u8>, [f32; 16]>,
    /// Lane M13: world children an anim took out of the world again (its root, at State(5 | 1));
    /// kept in the tree (the places index it), not compared, not drawn.
    pub detached: std::collections::BTreeSet<usize>,
    /// Lane M13: a game node's chain of local matrices (root first), for TransformToWorld.
    pub chains: BTreeMap<Vec<u8>, Vec<[f32; 16]>>,
    /// Lane M14: a game node's box (`[ms] Ab`: GetBBox at the activation that handed it), and the
    /// game nodes an OBJECT_MOTION ground test moves here (their matrices computed, not fed).
    pub bboxes: BTreeMap<Vec<u8>, [f32; 6]>,
    pub moved: std::collections::BTreeSet<Vec<u8>>,
    /// Lane M15: game nodes whose `[fe] Tc` chain is their own matrix alone though it never
    /// reached the world (a pickup's box not in the world's tree: BuildMTW its matrix).
    pub own_only: std::collections::BTreeSet<Vec<u8>>,
    /// (lane n50) A SEAL's parts under its stand-in node (`#seal_ai<i>/<part>`: the body's root part's node's parent,
    /// which CZBodyAnimBlend::CallbackTick hands its archive anims as their root): the ones an anim looked up
    /// (`FindChild(name, true)`), their matrices moved each frame to where the body put them.
    pub parts_asked: std::collections::BTreeSet<Vec<u8>>,
}

impl Nodes {
    pub(crate) fn id(&mut self, p: Place) -> NodeId {
        if let Some(i) = self.places.iter().position(|q| *q == p) {
            return i;
        }
        self.places.push(p);
        self.places.len() - 1
    }
}

/// `CNode::FindChild(name, true)`: among the children, then below each in turn.
fn find_child(n: &Node, name: &[u8], path: &mut Vec<usize>) -> bool {
    if let Some(i) = n.children.iter().position(|c| c.name == name) {
        path.push(i);
        return true;
    }
    for (i, c) in n.children.iter().enumerate() {
        path.push(i);
        if find_child(c, name, path) {
            return true;
        }
        path.pop();
    }
    false
}

fn at<'n>(mut n: &'n Node, path: &[usize]) -> Option<&'n Node> {
    for &i in path {
        n = n.children.get(i)?;
    }
    Some(n)
}

fn at_mut<'n>(mut n: &'n mut Node, path: &[usize]) -> Option<&'n mut Node> {
    for &i in path {
        n = n.children.get_mut(i)?;
    }
    Some(n)
}

/// A row-major 4x4 product (a * b), the translation in the last row.
fn mul(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut o = [0.0; 16];
    for r in 0..4 {
        for c in 0..4 {
            o[r * 4 + c] = a[r * 4] * b[c] + a[r * 4 + 1] * b[4 + c] + a[r * 4 + 2] * b[8 + c] + a[r * 4 + 3] * b[12 + c];
        }
    }
    o
}

/// BuildMTW over a chain of local matrices (root first): the leaf's through each parent's.
pub fn chain_product(c: &[[f32; 16]]) -> [f32; 16] {
    let mut m = *c.last().unwrap_or(&crate::particles::IDENTITY);
    for p in c.iter().rev().skip(1) {
        m = mul(&m, p);
    }
    m
}

/// BuildMTW of a host node: its matrix through each parent's, the world's own last; a `Named`
/// node's matrix as fed.
pub fn node_world_matrix(tree: &Node, nodes: &Nodes, n: NodeId) -> Option<[f32; 16]> {
    match nodes.places.get(n)? {
        Place::Named(k) => nodes.named.get(k).copied(),
        Place::World(p) => {
            let mut m = at(tree, p)?.matrix();
            for d in (0..p.len()).rev() {
                let parent = at(tree, &p[..d])?;
                if d == 0 {
                    break;
                }
                m = mul(&m, &parent.matrix());
            }
            Some(m)
        }
        _ => None,
    }
}

/// One line of the record's ZAnim trace (`[fe] C`), with its `[fe] R` when the record has them.
#[derive(Clone, Debug, PartialEq)]
pub struct RecLine {
    pub anim: String,
    pub seq: usize,
    pub pc: usize,
    pub ty: u16,
    pub done: bool,
    /// The record's task (`[fe] T`, by its index in the walk) the line ran in, when it has them.
    pub task: Option<usize>,
    /// `[fe] R`: the dT given and left, the sequence's header words, the record's words.
    pub r: Option<(f32, f32, [u32; 7], Vec<u32>)>,
}

impl RecLine {
    pub fn key(&self) -> String {
        format!("{} {} {} {:x} {}", self.anim, self.seq, self.pc, self.ty, self.done as u8)
    }
}

/// One scheduler walk of the record: its lines, the tasks it ticked (`[fe] T`), the valves
/// the game set before each task (`[fe] v`), and the world frame it preceded.
#[derive(Clone, Debug, Default)]
pub struct RecFrame {
    /// `[ms] Wt <n>`: zVid.frameNumber of the RenderWorld after the walk.
    pub frame: u32,
    /// The walk's dT: the `[fe] T` lines', else `[ms] Wt`'s.
    pub dt: f32,
    /// `[ms] Wt`'s dT (the ripples ticked: the mission not paused).
    pub wt: Option<f32>,
    /// Whether the scheduler walked the anims before this frame (a paused frame's did not).
    pub walked: bool,
    pub lines: Vec<RecLine>,
    /// `[fe] T`: each task's anim, dT and paused flag, in the walk's order; for each, the `[fe] v`
    /// lines before it.
    pub tasks: Vec<(String, f32, bool, Vec<(String, i32)>)>,
    /// Each `[fe] T`'s anim state (2: activated since the last walk, its ActivateBegin pending).
    pub task_state: Vec<u8>,
    /// Lane M13: each `[fe] T`'s anim pointer (0 in records before it) and its node arguments as
    /// the task found them (`[fe] Ta`: type, node pointer, world matrix).
    pub task_ptr: Vec<u32>,
    pub task_nodes: Vec<Vec<(u8, u32, String, [f32; 16])>>,
    /// Lane M14: each task's node arguments' chains (`[fe] Tc`: the node, whether the walk reached
    /// the world's node, its matrix then each parent's -- the leaf's first).
    pub task_chains: Vec<Vec<(u32, bool, Vec<[f32; 16]>)>>,
    /// Lane M14: the game activations' node boxes (`[ms] Ab`: the node, min and max).
    pub ab: Vec<(u32, [f32; 6])>,
    /// Lane M13: `[ms] T` (PLAT_MS_TREES: each SEAL's tree after the last world frame) -- the chain
    /// of local matrices (root first) down to each node named as a game activation's node argument
    /// was named: the root's name, the node's, the chain.
    pub chains: Vec<(String, String, Vec<[f32; 16]>)>,
    /// The next frame's (`chains` of the trees after this walk): a task late in the walk sees the
    /// pose the SEALs' ticks of this pass made.
    pub chains_next: Vec<(String, String, Vec<[f32; 16]>)>,
    /// Lane M13: the game's activations with arguments (`[ms] Aa`) since the last world frame.
    pub aa: Vec<AaLine>,
    /// `[fe] v` lines after the walk's last task (before the next walk's first).
    pub valves_after: Vec<(String, i32)>,
    /// Lane M14: the lodLevel the frame's zVid_Swap set (SetDynamicLOD, between the walk and
    /// RenderWorld -- before this frame's Particle::Tick): a `[fe] v lodLevel` line after the
    /// frame's `[ms] W` and before the next task. Its `Instance::ageFactor` ages the frame's
    /// particles; the value comes from the host's frame time (the port's dropped frame), fed.
    pub lod_swap: Option<i32>,
    /// `[ms] I` (lane M8): the world's ZAnim instances before RenderWorld: per node (depth, name,
    /// active, opacity bits, matrix bits).
    pub zinst: Vec<(usize, String, bool, u32, [u32; 16])>,
    /// `[ms] Ep` (lane M9): the ring, the frame time, the effect's words before and after its tick.
    pub ep: Option<EpLine>,
    /// `[ms] E` (lane M4): the pipe's words 0x6D0.. (the effect's colour: mode, rgba, the ALPHA
    /// word's halves) and the brightness ring (index, 16 floats).
    pub e: Option<([u32; 4], i32, [f32; 16])>,
    /// `[pt] M` (lane M9): each Particle::Source::Tick of the frame's CCoreState tick (after the
    /// walk and RenderWorld).
    pub pt: Vec<PtLine>,
    /// `[ms] W` (lane M10 reads it): the world camera's matrix and its far plane
    /// (tag_CAMERA_PARAMS' word 12) at the frame's RenderWorld.
    pub cam: Option<[f32; 16]>,
    pub cam_far: Option<f32>,
    /// Lane pworld6: the world camera's tag_CAMERA_PARAMS (36 words) on the same line.
    pub cam_params: Option<[u32; 36]>,
    /// `[ms] N`: each SEAL's root (its name and matrix) at the frame.
    pub seals: Vec<(String, [f32; 16])>,
    /// `[ms] Pe`: the particle buffer Particle::Render filled (draw type, tint, texture name, the
    /// words: colour 4, scale, depth, the instance's m_10 4 and m_pos 4, the source's streak 2).
    pub pe: Vec<(i32, i32, String, Vec<u32>)>,
    /// `[ms] Zr`: rand's draws and state at the frame's RandomizeOverlay, and its pixel count.
    pub zr: Option<(u64, u64, u64)>,
    /// `[ms] Zc`: the draws since the last Zr by caller (the port's host return addresses).
    pub zc: Vec<(u32, u64)>,
    /// `[ms] Ce`: zVid.frameTime at the frame.
    pub frame_time: Option<f32>,
    /// `[ms] Rg` (lane M11): ai::INREGION's census -- the entities and pickups its tick read, each
    /// census before the walk's line it preceded.
    pub census: Vec<Census>,
    /// `[ms] Hw` (lane M11): each SEAL's ripple node (StartRipple's argument) as HandleWater left it,
    /// in the scheduler pass after this frame's RenderWorld.
    pub hw: Vec<HwLine>,
    /// `[ms] Zp` (lane M11): the rand stream at the frame's Particle::Tick -- draws, state, and the
    /// draws since the last Zp by caller.
    pub zp: Option<(u64, u64, Vec<(u32, u64)>)>,
    /// `[ms] Jb` (lane M11): the jukebox's tick: its state and the draws before and after it.
    pub jb: Vec<JbLine>,
    /// `[ms] Jp` (lane M12): the music asked for during the walk.
    pub jp: Vec<JpLine>,
    /// `[rand]` (lane M12's PLAT_RAND_TRACE=2, read by lane M13): each draw outside the overlay and
    /// the particles since the last world frame, three return addresses deep.
    pub rand: Vec<[u32; 3]>,
    /// Lane M15: each `[rand]` line's value (what rand() answered) and the walk's line it came
    /// before (`lines.len()` then: a command's begin draws before its own `[fe] C`).
    pub rand_v: Vec<i32>,
    pub rand_at: Vec<usize>,
    /// Lane M15: how many of the frame's `[rand]` lines came before its particle tick (`[ms] Zp`):
    /// the draws this side's stream has already taken by the walk.
    pub rand_pt: Option<usize>,
    /// Lane M16: each `[rand]` line's place in the run's stream (the draws before it) where the
    /// record fixes it before the stream runs: every draw is a `[rand]` line but the overlay's (its
    /// pixel count at each `[ms] Zr`) until the first particle tick (`[ms] Zp`, whose draws are not
    /// counted); the lines after it placed back from the next overlay's count. The overlay's place
    /// (`zr_abs`) likewise, and the last `[rand] seed` before them (the count then, the seed): the
    /// stream at those places is the seed's, stepped by count.
    pub rand_abs: Vec<Option<u64>>,
    pub zr_abs: Option<u64>,
    pub seed_at: Option<(u64, u32)>,
    /// Lane M15: the frame's `[di] I` lines (CGrid::GetIntersect: a record made with
    /// PLAT_SIM_TRACE=1 PLAT_DI_TRACE=1), each with the walk's line it came before.
    pub di: Vec<(usize, sim::collide::DiLine)>,
    /// Lane M17: the player SEAL's `m_last_altitude` after each of its entity ticks (`[sim] a`-`e`:
    /// PLAT_SIM_TRACE=1's `alt <pos> <poly?1:0> <norm>`), each with the walk's line it came before --
    /// the hit PostCheckDIDown steps the SEAL against (func_0059B440: `m_inside` from its polygon).
    pub sim_alt: Vec<(usize, [f32; 3], bool, u8)>,
    /// Lane M17: the frame's pad as the game read it (`[sim] I`: m_state, a hex digit a button):
    /// whether the cross was KEY_RISING (zinput.h: KEY_UP, KEY_FALLING, KEY_DOWN, KEY_RISING = 3: the
    /// button let go -- the pad's bits are active low, so the
    /// signal rises on release; rec23s: the cross 1, 2 ... 2, then 3 at the walk m51bs stops) --
    /// CZHudMissionCams::HudTick's skip.
    pub cross_rising: bool,
    /// Lane pworld8: whether the walk's frame ticked the app camera (`[sim] Ac`, CAppCamera::Tick under
    /// `func_00299C00`: PLAT_SIM_TRACE=1) -- the last `[sim] F` before the walk's `[ms] Wt` and an Ac after it;
    /// `None`: no `[sim] F` traced.
    pub cam_ticked: Option<bool>,
    /// The record's command type names (`[fe] C`'s fifth word) and its callers' names (`[ms] Zn`),
    /// gathered into the first walk.
    pub cmd_names: BTreeMap<u16, String>,
    pub zn: BTreeMap<u32, String>,
}

/// `[ms] Re`: an entity of CEntity::m_list as ai::INREGION's tick found it.
#[derive(Clone, Debug, PartialEq)]
pub struct REnt {
    pub id: u32,
    pub name: String,
    pub team: u32,
    pub alive: bool,
    pub map_loc: u32,
    pub map_loc_valid: u32,
    pub pos: [f32; 3],
}

/// An argument of a game activation (`[ms] Aa`, lane M13): a node (its type, pointer, name and
/// world matrix at the activation), a point (5, 6, 7: copied at activation), an integer, a
/// command word, a valve's name, a string.
#[derive(Clone, Debug, PartialEq)]
pub enum AaArg {
    Node(u8, u32, String, Option<[f32; 16]>),
    Pnt(u8, [f32; 3]),
    Int(u8, i32),
    Cmd(u8, u32),
    Valve(u8, String),
    Str(u8, String),
}

/// `[ms] Aa` (lane M13): CZAnim::ActivateArgV -- the anim, the copy it activated (0 none), its
/// arguments; `at` the walk's line count and `task` its task count when it came.
#[derive(Clone, Debug, PartialEq)]
pub struct AaLine {
    pub at: usize,
    pub task: usize,
    pub frame: u32,
    pub anim: String,
    pub copy: u32,
    pub args: Vec<AaArg>,
}

fn aa_args(w: &[&str]) -> Vec<AaArg> {
    let mut out = vec![];
    let mut i = 0;
    let m16 = |w: &[&str]| -> Option<[f32; 16]> {
        if w.len() < 16 {
            return None;
        }
        let mut m = [0f32; 16];
        for (k, x) in w.iter().take(16).enumerate() {
            m[k] = f32::from_bits(hexw(x)?);
        }
        Some(m)
    };
    while i < w.len() {
        let t = w[i];
        let (c, ty) = (t.as_bytes()[0], t[1..].parse::<u8>().unwrap_or(0));
        i += 1;
        match c {
            b'N' => {
                let node = w.get(i).and_then(|x| hexw(x)).unwrap_or(0);
                let name = w.get(i + 1).copied().unwrap_or("-").to_string();
                i += 2;
                if w.get(i) == Some(&"-") {
                    i += 1;
                    out.push(AaArg::Node(ty, node, name, None));
                } else {
                    let m = m16(&w[i.min(w.len())..]);
                    i += 16;
                    out.push(AaArg::Node(ty, node, name, m));
                }
            }
            b'P' => {
                let p = std::array::from_fn(|k| f32::from_bits(w.get(i + k).and_then(|x| hexw(x)).unwrap_or(0)));
                i += 3;
                out.push(AaArg::Pnt(ty, p));
            }
            b'I' => {
                out.push(AaArg::Int(ty, w.get(i).and_then(|x| x.parse().ok()).unwrap_or(0)));
                i += 1;
            }
            b'C' => {
                out.push(AaArg::Cmd(ty, w.get(i).and_then(|x| hexw(x)).unwrap_or(0)));
                i += 1;
            }
            b'V' => {
                out.push(AaArg::Valve(ty, w.get(i).copied().unwrap_or("-").to_string()));
                i += 1;
            }
            b'S' => {
                out.push(AaArg::Str(ty, w.get(i).copied().unwrap_or("-").to_string()));
                i += 1;
            }
            _ => {}
        }
    }
    out
}

/// `[ms] Rp`: a pickup of CPickup's list: its type, its weapon's id as the tick takes it (-1 none),
/// its place.
#[derive(Clone, Debug, PartialEq)]
pub struct RPickup {
    pub ty: i32,
    pub weapon: i32,
    pub pos: [f32; 3],
}

/// `[ms] Rg`: a census and the index of the walk's line it preceded.
#[derive(Clone, Debug, Default)]
pub struct Census {
    pub at: usize,
    pub ents: Vec<REnt>,
    pub pickups: Vec<RPickup>,
}

/// `[ms] Hw`: a SEAL's ripple node after HandleWater: whether the scheduler's particle tick came
/// before it in the pass, the SEAL, the node's matrix, the two ripple anims it holds (pointer, name)
/// and its in-water flag.
#[derive(Clone, Debug, PartialEq)]
pub struct HwLine {
    pub after_pt: bool,
    pub seal: String,
    pub node: u32,
    pub matrix: [f32; 16],
    pub inw: (u32, String),
    pub below: (u32, String),
    pub inwater: bool,
}

/// `[ms] Jb`: the jukebox's state as its tick found it (stopped, mode, current mode, queued mode,
/// mode changed, sequence, instance, the four playlists' weights' sizes) and rand's draws around it.
#[derive(Clone, Debug, PartialEq)]
pub struct JbLine {
    pub stopped: bool,
    pub mode: i32,
    pub current: i32,
    pub queued: i32,
    pub changed: bool,
    pub sequence: u32,
    pub instance: u32,
    pub weights: [u32; 4],
    pub d0: u64,
    pub d1: u64,
    /// Lane M12: the tick's dT and the queued sound after it (records from rec20v on).
    pub dt: Option<f32>,
    pub queued_after: Option<u32>,
    /// Lane M12: the sequence's and the voice's state before the tick (`[ms] Js`/`Ji` b) and after
    /// it (a), and every list's weights after a tick that drew (`[ms] Jw`).
    pub before: Vec<JsLine>,
    pub after: Vec<JsLine>,
    pub weights_after: Vec<(usize, Vec<u32>)>,
}

/// A voice as the jukebox trace prints it: its pointer, handle (-1 while its play command is
/// queued), flag bits (0x1C) and fade time; `ptr` 0 for none.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct JVoice {
    pub ptr: u32,
    pub handle: u32,
    pub flags: u32,
    pub fade: f32,
}

/// `[ms] Js` (the sequence: list, index, m_current, m_done, m_fading, entries; the current entry's
/// sound pointer, timer, pause and voice) or `[ms] Ji` (the jukebox's own voice).
#[derive(Clone, Debug, PartialEq)]
pub enum JsLine {
    Seq { list: i32, idx: i32, current: i32, done: bool, fading: bool, n: usize, entry: Option<(u32, f32, f32, JVoice)> },
    Voice(JVoice),
}

/// `[ms] Jp`: CSndJukebox::Play outside the jukebox's tick (the ZAnim SOUND command's music cue):
/// the mode, the sound, and the jukebox after it (current mode, queued mode, queued sound, sequence,
/// voice); `at` the walk's line it followed.
#[derive(Clone, Debug, PartialEq)]
pub struct JpLine {
    pub at: usize,
    /// The frame's jukebox ticks before it (`[ms] Jb` lines of the frame).
    pub jb_at: usize,
    pub frame: u32,
    pub mode: i32,
    pub sound: u32,
    pub current: i32,
    pub queued_mode: i32,
    pub queued: u32,
    pub sequence: u32,
    pub instance: u32,
}

fn jvoice(w: &[&str]) -> Option<JVoice> {
    if w.first() == Some(&"0") {
        return Some(JVoice::default());
    }
    Some(JVoice { ptr: hexw(w.first()?)?, handle: hexw(w.get(1)?)?, flags: hexw(w.get(2)?)?, fade: f32::from_bits(hexw(w.get(3)?)?) })
}

fn js_line(w: &[&str]) -> Option<(char, JsLine)> {
    // w: [frame, when, ...]
    let when = w.get(1)?.chars().next()?;
    if w.len() >= 9 {
        let entry = if w.get(8) == Some(&"-") || w.len() < 12 {
            None
        } else {
            Some((hexw(w[8])?, f32::from_bits(hexw(w[9])?), f32::from_bits(hexw(w[10])?), jvoice(&w[11..]).unwrap_or_default()))
        };
        return Some((
            when,
            JsLine::Seq {
                list: w[2].parse().ok()?,
                idx: w[3].parse().ok()?,
                current: w[4].parse().ok()?,
                done: w[5] == "1",
                fading: w[6] == "1",
                n: w[7].parse().ok()?,
                entry,
            },
        ));
    }
    None
}

/// `[pt] M`: the source's pointer, the rand draws before, the dT, its 78 words before; the draws
/// and words after (`None`: a source that was shutting off).
#[derive(Clone, Debug, Default)]
pub struct PtLine {
    /// Lane M13: the source's node and its world matrix as the tick found it (`[pt] N`).
    pub node: Option<(u32, [f32; 16])>,
    pub ptr: u32,
    pub d0: u64,
    pub dt: f32,
    pub before: Vec<u32>,
    pub d1: Option<u64>,
    pub after: Option<Vec<u32>>,
}

/// `[ms] Ep`.
#[derive(Clone, Debug, PartialEq)]
pub struct EpLine {
    pub frame: u32,
    pub frame_time: f32,
    pub ring_index: i32,
    pub ring: [f32; 16],
    pub before: [u32; 22],
    pub after: [u32; 22],
}

fn hexw(s: &str) -> Option<u32> {
    u32::from_str_radix(s, 16).ok()
}

fn hexf(s: &str) -> Option<f32> {
    // `%a`: [-]0x1.hhhp[+-]d, or 0x0p+0
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s),
    };
    let s = s.strip_prefix("0x")?;
    let (m, e) = s.split_once('p')?;
    let e: i32 = e.parse().ok()?;
    let (ip, fp) = m.split_once('.').unwrap_or((m, ""));
    let mut v = u64::from_str_radix(ip, 16).ok()? as f64;
    let mut scale = 1.0 / 16.0;
    for c in fp.chars() {
        v += c.to_digit(16)? as f64 * scale;
        scale /= 16.0;
    }
    let v = v * 2f64.powi(e);
    Some(if neg { -v } else { v } as f32)
}

/// The record's mission walks out of a run.log: from the first `[fe] C` line of an anim in
/// `anims` (the mission's and common sets') on, each closed by its `[ms] Wt` line. Lines of
/// anims outside `anims` (the front end's, the HUD's menus) are left out.
pub fn read_record(path: &std::path::Path, anims: &std::collections::HashSet<String>) -> std::io::Result<Vec<RecFrame>> {
    use std::io::BufRead;
    let f = gamez::runlog::open(path)?;
    let mut out: Vec<RecFrame> = vec![];
    let mut cur = RecFrame::default();
    let mut started = false;
    let mut pending_v: Vec<(String, i32)> = vec![];
    let mut keep_r = false;
    let mut has_t = false;
    let mut buf = vec![];
    let mut rd = f;
    let mut cmd_names: BTreeMap<u16, String> = BTreeMap::new();
    let mut zn: BTreeMap<u32, String> = BTreeMap::new();
    let mut zp_seen = false;
    let mut js_pending: Vec<JsLine> = vec![];
    let mut last_t_kept = false;
    let mut want: std::collections::HashSet<String> = Default::default();
    let mut tstack: Vec<Vec<u8>> = vec![];
    let mut troot = String::new();
    let mut pending_ptn: Option<(u32, u32, [f32; 16])> = None;
    let mut t_since_w = true;
    // lane M16: the run's traced draws so far, the overlays' quiet draws, whether every draw so far is
    // counted (until the first particle tick), whether the lines after it are placed yet, and the last seed
    let (mut abs, mut qcount, mut exact, mut resolved, mut seed_at) = (0u64, 0u64, true, false, None::<(u64, u32)>);
    let f3 = |w: &[&str], k: usize| -> [f32; 3] { std::array::from_fn(|i| f32::from_bits(w.get(k + i).and_then(|x| hexw(x)).unwrap_or(0))) };
    loop {
        buf.clear();
        if rd.read_until(b'\n', &mut buf)? == 0 {
            break;
        }
        let Ok(l) = std::str::from_utf8(&buf) else { continue };
        let l = l.trim_end();
        if let Some(r) = l.strip_prefix("[fe] C ") {
            let w: Vec<&str> = r.split(' ').collect();
            if w.len() < 6 {
                continue;
            }
            if let Ok(t) = u16::from_str_radix(w[3], 16) {
                cmd_names.entry(t).or_insert_with(|| w[4].to_string());
            }
            if !anims.contains(w[0]) {
                keep_r = false;
                continue;
            }
            started = true;
            keep_r = true;
            cur.lines.push(RecLine {
                anim: w[0].to_string(),
                seq: w[1].parse().unwrap_or(0),
                pc: w[2].parse().unwrap_or(0),
                ty: u16::from_str_radix(w[3], 16).unwrap_or(0),
                done: w[5] == "1",
                task: cur.tasks.len().checked_sub(1),
                r: None,
            });
        } else if let Some(r) = l.strip_prefix("[fe] R ") {
            if !keep_r || !started {
                continue;
            }
            let (a, b) = r.split_once(" | ").unwrap_or((r, ""));
            let w: Vec<&str> = a.split(' ').collect();
            if w.len() < 9 {
                continue;
            }
            let mut hdr = [0u32; 7];
            for (k, h) in hdr.iter_mut().enumerate() {
                *h = hexw(w[2 + k]).unwrap_or(0);
            }
            let rec: Vec<u32> = b.split(' ').filter_map(hexw).collect();
            if let Some(last) = cur.lines.last_mut() {
                last.r = Some((hexf(w[0]).unwrap_or(0.0), hexf(w[1]).unwrap_or(0.0), hdr, rec));
            }
        } else if let Some(r) = l.strip_prefix("[fe] T ") {
            t_since_w = true;
            let w: Vec<&str> = r.split(' ').collect();
            if w.len() < 2 || !anims.contains(w[0]) {
                // another set's task: its valves stay pending for the next mission task
                last_t_kept = false;
                continue;
            }
            started = true;
            let dt = hexf(w[1]).unwrap_or(0.0);
            let paused = w.get(3).is_some_and(|p| *p == "1");
            cur.tasks.push((w[0].to_string(), dt, paused, std::mem::take(&mut pending_v)));
            cur.task_state.push(w.get(2).and_then(|x| x.parse().ok()).unwrap_or(0));
            cur.task_ptr.push(w.get(4).and_then(|x| hexw(x)).unwrap_or(0));
            cur.task_nodes.push(vec![]);
            cur.task_chains.push(vec![]);
            last_t_kept = true;
        } else if let Some(r) = l.strip_prefix("[fe] Ta ") {
            // lane M13: the task's node arguments
            if !last_t_kept {
                continue;
            }
            let w: Vec<&str> = r.split(' ').collect();
            let nodes = aa_args(&w[1.min(w.len())..])
                .into_iter()
                .filter_map(|a| if let AaArg::Node(t, p, n, Some(m)) = a { Some((t, p, n, m)) } else { None })
                .collect();
            if let Some(t) = cur.task_nodes.last_mut() {
                *t = nodes;
            }
        } else if let Some(r) = l.strip_prefix("[fe] Tc ") {
            // lane M14: a task's node argument's chain
            if !last_t_kept {
                continue;
            }
            let w: Vec<&str> = r.split(' ').collect();
            if w.len() < 3 {
                continue;
            }
            let cnt: usize = w[2].parse().unwrap_or(0);
            let ws: Vec<u32> = w[3..].iter().filter_map(|x| hexw(x)).collect();
            if ws.len() != 16 * cnt {
                continue;
            }
            let mats = ws.chunks(16).map(|c| std::array::from_fn(|i| f32::from_bits(c[i]))).collect();
            if let Some(t) = cur.task_chains.last_mut() {
                t.push((hexw(w[0]).unwrap_or(0), w[1] == "1", mats));
            }
        } else if let Some(r) = l.strip_prefix("[ms] Ab ") {
            let w: Vec<&str> = r.split(' ').collect();
            if w.len() >= 7 {
                cur.ab.push((hexw(w[0]).unwrap_or(0), std::array::from_fn(|k| f32::from_bits(hexw(w[1 + k]).unwrap_or(0)))));
            }
        } else if let Some(r) = l.strip_prefix("[ms] Aa ") {
            let w: Vec<&str> = r.split(' ').collect();
            if w.len() >= 4 {
                for a in aa_args(&w[4..]) {
                    if let AaArg::Node(_, _, n, _) = a
                        && n != "-"
                    {
                        want.insert(n);
                    }
                }
                cur.aa.push(AaLine {
                    at: cur.lines.len(),
                    task: cur.tasks.len(),
                    frame: w[0].parse().unwrap_or(0),
                    anim: w[1].to_string(),
                    copy: hexw(w[2]).unwrap_or(0),
                    args: aa_args(&w[4..]),
                });
            }
        } else if let Some(r) = l.strip_prefix("[ms] T ") {
            // lane M13: the trees' chains to the nodes the game hands its anims
            if want.is_empty() {
                continue;
            }
            let mut it = r.splitn(4, ' ');
            let (Some(d), Some(name), Some(_), Some(rest)) = (it.next(), it.next(), it.next(), it.next()) else { continue };
            let Ok(d) = d.parse::<usize>() else { continue };
            if tstack.len() <= d {
                tstack.resize(d + 1, vec![]);
            }
            tstack[d].clear();
            tstack[d].extend_from_slice(rest.as_bytes());
            if d == 0 {
                troot = name.to_string();
            }
            if want.contains(name) {
                let mut chain = vec![];
                for k in 0..=d {
                    let t = std::str::from_utf8(&tstack[k]).unwrap_or("");
                    let ws: Vec<u32> = t.split(' ').take(16).filter_map(hexw).collect();
                    if ws.len() == 16 {
                        chain.push(std::array::from_fn(|i| f32::from_bits(ws[i])));
                    }
                }
                if chain.len() == d + 1 {
                    cur.chains.push((troot.clone(), name.to_string(), chain));
                }
            }
        } else if let Some(r) = l.strip_prefix("[pt] N ") {
            let w: Vec<&str> = r.split(' ').collect();
            if w.len() >= 18 {
                let m: [f32; 16] = std::array::from_fn(|k| f32::from_bits(hexw(w[2 + k]).unwrap_or(0)));
                pending_ptn = Some((hexw(w[0]).unwrap_or(0), hexw(w[1]).unwrap_or(0), m));
            }
        } else if let Some(r) = l.strip_prefix("[fe] v ") {
            if let Some((n, v)) = r.rsplit_once(' ') {
                // lane M14: SetDynamicLOD's (zVid_Swap's) change, seen before any task after the
                // frame's world line: the frame's own swap (CCoreState: walk, swap, RenderWorld)
                if n == "lodLevel" && !t_since_w && started && let Some(f) = out.last_mut() {
                    f.lod_swap = v.parse().ok();
                }
                pending_v.push((n.to_string(), v.parse().unwrap_or(0)));
            }
        } else if let Some(r) = l.strip_prefix("[ms] Wt ") {
            // the ripples' tick: the mission ran this frame (not paused); its dT
            let w: Vec<&str> = r.split(' ').collect();
            cur.wt = hexw(w.get(1).copied().unwrap_or("0")).map(f32::from_bits);
        } else if let Some(r) = l.strip_prefix("[ms] W ") {
            // the world frame closes the walk before it (a paused frame -- no [ms] Wt -- had
            // none, unless the record's [fe] T lines say otherwise)
            zp_seen = false;
            if !started {
                // the front end's frames: what they gathered is not the mission's
                cur.jb.clear();
                cur.jp.clear();
                cur.rand.clear();
                cur.rand_v.clear();
                cur.rand_at.clear();
                cur.rand_pt = None;
                cur.rand_abs.clear();
                cur.di.clear();
                cur.aa.clear();
                cur.chains.clear();
                cur.hw.clear();
                cur.census.clear();
                continue;
            }
            let w: Vec<&str> = r.split(' ').collect();
            cur.frame = w.first().and_then(|x| x.parse().ok()).unwrap_or(0);
            if w.len() >= 1 + 16 + 36 {
                cur.cam = Some(std::array::from_fn(|k| f32::from_bits(hexw(w[1 + k]).unwrap_or(0))));
                cur.cam_far = hexw(w[17 + 12]).map(f32::from_bits);
                cur.cam_params = (0..36).map(|k| hexw(w[17 + k])).collect::<Option<Vec<u32>>>().and_then(|v| v.try_into().ok());
            }
            has_t |= !cur.tasks.is_empty();
            cur.walked = if has_t { !cur.tasks.is_empty() } else { cur.wt.is_some() };
            cur.dt = cur.tasks.first().map_or(cur.wt.unwrap_or(0.0), |t| t.1);
            cur.valves_after = std::mem::take(&mut pending_v);
            out.push(std::mem::take(&mut cur));
            t_since_w = false;
        } else if let Some(r) = l.strip_prefix("[ms] I ") {
            if !started || out.is_empty() {
                continue;
            }
            let w: Vec<&str> = r.split(' ').collect();
            if w.len() < 24 {
                continue;
            }
            let m: [u32; 16] = std::array::from_fn(|k| hexw(w[8 + k]).unwrap_or(0));
            out.last_mut().unwrap().zinst.push((
                w[0].parse().unwrap_or(0),
                w[3].to_string(),
                w[4] == "1",
                hexw(w[5]).unwrap_or(0),
                m,
            ));
        } else if let Some(r) = l.strip_prefix("[pt] M ") {
            if !started || out.is_empty() {
                continue;
            }
            let (a, b) = r.split_once(" | ").unwrap_or((r, ""));
            let w: Vec<&str> = a.split(' ').collect();
            if w.len() < 3 + 78 {
                continue;
            }
            let bw: Vec<&str> = b.split(' ').collect();
            let d1 = (bw[0] != "-").then(|| u64::from_str_radix(bw[0], 16).ok()).flatten();
            let ptr = hexw(w[0]).unwrap_or(0);
            let node = pending_ptn.take().filter(|x| x.0 == ptr).map(|x| (x.1, x.2));
            out.last_mut().unwrap().pt.push(PtLine {
                node,
                ptr,
                d0: u64::from_str_radix(w[1], 16).unwrap_or(0),
                dt: hexf(w[2]).unwrap_or(0.0),
                before: w[3..3 + 78].iter().filter_map(|x| hexw(x)).collect(),
                d1,
                after: d1.map(|_| bw[1..].iter().take(78).filter_map(|x| hexw(x)).collect()),
            });
        } else if let Some(r) = l.strip_prefix("[ms] N ") {
            if !started || out.is_empty() {
                continue;
            }
            let w: Vec<&str> = r.split(' ').collect();
            if w.len() < 18 {
                continue;
            }
            let m: [f32; 16] = std::array::from_fn(|k| f32::from_bits(hexw(w[2 + k]).unwrap_or(0)));
            out.last_mut().unwrap().seals.push((w[0].to_string(), m));
        } else if let Some(r) = l.strip_prefix("[ms] Pe ") {
            if !started || out.is_empty() {
                continue;
            }
            let w: Vec<&str> = r.split(' ').collect();
            if w.len() < 4 {
                continue;
            }
            out.last_mut().unwrap().pe.push((
                w[1].parse().unwrap_or(-1),
                w[2].parse().unwrap_or(-1),
                w[3].to_string(),
                w[4..].iter().filter_map(|x| hexw(x)).collect(),
            ));
        } else if let Some(r) = l.strip_prefix("[ms] Zc ") {
            if !started || out.is_empty() {
                continue;
            }
            out.last_mut().unwrap().zc = r
                .split(' ')
                .filter_map(|x| {
                    let (a, n) = x.split_once(':')?;
                    Some((u32::from_str_radix(a, 16).ok()?, n.parse().ok()?))
                })
                .collect();
        } else if let Some(r) = l.strip_prefix("[ms] Rg ") {
            let _ = r;
            cur.census.push(Census { at: cur.lines.len(), ..Default::default() });
        } else if let Some(r) = l.strip_prefix("[ms] Re ") {
            let w: Vec<&str> = r.split(' ').collect();
            if let (Some(c), true) = (cur.census.last_mut(), w.len() >= 9) {
                c.ents.push(REnt {
                    id: w[0].parse().unwrap_or(0),
                    name: w[1].to_string(),
                    team: hexw(w[2]).unwrap_or(0),
                    alive: w[3] == "1",
                    map_loc: hexw(w[4]).unwrap_or(0),
                    map_loc_valid: hexw(w[5]).unwrap_or(0),
                    pos: f3(&w, 6),
                });
            }
        } else if let Some(r) = l.strip_prefix("[ms] Rp ") {
            let w: Vec<&str> = r.split(' ').collect();
            if let (Some(c), true) = (cur.census.last_mut(), w.len() >= 5) {
                c.pickups.push(RPickup { ty: w[0].parse().unwrap_or(0), weapon: w[1].parse().unwrap_or(-1), pos: f3(&w, 2) });
            }
        } else if let Some(r) = l.strip_prefix("[ms] Hw ") {
            // HandleWater runs in the SEAL's tick, a scheduler task like the particles' tick: the
            // frame the scheduler's pass follows (its [pt] M lines'), and whether the particle tick
            // ([ms] Zp) came first
            let w: Vec<&str> = r.split(' ').collect();
            if !started || out.is_empty() {
                continue;
            }
            if w.len() >= 3 + 16 + 5 {
                out.last_mut().unwrap().hw.push(HwLine {
                    after_pt: zp_seen,
                    seal: w[1].to_string(),
                    node: hexw(w[2]).unwrap_or(0),
                    matrix: std::array::from_fn(|k| f32::from_bits(hexw(w[3 + k]).unwrap_or(0))),
                    inw: (hexw(w[19]).unwrap_or(0), w[20].to_string()),
                    below: (hexw(w[21]).unwrap_or(0), w[22].to_string()),
                    inwater: w[23] == "1",
                });
            }
        } else if let Some(r) = l.strip_prefix("[ms] Zp ") {
            exact = false;
            cur.rand_pt = Some(cur.rand.len());
            if !started || out.is_empty() {
                continue;
            }
            zp_seen = true;
            let w: Vec<&str> = r.split(' ').collect();
            let draws = w[0].split_once(':').and_then(|(h, l)| Some((u64::from_str_radix(h, 16).ok()? << 32) | u64::from_str_radix(l, 16).ok()?));
            if let (Some(d), Some(st)) = (draws, w.get(1).and_then(|x| u64::from_str_radix(x, 16).ok())) {
                let callers = w[2..]
                    .iter()
                    .filter_map(|x| {
                        let (a, n) = x.split_once(':')?;
                        Some((u32::from_str_radix(a, 16).ok()?, n.parse().ok()?))
                    })
                    .collect();
                out.last_mut().unwrap().zp = Some((d, st, callers));
            }
        } else if let Some(r) = l.strip_prefix("[ms] Js ") {
            let w: Vec<&str> = r.split(' ').collect();
            if let Some((when, js)) = js_line(&w) {
                match when {
                    'b' => js_pending.push(js),
                    'a' => {
                        if let Some(j) = cur.jb.last_mut() {
                            j.after.push(js)
                        }
                    }
                    _ => {}
                }
            }
        } else if let Some(r) = l.strip_prefix("[ms] Ji ") {
            let w: Vec<&str> = r.split(' ').collect();
            if w.len() >= 3
                && let Some(v) = jvoice(&w[2..])
            {
                match w[1] {
                    "b" => js_pending.push(JsLine::Voice(v)),
                    "a" => {
                        if let Some(j) = cur.jb.last_mut() {
                            j.after.push(JsLine::Voice(v))
                        }
                    }
                    _ => {}
                }
            }
        } else if let Some(r) = l.strip_prefix("[ms] Jw ") {
            let w: Vec<&str> = r.split(' ').collect();
            if let (Some(j), Some(list)) = (cur.jb.last_mut(), w.get(1).and_then(|x| x.parse().ok())) {
                j.weights_after.push((list, w[2..].iter().filter_map(|x| hexw(x)).collect()));
            }
        } else if let Some(r) = l.strip_prefix("[ms] Jp ") {
            let w: Vec<&str> = r.split(' ').collect();
            if w.len() >= 9 {
                cur.jp.push(JpLine {
                    at: cur.lines.len(),
                    jb_at: cur.jb.len(),
                    frame: w[0].parse().unwrap_or(0),
                    mode: w[1].parse().unwrap_or(0),
                    sound: hexw(w[2]).unwrap_or(0),
                    current: w[4].parse().unwrap_or(0),
                    queued_mode: w[5].parse().unwrap_or(0),
                    queued: hexw(w[6]).unwrap_or(0),
                    sequence: hexw(w[7]).unwrap_or(0),
                    instance: hexw(w[8]).unwrap_or(0),
                });
            }
        } else if let Some(r) = l.strip_prefix("[ms] Jb ") {
            let w: Vec<&str> = r.split(' ').collect();
            if w.len() >= 14 {
                cur.jb.push(JbLine {
                    stopped: w[1] == "1",
                    mode: w[2].parse().unwrap_or(0),
                    current: w[3].parse().unwrap_or(0),
                    queued: w[4].parse().unwrap_or(0),
                    changed: w[5] == "1",
                    sequence: hexw(w[6]).unwrap_or(0),
                    instance: hexw(w[7]).unwrap_or(0),
                    weights: std::array::from_fn(|k| w[8 + k].parse().unwrap_or(0)),
                    d0: u64::from_str_radix(w[12], 16).unwrap_or(0),
                    d1: u64::from_str_radix(w[13], 16).unwrap_or(0),
                    dt: w.get(14).and_then(|x| hexw(x)).map(f32::from_bits),
                    queued_after: w.get(15).and_then(|x| hexw(x)),
                    before: std::mem::take(&mut js_pending),
                    after: vec![],
                    weights_after: vec![],
                });
            }
        } else if let Some(r) = l.strip_prefix("[rand] ") {
            let w: Vec<&str> = r.split(' ').collect();
            if w.len() == 2 && w[0] == "seed" {
                seed_at = w[1].parse().ok().map(|v| (abs, v));
            }
            if w.len() == 5 {
                cur.rand_abs.push(exact.then_some(abs + qcount));
                if exact {
                    cur.seed_at = seed_at;
                }
                abs += 1;
                cur.rand.push([hexw(w[0]).unwrap_or(0), hexw(w[1]).unwrap_or(0), hexw(w[2]).unwrap_or(0)]);
                cur.rand_v.push(w[4].parse().unwrap_or(-1));
                cur.rand_at.push(cur.lines.len());
            }
        } else if started && l.starts_with("[sim] F ") {
            cur.cam_ticked = Some(false);
        } else if started && l.starts_with("[sim] Ac ") {
            cur.cam_ticked = Some(true);
        } else if started && let Some(r) = l.strip_prefix("[sim] I ") {
            if r.as_bytes().get(9) == Some(&b'3') {
                cur.cross_rising = true;
            }
        } else if started && l.len() > 8 && l.starts_with("[sim] ") && matches!(&l[6..8], "a " | "b " | "c " | "d " | "e ") {
            let w: Vec<&str> = l.split(' ').collect();
            if let Some(k) = w.iter().position(|x| *x == "alt")
                && let (Some(x), Some(y), Some(z), Some(p)) = (w.get(k + 1), w.get(k + 2), w.get(k + 3), w.get(k + 4))
                && let (Some(x), Some(y), Some(z)) = (sim::record::hexf(x), sim::record::hexf(y), sim::record::hexf(z))
            {
                cur.sim_alt.push((cur.lines.len(), [x, y, z], *p == "1", l.as_bytes()[6]));
            }
        } else if l.starts_with("[di] I ") {
            if started && let Some(d) = sim::collide::parse_di(l, false) {
                cur.di.push((cur.lines.len(), d));
            }
        } else if let Some(r) = l.strip_prefix("[ms] Zn ") {
            if let Some((a, n)) = r.split_once(' ')
                && let Ok(a) = u32::from_str_radix(a, 16)
            {
                zn.insert(a, n.to_string());
            }
        } else if let Some(r) = l.strip_prefix("[ms] Ce ") {
            if !started || out.is_empty() {
                continue;
            }
            out.last_mut().unwrap().frame_time = r.split(' ').nth(1).and_then(hexw).map(f32::from_bits);
        } else if let Some(r) = l.strip_prefix("[ms] Zr ") {
            {
                let w: Vec<&str> = r.split(' ').collect();
                let d = w.get(1).and_then(|x| x.split_once(':')).and_then(|(h, l)| Some((u64::from_str_radix(h, 16).ok()? << 32) | u64::from_str_radix(l, 16).ok()?));
                let px: u64 = w.get(3).and_then(|x| x.parse().ok()).unwrap_or(0);
                if exact {
                    if started && let Some(f) = out.last_mut() {
                        f.zr_abs = Some(abs + qcount);
                        f.seed_at = seed_at;
                    }
                    qcount += px;
                } else if !resolved && let Some(d) = d {
                    // the lines since the particle tick, back from the overlay's count (the walk's
                    // frame pushed at its [ms] W, then the lines of the next before RenderWorld's overlay)
                    resolved = true;
                    let mut k = d;
                    for x in cur.rand_abs.iter_mut().rev() {
                        k -= 1;
                        *x = Some(k);
                    }
                    if let Some(f) = out.last_mut() {
                        for x in f.rand_abs.iter_mut().rev() {
                            if x.is_some() {
                                break;
                            }
                            k -= 1;
                            *x = Some(k);
                        }
                        f.zr_abs = Some(d);
                        f.seed_at = seed_at;
                    }
                }
            }
            if !started || out.is_empty() {
                continue;
            }
            let w: Vec<&str> = r.split(' ').collect();
            if w.len() < 4 {
                continue;
            }
            let draws = w[1].split_once(':').and_then(|(h, l)| Some((u64::from_str_radix(h, 16).ok()? << 32) | u64::from_str_radix(l, 16).ok()?));
            if let (Some(d), Ok(st), Ok(px)) = (draws, u64::from_str_radix(w[2], 16), w[3].parse()) {
                out.last_mut().unwrap().zr = Some((d, st, px));
            }
        } else if let Some(r) = l.strip_prefix("[ms] Ep ") {
            if !started {
                continue;
            }
            let (a, b) = r.split_once(" | ").unwrap_or((r, ""));
            let w: Vec<&str> = a.split(' ').collect();
            if w.len() < 3 + 16 + 22 {
                continue;
            }
            let ring: [f32; 16] = std::array::from_fn(|k| f32::from_bits(hexw(w[3 + k]).unwrap_or(0)));
            let before: [u32; 22] = std::array::from_fn(|k| hexw(w[19 + k]).unwrap_or(0));
            let bw: Vec<u32> = b.split(' ').filter_map(hexw).collect();
            let after: [u32; 22] = std::array::from_fn(|k| bw.get(k).copied().unwrap_or(0));
            // the tick runs in CCoreState::Tick after the world's frame: the walk just closed
            let line = EpLine {
                frame: w[0].parse().unwrap_or(0),
                frame_time: f32::from_bits(hexw(w[1]).unwrap_or(0)),
                ring_index: w[2].parse().unwrap_or(0),
                ring,
                before,
                after,
            };
            if let Some(f) = out.last_mut() {
                f.ep = Some(line);
            }
        } else if let Some(r) = l.strip_prefix("[ms] E ") {
            if !started {
                continue;
            }
            let w: Vec<&str> = r.split(' ').collect();
            let Some(b) = w.iter().position(|x| *x == "B") else { continue };
            if w.len() < b + 18 || b < 6 {
                continue;
            }
            let col: [u32; 4] = std::array::from_fn(|k| hexw(w[2 + k]).unwrap_or(0));
            let ring: [f32; 16] = std::array::from_fn(|k| f32::from_bits(hexw(w[b + 2 + k]).unwrap_or(0)));
            if let Some(f) = out.last_mut() {
                f.e = Some((col, w[b + 1].parse().unwrap_or(0), ring));
            }
        }
    }
    for k in 1..out.len() {
        let c = out[k].chains.clone();
        out[k - 1].chains_next = c;
    }
    if let Some(f) = out.first_mut() {
        f.cmd_names = cmd_names;
        f.zn = zn;
    }
    Ok(out)
}

/// An `[ms] Aa` line's arguments as the interpreter's (lane M13): a node a stand-in named by the
/// game's pointer (`#n<ptr>`, its matrix the record's), the rest as they are.
fn aa_to_args(args: &[AaArg], z: &mut Zanim, nodes: &mut Nodes) -> Vec<exec::Arg> {
    let mut out = vec![];
    for a in args {
        match a {
            AaArg::Node(t, p, _, m) => {
                let key = format!("#n{p:x}").into_bytes();
                if let Some(m) = m {
                    nodes.named.insert(key.clone(), *m);
                }
                out.push(exec::Arg::Node(*t, nodes.id(Place::Named(key))));
            }
            AaArg::Pnt(t, p) => out.push(exec::Arg::Pnt(*t, *p)),
            AaArg::Int(t, v) => out.push(exec::Arg::Int(*t, *v)),
            AaArg::Cmd(t, v) => out.push(exec::Arg::Int(*t, *v as i32)),
            AaArg::Valve(_, n) => {
                let i = match z.valve_by_name(n.as_bytes()) {
                    Some(i) => i,
                    None => z.valve_create(n.as_bytes(), 2),
                };
                out.push(exec::Arg::Valve(i));
            }
            AaArg::Str(_, s) => out.push(exec::Arg::Str(s.as_bytes().to_vec())),
        }
    }
    out
}

/// Where the game's code acted on an anim in the walk (lane M13): the record's first line of the
/// anim outside its own tasks (an activation's or a cleanup's sequence, run at the act) after the
/// walk's task `k - 1` -- `Some(k)`; `None` before the walk's first task, or no such line.
fn event_at(rec: &RecFrame, name: &str) -> Option<usize> {
    if std::env::var("MZ_NC").is_ok_and(|v| v == "actfirst") {
        // a negative control: every act before the walk (lane M12's)
        return None;
    }
    let l = rec.lines.iter().find(|l| l.anim == name && l.task.is_none_or(|t| rec.tasks.get(t).is_none_or(|x| x.0 != name)))?;
    l.task.map(|t| t + 1)
}

/// `ftsGetAltitudeApprox(pos, h, false)`'s AI-map half (lane M14): the cell under the point raised
/// by `h` (CAiMaps::GetLocation), neither of bad altitude nor of soil 10; the height at the point
/// itself on that cell's map (CAiMap::GetLocation, the cell blended when it asks -- GetBilinearAltitude
/// -- its own else); the raised cell's extra data, whose byte 3 is the ground's material. `None`:
/// the world's own altitude asked instead (not modelled).
pub fn fts_altitude_approx(maps: &sim::aimap::AiMaps, pos: [f32; 3], h: f32) -> Option<(f32, u8)> {
    let p = [pos[0], pos[1] + h, pos[2]];
    let loc = maps.location(p)?;
    let map = maps.map(loc.map)?;
    let cell = map.cell(loc)?;
    if cell >> 25 & 1 != 0 || cell & 0x1f == 10 {
        return None;
    }
    let l2 = map.location(pos)?;
    let c2 = map.cell(l2)?;
    let alt = if c2 >> 27 & 1 != 0 { bilinear_altitude(map, l2, pos)? } else { map.altitude(c2) };
    let ex = map.map_ex(loc)?;
    Some((alt, *ex.get(3)?))
}

/// `CAiMap::GetBilinearAltitude(loc, pos)`: the cell and its three neighbours toward the point,
/// each weighted by the point's nearness to its centre, a cell of bad altitude left out, the rest
/// renormalised when their weights sum below 0.98.
fn bilinear_altitude(map: &sim::aimap::Map, loc: sim::aimap::Loc, pos: [f32; 3]) -> Option<f32> {
    if loc.y >= map.ny || loc.x >= map.nx {
        return None;
    }
    let z = map.min[2] + loc.y as f32 * map.dy;
    let x = map.min[0] + loc.x as f32 * map.dx;
    let t = [map.idx * (pos[0] - x), map.idy * (pos[2] - z)];
    let (s0, fx) = if t[0] > 0.5 { (1i32, 1.5 - t[0]) } else { (-1, 0.5 + t[0]) };
    let (s1, fy) = if t[1] > 0.5 { (1i32, 1.5 - t[1]) } else { (-1, 0.5 + t[1]) };
    let at = |dx: i32, dy: i32| {
        let l = sim::aimap::Loc { map: loc.map, x: (loc.x as i32 + dx) as u32 & 0x1fff, y: (loc.y as i32 + dy) as u32 & 0x1fff };
        map.cell(l).filter(|c| c >> 25 & 1 == 0)
    };
    let mut sum = 0.0f32;
    let mut alt = 0.0f32;
    let mut found = false;
    for (c, w) in [
        (at(0, 0), fx * fy),
        (at(s0, 0), (1.0 - fx) * fy),
        (at(0, s1), fx * (1.0 - fy)),
        (at(s0, s1), (1.0 - fx) * (1.0 - fy)),
    ] {
        if let Some(c) = c {
            sum += w;
            let a = map.altitude(c);
            found = true;
            alt += w * a;
        }
    }
    if !found {
        return None;
    }
    if sum < 0.98 {
        alt /= sum;
    }
    Some(alt)
}

/// Where the particles, the rand stream, the jukebox and the instances stop being held (lane
/// M13): a record with the game's activations' arguments (`[ms] Aa`: rec21v on) is held to its
/// end -- `None` (lane M14: past zVid's dropped frame too, SetDynamicLOD's level taken where the
/// frame's zVid_Swap set it -- lane M13 held rec21v to 8897); an older record to its first shot
/// (`first_shot`). MZ_HOLD=shot: the first shot on any record; MZ_HOLD=drop: the first frame after
/// a dropped one (lane M13's).
pub fn hold_from(rec: &[RecFrame]) -> Option<u32> {
    let m13 = rec.iter().any(|f| !f.aa.is_empty() || f.task_ptr.iter().any(|&p| p != 0));
    let hold = std::env::var("MZ_HOLD").unwrap_or_default();
    if m13 && hold == "drop" {
        let start = rec.iter().find(|f| f.walked).map_or(0, |f| f.frame);
        return rec.windows(2).find(|w| w[0].frame > start + 100 && w[1].frame > w[0].frame + 1).map(|w| w[1].frame);
    }
    if m13 && hold != "shot" {
        return None;
    }
    first_shot(rec)
}

/// The record's first shot (lane M12): the first frame whose ZAnim instances (`[ms] I`) hold a
/// weapon's muzzle flash -- from there the weapons' own particle sources, their rand draws and their
/// instances run, none of which this side models.
pub fn first_shot(rec: &[RecFrame]) -> Option<u32> {
    rec.iter().find(|f| f.zinst.iter().any(|z| z.1.starts_with("muzzle_flash"))).map(|f| f.frame)
}

/// The valves as the front end's frames left them (`[fe] V`: each change at a menu frame's end,
/// a new valve's first value), in their first appearance's order -- what CValve::m_list holds when
/// the mission's sets load (the load's own changes, made outside a menu frame, are not in them).
pub fn read_fe_valves(path: &std::path::Path) -> std::io::Result<Vec<(String, i32)>> {
    use std::io::BufRead;
    let mut rd = gamez::runlog::open(path)?;
    let mut out: Vec<(String, i32)> = vec![];
    let mut buf = vec![];
    loop {
        buf.clear();
        if rd.read_until(b'\n', &mut buf)? == 0 {
            break;
        }
        let Ok(l) = std::str::from_utf8(&buf) else { continue };
        if l.starts_with("[ms] W ") {
            break;
        }
        if let Some(r) = l.trim_end().strip_prefix("[fe] V ") {
            if let Some((n, v)) = r.rsplit_once(' ') {
                let v = v.parse().unwrap_or(0);
                match out.iter_mut().find(|x| x.0 == n) {
                    Some(x) => x.1 = v,
                    None => out.push((n.to_string(), v)),
                }
            }
        }
    }
    Ok(out)
}

/// The pipe's post effect (`CPipeEffect`, thePipe+0x688; zrndr_postfx.cpp), which IRIS_EFFECT
/// sets (`IrisEffect`'s view of it) and CCoreState::Tick ticks.
#[derive(Clone, Debug, PartialEq)]
pub struct PipeEffect {
    pub mode: u32,
    pub m_4: f32,
    pub m_8: f32,
    pub m_c: f32,
    pub m_10: f32,
    pub color: u32,
    pub m_18: f32,
    pub m_1c: f32,
    pub m_20: i32,
    pub m_24: u8,
    pub reg: u64,
    pub on: bool,
    pub m_32: u8,
    pub m_34: f32,
    /// Tick's statics: the last three m_34 and where the next goes.
    pub hist: [f32; 3],
    pub idx: usize,
    /// The colour the tick leaves at thePipe+0x6D0: mode, rgba, the register word's halves.
    pub out: [u32; 4],
    /// Lane pworld9: the pipe's next member, `m_color0` (thePipe+0x6E0, zrndr_pipe.cpp's tag_PipeColor), which BLUR3D
    /// sets ([`PipeEffect::blur_command`]). Not in `[ms] Ep`'s words.
    pub color0: PipeColor,
}

/// `tag_PipeColor` (zrndr_pipe.cpp): BLUR3D's `BlurEffect` view -- a level (`m_0`), a colour (the "amount", the RGBA
/// expression's four bytes) and a GS ALPHA register word. CPipe's constructor: 0, 0x80808080, 0x80000000A8.
/// thezoom.cpp's lens code and camera.cpp also write the level (`data_00488EA0`): not modelled here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PipeColor {
    pub m_0: i32,
    pub rgba: u32,
    pub reg: u64,
}

impl Default for PipeColor {
    fn default() -> Self {
        PipeColor { m_0: 0, rgba: 0x8080_8080, reg: 0x80_0000_00A8 }
    }
}

/// `zAnimRGBAExpr(rgba, expr, n, t)` (zanim_cmd_parse.cpp) over the record's keys (`ZANIM_COLOR_KEY`: t, then x y z w):
/// `None` at or before the first key (the game writes nothing: its caller's uninitialised local), or where a key is
/// past the record or a channel's `(unsigned int)(0.5 + 128c)` is not a value the conversion defines.
pub fn rgba_expr(rec: &[u8], off: usize, n: usize, t: f32) -> Option<[u8; 4]> {
    let f = |o: usize| rec.get(o..o + 4).map(|b| f32::from_le_bytes(b.try_into().unwrap()));
    let key = |i: usize| -> Option<(f32, [f32; 4])> {
        let o = off + 20 * i;
        Some((f(o)?, [f(o + 4)?, f(o + 8)?, f(o + 12)?, f(o + 16)?]))
    };
    if n == 0 || t <= key(0)?.0 {
        return None;
    }
    let mut c = None;
    for i in 0..n - 1 {
        let (t0, c0) = key(i)?;
        let (t1, c1) = key(i + 1)?;
        if t <= t1 {
            let k = (t - t0) / (t1 - t0);
            c = Some(std::array::from_fn::<f32, 4, _>(|j| c0[j] + k * (c1[j] - c0[j])));
            break;
        }
    }
    let c = match c {
        Some(c) => c,
        None => key(n - 1)?.1,
    };
    let mut out = [0u8; 4];
    for j in 0..4 {
        let v = 0.5f32 + 128.0 * c[j];
        if !(v >= 0.0 && v < 2147483648.0) {
            return None;
        }
        out[j] = v as u32 as u8;
    }
    Some(out)
}

/// `zAnimAlphaExpr(alpha, expr, n, t)` (zanim_cmd_parse.cpp) over the record's keys (`ZANIM_EXPR_KEY`: t, v): the FIX
/// byte it writes, `Ok(None)` at or before the first key (FIX left as it was); `Err` where a key is past the record.
pub fn alpha_expr(rec: &[u8], off: usize, n: usize, t: f32) -> Result<Option<u8>, String> {
    let f = |o: usize| rec.get(o..o + 4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).ok_or("zAnimAlphaExpr: a key past the record".to_string());
    if t <= f(off)? {
        return Ok(None);
    }
    let mut v = None;
    for i in 0..n.saturating_sub(1) {
        let (t0, v0) = (f(off + 8 * i)?, f(off + 8 * i + 4)?);
        let (t1, v1) = (f(off + 8 * i + 8)?, f(off + 8 * i + 12)?);
        if t <= t1 {
            v = Some(v0 + (t - t0) / (t1 - t0) * (v1 - v0));
            break;
        }
    }
    let v = match v {
        Some(v) => v,
        // n == 0: keys[-1] -- the bytes before the expression
        None if n == 0 => return Err("zAnimAlphaExpr with no keys (keys[n - 1] before the expression)".into()),
        None => f(off + 8 * (n - 1) + 4)?,
    };
    let a = 128.0f32 * v;
    if !(a > -2147483648.0 && a < 2147483648.0) {
        return Err(format!("zAnimAlphaExpr: (int)(128 * {v}) out of range"));
    }
    Ok(Some((a as i32).clamp(0, 255) as u8))
}

impl Default for PipeEffect {
    /// `CPipeEffect()`.
    fn default() -> Self {
        PipeEffect {
            mode: 2,
            m_4: 0.35,
            m_8: 0.0,
            m_c: 100.0,
            m_10: 0.0,
            m_20: 16,
            m_18: -5.0,
            m_1c: -0.6666667,
            color: 0x80808080,
            m_34: 0.0,
            on: false,
            m_24: 0,
            m_32: 0,
            reg: 0x80_0000_0069,
            hist: [0.0; 3],
            idx: 0,
            out: [0; 4],
            color0: PipeColor::default(),
        }
    }
}

/// `func_0033D1E0`: v eased toward target by exp(rate * dt).
fn ease(v: f32, target: f32, rate: f32, dt: f32) -> f32 {
    target + (v - target) * (rate * dt).exp()
}

impl PipeEffect {
    /// The effect's 0x58 bytes as words (`[ms] Ep`'s layout), the parts this model keeps.
    pub fn words(&self) -> [u32; 22] {
        let mut w = [0u32; 22];
        w[0] = self.mode;
        w[1] = self.m_4.to_bits();
        w[2] = self.m_8.to_bits();
        w[3] = self.m_c.to_bits();
        w[4] = self.m_10.to_bits();
        w[5] = self.color;
        w[6] = self.m_18.to_bits();
        w[7] = self.m_1c.to_bits();
        w[8] = self.m_20 as u32;
        w[9] = self.m_24 as u32;
        w[10] = self.reg as u32;
        w[11] = (self.reg >> 32) as u32;
        w[12] = self.on as u32 * 0x100 | (self.m_32 as u32) << 16;
        w[13] = self.m_34.to_bits();
        w
    }

    /// Words `[ms] Ep` and [`words`] both carry, compared (the byte at 0x24 and 0x30-0x32 masked to
    /// what is set; 0x38 on: padding and SOCOM II's unused words).
    pub fn differs(&self, w: &[u32; 22]) -> Vec<usize> {
        let mine = self.words();
        let mask = |k: usize| match k {
            9 => 0xFF,
            12 => 0xFFFF00,
            _ => 0xFFFF_FFFF,
        };
        (0..14).filter(|&k| mine[k] & mask(k) != w[k] & mask(k)).collect()
    }

    /// `func_00264610`, IRIS_EFFECT: the fields its flags name; the blend by its selectors and
    /// alpha (0x8000; an expression, 0x10000, refused); done after its time.
    pub fn iris_command(&mut self, rec: &[u8], cmd_timer: f32, dt: &mut f32) -> Result<bool, String> {
        let w = |o: usize| u32::from_le_bytes(rec[o..o + 4].try_into().unwrap());
        let f = |o: usize| f32::from_bits(w(o));
        let flags = w(4) & 0xFF_FFFF;
        let i20 = (w(4) >> 24) as i32;
        let mode = rec[8];
        let sel = rec[9];
        if flags & 1 != 0 {
            // SetOn (and data_004A4548's mirror)
            self.on = flags & 2 != 0;
        }
        if flags & 4 != 0 {
            self.m_20 = i20;
        }
        if flags & 8 != 0 {
            self.m_4 = f(0xC);
        }
        if flags & 0x10 != 0 {
            self.m_8 = f(0x10);
        }
        if flags & 0x20 != 0 {
            self.mode = mode as u32;
        }
        if flags & 0x40 != 0 {
            self.color = w(0x28);
        }
        if flags & 0x80 != 0 {
            self.m_c = f(0x14);
        }
        if flags & 0x100 != 0 {
            self.m_10 = f(0x18);
        }
        if flags & 0x200 != 0 {
            self.m_18 = -1.0 / f(0x1C);
        }
        if flags & 0x400 != 0 {
            self.m_1c = -1.0 / f(0x20);
        }
        if flags & 0x800 != 0 {
            self.m_32 = (flags & 0x1000 != 0) as u8;
        }
        if flags & 0x2000 != 0 {
            self.m_24 = (flags & 0x4000 != 0) as u8;
        }
        if flags & 0x8000 != 0 {
            let fix = ((128.0 * f(0x24)) as i32).clamp(0, 255) as u64;
            // GsAlpha: A 0-1, B 2-3, C 4-5, D 6-7, FIX 32-39, from the record's selector byte
            let (a, b, c, d) = (sel & 3, sel >> 2 & 3, sel >> 4 & 3, sel >> 6 & 3);
            self.reg = (a as u64) | (b as u64) << 2 | (c as u64) << 4 | (d as u64) << 6 | fix << 32;
        }
        if flags & 0x10000 != 0 {
            return Err("IRIS_EFFECT with an alpha expression (zAnimAlphaExpr)".into());
        }
        let time = f(0x30);
        let mut done = true;
        if !(time <= 0.0) {
            if !(*dt + cmd_timer <= time) {
                *dt -= time - cmd_timer;
            } else {
                done = false;
                *dt = 0.0;
            }
        }
        Ok(done)
    }

    /// `func_00264A40`, BLUR3D (zanim_cmd_tick.cpp), on `color0`: the level (flag 1), the colour as the record's word
    /// (2) or its RGBA expression at `dT + cmd_timer` (expr_len > 0), the blend from the selectors and alpha (4) or the
    /// alpha expression over a local GsAlpha of 0x44 (8); done after its time. Refused: the RGBA expression at or before
    /// its first key (the caller's float uninitialised).
    pub fn blur_command(&mut self, rec: &[u8], cmd_timer: f32, dt: &mut f32) -> Result<bool, String> {
        let w = |o: usize| rec.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).ok_or_else(|| format!("BLUR3D: the record ends before {o}"));
        let h = |o: usize| rec.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize).ok_or_else(|| format!("BLUR3D: the record ends before {o}"));
        let flags = rec[4];
        let sel = rec[6];
        let mut alpha: u64 = 0x44;
        let at = *dt + cmd_timer;
        if flags & 1 != 0 {
            self.color0.m_0 = rec[5] as i32;
        }
        if flags & 2 != 0 {
            self.color0.rgba = w(0xC)?;
        }
        let (n, off) = (h(0x10)?, h(0x12)?);
        if n > 0 {
            let c = rgba_expr(rec, off, n, at).ok_or("BLUR3D: its colour expression before its first key (zAnimRGBAExpr writes nothing: the caller's uninitialised float) or past the record")?;
            self.color0.rgba = u32::from_le_bytes(c);
        }
        if flags & 4 != 0 {
            let fix = ((128.0 * f32::from_bits(w(8)?)) as i32).clamp(0, 255) as u64;
            let (a, b, c, d) = (sel & 3, sel >> 2 & 3, sel >> 4 & 3, sel >> 6 & 3);
            alpha = (a as u64) | (b as u64) << 2 | (c as u64) << 4 | (d as u64) << 6 | fix << 32;
            self.color0.reg = alpha;
        }
        if flags & 8 != 0 {
            let (n, off) = (h(0x14)?, h(0x16)?);
            if let Some(fix) = alpha_expr(rec, off, n, at)? {
                alpha = alpha & !(0xFF << 32) | (fix as u64) << 32;
            }
            self.color0.reg = alpha;
        }
        let time = f32::from_bits(w(0x18)?);
        let mut done = true;
        if !(time <= 0.0) {
            if !(*dt + cmd_timer <= time) {
                *dt -= time - cmd_timer;
            } else {
                done = false;
                *dt = 0.0;
            }
        }
        Ok(done)
    }

    /// `CPipeEffect::Tick`: the level the ring gives (func_003B1BF0(m_20)), m_34 eased toward the
    /// target and averaged over three frames, the alpha into the register word's high half.
    /// `None` where the tick reads `target` uninitialised (the level at or past m_4 with m_24
    /// clear: the stack's word, in both builds).
    pub fn tick(&mut self, ring: &[f32; 16], ring_index: i32, frame_time: f32) -> Option<()> {
        self.tick_with(ring, ring_index, frame_time, None, None)
    }

    /// [`tick`], where the target is unset: `unset` the value taken for it (`None`: refused), or
    /// `fed` m_34 as the record's tick left it (the rest of the tick then computed from it).
    pub fn tick_with(&mut self, ring: &[f32; 16], ring_index: i32, frame_time: f32, unset: Option<f32>, fed: Option<f32>) -> Option<()> {
        if !self.on {
            self.out[0] = 0;
            return Some(());
        }
        let level = brightness(ring, ring_index, self.m_20 as u32);
        let target = if self.m_24 != 0 && !(level <= self.m_4) {
            Some((level - self.m_4) / (self.m_8 - level))
        } else if level < self.m_4 {
            Some((self.m_4 - level) / (self.m_4 - self.m_8))
        } else {
            unset
        };
        match (target, fed) {
            (Some(target), _) => {
                if self.m_34 < target {
                    self.m_34 = ease(self.m_34, target, self.m_1c, frame_time);
                } else if !(self.m_34 <= target) {
                    self.m_34 = ease(self.m_34, target, self.m_18, frame_time);
                }
            }
            (None, Some(v)) => self.m_34 = v,
            (None, None) => return None,
        }
        self.hist[self.idx] = self.m_34;
        self.idx += 1;
        if self.idx >= 3 {
            self.idx = 0;
        }
        let mut avg = 0.0f32;
        for h in self.hist {
            avg += h;
        }
        avg /= 3.0;
        let mut a: f32 = if !(self.m_10 <= 0.0) {
            let k = (0.785_398_2f32).cos() - 0.5;
            let t = std::f32::consts::PI * (1.0 - avg);
            let w = k * ((self.m_10 - 1.0) * (2.0 * t).sin());
            let c = 0.5 * (1.0 + (t.cos() - w));
            (0.5 + c * self.m_c) as i32 as f32
        } else {
            (0.5 + avg * self.m_c) as i32 as f32
        };
        if 255.0 < a {
            a = 255.0;
        }
        self.out = [self.mode, self.color, self.reg as u32, a as u32];
        if target.is_none() { None } else { Some(()) }
    }
}

/// `func_003B1BF0(n)`: the mean of the ring -- all sixteen, or n back from the newest.
pub fn brightness(ring: &[f32; 16], index: i32, n: u32) -> f32 {
    let mut sum = 0.0f32;
    if n == 16 {
        for x in ring {
            sum += x;
        }
        sum / 16.0
    } else {
        let mut idx = index as u32;
        for _ in 0..n {
            sum += ring[(idx & 15) as usize];
            idx = idx.wrapping_sub(1);
        }
        sum / n as f32
    }
}



/// What the record gave and this side computed.
#[derive(Clone, Debug, Default)]
pub struct Stats {
    /// Commands run here and found equal to the record's line.
    pub computed: usize,
    /// Lane pworld5: RIPPLE / RIPPLE_NODE_GROUP run here (func_00263F90 / func_00263E20: done at once, their
    /// effect the ripple manager's -- `client::tick::Ripples`, made from every record at the mission's start).
    pub ripple_cmds: usize,
    /// Lane pworld9: BLUR3D ticks run here (`PipeEffect::blur_command`; MZ_NC=blurnow: done at once).
    pub blur_cmds: usize,
    /// Commands whose result was the record's (by type name).
    pub fed: BTreeMap<String, usize>,
    /// Lane M16: the same by type and anim (`<type> <anim>`; an anim's copies by their source's name).
    pub fed_by_anim: BTreeMap<String, usize>,
    /// Anims activated as the record first ticks them (the game's code's activations).
    pub activated: BTreeMap<String, usize>,
    /// Anims the game's code stopped (by name).
    pub stopped: BTreeMap<String, usize>,
    /// Sequences the game's code started (by anim and index).
    pub seqs_fed: BTreeMap<String, usize>,
    /// Anims paused or resumed as the record's `[fe] T` has them (the game's code: an AI's).
    pub paused_fed: BTreeMap<String, usize>,
    /// Valves set from the record's `[fe] v` (by name).
    pub valves_fed: BTreeMap<String, usize>,
    /// Walks run with the camera node's matrix the record's (`[ms] W`).
    pub camera_fed: usize,
    /// Lines in the frames run, and those equal in the walk's own order.
    pub lines: usize,
    pub in_order: usize,
    /// The first walk whose order across anims differs (each anim's own lines equal).
    pub order_first: Option<String>,
    /// Lane M13: the game's acts made mid-walk at the record's place (`Deferred`); the game's
    /// activations given their arguments from `[ms] Aa`; the node arguments placed from `[fe] Ta`
    /// before their tasks (fed: the game's nodes).
    pub deferred: usize,
    pub aa_used: usize,
    pub node_args_fed: usize,
    /// Lane M13: the node arguments' chains found (`[ms] T`), not found.
    pub chains: (usize, usize),
    /// Lane M14: chains from the task's own `[fe] Tc` lines.
    pub chains_tc: usize,
    /// Lane M14: OBJECT_MOTION's computed nodes at their next task (`[fe] Ta`): equal, differing
    /// (set to the record's); its command's velocity and acceleration after each tick against
    /// `[fe] R` (equal, differing); its ground tests by the answer (AI map, none, liquid).
    pub motion_nodes: (usize, usize),
    pub motion_r: (usize, usize),
    pub ground: (usize, usize, usize),
    pub motion_first: Vec<String>,
    /// Lane M13: game activations made in the walk before their task's first (`[ms] Aa`).
    pub aa_late: usize,
    /// Lane M15: OBJECT_MOTION's whole record after each computed tick against `[fe] R` (equal,
    /// differing); its random draws (the heading's, the spread's) -- the value computed from this
    /// side's stream at the record's place equal, differing, fed (no `[rand]` line to place it);
    /// its walls' rays -- the ends equal to the record's `[di] I` line, differing, no line; the
    /// rays' answers computed (the world's collision) equal to the line's nearest, differing, fed
    /// (the line's: no collision here, or it refused); its bounce sounds; the walls' hits.
    pub motion_whole: (usize, usize),
    pub motion_rand: (usize, usize, usize),
    /// Lane M16: the walk draws fed (`motion_rand.2`) by reason.
    pub walk_rand_fed: BTreeMap<String, usize>,
    /// Lane M16: walk draws computed from the seed (before the stream runs), and the seed computed
    /// equal / differing to the record's `[rand] seed` (at each such draw and at the first overlay).
    pub walk_rand_seed: usize,
    pub seed_eq: (usize, usize),
    pub motion_rays: (usize, usize, usize),
    pub motion_walls: (usize, usize, usize),
    pub motion_sounds: usize,
    pub motion_wall_hits: usize,
    /// Lane M15: wall rays whose record's hits are this world's and more (on the mission's own
    /// nodes: a vehicle's, a character's): the record's answer.
    pub motion_walls_mission: usize,
    /// The nodes those rays' last hits were on (rec23s: `di_1`, a SEAL's satchel -- the Satchel
    /// model's DI, carried on the SEALs' trees).
    pub motion_walls_nodes: BTreeMap<String, usize>,
    /// Lane M15: SEALs' ripple anims bound by the `[ms] Aa` line's water node (the SEAL whose
    /// `[ms] Hw` holds it).
    pub hw_by_aa: usize,
}

/// Lane M15: the world's collision for OBJECT_MOTION's walls -- `CGrid::GetIntersect` over the set
/// (its hits filled), or why not.
pub type WallsFn = dyn FnMut(&mut sim::collide::Set) -> Result<(), String>;

/// Lane M17: the world's ground hits under a point (`CGrid::GetAltitude`: type 2, no characters).
pub type AltFn = dyn FnMut([f32; 3]) -> Result<Vec<sim::collide::Hit>, String>;

/// Lane M17: PLAYER_INDOORS -- the player's altitude lines whose hit this side's probe found (the
/// point equal to the line's, bit for bit) and not; the polygons with `m_reserved26` (bit 26) whose
/// `m_inside` (bit 23) func_0059B440 took; the commands answered.
#[derive(Clone, Debug, Default)]
pub struct IStats {
    pub alt_found: usize,
    pub alt_missing: usize,
    pub alt_no_poly: usize,
    pub taken: usize,
    pub inside_frames: usize,
    /// CAMERA_INDOORS: walks whose camera ground had a polygon (its inside bit taken), had none, the
    /// walks with the camera inside.
    pub cam_poly: usize,
    pub cam_none: usize,
    pub cam_inside_frames: usize,
    /// HUD_TRIGGER_MISSION_CAM: cameras started, begins with one playing, identifiers not found,
    /// ticks answered; HudTick's clears (the camera's anim no longer running).
    pub mcam: (usize, usize, usize, usize),
    pub mcam_cleared: usize,
    pub mcam_skips: usize,
    /// LIGHT's ticks answered (zAnimLightTick).
    pub light_ticks: usize,
    pub ticks: usize,
    pub first_missing: Option<String>,
}

/// The host: the world's tree and models, the instances, the record's frame for the fed results.
pub struct MHost<'a> {
    pub tree: &'a mut Node,
    pub assets: &'a mut gamez::world::Assets,
    pub nodes: &'a mut Nodes,
    pub effect: &'a mut PipeEffect,
    pub rec: &'a RecFrame,
    /// Per anim name: how many of its record lines this walk has used.
    pub used: BTreeMap<String, usize>,
    pub queues: BTreeMap<String, Vec<usize>>,
    pub stats: &'a mut Stats,
    /// The particle system, the anims' sources in it (by anim and source name) and those made
    /// this walk.
    pub ps: &'a mut crate::particles::System,
    pub sources: &'a mut BTreeMap<(usize, u8), usize>,
    pub new_sources: Vec<usize>,
    /// Per anim name: its tasks run this walk (the record's `[fe] T` of the same rank).
    pub task_seen: BTreeMap<String, usize>,
    /// Commands this side runs itself even where a handler could be fed (none: all modelled
    /// types are computed); types listed here are fed although modelled (a negative control).
    pub feed_types: &'a [u16],
    /// Anims whose commands (but the flow's) are all fed: those on nodes this side does not
    /// make (camera_jiggle: the player's camera_effects, the camera's tether).
    pub feed_anims: &'a [String],
    /// Lane M11: ai::INREGION computed -- the AI maps, the walk's censuses with each entity's
    /// m_mapLoc as computed here (by id), the command's id in the record (`[fe] C`'s names), the
    /// counts.
    pub aimaps: Option<&'a mut sim::aimap::AiMaps>,
    /// Lane M14: the mission's materials (OBJECT_MOTION's ground: a liquid stops it).
    pub materials: Option<&'a sim::material::Materials>,
    /// Lane M15: the world's collision (OBJECT_MOTION's walls), and the walk's `[rand]` / `[di] I`
    /// lines taken so far by the walk's line they precede.
    pub walls: Option<&'a mut WallsFn>,
    /// (lane n40) the world's altitude probe (CGrid::GetAltitude over the world's collision): OBJECT_MOTION's ground where
    /// the AI maps have none (ftsGetAltitudeApprox's CWorld::GetAltitude)
    pub world_alt: Option<&'a mut AltFn>,
    /// Lane pworld6: the world camera's parameters CAMERA_PARAMS runs on (`None`: the command fed).
    pub campar: Option<&'a mut crate::camparams::CamPar>,
    /// Lane pworld6: PlayMPEG's toggle (`None`: the UI command fed or refused).
    pub mpeg: Option<&'a mut crate::mzfree::Mpeg>,
    /// Lane pworld7: TRUE_COLOR_SCALE's lens colours and MESSAGE's queue (`None`: the commands fed or refused).
    pub lens: Option<&'a mut crate::mzfree::Lens>,
    pub film: Option<&'a mut crate::mzfree::Film>,
    /// Lane pworld10: the message pop-ups (HUD_TRIGGER_POPUP computed; `None`: fed/refused) and the command's id.
    pub popups: Option<&'a mut crate::popup::Popups>,
    pub popup_id: Option<u16>,
    pub rand_used: BTreeMap<usize, usize>,
    /// Lane M16: the stream's state after the run's seed (`Mission::seed`).
    pub seed: Option<u64>,
    pub di_used: BTreeMap<usize, usize>,
    pub census: Vec<BTreeMap<u32, sim::aimap::Loc>>,
    pub inregion: Option<u16>,
    /// Lane M17: PLAYER_INDOORS's command id, and the player body's `m_inside` through the walk --
    /// at the walk's start, then after each `[sim]` altitude line (`RecFrame::sim_alt`: the walk's
    /// line it came before, the bit after it). None: fed.
    pub indoors: Option<u16>,
    pub inside0: bool,
    pub inside_at: Vec<(usize, bool)>,
    pub indoors_ticks: usize,
    /// Lane M17: CAMERA_INDOORS's command id and the world camera's `m_IsInside` for the walk.
    pub cam_indoors: Option<u16>,
    pub cam_inside: bool,
    /// Lane M17: HUD_TRIGGER_MISSION_CAM's command id, the mission's cameras (missioncams.rdr:
    /// IDENTIFIER, ON_CALL_ANIMATION) and the HUD's camera playing (`m_animhandle`: its anim's name
    /// here), with the counts (begins that started one, begins refused for one already playing,
    /// identifiers not found, ticks answered).
    pub mission_cam: Option<u16>,
    pub missioncams: &'a [(Vec<u8>, Option<Vec<u8>>)],
    pub hud_cam: Option<Vec<u8>>,
    pub mcam: (usize, usize, usize, usize),
    /// Lane M17: LIGHT's light maps made (by anim and node reference: `ref->created_here`, kept as
    /// the reference keeps its node) and the ticks answered.
    pub light_maps: &'a mut std::collections::BTreeSet<(usize, u8)>,
    pub light_ticks: usize,
    pub wind: u16,
    pub rstats: &'a mut RStats,
    /// Lane M12: the walk's music cues (a SOUND command's CSndJukebox::Play: the mode, the sound's
    /// name), handed to the jukebox after the walk.
    pub cues: Vec<(i8, Option<String>)>,
    /// Lane M13: the game's code acting on an anim mid-walk (a stop, an activation) where the
    /// record's lines put it -- after the record's task `k - 1`, so before task `k` here
    /// ([`Deferred`]); and the activations made so (the copy, the ripple pointer it was bound by).
    pub deferred: Vec<(usize, Deferred)>,
    pub fired: Vec<(Option<usize>, Option<u32>)>,
    /// Lane M13: the priority of the walk's task running (the scheduler's: an anim's own), and the
    /// walk's draws in tasks at or past CSnd::PostTick's (11.0: the jukebox's tick) -- after the
    /// jukebox in the frame's stream.
    pub task_prio: Option<f32>,
    pub after_jb: u64,
    /// Lane pworld2: no record -- the stand-ins' state ([`Free`]); `None` on a record's walk.
    pub free: Option<&'a mut Free>,
    /// (lane snd6) The mission's sound (`Mission::sound`): the walk's SOUND commands and the AI
    /// tasks' sounds sent where the game makes them. Observes the walk only.
    pub sound: Option<&'a mut ui::sound::Sounds>,
}

/// `zTaskScheduler.AddTask("sound_post_tick", CSnd::PostTick, 11.0f)` (st_core.cpp): the jukebox
/// ticks there, between the anims' tasks by priority.
pub const SOUND_POST_TICK: f32 = 11.0;

/// An act of the game's code on an anim, made at its place in the walk (lane M13).
#[derive(Clone, Debug)]
pub enum Deferred {
    Stop { anim: usize, name: String },
    Activate { anim: usize, name: String, args: Option<Vec<exec::Arg>>, bound: Option<u32> },
}

impl MHost<'_> {
    /// A draw of the walk's commands: counted after the jukebox when its task runs at or past
    /// CSnd::PostTick (MZ_NC=jbwalk: never).
    fn note_walk_draw(&mut self, n: u64) {
        if self.task_prio.is_some_and(|p| p >= SOUND_POST_TICK) && !std::env::var("MZ_NC").is_ok_and(|v| v == "jbwalk") {
            self.after_jb += n;
        }
    }

    /// The deferred acts due before the record's task `ti` (all: `usize::MAX`).
    fn fire_deferred(&mut self, z: &mut Zanim, ti: usize) {
        while let Some(k) = self.deferred.iter().position(|d| d.0 <= ti) {
            let (_, d) = self.deferred.remove(k);
            self.stats.deferred += 1;
            match d {
                Deferred::Stop { anim, name } => {
                    z.stop(self, anim);
                    *self.stats.stopped.entry(name).or_default() += 1;
                }
                Deferred::Activate { anim, name, args, bound } => {
                    let c = z.activate(self, anim, args);
                    if std::env::var_os("MZ_ACTDBG").is_some() {
                        eprintln!("[act] frame {}: {name} (base {anim}) -> {c:?}, state of base {}", self.rec.frame, z.anims[anim].state);
                    }
                    if c.is_some() {
                        *self.stats.activated.entry(name).or_default() += 1;
                    }
                    self.fired.push((c, bound));
                }
            }
        }
    }
}

impl MHost<'_> {
    fn node(&self, n: NodeId) -> Option<&Node> {
        match self.nodes.places.get(n)? {
            Place::World(p) => at(self.tree, p),
            Place::Model(m) => self.assets.libs.get(m.0)?.models.get(m.1).map(|x| &x.node),
            Place::Loose(k, p) => at(self.nodes.loose.get(*k)?.as_ref()?, p),
            Place::Named(_) => None,
        }
    }
    fn node_mut(&mut self, n: NodeId) -> Option<&mut Node> {
        match self.nodes.places.get(n)?.clone() {
            Place::World(p) => at_mut(self.tree, &p),
            Place::Model(_) => None,
            Place::Loose(k, p) => at_mut(self.nodes.loose.get_mut(k)?.as_mut()?, &p),
            Place::Named(_) => None,
        }
    }

    /// The record's line this command's tick stands for: the anim's next line after those the
    /// walk's trace holds already.
    /// Lane M15: the record's line (its index) the current command stands for.
    fn cur_line(&self, z: &Zanim) -> Option<usize> {
        let a = z.cur_anim?;
        let anim = String::from_utf8_lossy(z.anim_name(a)?).into_owned();
        let pre = format!("{anim} ");
        let k = z.trace.as_ref().map_or(0, |t| t.iter().filter(|l| l.starts_with(&pre)).count());
        self.queues.get(&anim)?.get(k).copied()
    }

    pub fn expected(&self, z: &Zanim, anim: &str) -> Option<&RecLine> {
        let pre = format!("{anim} ");
        let k = z.trace.as_ref().map_or(0, |t| t.iter().filter(|l| l.starts_with(&pre)).count());
        let q = self.queues.get(anim)?;
        q.get(k).map(|&i| &self.rec.lines[i])
    }
}

impl Host for MHost<'_> {
    fn database_node(&mut self, name: &[u8], scope: u8) -> Option<NodeId> {
        // (lane n26) the player's camera-effects node by name in the database: the world's only node so named
        // (CZSealBody::Create makes it for a player SEAL alone). MP2's camera_jiggle names it directly (a ref with no
        // parent, search 0); the campaign's through `player` (`find_child` below) -- the same node either way
        if name == b"camera_effects" && (scope == 3 || scope == 0) && !crate::particles::nc("nofx") {
            let key = b"player/camera_effects".to_vec();
            self.nodes.named.entry(key.clone()).or_insert(crate::particles::IDENTITY);
            return Some(self.nodes.id(Place::Named(key)));
        }
        if scope == 3 || scope == 0 {
            if self.tree.name == name {
                return Some(self.nodes.id(Place::World(vec![])));
            }
            let mut p = vec![];
            if find_child(self.tree, name, &mut p) {
                return Some(self.nodes.id(Place::World(p)));
            }
        }
        if scope == 2 || scope == 0 {
            if let Some(m) = self.assets.find_model(name) {
                return Some(self.nodes.id(Place::Model(m)));
            }
        }
        if scope == 0 {
            // the node universe's (the camera): a node this side keeps no tree for, its matrix
            // the record's where the viewer feeds it, else the unit matrix
            self.nodes.named.entry(name.to_vec()).or_insert_with(|| {
                let mut m = [0.0; 16];
                m[0] = 1.0;
                m[5] = 1.0;
                m[10] = 1.0;
                m[15] = 1.0;
                m
            });
            return Some(self.nodes.id(Place::Named(name.to_vec())));
        }
        None
    }
    fn find_child(&mut self, parent: NodeId, name: &[u8]) -> Option<NodeId> {
        let base = self.nodes.places.get(parent)?.clone();
        // lane M17: the player's camera-effects node (CZSealBody::Create: a new CNode named
        // camera_effects under a player SEAL's node, no visuals, the unit matrix) -- camera_jiggle's
        // OBJECT_ROTATE_STATE and OBJECT_MOTION spin it. This side keeps it as a named node of its
        // own (`player/camera_effects`), made the first time it is looked for (MZ_NC=nofx: none --
        // a negative control: the anim's commands then end at once)
        if let Place::Named(k) = &base
            && k == b"player"
            && name == b"camera_effects"
            && !crate::particles::nc("nofx")
        {
            let key = b"player/camera_effects".to_vec();
            self.nodes.named.entry(key.clone()).or_insert(crate::particles::IDENTITY);
            return Some(self.nodes.id(Place::Named(key)));
        }
        // (lane n50) a SEAL's part under its stand-in node: a death anim's vomit_blood on its `head`. Control
        // N72_NO_SEAL_PARTS=1
        if let Place::Named(k) = &base
            && k.starts_with(b"#seal")
            && std::env::var_os("N72_NO_SEAL_PARTS").is_none()
        {
            let mut key = k.clone();
            key.push(b'/');
            key.extend_from_slice(name);
            if !self.nodes.named.contains_key(&key) {
                return None;
            }
            self.nodes.parts_asked.insert(key.clone());
            return Some(self.nodes.id(Place::Named(key)));
        }
        let n = self.node(parent)?;
        let mut p = vec![];
        if !find_child(n, name, &mut p) {
            return None;
        }
        let place = match base {
            Place::World(mut q) => {
                q.extend(p);
                Place::World(q)
            }
            Place::Loose(k, mut q) => {
                q.extend(p);
                Place::Loose(k, q)
            }
            // a model's own nodes: never anything's (an instance is looked under, not the model)
            Place::Model(_) | Place::Named(_) => return None,
        };
        Some(self.nodes.id(place))
    }
    fn set_active(&mut self, n: NodeId, on: bool) {
        if let Some(x) = self.node_mut(n) {
            let f = x.flags();
            x.set_flags(if on { f | gamez::node::F_ACTIVE } else { f & !gamez::node::F_ACTIVE });
        }
    }
    fn active(&self, n: NodeId) -> bool {
        self.node(n).is_some_and(|x| x.flags() & gamez::node::F_ACTIVE != 0)
    }
    fn opacity(&self, n: NodeId) -> f32 {
        self.node(n).map_or(1.0, |x| x.opacity)
    }
    fn set_opacity(&mut self, n: NodeId, o: f32) {
        if let Some(x) = self.node_mut(n) {
            x.opacity = o;
        }
    }
    fn position(&self, n: NodeId) -> [f32; 3] {
        if let Some(Place::Named(k)) = self.nodes.places.get(n) {
            let m = self.nodes.named[k];
            return [m[12], m[13], m[14]];
        }
        self.node(n).map_or([0.0; 3], |x| {
            let m = x.matrix();
            [m[12], m[13], m[14]]
        })
    }
    fn set_position(&mut self, n: NodeId, p: [f32; 3]) {
        if let Some(Place::Named(k)) = self.nodes.places.get(n).cloned() {
            let m = self.nodes.named.get_mut(&k).unwrap();
            m[12] = p[0];
            m[13] = p[1];
            m[14] = p[2];
            return;
        }
        if let Some(x) = self.node_mut(n) {
            let mut m = x.matrix();
            m[12] = p[0];
            m[13] = p[1];
            m[14] = p[2];
            x.set_matrix(&m);
        }
    }
    fn rotation(&self, n: NodeId) -> Option<[f32; 4]> {
        let m = self.matrix(n)?;
        Some(ui::menu::to_quat(&m))
    }
    fn set_rotation(&mut self, n: NodeId, q: [f32; 4]) {
        let mut m = match self.matrix(n) {
            Some(m) => m,
            None => return,
        };
        gamez::chars::quat_to_matrix(&q, &mut m);
        if let Some(Place::Named(k)) = self.nodes.places.get(n).cloned() {
            self.nodes.named.insert(k, m);
        } else if let Some(x) = self.node_mut(n) {
            x.set_matrix(&m);
        }
    }
    fn scale(&self, n: NodeId) -> Option<[f32; 3]> {
        self.matrix(n).map(|m| [m[0], m[5], m[10]])
    }
    fn set_matrix(&mut self, n: NodeId, m: [f32; 16]) -> bool {
        if let Some(Place::Named(k)) = self.nodes.places.get(n).cloned() {
            self.nodes.named.insert(k, m);
            true
        } else if let Some(x) = self.node_mut(n) {
            x.set_matrix(&m);
            true
        } else {
            false
        }
    }
    fn set_scale(&mut self, n: NodeId, s: [f32; 3]) {
        let mut m = match self.matrix(n) {
            Some(m) => m,
            None => return,
        };
        m[0] = s[0];
        m[5] = s[1];
        m[10] = s[2];
        if let Some(Place::Named(k)) = self.nodes.places.get(n).cloned() {
            self.nodes.named.insert(k, m);
        } else if let Some(x) = self.node_mut(n) {
            x.set_matrix(&m);
        }
    }
    fn has_c2d(&self, _n: NodeId) -> bool {
        false
    }
    fn c2d_command(&mut self, _z: &mut Zanim, _n: NodeId, _rec: &[u8]) -> Option<bool> {
        None
    }
    fn ui_command(&mut self, z: &mut Zanim, _verb: Option<&[u8]>, _arg: Option<&[u8]>) -> Option<bool> {
        // lane pworld6: PlayMPEG computed (`mzfree::Mpeg`) in both walks when given (MZ_NC=mpegdone: done at once -- a
        // negative control)
        if _verb == Some(b"PlayMPEG".as_slice()) && let Some(m) = self.mpeg.as_mut() {
            return Some(m.play(_arg) || crate::particles::nc("mpegdone"));
        }
        // the mission's UI commands (PlayMPEG ...): the record's result
        let (name, seq, pc) = z.cur_cmd()?;
        self.fed(z, &name, seq, pc, exec::ty::UI_COMMAND, None, None)
    }
    fn node_name(&self, n: NodeId) -> Option<Vec<u8>> {
        match self.nodes.places.get(n)? {
            Place::Named(k) => Some(k.clone()),
            _ => self.node(n).map(|x| x.name.clone()),
        }
    }
    fn nodes_named(&mut self, name: &[u8]) -> Vec<NodeId> {
        fn walk(n: &Node, name: &[u8], path: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
            if n.name == name {
                out.push(path.clone());
            }
            for (i, c) in n.children.iter().enumerate() {
                path.push(i);
                walk(c, name, path, out);
                path.pop();
            }
        }
        let mut out = vec![];
        for (i, c) in self.tree.children.iter().enumerate() {
            let mut p = vec![i];
            walk(c, name, &mut p, &mut out);
        }
        out.into_iter().map(|p| self.nodes.id(Place::World(p))).collect()
    }
    fn new_node(&mut self, name: &[u8]) -> Option<NodeId> {
        self.nodes.loose.push(Some(Node::new(gamez::node::Kind::Node, name.to_vec(), gamez::node::default_params())));
        let k = self.nodes.loose.len() - 1;
        Some(self.nodes.id(Place::Loose(k, vec![])))
    }
    fn world_model(&mut self, name: &[u8]) -> Option<NodeId> {
        let m = self.assets.find_model(name)?;
        Some(self.nodes.id(Place::Model(m)))
    }
    fn create_instance(&mut self, model: NodeId, copy: bool) -> Option<NodeId> {
        let Some(Place::Model(m)) = self.nodes.places.get(model).cloned() else { return None };
        let inst = self.assets.instance_of(m)?;
        let mname = self.assets.libs[m.0].models[m.1].node.name.clone();
        let mut name = mname;
        name.extend_from_slice(b":zanim_instance");
        let n = if copy {
            let mut n = inst;
            n.name = name;
            n
        } else {
            let mut n = Node::new(gamez::node::Kind::Node, name, gamez::node::default_params());
            n.set_ty(3);
            n.children.push(inst);
            n
        };
        self.nodes.loose.push(Some(n));
        let k = self.nodes.loose.len() - 1;
        Some(self.nodes.id(Place::Loose(k, vec![])))
    }
    fn remove_from_world(&mut self, n: NodeId) {
        if let Some(Place::World(p)) = self.nodes.places.get(n)
            && p.len() == 1
        {
            self.nodes.detached.insert(p[0]);
        }
    }
    fn add_to_world(&mut self, n: NodeId) -> bool {
        if let Some(Place::World(p)) = self.nodes.places.get(n)
            && p.len() == 1
            && self.nodes.detached.remove(&p[0])
        {
            return true;
        }
        let Some(Place::Loose(k, p)) = self.nodes.places.get(n).cloned() else { return false };
        if !p.is_empty() {
            return false;
        }
        let Some(node) = self.nodes.loose[k].take() else { return false };
        self.tree.children.push(node);
        let i = self.tree.children.len() - 1;
        for pl in &mut self.nodes.places {
            if let Place::Loose(kk, q) = pl {
                if *kk == k {
                    let mut w = vec![i];
                    w.extend(q.iter().copied());
                    *pl = Place::World(w);
                }
            }
        }
        self.nodes.added.push(i);
        true
    }
    fn world_matrix(&self, n: NodeId) -> Option<[f32; 16]> {
        node_world_matrix(self.tree, self.nodes, n)
    }
    fn to_world(&self, n: NodeId, p: [f32; 3]) -> Option<[f32; 3]> {
        // a game node with its chain: each local matrix in turn, the leaf's first
        if let Some(Place::Named(k)) = self.nodes.places.get(n)
            && let Some(c) = self.nodes.chains.get(k)
        {
            let mut q = p;
            for m in c.iter().rev() {
                q = exec::transform_point(m, q);
            }
            return Some(q);
        }
        if let Some(Place::World(path)) = self.nodes.places.get(n) {
            // the node, then each parent up to the world's child
            let mut q = p;
            for d in (1..=path.len()).rev() {
                q = exec::transform_point(&at(self.tree, &path[..d])?.matrix(), q);
            }
            return Some(q);
        }
        self.world_matrix(n).map(|m| exec::transform_point(&m, p))
    }
    fn matrix(&self, n: NodeId) -> Option<[f32; 16]> {
        if let Some(Place::Named(k)) = self.nodes.places.get(n) {
            return self.nodes.named.get(k).copied();
        }
        self.node(n).map(|x| x.matrix())
    }
    fn bbox(&self, n: NodeId) -> Option<[f32; 6]> {
        if let Some(Place::Named(k)) = self.nodes.places.get(n) {
            return self.nodes.bboxes.get(k).copied();
        }
        Some(self.node(n)?.bbox())
    }
    fn ground(&mut self, n: NodeId, pos: [f32; 3], h: f32) -> Result<Option<([f32; 3], [f32; 3], bool, u32)>, String> {
        // lane M14: a game node (a dropped weapon, an ammo box) whose matrix is its world one (the
        // record's chain: one matrix, up to the world's node)
        // lane M15: or an anim's instance the world holds as its child (a shell: its matrix its
        // world one)
        match self.nodes.places.get(n).cloned() {
            Some(Place::Named(k)) => {
                if !self.nodes.chains.get(&k).is_some_and(|c| c.len() == 1) && !self.nodes.own_only.contains(&k) {
                    return Err("a node whose chain is not its own matrix alone (or unknown)".into());
                }
                self.nodes.moved.insert(k.clone());
            }
            Some(Place::World(p)) if p.len() == 1 => {}
            _ => return Err("a node not the game's nor a world child".into()),
        }
        let (Some(maps), Some(mats)) = (self.aimaps.as_deref(), self.materials) else { return Err("no AI maps or materials".into()) };
        // MZ_NC=noground: the ground's test answers none (a negative control: the node falls on)
        if std::env::var("MZ_NC").is_ok_and(|v| v == "noground") {
            return Ok(None);
        }
        match fts_altitude_approx(maps, pos, h) {
            Some((alt, mat)) => {
                let material = mats.of_poly(mat as u32);
                let liquid = mats.ex(material).liquid;
                if liquid {
                    self.stats.ground.2 += 1;
                } else {
                    self.stats.ground.0 += 1;
                }
                Ok(Some(([pos[0], alt, pos[2]], [0.0, 1.0, 0.0], liquid, material as u32)))
            }
            // (lane n40) ftsGetAltitudeApprox's fallback: CWorld::GetAltitude(pos, h, true) -- the vertical through the point
            // over the world's collision (characters not hit: SetIntersectCharacters(false)), GetHighestAltitude(pos, h):
            // the highest hit no more than h over it, or none. ckl1's host 2162: a shell bounced off a wall where no AI
            // map reaches (refused there, its motion ended 21 frames early)
            None => {
                let Some(alt) = self.world_alt.as_mut() else {
                    self.stats.ground.1 += 1;
                    return Err(format!("the world's altitude at {pos:?} (the AI maps have none, the world's probe not given)"));
                };
                let hits = alt(pos)?;
                let set = sim::collide::Set { word0: 2, tail: pos, tip: pos, buf: 256, mask: u32::MAX, ignore: None, hits };
                match set.highest(pos, h) {
                    Some(hit) => {
                        let material = mats.of_poly((hit.flags >> 10) & 0xFF);
                        let liquid = mats.ex(material).liquid;
                        if liquid {
                            self.stats.ground.2 += 1;
                        } else {
                            self.stats.ground.0 += 1;
                        }
                        Ok(Some((hit.pos, hit.norm, liquid, material as u32)))
                    }
                    None => Ok(None),
                }
            }
        }
    }
    fn rand(&mut self, z: &Zanim) -> Option<i32> {
        if self.free.is_some() {
            // lane pworld2: no record -- the stream runs on (the particles' state: the game's one rand)
            let _ = z;
            return Some(self.free_rand());
        }
        // lane M15: a walk command's draw -- placed where the record's `[rand]` line stands (the
        // k-th draw before the command's own line), its value computed from this side's stream
        // jumped to that place (the frame's draws before it, by count) and held to the line's
        let z_line = self.cur_line(z)?;
        let k = self.rand_used.entry(z_line).or_default();
        let nth = *k;
        *k += 1;
        let Some(i) = self.rec.rand_at.iter().enumerate().filter(|x| *x.1 == z_line).nth(nth).map(|x| x.0) else {
            self.stats.motion_rand.2 += 1;
            *self.stats.walk_rand_fed.entry(format!("no [rand] line ({})", self.rec.frame)).or_default() += 1;
            return None;
        };
        let rec = self.rec.rand_v[i];
        let Some(pt) = self.rec.rand_pt.filter(|&p| p <= i) else {
            // no particle tick in the frame before it (a paused stretch): the record's value (fed)
            self.stats.motion_rand.2 += 1;
            *self.stats.walk_rand_fed.entry("no particle tick before it".into()).or_default() += 1;
            self.note_walk_draw(1);
            return Some(rec);
        };
        if self.ps.rand.draws == 0
            && let (Some(Some(at)), Some((sc, sv)), Some(seed)) = (self.rec.rand_abs.get(i), self.rec.seed_at, self.seed)
        {
            let (a0, i) = (*at, 0usize);
            // lane M16: before the first quiet draw the stream is the seed's (computed from the RTC),
            // stepped by the record's count of draws since it
            if seed == u64::from(sv) {
                self.stats.seed_eq.0 += 1;
            } else {
                self.stats.seed_eq.1 += 1;
            }
            let mine = crate::particles::Rand { state: crate::tick::lcg_jump(seed, a0 + i as u64 - sc), draws: 0 }.next();
            if mine == rec {
                self.stats.motion_rand.0 += 1;
                self.stats.walk_rand_seed += 1;
            } else {
                self.stats.motion_rand.1 += 1;
                if self.stats.motion_first.len() < 10 {
                    self.stats.motion_first.push(format!("frame {}: a walk draw before the stream at draw {}: {mine} here, {rec} the record's", self.rec.frame, a0 + i as u64));
                }
            }
            self.note_walk_draw(1);
            return Some(mine);
        }
        if self.ps.rand.draws == 0 {
            // this side's stream not yet running (set from the record at the first overlay): the
            // record's value (fed)
            self.stats.motion_rand.2 += 1;
            *self.stats.walk_rand_fed.entry("before the stream".into()).or_default() += 1;
            self.note_walk_draw(1);
            return Some(rec);
        }
        // MZ_NC=randplace: the draw one place early (a negative control)
        let back = if std::env::var("MZ_NC").is_ok_and(|v| v == "randplace") { 1 } else { 0 };
        let st = crate::tick::lcg_jump(self.ps.rand.state, ((i - pt) as u64).wrapping_sub(back));
        let mine = crate::particles::Rand { state: st, draws: 0 }.next();
        if std::env::var_os("MZ_RANDDBG").is_some() {
            let mut r = crate::particles::Rand { state: crate::tick::lcg_jump(self.ps.rand.state, 0u64.wrapping_sub(200000)), draws: 0 };
            let hit = (0..400000i64).find(|_| r.next() == rec).map(|j| j - 200000);
            eprintln!("[randdbg] frame {} line {z_line}: [rand] index {i} of {}, found at {hit:?} from this side's state (draws {})", self.rec.frame, self.rec.rand.len(), self.ps.rand.draws);
        }
        if mine == rec {
            self.stats.motion_rand.0 += 1;
        } else {
            self.stats.motion_rand.1 += 1;
            if self.stats.motion_first.len() < 10 {
                self.stats.motion_first.push(format!("frame {}: a walk draw at [rand] {i}: {mine} here, {rec} the record's", self.rec.frame));
            }
        }
        self.note_walk_draw(1);
        Some(mine)
    }
    fn intersect(&mut self, z: &Zanim, _n: NodeId, from: [f32; 3], to: [f32; 3], _characters: bool) -> Result<Option<exec::WallHit>, String> {
        // (lane n37) no record (the free walk): CWorld::GetIntersect on the world's collision itself -- the world's
        // set (type 2), the nearest hit; the mission's own nodes (the SEALs, vehicles) are not in that world
        if self.free.is_some() {
            let Some(w) = self.walls.as_mut() else { return Err("the world's collision not given (Mission::set_walls)".into()) };
            let mut set = sim::collide::Set { word0: 2, tail: from, tip: to, buf: 256, mask: u32::MAX, ignore: None, hits: vec![] };
            w(&mut set)?;
            self.stats.motion_walls.2 += 1;
            let Some(h) = set.nearest().cloned() else { return Ok(None) };
            let Some(mats) = self.materials else { return Err("no materials".into()) };
            self.stats.motion_wall_hits += 1;
            let material = mats.of_poly((h.flags >> 10) & 0xFF) as u32;
            return Ok(Some(exec::WallHit { pos: h.pos, norm: h.norm, material, liquid: mats.ex(material as usize).liquid }));
        }
        // lane M15: the record's `[di] I` line for this ray (the k-th before the command's line)
        let Some(z_line) = self.cur_line(z) else { return Err("no command line".into()) };
        let k = self.di_used.entry(z_line).or_default();
        let nth = *k;
        *k += 1;
        let Some((_, d)) = self.rec.di.iter().filter(|x| x.0 == z_line).nth(nth) else {
            self.stats.motion_rays.2 += 1;
            return Err(format!("frame {}: no [di] I line for the ray (a record without PLAT_DI_TRACE)", self.rec.frame));
        };
        let d = d.clone();
        let bits = |p: [f32; 3]| p.map(f32::to_bits);
        if bits(d.set.tail) == bits(from) && bits(d.set.tip) == bits(to) {
            self.stats.motion_rays.0 += 1;
        } else {
            self.stats.motion_rays.1 += 1;
            if self.stats.motion_first.len() < 10 {
                self.stats.motion_first.push(format!("frame {}: a wall ray {from:?} -> {to:?} here, {:?} -> {:?} the record's", self.rec.frame, d.set.tail, d.set.tip));
            }
        }
        let mut recn = d.set.clone();
        recn.hits = d.hits.clone();
        let rec_hit = recn.nearest().cloned();
        let mut computed = None;
        if let Some(w) = self.walls.as_mut() {
            let mut set = d.set.clone();
            set.tail = from;
            set.tip = to;
            set.hits.clear();
            // MZ_NC=nowalls: the world answers nothing (a negative control)
            let r = if std::env::var("MZ_NC").is_ok_and(|v| v == "nowalls") { Ok(()) } else { w(&mut set) };
            if r.is_ok() {
                let same = |a: &sim::collide::Hit, b: &sim::collide::Hit| {
                    bits(a.pos) == bits(b.pos) && bits(a.norm) == bits(b.norm) && a.flags == b.flags && a.index == b.index && a.node == b.node
                };
                // the record's hits this world's in order and more: the rest on the mission's own
                // nodes (a vehicle's, a character's -- not in LoadWorld's world): the record's
                // answer (fed, counted apart: lane S3's `mission_only`)
                let mut k = 0;
                for w in &d.hits {
                    if k < set.hits.len() && same(w, &set.hits[k]) {
                        k += 1;
                    }
                }
                // (MZ_NC=nowalls: the empty answer taken as the world's)
                let nowalls = std::env::var("MZ_NC").is_ok_and(|v| v == "nowalls");
                if d.hits.len() > set.hits.len() && k == set.hits.len() && !nowalls {
                    self.stats.motion_walls_mission += 1;
                    for h in &d.hits[k.min(d.hits.len())..] {
                        *self.stats.motion_walls_nodes.entry(String::from_utf8_lossy(&h.node).into_owned()).or_default() += 1;
                    }
                    if std::env::var_os("MZ_WALLDBG").is_some() {
                        eprintln!("[walldbg] frame {}: the record's hits {:?}, ours {:?}", self.rec.frame, d.hits.iter().map(|h| (String::from_utf8_lossy(&h.node).into_owned(), h.index, h.flags, h.pos)).collect::<Vec<_>>(), set.hits.iter().map(|h| (String::from_utf8_lossy(&h.node).into_owned(), h.index)).collect::<Vec<_>>());
                    }
                } else {
                    computed = Some(set.nearest().cloned());
                }
            }
        }
        let hit = match computed {
            Some(h) => {
                let same = match (&h, &rec_hit) {
                    (None, None) => true,
                    (Some(a), Some(b)) => bits(a.pos) == bits(b.pos) && bits(a.norm) == bits(b.norm) && a.flags == b.flags,
                    _ => false,
                };
                if same {
                    self.stats.motion_walls.0 += 1;
                } else {
                    self.stats.motion_walls.1 += 1;
                    if self.stats.motion_first.len() < 10 {
                        self.stats.motion_first.push(format!("frame {}: a wall's answer {:?} here, {:?} the record's", self.rec.frame, h.as_ref().map(|x| (x.pos, x.norm, x.flags)), rec_hit.as_ref().map(|x| (x.pos, x.norm, x.flags))));
                    }
                }
                h
            }
            None => {
                self.stats.motion_walls.2 += 1;
                rec_hit
            }
            // (the mission's own nodes: counted in motion_walls_mission as well as fed)
        };
        let Some(h) = hit else { return Ok(None) };
        let Some(mats) = self.materials else { return Err("no materials".into()) };
        self.stats.motion_wall_hits += 1;
        let material = mats.of_poly((h.flags >> 10) & 0xFF) as u32;
        Ok(Some(exec::WallHit { pos: h.pos, norm: h.norm, material, liquid: mats.ex(material as usize).liquid }))
    }
    fn motion_sound(&mut self, _z: &mut Zanim, _a: usize, _sound: usize, _at: [f32; 3], _vol: f32) {
        // the bounce's PlaySound3D: not modelled (its group's pick is a [rand] draw, fed by count)
        self.stats.motion_sounds += 1;
    }
    fn motion_after(&mut self, z: &Zanim, pc: usize) {
        // the command's velocity and acceleration (0x3C..0x54) against the record's [fe] R
        let Some(a) = z.cur_anim else { return };
        let Some(name) = z.anim_name(a).map(|n| String::from_utf8_lossy(n).into_owned()) else { return };
        let Some(e) = self.expected(z, &name) else { return };
        let Some((_, _, _, words)) = &e.r else { return };
        let words = words.clone();
        // lane M15: the whole record as the tick left it (every word but the header)
        let seq = &z.anims[a].seq;
        let first = (1..words.len()).find(|&k| pc + 4 * k + 4 > seq.len() || u32::from_le_bytes(seq[pc + 4 * k..pc + 4 * k + 4].try_into().unwrap()) != words[k]);
        match first {
            None => self.stats.motion_whole.0 += 1,
            Some(k) => {
                self.stats.motion_whole.1 += 1;
                if self.stats.motion_first.len() < 10 {
                    let mine = seq.get(pc + 4 * k..pc + 4 * k + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
                    self.stats.motion_first.push(format!("frame {}: {name}'s OBJECT_MOTION record word {k:#x} after its tick: {mine:08x?} here, {:08x} the record's", self.rec.frame, words[k]));
                }
            }
        }
        let mine: Vec<u32> = (0..6).map(|k| u32::from_le_bytes(z.anims[a].seq[pc + 0x3C + 4 * k..pc + 0x40 + 4 * k].try_into().unwrap())).collect();
        if words.get(15..21).is_some_and(|w| w == mine.as_slice()) {
            self.stats.motion_r.0 += 1;
        } else {
            self.stats.motion_r.1 += 1;
            if self.stats.motion_first.len() < 10 {
                self.stats.motion_first.push(format!("frame {}: {name}'s OBJECT_MOTION after its tick: {mine:08x?} here, {:08x?} the record's", self.rec.frame, words.get(15..21)));
            }
        }
    }
    fn sources_live(&self, a: usize) -> bool {
        if std::env::var("MZ_NC").is_ok_and(|v| v == "srcidle") {
            return false;
        }
        self.sources.iter().any(|(k, &s)| k.0 == a && self.ps.live_source(s))
    }
    fn stop_particles(&mut self, _z: &mut Zanim, a: usize) {
        let mine: Vec<usize> = self.sources.iter().filter(|(k, _)| k.0 == a).map(|(_, &s)| s).collect();
        for s in mine {
            self.ps.shut_off(s);
        }
    }
    fn delete_particles(&mut self, _z: &mut Zanim, a: usize) {
        let mine: Vec<((usize, u8), usize)> = self.sources.iter().filter(|(k, _)| k.0 == a).map(|(k, &s)| (*k, s)).collect();
        for (k, s) in mine {
            self.ps.delete_source(s);
            self.sources.remove(&k);
        }
    }
    fn before_task(&mut self, z: &mut Zanim, a: usize) {
        if let Some(f) = self.free.as_deref_mut() {
            // lane pworld2: no record -- a refusal in the last task skipped (counted), the walk goes on
            if let Some(r) = z.refused.take() {
                *f.refused.entry(r).or_default() += 1;
            }
            return;
        }
        let Some(name) = z.anim_name(a).map(|n| String::from_utf8_lossy(n).into_owned()) else { return };
        let k = self.task_seen.entry(name.clone()).or_default();
        let nth = *k;
        *k += 1;
        let Some(ti) = self.rec.tasks.iter().enumerate().filter(|t| t.1.0 == name).nth(nth).map(|t| t.0) else { return };
        // lane M13: the game's acts the record shows before this task (after the one before it)
        self.fire_deferred(z, ti);
        self.task_prio = Some(z.anims[a].priority);
        // and the anim's node arguments where the game's nodes stand as the task finds them
        // (`[fe] Ta`: a weapon's fire point moves with its holder -- fed)
        if let Some(ns) = self.rec.task_nodes.get(ti) {
            for (_, p, name, m) in ns {
                let key = format!("#n{p:x}").into_bytes();
                // lane M14: a node OBJECT_MOTION moves here: its matrix computed, held to the task's
                // (its local one is its world one: the chain of one matrix)
                if self.nodes.moved.contains(&key)
                    && let Some(x) = self.nodes.named.get(&key)
                {
                    // BuildMTW: Multiply(node, &m) from the unit -- sceVu0MulMatrix(out, node, unit): the
                    // unit's rows through the node's (lane M15: a -0 kept, which node * unit loses)
                    let w = mul(&crate::particles::IDENTITY, x);
                    if w.iter().zip(m).all(|(a, b)| a.to_bits() == b.to_bits()) {
                        self.stats.motion_nodes.0 += 1;
                    } else {
                        self.stats.motion_nodes.1 += 1;
                        if self.stats.motion_first.len() < 10 {
                            self.stats.motion_first.push(format!(
                                "frame {}: {name}'s node at its task: {:08x?} here, {:08x?} the record's",
                                self.rec.frame,
                                w.map(f32::to_bits),
                                m.map(f32::to_bits)
                            ));
                        }
                        self.nodes.named.insert(key.clone(), *m);
                    }
                    continue;
                }
                if let Some(x) = self.nodes.named.get_mut(&key) {
                    *x = *m;
                    self.stats.node_args_fed += 1;
                    // lane M14: the task's own chain (`[fe] Tc`): each matrix TransformToWorld
                    // walks, root first here
                    if let Some(c) = self.rec.task_chains.get(ti).and_then(|cs| cs.iter().find(|c| c.0 == *p))
                        && !c.1
                        && c.2.len() == 1
                    {
                        self.nodes.own_only.insert(key.clone());
                    }
                    if let Some(c) = self.rec.task_chains.get(ti).and_then(|cs| cs.iter().find(|c| c.0 == *p))
                        && c.1
                        && !std::env::var("MZ_NC").is_ok_and(|v| v == "nochain" || v == "notc")
                    {
                        self.nodes.chains.insert(key, c.2.iter().rev().copied().collect());
                        self.stats.chains_tc += 1;
                        continue;
                    }
                    // the node's chain of local matrices (`[ms] T`, the trees before this walk) whose
                    // product is the task's world matrix: TransformToWorld through it (MZ_NC=nochain:
                    // through the world matrix)
                    let chain = self.rec.chains.iter().chain(&self.rec.chains_next).find(|c| &c.1 == name && chain_product(&c.2).iter().zip(m).all(|(a, b)| a.to_bits() == b.to_bits()));
                    if std::env::var_os("MZ_CHAINDBG").is_some() && !name.starts_with(char::is_uppercase) {
                        let cands: Vec<String> = self.rec.chains.iter().filter(|c| &c.1 == name).map(|c| {
                            let pm = chain_product(&c.2);
                            format!("{} {:08x?}", c.0, [pm[12].to_bits(), pm[13].to_bits(), pm[14].to_bits()])
                        }).collect();
                        eprintln!("[chain] frame {} {name} {:08x?}: {} -- {cands:?}", self.rec.frame, [m[12].to_bits(), m[13].to_bits(), m[14].to_bits()], chain.is_some());
                    }
                    match chain {
                        Some(c) if !std::env::var("MZ_NC").is_ok_and(|v| v == "nochain") => {
                            self.nodes.chains.insert(key, c.2.clone());
                            self.stats.chains.0 += 1;
                        }
                        _ => {
                            self.nodes.chains.remove(&key);
                            self.stats.chains.1 += 1;
                        }
                    }
                }
            }
        }
        let t = &self.rec.tasks[ti];
        // the valves the game (or the tasks before) set: the record's where they differ here
        for (n, v) in &t.3 {
            let i = match z.valve_by_name(n.as_bytes()) {
                Some(i) => i,
                None => z.valve_create(n.as_bytes(), 2),
            };
            if z.valves[i].value != *v as u16 {
                z.set_valve(i, *v);
                *self.stats.valves_fed.entry(n.clone()).or_default() += 1;
            }
        }
        if z.anims[a].paused != t.2 {
            z.anims[a].paused = t.2;
            *self.stats.paused_fed.entry(name.clone()).or_default() += 1;
        }
        // sequences the game's code started (CZAnim::ActivateSequence by name: an AI's
        // on_aware ...): a sequence the record runs from its first command this walk that runs
        // not here and no CALL_SEQUENCE of the anim's lines names
        if let Some(q) = self.queues.get(&name) {
            let lines: Vec<&RecLine> = q.iter().map(|&i| &self.rec.lines[i]).filter(|l| l.task.is_none_or(|k| k == ti)).collect();
            let called: Vec<usize> = lines
                .iter()
                .filter(|l| l.ty == exec::ty::CALL_SEQUENCE)
                .filter_map(|l| z.call_seq_target(a, l.seq, l.pc))
                .collect();
            let mut started = vec![];
            for l in &lines {
                if started.contains(&l.seq) || called.contains(&l.seq) {
                    continue;
                }
                started.push(l.seq);
                if l.pc == 28 && z.anims[a].state == 4 && !z.seq_running(a, l.seq) && !z.anims[a].paused {
                    z.start_seq(a, l.seq);
                    *self.stats.seqs_fed.entry(format!("{name} {}", l.seq)).or_default() += 1;
                    // lane M12: an AI script's response (CAiSScript::ActivateSequence) pauses the AI's
                    // own sequence first -- a running, unpaused sequence of the anim past the main one
                    // that the record's walk no longer ticks (fed with the start, counted)
                    for k in 1..64 {
                        if k == l.seq || !z.seq_running(a, k) || z.seq_is_paused(a, k) || lines.iter().any(|x| x.seq == k) {
                            continue;
                        }
                        if z.pause_seq(a, k) {
                            *self.stats.seqs_fed.entry(format!("{name} {k} paused")).or_default() += 1;
                        }
                    }
                }
            }
        }
    }
    fn feeds(&mut self, z: &Zanim, ty: u16) -> bool {
        if self.feed_types.contains(&ty) {
            return true;
        }
        let Some(a) = z.cur_anim else { return false };
        z.anim_name(a).is_some_and(|n| self.feed_anims.iter().any(|f| f.as_bytes() == n))
    }
    fn sound(&mut self, z: &mut Zanim, a: usize, pc: usize) {
        // (lane snd6) the command's sound itself, where the viewer asked for the mission's sound
        if self.sound.is_some() {
            let place = ui::sound::zanim_sound_place(z, self, a, pc);
            let late = self.task_prio.is_some_and(|p| p >= SOUND_POST_TICK);
            if let Some(s) = self.sound.as_deref_mut() {
                if late {
                    s.late.push(ui::sound::Late::Zanim { a, pc, place });
                } else {
                    s.zanim_sound_placed(z, a, pc, Some(place));
                }
            }
        }
        // zAnimSoundTick's music: flag 0x80 starts the sound (GetSoundRef: flag 1 takes a node
        // instead), 0x400 as CSndJukebox::Play(1), 0x800 as Play(3)
        let b = &z.anims[a].seq;
        let flags = u16::from_le_bytes([b[pc + 4], b[pc + 5]]);
        if flags & 1 != 0 || flags & 0x80 == 0 || flags & 0xC00 == 0 {
            return;
        }
        let name = z.name(a, b[pc + 6] as usize).map(|n| String::from_utf8_lossy(n).into_owned());
        self.cues.push((if flags & 0x400 != 0 { 1 } else { 3 }, name));
    }
    fn cmd_end(&mut self, z: &mut Zanim, ty: u16, pc: usize) {
        // lane ai4: the AI's tasks' End with no record (mzfree.rs)
        if self.free.is_some() {
            self.free_end(z, ty, pc);
        }
    }
    fn begin_hook(&mut self, z: &mut Zanim, ty: u16, pc: usize) {
        // lane aigoto: the ai set's Begins with no record (ui::exec hands every non-core command's Begin here, not to
        // other_begin): CTGoto::Begin, CTPlay::Begin, ... were skipped in the free loop -- their Ticks ran without them
        if self.free.is_some() && sim::aitask::runs(ty) {
            self.free_begin(z, ty, pc);
            return;
        }
        if self.campar.as_ref().is_some_and(|c| c.id == ty) && !self.feeds(z, ty) {
            // lane pworld6: CAMERA_PARAMS' begin (CCamera::CmdBeginParams) on the world camera
            let Some(a) = z.cur_anim else { return };
            let b = &z.anims[a].seq;
            let rec = b[pc..pc + (u32::from_le_bytes(b[pc..pc + 4].try_into().unwrap()) >> 18) as usize].to_vec();
            let c = self.campar.as_mut().unwrap();
            c.begins += 1;
            if let Err(e) = crate::camparams::begin(&mut c.cam, &mut c.saved, &rec) {
                z.refused.get_or_insert(e);
            }
            return;
        }
        if Some(ty) == self.mission_cam && !self.feeds(z, ty) {
            // HUDTriggerMissionCamBegin: CZHudMissionCams::PlayCamera(the command's name) --
            // GetMissionCamByIdentifier (the cameras' list in order, the identifier compared with
            // strcmp), none while one plays; its anim activated (ActivateArg(0, 0): the record's
            // activation, as every game activation here). PlayCamera's other refusals (the HUD
            // owner's and the player's bit 0xE1.4, the abort valve at 1 or 2, the score pop-up) are
            // the game's state this side does not keep: taken as passing (counted)
            let Some(a) = z.cur_anim else { return };
            let id = z.name(a, z.anims[a].seq[pc + 4] as usize).map(<[u8]>::to_vec);
            if self.free.is_some() && self.film.is_some() {
                // lane pworld8: PlayCamera with no record (mzfree::Film)
                if let Err(e) = self.film_play(z, id) {
                    z.refused.get_or_insert(e);
                }
                return;
            }
            match id.and_then(|id| self.missioncams.iter().find(|c| c.0 == id)) {
                Some(c) if self.hud_cam.is_none() => {
                    if let Some(anim) = &c.1 {
                        self.hud_cam = Some(anim.clone());
                        self.mcam.0 += 1;
                    }
                }
                Some(_) => self.mcam.1 += 1,
                None => self.mcam.2 += 1,
            }
        }
    }
    fn other_begin(&mut self, z: &mut Zanim, ty: u16, pc: usize) -> bool {
        if self.free.is_some() {
            return self.free_begin(z, ty, pc);
        }
        // a begin that draws from rand (WAIT's range): the record's drawn value, from its [fe] R
        let Some((name, seq, rel)) = z.cur_cmd() else { return false };
        let Some(e) = self.expected(z, &name).cloned() else { return false };
        if e.seq != seq || e.pc != rel || e.ty != ty {
            return false;
        }
        if ty != exec::ty::WAIT {
            // a command this side does not run: its begin is the record's too (its tick fed)
            return true;
        }
        let Some((_, _, _, words)) = &e.r else { return false };
        if ty == exec::ty::WAIT && words.len() > 2 {
            self.note_walk_draw(1);
            let a = z.cur_anim.unwrap();
            z.anims[a].seq[pc + 8..pc + 12].copy_from_slice(&words[2].to_le_bytes());
            *self.stats.fed.entry("WAIT's rand draw".into()).or_default() += 1;
            return true;
        }
        false
    }
    fn other(&mut self, z: &mut Zanim, ty: u16, pc: usize, dt: &mut f32) -> Option<bool> {
        let (name, seq, rel) = z.cur_cmd()?;
        if ty == 0x3C && self.free.is_some() {
            // (lane n37) BODY_FALL_ON_MATERIAL_SOUND (func_0059A8E0, the death anims' seal_thud callback): the fall sound of
            // the material under the node's SEAL -- timeless, done at once whatever it finds. The sound is not played here
            return Some(true);
        }
        if ty == 0x1B && !self.feeds(z, ty) {
            // PARTICLE_SOURCE (zAnimParticleSourceTick): GetParticleSource (made on first use,
            // appended to Source::list), then the command onto the source
            let a = z.cur_anim?;
            let b = &z.anims[a].seq;
            let rec = b[pc..pc + (u32::from_le_bytes(b[pc..pc + 4].try_into().unwrap()) >> 18) as usize].to_vec();
            let (name, node) = (rec[0xC], rec[0xD]);
            let flags = u32::from_le_bytes(rec[4..8].try_into().unwrap());
            let node_id = if flags & 0x30 != 0 { z.get_node(self, a, node as usize, false) } else { None };
            // node->TransformToWorld of the origin (lane M13: through each matrix in turn)
            let node_world = if flags & 0x20 != 0 { node_id.and_then(|n| self.to_world(n, [0.0; 3])) } else { None };
            let s = match self.sources.get(&(a, name)) {
                Some(&s) => s,
                None => {
                    // lane pworld6: the world camera's far plane as the walk has it at the making (CAMERA_PARAMS
                    // computed); on a record, counted against the frame's `[ms] W`
                    if let Some(c) = self.campar.as_mut() {
                        let far = c.cam.p[pkt::camera::p::FAR];
                        if let Some(rf) = self.rec.cam_far {
                            if rf.to_bits() == far.to_bits() { c.far_at_make.0 += 1 } else { c.far_at_make.1 += 1 }
                        }
                        self.ps.far = Some(far);
                    }
                    let s = self.ps.create();
                    self.sources.insert((a, name), s);
                    self.new_sources.push(s);
                    s
                }
            };
            let args = |t: u8| z.arg_pnt(a, t);
            let tex = |i: usize| z.name(a, i).map(<[u8]>::to_vec);
            let model = |i: usize| z.name(a, i).map(<[u8]>::to_vec);
            if let Err(e) = self.ps.command(s, &rec, &args, if flags & 0x10 != 0 { node_id } else { None }, node_world, &tex, &model) {
                z.refused.get_or_insert(e);
            }
            // lane pworld7: m_dyntexlist holds handles -- a name no library has (GetTexHandle null: M51's "NA") is not
            // listed (the records' `[ms] P` lack it)
            let assets = &self.assets;
            self.ps.dyn_tex.retain(|t| assets.find_texture(t).is_some());
            return Some(true);
        }
        if ui::zanim::cmd_name(ty) == Some("LIGHT") && !self.feeds(z, ty) {
            // zAnimLightTick: the anim's light -- a local light (the reference's CLight node) or a
            // light map (one made here with the command's 0x400 when the reference has none); none
            // of either: done at once. Then the command's time (cmd->time at 0x3C, > 0): done once
            // the sequence's timer passes it, the dT left handed on. The light's place, range,
            // colour, opacity and blend (the light map the world's list draws) change no answer:
            // not kept (MZ_NC=lightnow: done at once -- a negative control)
            let a = z.cur_anim?;
            let b = &z.anims[a].seq;
            let flags = u16::from_le_bytes([b[pc + 4], b[pc + 5]]);
            let node = b[pc + 6];
            let time = f32::from_le_bytes(b[pc + 0x3C..pc + 0x40].try_into().unwrap());
            self.light_ticks += 1;
            let word = z.node_ref_word(a, node as usize);
            let is_light = word.is_some_and(|w| w >> 22 & 1 != 0);
            let local = word.is_some_and(|w| w >> 30 & 1 != 0);
            let present = if !is_light {
                false
            } else if local {
                z.get_node(self, a, node as usize, false).is_some()
            } else {
                if flags & 0x400 != 0 {
                    self.light_maps.insert((a, node));
                }
                self.light_maps.contains(&(a, node))
            };
            if word.is_none() || !present || crate::particles::nc("lightnow") {
                return Some(true);
            }
            if time > 0.0 {
                let t = z.cmd_timer();
                if !(*dt + t <= time) {
                    *dt -= time - t;
                    return Some(true);
                }
                *dt = 0.0;
                return Some(false);
            }
            return Some(true);
        }
        if Some(ty) == self.popup_id && self.popups.is_some() && !self.feeds(z, ty) {
            // lane pworld10: HUD_TRIGGER_POPUP (func_002AE340, client::popup): the anim's name at the record's byte 4
            let a = z.cur_anim?;
            let name = z.anims[a].seq.get(pc + 4).and_then(|&i| z.name(a, i as usize)).map(<[u8]>::to_vec);
            let film_menu = self.film.as_ref().map(|f| f.menu);
            let p = self.popups.as_deref_mut().unwrap();
            let Some(mut g) = p.gate else {
                z.refused.get_or_insert("HUD_TRIGGER_POPUP: hudOpenPopup's state (client::popup::Gate) not given".into());
                return Some(false);
            };
            // (a film's menu state, set by this walk, is the player's)
            if let Some(m) = film_menu {
                g.menu = m;
            }
            if let Some(v) = z.valve_by_name(b"mission_abort") {
                g.abort = Some(z.valves[v].value);
            }
            if let Some(v) = z.valve_by_name(b"HelpWindowsEnabled") {
                g.help = Some(z.valves[v].value as i32);
            }
            let alive = Some(g.owner_alive);
            let r = p.anim_cmd(name.as_deref(), alive, &mut g);
            p.gate = Some(g);
            if let Some(f) = self.film.as_deref_mut() {
                f.menu = g.menu;
            }
            return Some(r);
        }
        if Some(ty) == self.mission_cam && !self.feeds(z, ty) {
            // HUDTriggerMissionCamTick: done when no mission camera plays (IsPlaying: m_animhandle
            // set; CZHudMissionCams::HudTick clears it once the camera's anim no longer runs --
            // between the walks). MZ_NC=mcamdone: always done (a negative control)
            self.mcam.3 += 1;
            return Some(self.hud_cam.is_none() || crate::particles::nc("mcamdone"));
        }
        if Some(ty) == self.cam_indoors && !self.feeds(z, ty) {
            // CAMERA_INDOORS (CCamera::CmdTickIndoorsTest): the world camera's m_IsInside (MZ_NC=cam0:
            // always 0 -- a negative control; camnow, the camera a frame later, is vacuous on rec24a)
            self.indoors_ticks += 1;
            return Some(self.cam_inside && !crate::particles::nc("cam0"));
        }
        if Some(ty) == self.indoors && !self.feeds(z, ty) && self.free.as_ref().is_some_and(|f| f.player_inside.is_some()) {
            // lane pworld5: the walk with no record -- the player body's m_inside as its own tick left it (the
            // caller's: `Free::player_inside`); not given, the command is refused (mzfree)
            self.indoors_ticks += 1;
            return Some(self.free.as_ref().and_then(|f| f.player_inside).unwrap_or(false) && !crate::particles::nc("indoors0"));
        }
        if Some(ty) == self.indoors && !self.feeds(z, ty) && self.free.is_none() {
            // PLAYER_INDOORS (CftsPlayer::CmdTickIndoorsTest): the player body's m_inside as it stood
            // at the record's line this tick stands for (MZ_NC=indoors0: always 0 -- a negative control)
            let pre = format!("{name} ");
            let k = z.trace.as_ref().map_or(0, |t| t.iter().filter(|l| l.starts_with(&pre)).count());
            let idx = self.queues.get(&name).and_then(|q| q.get(k)).copied().unwrap_or(usize::MAX);
            let v = self.inside_at.iter().rev().find(|x| x.0 <= idx).map_or(self.inside0, |x| x.1);
            self.indoors_ticks += 1;
            return Some(v && !crate::particles::nc("indoors0"));
        }
        if Some(ty) == self.inregion && !self.feeds(z, ty) && self.aimaps.is_some() && !self.rec.census.is_empty() {
            let a = z.cur_anim?;
            let b = &z.anims[a].seq;
            let rec = b[pc..pc + (u32::from_le_bytes(b[pc..pc + 4].try_into().unwrap()) >> 18) as usize].to_vec();
            // the census before the record's line this tick stands for
            let pre = format!("{name} ");
            let k = z.trace.as_ref().map_or(0, |t| t.iter().filter(|l| l.starts_with(&pre)).count());
            let idx = self.queues.get(&name).and_then(|q| q.get(k)).copied().unwrap_or(usize::MAX);
            let ci = self.rec.census.iter().rposition(|c| c.at <= idx).unwrap_or(0);
            let r = self.inregion_tick(z, a, &rec, ci);
            return match r {
                Ok(v) => Some(v),
                Err(e) => {
                    z.refused.get_or_insert(e);
                    Some(false)
                }
            };
        }
        if ty == self.wind && !self.feeds(z, ty) {
            // WIND (CWind::CmdTickWind) on the world's wind
            let a = z.cur_anim?;
            let b = &z.anims[a].seq;
            let rec = b[pc..pc + (u32::from_le_bytes(b[pc..pc + 4].try_into().unwrap()) >> 18) as usize].to_vec();
            self.ps.wind.command(&rec);
            return Some(true);
        }
        if ty == 0x22 && !self.feeds(z, ty) {
            // IRIS_EFFECT (func_00264610)
            let a = z.cur_anim?;
            let rec = z.anims[a].seq[pc..pc + (u32::from_le_bytes(z.anims[a].seq[pc..pc + 4].try_into().unwrap()) >> 18) as usize].to_vec();
            let timer = z.cmd_timer();
            return match self.effect.iris_command(&rec, timer, dt) {
                Ok(d) => Some(d),
                Err(e) => {
                    z.refused.get_or_insert(e);
                    Some(true)
                }
            };
        }
        if ty == 0x21 && !self.feeds(z, ty) {
            // lane pworld9: BLUR3D (func_00264A40) on thePipe's m_color0
            let a = z.cur_anim?;
            let rec = z.anims[a].seq[pc..pc + (u32::from_le_bytes(z.anims[a].seq[pc..pc + 4].try_into().unwrap()) >> 18) as usize].to_vec();
            let timer = z.cmd_timer();
            self.stats.blur_cmds += 1;
            if crate::particles::nc("blurnow") {
                return Some(true);
            }
            return match self.effect.blur_command(&rec, timer, dt) {
                Ok(d) => Some(d),
                Err(e) => {
                    z.refused.get_or_insert(e);
                    Some(true)
                }
            };
        }
        if (ty == 0x24 || ty == 0x23) && self.lens.as_ref().is_some_and(|l| l.dropped) && !self.feeds(z, ty) {
            // lane pworld8: the lens state dropped at a film's clean-up (mzfree::Lens::dropped)
            z.refused.get_or_insert(format!("{}: the lens anims' state unknown (client::mzfree::LensFx refused)", if ty == 0x24 { "TRUE_COLOR_SCALE" } else { "SCALE_COLOR" }));
            return Some(false);
        }
        if (ty == 0x24 || ty == 0x37 || ty == 0x23) && self.lens.is_some() && !self.feeds(z, ty) {
            // lane pworld7: TRUE_COLOR_SCALE (func_002642F0) and MESSAGE (zAnimMessageTick)
            let a = z.cur_anim?;
            let b = &z.anims[a].seq;
            let rec = b[pc..pc + (u32::from_le_bytes(b[pc..pc + 4].try_into().unwrap()) >> 18) as usize].to_vec();
            let r = if ty == 0x23 {
                // lane pworld8: SCALE_COLOR (func_00264580)
                self.lens.as_mut().unwrap().scale_color(&rec)
            } else if ty == 0x24 {
                let timer = z.cmd_timer();
                self.lens.as_mut().unwrap().true_color_scale(&rec, timer, dt)
            } else {
                let names: Vec<Option<Vec<u8>>> = (0..=u16::from_le_bytes([rec[4], rec[5]]) as usize).map(|i| z.name(a, i).map(|n| n.to_vec())).collect();
                let r = self.lens.as_mut().unwrap().message(&rec, |i| names.get(i).cloned().flatten());
                if r.is_ok() {
                    // lane pworld11: which anim queued the line, and where
                    eprintln!("[pw] MESSAGE {:?} from {} pc {pc:#x}", self.lens.as_ref().unwrap().messages.last().map(|m| &m.text), String::from_utf8_lossy(z.anim_name(a).unwrap_or(b"?")));
                }
                r
            };
            return match r {
                Ok(d) => Some(d),
                Err(e) => {
                    z.refused.get_or_insert(e);
                    Some(false)
                }
            };
        }
        if (ty == 0x25 || ty == 0x26) && !self.feeds(z, ty) {
            // lane pworld5: RIPPLE (func_00263F90) and RIPPLE_NODE_GROUP (func_00263E20) -- each returns true on every
            // path (timeless: the dT untouched); what they do to theWaterRippleManager is client::tick::Ripples'
            self.stats.ripple_cmds += 1;
            return Some(true);
        }
        if let Some(k) = self.film.as_ref().and_then(|f| f.ids.iter().position(|i| *i == Some(ty)))
            && !self.feeds(z, ty)
        {
            // lane pworld8: DYNAMICS_RELEASE/ACQUIRE_CAMERA, SET/GET_CAMERA_REGION_TEST (mzfree::Film)
            let a = z.cur_anim?;
            let b = &z.anims[a].seq;
            let rec = b[pc..pc + (u32::from_le_bytes(b[pc..pc + 4].try_into().unwrap()) >> 18) as usize].to_vec();
            return match self.film.as_mut().unwrap().cmd(k, &rec) {
                Ok(d) => Some(d),
                Err(e) => {
                    z.refused.get_or_insert(e);
                    Some(false)
                }
            };
        }
        if self.campar.as_ref().is_some_and(|c| c.id == ty) && !self.feeds(z, ty) {
            // lane pworld6: CAMERA_PARAMS (CCamera::CmdTickParams) on the world camera
            let a = z.cur_anim?;
            let b = &z.anims[a].seq;
            let rec = b[pc..pc + (u32::from_le_bytes(b[pc..pc + 4].try_into().unwrap()) >> 18) as usize].to_vec();
            let timer = z.cmd_timer();
            let c = self.campar.as_mut().unwrap();
            c.ticks += 1;
            return match crate::camparams::tick(&mut c.cam, &c.saved, &rec, timer, dt) {
                Ok(d) => Some(d),
                Err(e) => {
                    z.refused.get_or_insert(e);
                    Some(false)
                }
            };
        }
        self.fed(z, &name, seq, rel, ty, Some(pc), Some(dt))
    }
}

/// Lane M15: the world's collision for OBJECT_MOTION's walls off the disc (`sim::collide` over a
/// second LoadWorld of the map: the cells, their atoms and DI clutter -- the mission's own nodes,
/// and nodes an anim moved, are not in it), its materials, VU0's micro programs. Leaked: it lives
/// as long as the replay. Hits on the mission's own nodes (its vehicles, its characters) are
/// the record's: the caller tells them by the record's hits holding this world's in order and more.
pub fn disc_walls(files: &mut gamez::files::Files, map: &str, ftscore: &overlay::Overlay) -> Option<Box<WallsFn>> {
    let mut eng = gamez::world::Engine::new();
    let world = eng.load_world(files, map).flatten()?;
    let mats = sim::material::Materials::load(files, map, world.default_material.as_deref())?;
    let eng: &'static gamez::world::Engine = Box::leak(Box::new(eng));
    let world: &'static gamez::world::World = Box::leak(Box::new(world));
    let mats: &'static sim::material::Materials = Box::leak(Box::new(mats));
    let mut vu0 = sim::body::Vu0::new(ftscore)?;
    let mut col = sim::collide::Collide::new(world, &eng.assets);
    col.materials = Some(mats);
    Some(Box::new(move |s: &mut sim::collide::Set| {
        col.refused = None;
        col.intersect(&mut vu0, s, std::ptr::null());
        match col.refused.take() {
            Some(r) => Err(format!("the world's collision refused: {r:?}")),
            None => Ok(()),
        }
    }))
}

/// Lane M17: the mission's cameras (CMission::LoadMissionCams: missioncams.rdr's MISSIONCAMS, each
/// item's IDENTIFIER and ON_CALL_ANIMATION, in order) -- from the mission's readerm.zar.
pub fn mission_cams(files: &mut gamez::files::Files, db: &str) -> Result<Vec<(Vec<u8>, Option<Vec<u8>>)>, String> {
    let dir = if db.starts_with("mp") { "mp" } else { "sp" };
    let b = files.open(&format!("/run/{dir}/{db}/readerm.zar")).ok_or("no readerm.zar")?;
    let z = gamez::zar::Zar::open(&b, 0, 1).ok_or("readerm.zar")?;
    let key = z.root.find(b"missioncams.rdr").ok_or("no missioncams.rdr")?;
    let r = gamez::rdr::create(z.fetch(key).ok_or("missioncams.rdr's data")?).ok_or("missioncams.rdr")?;
    let Some(gamez::rdr::Found::Value(cams)) = gamez::rdr::findtag(&r, b"MISSIONCAMS") else { return Err("no MISSIONCAMS".into()) };
    let gamez::rdr::Data::Array(items) = &cams.data else { return Err("MISSIONCAMS not an array".into()) };
    let s = |v: &gamez::rdr::Value, t: &[u8]| gamez::rdr::find_string(v, t).flatten().map(<[u8]>::to_vec);
    Ok(items.iter().map(|c| (s(c, b"IDENTIFIER").unwrap_or_default(), s(c, b"ON_CALL_ANIMATION"))).collect())
}

/// Lane M17: the world's ground hits under a point (PLAYER_INDOORS's m_inside): `CGrid::GetAltitude`
/// over a LoadWorld of the map's (type 2, no characters, nothing ignored).
/// (lane n37) The world's collision for both of the free walk's questions over ONE LoadWorld: OBJECT_MOTION's walls
/// ([`disc_walls`]), the altitude probe ([`disc_altitude`]) and the materials the walls' hits are named by.
pub fn disc_collision(files: &mut gamez::files::Files, map: &str, ftscore: &overlay::Overlay) -> Option<(Box<WallsFn>, Box<AltFn>, sim::material::Materials)> {
    let mut eng = gamez::world::Engine::new();
    let world = eng.load_world(files, map).flatten()?;
    let mats = sim::material::Materials::load(files, map, world.default_material.as_deref())?;
    let eng: &'static gamez::world::Engine = Box::leak(Box::new(eng));
    let world: &'static gamez::world::World = Box::leak(Box::new(world));
    let lm: &'static sim::material::Materials = Box::leak(Box::new(mats.clone()));
    let mut vu0 = sim::body::Vu0::new(ftscore)?;
    let mut col = sim::collide::Collide::new(world, &eng.assets);
    col.materials = Some(lm);
    let walls: Box<WallsFn> = Box::new(move |s: &mut sim::collide::Set| {
        col.refused = None;
        col.intersect(&mut vu0, s, std::ptr::null());
        match col.refused.take() {
            Some(r) => Err(format!("the world's collision refused: {r:?}")),
            None => Ok(()),
        }
    });
    let mut vu1 = sim::body::Vu0::new(ftscore)?;
    let mut col1 = sim::collide::Collide::new(world, &eng.assets);
    let alt: Box<AltFn> = Box::new(move |p: [f32; 3]| {
        let mut s = sim::collide::Set { word0: 2, tail: p, tip: p, buf: 256, mask: u32::MAX, ignore: None, hits: vec![] };
        col1.refused = None;
        col1.altitude(&mut vu1, &mut s, std::ptr::null());
        match col1.refused.take() {
            Some(r) => Err(format!("the world's altitude refused: {r:?}")),
            None => Ok(s.hits),
        }
    });
    Some((walls, alt, mats))
}

pub fn disc_altitude(files: &mut gamez::files::Files, map: &str, ftscore: &overlay::Overlay) -> Option<Box<AltFn>> {
    let mut eng = gamez::world::Engine::new();
    let world = eng.load_world(files, map).flatten()?;
    let eng: &'static gamez::world::Engine = Box::leak(Box::new(eng));
    let world: &'static gamez::world::World = Box::leak(Box::new(world));
    let mut vu0 = sim::body::Vu0::new(ftscore)?;
    let mut col = sim::collide::Collide::new(world, &eng.assets);
    Some(Box::new(move |p: [f32; 3]| {
        let mut s = sim::collide::Set { word0: 2, tail: p, tip: p, buf: 256, mask: u32::MAX, ignore: None, hits: vec![] };
        col.refused = None;
        col.altitude(&mut vu0, &mut s, std::ptr::null());
        match col.refused.take() {
            Some(r) => Err(format!("the world's altitude refused: {r:?}")),
            None => Ok(s.hits),
        }
    }))
}

/// ai::INREGION against the record (lane M11).
#[derive(Clone, Debug, Default)]
pub struct RStats {
    /// Ticks computed, by the kind (1 an entity, 2 a team, 3 a weapon's pickup), and how many
    /// answered true.
    pub ticks: BTreeMap<u8, usize>,
    pub true_ticks: usize,
    /// The census's entities whose m_mapLoc this side computed (CAiMaps::GetLocation of m_posW, kept
    /// when off every map): equal to the game's, differing; and those taken from the census (an
    /// entity first seen off the maps: fed).
    pub locs: (usize, usize),
    pub locs_fed: usize,
    /// Pickups placed by GetLocation in the ticks (computed).
    pub pickups: usize,
    /// The nearest any tick's subject came to its region (cells outside it, the tick's place).
    pub nearest: Option<(i32, String)>,
    /// Census inputs fed: entities' places, teams and life, pickups' places and weapons.
    pub ents_fed: usize,
    pub pickups_fed: usize,
    /// What the ticks asked: "<region> <kind> <subject>" and how often (the subject the entity's
    /// name, the team mask or the weapon's id).
    pub asked: BTreeMap<String, usize>,
    /// Those that answered true, and how often.
    pub asked_true: BTreeMap<String, usize>,
    pub first: Vec<String>,
}

impl RStats {
    fn near(&mut self, r: &sim::aimap::Region, l: sim::aimap::Loc, what: &str) {
        if l.map != r.loc.map {
            return;
        }
        let gap = |v: i32, lo: i32, n: i32| if v < lo { lo - v } else if v >= lo + n { v - (lo + n) + 1 } else { 0 };
        let d = gap(l.x as i32, r.loc.x as i32, r.dx as i32).max(gap(l.y as i32, r.loc.y as i32, r.dy as i32));
        if self.nearest.as_ref().is_none_or(|n| d < n.0) {
            self.nearest = Some((d, format!("{what} {d} cells from {}", r.name)));
        }
    }
}

impl MHost<'_> {
    /// CTRegion::Tick: the region by its corner cell (`m_loc`, word 2), then by the kind (byte 0x19):
    /// 1 the named entity's m_mapLoc in it (TASK_ENT: the name's index at 0x12), 2 a live entity of
    /// the team mask (0x10) in it (func_0056D530), 3 a pickup of the weapon (0x10) in it, its place by
    /// GetLocation (the list's order, the first that is). MZ_NC=team: a team's test passing any
    /// live entity (a negative control: the enemies stand in the SEALs' regions).
    fn inregion_tick(&mut self, z: &Zanim, a: usize, rec: &[u8], ci: usize) -> Result<bool, String> {
        let w = |k: usize| u32::from_le_bytes(rec[k..k + 4].try_into().unwrap());
        let maps = self.aimaps.as_deref().ok_or("no AI maps")?;
        let loc = sim::aimap::Loc::from_word(w(8));
        let Some(region) = maps.region_at(loc) else {
            return Ok(false);
        };
        let region = region.clone();
        let kind = rec[0x19];
        let nc_team = std::env::var("MZ_NC").is_ok_and(|v| v == "team");
        let c = &self.rec.census[ci];
        let locs = &self.census[ci];
        *self.rstats.ticks.entry(kind).or_default() += 1;
        let subject = match kind {
            1 => z.name(a, u16::from_le_bytes([rec[0x12], rec[0x13]]) as usize).map(|n| String::from_utf8_lossy(n).into_owned()).unwrap_or_default(),
            _ => format!("{:#x}", w(0x10)),
        };
        *self.rstats.asked.entry(format!("{} {kind} {subject}", region.name)).or_default() += 1;
        let r = match kind {
            1 => {
                let ni = u16::from_le_bytes([rec[0x12], rec[0x13]]) as usize;
                let name = z.name(a, ni).map(|n| String::from_utf8_lossy(n).into_owned()).ok_or("INREGION: no entity name")?;
                match c.ents.iter().find(|e| e.name.eq_ignore_ascii_case(&name)) {
                    Some(e) => {
                        let l = locs[&e.id];
                        self.rstats.near(&region, l, &name);
                        region.contains(l)
                    }
                    None => false,
                }
            }
            2 => {
                let team = w(0x10);
                let mut found = false;
                for e in &c.ents {
                    if found {
                        break;
                    }
                    if e.alive && (team & e.team != 0 || nc_team) {
                        let l = locs[&e.id];
                        self.rstats.near(&region, l, &e.name);
                        found = region.contains(l);
                    }
                }
                team != 0 && found
            }
            3 => {
                let weapon = w(0x10) as i32;
                let mut found = false;
                for p in &c.pickups {
                    if found {
                        break;
                    }
                    if p.weapon >= 0 && p.weapon == weapon {
                        self.rstats.pickups += 1;
                        if let Some(l) = maps.location(p.pos) {
                            self.rstats.near(&region, l, "a pickup");
                            found = region.contains(l);
                        }
                    }
                }
                found
            }
            k => return Err(format!("INREGION of kind {k} (a database node's: not modelled)")),
        };
        // MZ_NC=infalse: every INREGION answers false (a negative control: the walk's true answers)
        let r = r && !std::env::var("MZ_NC").is_ok_and(|v| v == "infalse");
        if r {
            self.rstats.true_ticks += 1;
            *self.rstats.asked_true.entry(format!("{} {kind} {subject}", region.name)).or_default() += 1;
        }
        Ok(r)
    }

    /// A command's result from the record: the anim's next line, which must be this command
    /// (sequence, offset, type); its `[fe] R` sets the dT left and the record's bytes.
    #[allow(clippy::too_many_arguments)]
    fn fed(&mut self, z: &mut Zanim, anim: &str, seq: usize, pc: usize, ty: u16, abs: Option<usize>, dt: Option<&mut f32>) -> Option<bool> {
        if self.free.is_some() {
            // lane pworld2: no record -- the stand-in's answer (mzfree.rs)
            let _ = (anim, seq, pc);
            return Some(self.free_cmd(z, ty, abs, dt));
        }
        let Some(e) = self.expected(z, anim).cloned() else {
            z.refused.get_or_insert(format!("{anim} {seq} {pc} {ty:x}: the record has no more lines of the anim this walk"));
            return Some(true);
        };
        if e.seq != seq || e.pc != pc || e.ty != ty {
            z.refused.get_or_insert(format!("{anim} {seq} {pc} {ty:x} here, the record's next is {}", e.key()));
            return Some(true);
        }
        let tn = ui::zanim::cmd_name(ty).map(str::to_string).unwrap_or(format!("{ty:#x}"));
        *self.stats.fed_by_anim.entry(format!("{tn} {}", anim.split('#').next().unwrap_or(anim))).or_default() += 1;
        *self.stats.fed.entry(tn).or_default() += 1;
        if ty == 0x0A {
            // RANDOM_WEIGHT draws once (zAnimRandomWeightTick): after the jukebox when its task runs
            // after CSnd::PostTick's (lane M13)
            self.note_walk_draw(1);
        }
        if let (Some(abs), Some(dt), Some((_, out, _, words))) = (abs, dt, &e.r) {
            *dt = *out;
            if let Some(a) = z.cur_anim {
                let b = &mut z.anims[a].seq;
                for (k, w) in words.iter().enumerate() {
                    if abs + 4 * k + 4 <= b.len() && k > 0 {
                        b[abs + 4 * k..abs + 4 * k + 4].copy_from_slice(&w.to_le_bytes());
                    }
                }
            }
        }
        Some(e.done)
    }
}

/// The mission's ZAnim, its host's state and the effect.
pub struct Mission {
    /// (lane rand1) noise50.tif's pixel count: CCoreState::Tick's RandomizeOverlay draws one a pixel each frame the
    /// mission runs unpaused (`overlay_draws`); None: the texture not found (no draws: the stream parts)
    pub noise_pixels: Option<u64>,
    /// (lane ai2) the walk's `ai_tick` as it ran the AIs: the stream's state at the AIs' start and, by SEAL, the
    /// offset past its PreTick's draws (its sensing and its state draws) -- where the game's CZSealBody::PreTick
    /// draws its body's picks (PickVariant) after its controller's PreTick, before the next entity's
    pub ai_slots: Option<(u64, Vec<u64>)>,
    /// (lane ai4) the free walk's wind ticks (their dTs) queued for RenderWorld's CWorld::Update: the wind's three draws
    /// land after the entities and the jukebox, the last before the overlay (`Mission::wind_free_tick`)
    pub wind_free: Vec<f32>,
    pub z: Zanim,
    pub nodes: Nodes,
    pub effect: PipeEffect,
    pub stats: Stats,
    /// The anims of the mission's and common sets, by name.
    pub names: std::collections::HashSet<String>,
    /// Types fed although modelled (negative controls).
    pub feed_types: Vec<u16>,
    /// Anims fed whole (but their flow): `MZ_FEED_ANIMS`, default drop_item (lane M12: a dropped weapon's, activated by the game on the pickup's node; computed on a record with `[ms] Ab`). Lane M17: camera_jiggle computed (the player's camera_effects node: `MHost::find_child`).
    pub feed_anims: Vec<String>,
    /// The first divergence (frame, what).
    pub diverged: Option<(u32, String)>,
    /// The particle system (lane M10), the anims' sources in it, the record's source each is
    /// (`[pt] M`'s pointer, by source index), and the comparisons ([`PStats`]).
    pub ps: crate::particles::System,
    pub sources: BTreeMap<(usize, u8), usize>,
    pub source_ptr: BTreeMap<usize, u32>,
    pub ptrs_seen: std::collections::HashSet<u32>,
    pub pstats: PStats,
    /// lodLevelLimits / ageRateLimits (SetDynamicLOD's tables: `Instance::ageFactor` by the
    /// lodLevel valve), from the image (`set_image`).
    pub age_rates: Option<[(i32, f32); 5]>,
    /// Lane M14: the lodLevel the last zVid_Swap set (the record's `lod_swap`, fed: the host's
    /// frame time); `None` until the record's first, the valve's value then.
    pub lod_level: Option<i32>,
    /// The SEAL each `#seal` argument node stands for (the game's StartRipple passes the SEAL:
    /// matched by place at its source's first tick -- fed).
    pub seal_args: BTreeMap<Vec<u8>, String>,
    pub seal_arg_n: usize,
    /// Whether the rand stream is this side's since the last overlay (the census's chain).
    pub rand_chain: bool,
    /// The last frame's camera matrix (`[ms] W`).
    pub last_cam: Option<[f32; 16]>,
    /// Lane pworld9: the node universe's camera as the record walk left it (before the frame's own is fed over it).
    pub walk_cam: Option<[f32; 16]>,
    /// The last Particle::Render's buffer (its frame): what the viewer draws.
    pub drawn: Option<(u32, Vec<crate::particles::Drawn>)>,
    pub others_after_overlay: u64,
    /// zVid.frameTime of each RenderWorld since the last RandomizeOverlay (the wind's steps).
    pub wind_dt: Vec<f32>,
    /// Lane M11: the AI maps (`set_aimaps`), each entity's m_mapLoc as computed here (by id), the
    /// INREGION counts.
    pub aimaps: Option<sim::aimap::AiMaps>,
    /// Lane M14: the mission's materials (`set_materials`).
    pub materials: Option<sim::material::Materials>,
    /// Lane M15: the world's collision for OBJECT_MOTION's walls ([`Mission::set_walls`]).
    pub walls: Option<Box<WallsFn>>,
    /// Lane M14: OBJECT_MOTION's ground computed (a record with `[ms] Ab`: drop_item no longer fed).
    pub motion_on: bool,
    pub ent_locs: BTreeMap<u32, sim::aimap::Loc>,
    pub rstats: RStats,
    /// The record's command type names (its first walk's `cmd_names`).
    pub cmd_names: BTreeMap<u16, String>,
    /// Lane M11: the census's callers by name (`[ms] Zn`), the draws after the overlay last
    /// window per caller not computed (B), those of frames without an overlay since (pending), the
    /// jukebox (`[ms] Jb`) and the counts.
    pub zn: BTreeMap<u32, String>,
    pub zp_b: BTreeMap<String, u64>,
    pub zp_pending: BTreeMap<String, u64>,
    pub jukebox: Option<crate::jukebox::Jukebox>,
    /// (lane n48) the AIs' voice queue and its groups' picks (`crate::vocal`), ticked after the jukebox's
    pub vocal: Option<crate::vocal::Vocal>,
    pub zstats: ZStats,
    /// Lane M11: the ripple anims the SEALs hold (`[ms] Hw`: the anim's pointer, its SEAL and name),
    /// those bound to a `#seal` stand-in, and each SEAL's ripple node matrix (the latest HandleWater).
    pub hw_owner: Vec<(u32, String, String)>,
    pub hw_bound: std::collections::HashSet<u32>,
    /// Lane M12: each bound copy's anim and the pointer it was bound by (a stop frees it).
    pub bound_anim: BTreeMap<usize, u32>,
    pub seal_mat: BTreeMap<String, [f32; 16]>,
    pub hw_unbound: usize,
    /// The last frame's `[ms] Hw` lines that came after its particle tick.
    pub hw_pending: Vec<HwLine>,
    /// The jukebox's draws since the last particle tick.
    pub jb_pending: u64,
    /// Lane M12: the mission's playlists (`set_playlists`: sndjukeboxm.rdr), the walk's music cues
    /// not yet handed to the jukebox, the record's Jp lines seen.
    pub playlists: Option<[Vec<crate::jukebox::Seq>; 4]>,
    /// (lane snd6) The mission's sound (`ui::sound::Sounds` over the game's CSnd), when the viewer
    /// asks for it: the walk hands it its SOUND commands and the AI tasks' sounds.
    pub sound: Option<Box<ui::sound::Sounds>>,
    pub cues: Vec<(i8, Option<String>)>,
    pub cue_at: usize,
    /// (lane n37) the record-free walk's trace lines (exec's `anim seq pc ty done`), kept when `Some` for the caller to
    /// take (the viewer holds them to a record's `[fe] C` lines); None: dropped as the walk ends
    pub walk_lines: Option<Vec<String>>,
    /// (lane n37) The free walk runs only the scheduler's tasks below entity_tick (4.6); those from 4.6 on (priority-15
    /// anims: the muzzle flashes' flash_fire_*) wait for [`Mission::tick_late`] after the entities' post ticks, the
    /// weapons' impacts and the camera -- the caller's to set and to call.
    pub late_band: bool,
    /// Lane M12: the frame the particles, the rand stream and the jukebox stop being held (the
    /// record's first shot: `first_shot`), and the frames past it.
    pub hold_until: Option<u32>,
    pub unheld: usize,
    /// Lane M13: the game's activations with arguments (`[ms] Aa`) by the copy they activated.
    pub aa_pool: BTreeMap<u32, AaLine>,
    /// Lane M13: copies activated in a walk before their task's first (by the record's pointer).
    pub pre_activated: std::collections::HashSet<u32>,
    /// Whether this frame's jukebox window holds sound-group picks split by caller.
    pub pick_window: bool,
    /// The last walk's draws after the jukebox (`MHost::after_jb`).
    pub after_jb: u64,
    /// Lane M16: the stream's state after zsys_init's second srand -- computed from the RTC the
    /// record's run pinned (`Lcg::from_rtc` of PLAT_CLOCK, 1068508800 as tools/mstart_record.sh sets
    /// it; MZ_CLOCK another; MZ_NC=seedclock a second later: a negative control): before the first
    /// quiet draw the stream at any place is this, stepped by the record's count of draws.
    pub seed: Option<u64>,
    /// Lane M16: the record's `[rand]` lines name their callers' callers (`prepare`); without them the
    /// sound-group picks' split is not made (the jukebox's place in such a window the record's, fed).
    pub rand_callers: bool,
    /// Lane M17: the world's altitude probe (`disc_altitude`: CGrid::GetAltitude over a second
    /// LoadWorld) for PLAYER_INDOORS -- without it the command is fed -- and the player body's
    /// `m_inside` (CZSealBody's constructor: 0), with the counts (`IStats`).
    pub altitude: Option<Box<AltFn>>,
    /// Lane pworld6: the world camera's parameters (`camparams::CamPar::new` from the world's): CAMERA_PARAMS computed
    /// on them in both walks; `None`, the command fed (a record) or refused (none).
    pub campar: Option<crate::camparams::CamPar>,
    /// Lane pworld6: PlayMPEG's toggle (`mzfree::Mpeg`): the mission's films computed in both walks; `None`, fed/refused.
    pub mpeg: Option<crate::mzfree::Mpeg>,
    /// Lane pworld7: TRUE_COLOR_SCALE and MESSAGE computed in both walks (`mzfree::Lens`); `None`, fed/refused.
    pub lens: Option<crate::mzfree::Lens>,
    /// Lane pworld8: the camera's switches (both walks) and the mission's films (the free walk), `mzfree::Film`; `None`:
    /// fed/refused.
    pub film: Option<crate::mzfree::Film>,
    /// Lane pworld10: the message pop-ups (`client::popup`): HUD_TRIGGER_POPUP computed in both walks; `None`,
    /// fed/refused (`Popups::gate` the caller's).
    pub popups: Option<crate::popup::Popups>,
    pub player_inside: bool,
    pub player_alt: Option<([f32; 3], bool)>,
    pub istats: IStats,
    /// Lane M17: the world camera's `m_IsInside` (CAppCamera::UpdateCameraRegions).
    pub cam_inside: bool,
    /// Lane M17: the mission's cameras (`mission_cams`, CMission::LoadMissionCams' missioncams.rdr;
    /// empty: HUD_TRIGGER_MISSION_CAM fed) and the HUD's camera playing (its anim's name).
    pub missioncams: Vec<(Vec<u8>, Option<Vec<u8>>)>,
    pub hud_cam: Option<Vec<u8>>,
    /// (lane pplayer18) the free walk's film HudTick already run for this frame ([`Mission::film_hud_tick`]: CHUD::Tick
    /// after the last frame's scheduler, so before this frame's entity_pre_tick) and the skip's stop it asked
    pub film_hud: Option<Option<Vec<u8>>>,
    pub hud_pause: u8,
    /// Lane M17: LIGHT's light maps made (`MHost::light_maps`).
    pub light_maps: std::collections::BTreeSet<(usize, u8)>,
    /// Lane M16: the AI's AttackTick draws by stream place (`aidraws::load` on a record with the
    /// AI's trace): each window's count of them computed, not fed.
    pub ai: Option<crate::aidraws::AiDraws>,
    /// Lane pworld2: the walk run with no record ([`Mission::start_free`], [`Mission::tick_free`]): the commands this
    /// side does not run answered by documented stand-ins ([`Free`]), nothing compared.
    pub free: Option<Free>,
}

/// The rand stream frame by frame (lane M11).
#[derive(Clone, Debug, Default)]
pub struct ZStats {
    /// Frames whose particle tick found the stream where this side's census put it (`[ms] Zp`),
    /// and where not; the overlay's place likewise (`[ms] Zr`).
    pub zp: (usize, usize),
    pub zr: (usize, usize),
    /// The draws of callers not modelled, fed by count: before the wind (A), after the overlay (B).
    pub fed_a: u64,
    pub fed_b: u64,
    /// Lane M16: the AI's AttackTick draws in the windows -- the model's computed and fed
    /// (`sim::airand`), the record's count of them they replace; windows whose census had fewer
    /// others than the AI's draws on a side.
    pub ai_ours: u64,
    pub ai_fed: u64,
    pub ai_nd: u64,
    pub ai_split_bad: usize,
    /// Lane M17: the record's traced draws (`[rand]` lines, PLAT_RAND_TRACE=2: the draws outside the
    /// overlay and the particles) once this side's stream runs, by what makes them -- `walk ` (a
    /// ZAnim command's: MHost::rand), `jukebox `, `wind `, `ai-attack ` (CSealCtrlAi::AttackTick's:
    /// `aidraws`), `fed ` (the rest, by count from the census) -- then the three callers named
    /// (`[ms] Zn`, innermost first; `?` an address without a name, `-` none: a record without the
    /// callers' callers). `rand_tally`.
    pub rand_by_caller: BTreeMap<String, u64>,
    /// Windows whose split by caller came out negative (the census's order broken).
    pub split_bad: usize,
    /// The jukebox: ticks modelled with their draws equal to the record's, differing; refused;
    /// its state found equal before a tick, and the fields the game's code set (fed: the mode by
    /// SetIntensity, stopped by Start/Stop); its draws equal to Zp's PlayRandom count per window.
    pub jb: (usize, usize),
    pub jb_refused: usize,
    pub jb_state: (usize, usize),
    pub jb_fed: usize,
    pub jb_window: (usize, usize),
    pub jb_draws: u64,
    /// Lane M12: the state after each tick (sequence, entry, voice, queue) equal / differing; the
    /// weights after a draw (`[ms] Jw`, per list); the first draw's place computed equal /
    /// differing, and taken from the record (a window of several frames); the picks made; the
    /// walk's music cues (Play) held to `[ms] Jp`.
    pub jb_after: (usize, usize),
    pub jb_weights: (usize, usize),
    pub jb_place: (usize, usize),
    pub jb_place_fed: usize,
    pub jb_picks: usize,
    pub jb_cues: (usize, usize),
    pub jb_cues_unheld: usize,
    /// The tick's dT: the walk's, and the line's where they differ (fed).
    pub jb_dt: (usize, usize),
    /// Lane M13: the windows with sound-group picks whose jukebox place was computed by the
    /// callers' split, and the vocal queue's picks taken off.
    pub jb_picks_split: usize,
    pub jb_vocal: u64,
    /// The jukebox's places computed equal in such a window.
    pub jb_place_picks: usize,
    /// The walk's draws after the jukebox (tasks at or past CSnd::PostTick's priority).
    pub jb_walk_after: u64,
    /// Sequence entries whose sound the record shows unresolved (GetSoundByName's 0: fed by lane
    /// M12; lane M13 computes the sound list, so none is fed), and the entries without a sound
    /// that played as the record has them (computed: lane M13).
    pub jb_sounds_fed: usize,
    pub jb_sounds_none: usize,
    pub first: Vec<String>,
}

impl ZStats {
    fn note(&mut self, s: String) {
        if self.first.len() < 30 {
            self.first.push(s);
        }
    }
}

/// The rand census's callers this side computes, by name: RandomizeOverlay, WindOffset, the
/// particles' (Source::Tick, Range::Get, an Instance's), the jukebox's PlayRandom.
fn zc_computed(name: &str) -> bool {
    name.starts_with("_ZN5CPipe16RandomizeOverlayEv") || name.starts_with("_ZL10WindOffset") || name.starts_with("_ZN8Particle") || name.starts_with("_ZNK8Particle") || name.starts_with("_ZN11CSndJukebox")
}

impl Mission {
    /// `CMission::ZAnimLoad` (the map's mzanim.zar, then run/czanim.zar: every set of each) and
    /// `CMission::Start`'s "common" then "mission" started.
    pub fn new(
        mzanim: &[ui::zanim::Set],
        czanim: &[ui::zanim::Set],
        valves: &[(String, i32)],
        tree: &mut Node,
        assets: &mut gamez::world::Assets,
    ) -> Mission {
        let typed: Vec<ui::exec::Valve> = valves.iter().map(|(n, v)| ui::exec::Valve { name: n.as_bytes().to_vec(), value: *v as u16, ty: 2 }).collect();
        Self::new_typed(mzanim, czanim, &typed, tree, assets)
    }

    /// (lane loop2) `new` over valves that keep their types: a replay's (CMission::ReOpen_Load's CValve::Reset keeps
    /// the PERM and PERSIST valves, their values as they stood, under the mission's Creates).
    pub fn new_typed(
        mzanim: &[ui::zanim::Set],
        czanim: &[ui::zanim::Set],
        valves: &[ui::exec::Valve],
        tree: &mut Node,
        assets: &mut gamez::world::Assets,
    ) -> Mission {
        let mut z = Zanim::new();
        z.trace = Some(vec![]);
        for v in valves {
            let i = z.valve_create(&v.name, v.ty);
            z.set_valve(i, v.value as i16 as i32);
        }
        let mut names = std::collections::HashSet::new();
        for sets in [mzanim, czanim] {
            let mut seen: Vec<Vec<u8>> = vec![];
            for s in sets {
                if seen.contains(&s.name) {
                    continue;
                }
                seen.push(s.name.clone());
                z.load_set(sets, &s.name);
            }
        }
        for s in z.sets.iter() {
            let n = s.name.as_deref().unwrap_or(b"");
            if n.eq_ignore_ascii_case(b"mission") || n.eq_ignore_ascii_case(b"common") {
                for &a in &s.anims {
                    if let Some(x) = z.anim_name(a) {
                        names.insert(String::from_utf8_lossy(x).into_owned());
                    }
                }
            }
        }
        let mut m = Mission {
            walk_lines: None,
            late_band: false,
            z,
            nodes: Nodes::default(),
            effect: PipeEffect::default(),
            stats: Stats::default(),
            names,
            feed_types: vec![],
            sources: BTreeMap::new(),
            source_ptr: BTreeMap::new(),
            ptrs_seen: Default::default(),
            ps: crate::particles::System::new(None),
            pstats: PStats::default(),
            age_rates: None,
            lod_level: None,
            seal_args: BTreeMap::new(),
            seal_arg_n: 0,
            wind_dt: vec![],
            aimaps: None,
            materials: None,
            walls: None,
            motion_on: false,
            ent_locs: BTreeMap::new(),
            rstats: RStats::default(),
            cmd_names: BTreeMap::new(),
            zn: BTreeMap::new(),
            zp_b: BTreeMap::new(),
            zp_pending: BTreeMap::new(),
            jukebox: None,
            vocal: None,
            playlists: None,
            cues: vec![],
            sound: None,
            cue_at: 0,
            hold_until: None,
            aa_pool: BTreeMap::new(),
            pre_activated: Default::default(),
            pick_window: false,
            after_jb: 0,
            ai: None,
            free: None,
            rand_callers: true,
            altitude: None,
            campar: None,
            mpeg: None,
            lens: None,
            film: None,
            popups: None,
            player_inside: false,
            player_alt: None,
            istats: IStats::default(),
            cam_inside: false,
            missioncams: vec![],
            hud_cam: None,
            film_hud: None,
            hud_pause: 0,
            light_maps: Default::default(),
            seed: {
                let c: u64 = std::env::var("MZ_CLOCK").ok().and_then(|v| v.parse().ok()).unwrap_or(1_068_508_800);
                let c = if std::env::var("MZ_NC").is_ok_and(|v| v == "seedclock") { c + 1 } else { c };
                Some(sim::ai::Lcg::from_rtc(sim::ai::Lcg::bcd_of_unix(c)).1.0)
            },
            bound_anim: BTreeMap::new(),
            unheld: 0,
            zstats: ZStats::default(),
            hw_owner: vec![],
            hw_bound: Default::default(),
            seal_mat: BTreeMap::new(),
            hw_unbound: 0,
            hw_pending: vec![],
            jb_pending: 0,
            rand_chain: false,
            last_cam: None,
            walk_cam: None,
            drawn: None,
            others_after_overlay: 0,
            noise_pixels: None,
            ai_slots: None,
            wind_free: vec![],
            feed_anims: std::env::var("MZ_FEED_ANIMS")
                .unwrap_or_else(|_| "drop_item".into())
                .split(',')
                .filter(|x| !x.is_empty())
                .map(str::to_string)
                .collect(),
            diverged: None,
        };
        let empty = RecFrame::default();
        let mut host = MHost {
            tree,
            assets,
            nodes: &mut m.nodes,
            effect: &mut m.effect,
            rec: &empty,
            used: BTreeMap::new(),
            task_seen: BTreeMap::new(),
            queues: BTreeMap::new(),
            stats: &mut m.stats,
            feed_types: &[],
            feed_anims: &[],
            ps: &mut m.ps,
            sources: &mut m.sources,
            new_sources: vec![],
            aimaps: None,
            materials: None,
            walls: None,
            world_alt: None,
            rand_used: BTreeMap::new(),
            seed: None,
            di_used: BTreeMap::new(),
            census: vec![],
            inregion: None,
            indoors: None,
            inside0: false,
            inside_at: vec![],
            indoors_ticks: 0,
            cam_indoors: None,
            cam_inside: false,
            mission_cam: None,
            missioncams: &[],
            hud_cam: None,
            mcam: (0, 0, 0, 0),
            // (Mission::new's start-up host: no LIGHT runs there; a set of its own, leaked once)
            light_maps: Box::leak(Box::default()),
            light_ticks: 0,
            wind: u16::MAX,
            rstats: &mut m.rstats,
            cues: vec![],
            deferred: vec![],
            fired: vec![],
            task_prio: None,
            after_jb: 0,
            free: None,
            campar: None,
            mpeg: None,
            lens: None,
            film: None,
            popups: None,
            popup_id: None,
            sound: None,
        };
        for set in [b"common".as_slice(), b"mission"] {
            if let Some(si) = m.z.set_index(set, false) {
                m.z.start_set(&mut host, si);
            }
        }
        m
    }

    /// (lane n37) The scheduler's tasks from entity_tick (4.6) on, after the free walk's band ([`Mission::late_band`]):
    /// the caller runs it where the game's list reaches them -- after the entities' post ticks (6.0), the weapons'
    /// (8.0: the impacts), the jukebox (11.0) and the camera (12.0). ckl1 1124: flash_fire_hider (15, called by the
    /// shot's muzzle_m4 in the walk) after the impact's decal draws and TickCameraWiggle's. Its lines join the walk's.
    pub fn tick_late(&mut self, tree: &mut Node, assets: &mut gamez::world::Assets, dt: f32) {
        if !self.late_band || self.free.is_none() || !self.z.tasks_from(LATE_PRIORITY) {
            return;
        }
        let empty = RecFrame { dt, wt: Some(dt), walked: true, ..Default::default() };
        let wind = self.cmd_names.iter().find(|x| x.1 == "WIND").map(|x| *x.0).unwrap_or(u16::MAX);
        let mut host = MHost {
            tree,
            assets,
            nodes: &mut self.nodes,
            effect: &mut self.effect,
            rec: &empty,
            used: BTreeMap::new(),
            task_seen: BTreeMap::new(),
            queues: BTreeMap::new(),
            stats: &mut self.stats,
            feed_types: &[],
            feed_anims: &[],
            ps: &mut self.ps,
            sources: &mut self.sources,
            new_sources: vec![],
            aimaps: self.aimaps.as_mut(),
            materials: self.materials.as_ref(),
            walls: self.walls.as_deref_mut(),
            world_alt: self.altitude.as_deref_mut(),
            rand_used: BTreeMap::new(),
            seed: self.seed,
            di_used: BTreeMap::new(),
            census: vec![],
            inregion: None,
            indoors: None,
            inside0: self.player_inside,
            inside_at: vec![],
            indoors_ticks: 0,
            cam_indoors: None,
            cam_inside: self.cam_inside,
            mission_cam: None,
            missioncams: &self.missioncams,
            hud_cam: self.hud_cam.take(),
            mcam: (0, 0, 0, 0),
            light_maps: &mut self.light_maps,
            light_ticks: 0,
            wind,
            rstats: &mut self.rstats,
            cues: vec![],
            deferred: vec![],
            fired: vec![],
            task_prio: None,
            after_jb: 0,
            free: self.free.as_mut(),
            sound: self.sound.as_deref_mut(),
            campar: self.campar.as_mut(),
            mpeg: self.mpeg.as_mut(),
            lens: self.lens.as_mut(),
            film: self.film.as_mut(),
            popup_id: None,
            popups: self.popups.as_mut(),
        };
        self.z.sched_tick_window(&mut host, dt, LATE_PRIORITY, f32::INFINITY);
        host.fire_deferred(&mut self.z, usize::MAX);
        self.hud_cam = host.hud_cam.take();
        self.istats.light_ticks += host.light_ticks;
        for (c, p) in std::mem::take(&mut host.fired) {
            if let (Some(c), Some(p)) = (c, p) {
                self.bound_anim.insert(c, p);
            }
        }
        self.cues.extend(std::mem::take(&mut host.cues));
        let mine = self.z.trace.as_mut().map(std::mem::take).unwrap_or_default();
        if let Some(f) = self.free.as_mut()
            && let Some(r) = self.z.refused.take()
        {
            *f.refused.entry(r).or_default() += 1;
        }
        self.stats.computed += mine.len();
        if let Some(w) = self.walk_lines.as_mut() {
            w.extend(mine);
        }
    }

    /// One scheduler walk against the record's: the game's activations and valves first (as the
    /// record shows them), every task ticked at the walk's dT, the lines compared. `Err` at the
    /// first divergence.
    /// (lane pplayer18) CZHudMissionCams::HudTick on the free walk's film (`mzfree::Film::hud_tick`): CHUD::Tick runs
    /// after the frame's scheduler (st_core.cpp: no task of it), so the film's skip and its CleanupCamera (the
    /// controllers on, the menu state back, the camera released) are in place before the next frame's
    /// entity_pre_tick reads them. The caller runs it at the frame's end (or before the next frame's ticks) with the
    /// film's inputs set; the walk's [`Mission::tick`] then stops the skipped anim. Whether it ran.
    pub fn film_hud_tick(&mut self) -> bool {
        if !(self.free.is_some() && self.film.is_some() && self.hud_cam.is_some()) || self.film_hud.is_some() {
            return false;
        }
        let stop = self.film_hud_tick_now();
        self.film_hud = Some(stop);
        true
    }

    fn film_hud_tick_now(&mut self) -> Option<Vec<u8>> {
        let (Some(f), Some(n)) = (self.film.as_mut(), self.hud_cam.clone()) else { return None };
        let running = !self.z.task_anims(&String::from_utf8_lossy(&n)).is_empty();
        match f.hud_tick(running) {
            Some(true) => return Some(n),
            Some(false) => {
                self.hud_cam = None;
                self.istats.mcam_cleared += 1;
                // CleanupCamera's ReleaseLensFx(1) (lane pworld9: its lens anims, colours and tints before this walk:
                // `LensFx::release`)
                if let Some(fr) = self.free.as_mut() {
                    fr.lensfx.release = true;
                }
            }
            None => {}
        }
        None
    }

    pub fn tick(&mut self, tree: &mut Node, assets: &mut gamez::world::Assets, rec: &RecFrame) -> Result<(), String> {
        // lane pworld10: a walk in the record means the game was not paused -- a pop-up up was closed by the HUD's tick
        // before it (hudTickScorePopup on the record's pad: the close fed by the walk's presence)
        if rec.walked && let Some(p) = self.popups.as_mut() {
            p.fed_close();
            if let (Some(f), Some(g)) = (self.film.as_mut(), p.gate) {
                f.menu = g.menu;
            }
        }
        for a in &rec.aa {
            if a.copy != 0 {
                self.aa_pool.insert(a.copy, a.clone());
            }
        }
        if rec.cam_far.is_some() {
            self.ps.far = rec.cam_far;
        }
        // the node universe's camera at the walk: the last frame's camera ([ms] W of the
        // RenderWorld before this walk -- the camera ticks after the scheduler's anims, so the walk
        // reads it a frame behind: translate_sky's sky in [ms] V lags W by one) -- fed, the camera's
        // tether is the simulation's; MZ_CAMERA=now this frame's (a negative control), =unit none
        let mode = std::env::var("MZ_CAMERA").unwrap_or_default();
        let cam = if mode == "now" { rec.cam } else { self.last_cam };
        let prev_cam = self.last_cam;
        self.walk_cam = None;
        if let Some(c) = cam
            && mode != "unit"
        {
            self.nodes.named.insert(b"camera".to_vec(), c);
            self.stats.camera_fed += 1;
        }
        if rec.cam.is_some() {
            self.last_cam = rec.cam;
        }
        if !rec.walked {
            if !rec.lines.is_empty() {
                return Err(format!("frame {}: lines but no walk", rec.frame));
            }
            // a paused walk: RenderWorld and the particles' tick still run
            return self.particle_frame(tree, assets, rec);
        }
        // the record's command names (its first walk carries them): INREGION's and WIND's ids in
        // the build that made it
        for (t, n) in &rec.cmd_names {
            self.cmd_names.entry(*t).or_insert_with(|| n.clone());
        }
        for (a, n) in &rec.zn {
            self.zn.entry(*a).or_insert_with(|| n.clone());
        }
        if self.zn.is_empty()
            && let Ok(f) = std::env::var("MZ_ZN")
            && let Ok(t) = std::fs::read_to_string(f)
        {
            // the names out of another file (a record still being made: tools/zcnames.py's lines)
            for l in t.lines().filter_map(|l| l.strip_prefix("[ms] Zn ")) {
                if let Some((a, n)) = l.split_once(' ')
                    && let Ok(a) = u32::from_str_radix(a, 16)
                {
                    self.zn.insert(a, n.to_string());
                }
            }
        }
        let id_of = |n: &str| self.cmd_names.iter().find(|x| x.1 == n).map(|x| *x.0);
        let inregion = id_of("INREGION");
        // lane M17: the player's m_inside after each of its altitude lines (func_0059B440: a landed
        // SEAL takes its ground polygon's inside bit where the polygon's bit 26 is set; the record's
        // m_last_altitude point found among the world's ground hits under it)
        let indoors = if self.altitude.is_some() { id_of("PLAYER_INDOORS") } else { None };
        let inside0 = self.player_inside;
        let mut inside_at = vec![];
        if let (Some(_), Some(alt)) = (indoors, self.altitude.as_mut()) {
            // the body's Tick (`[sim] b`) runs PostCheckDIDown on the m_last_altitude the frame came in
            // with (the record: the walk after the e line that first finds an inside polygon still
            // answers 0, the next 1) -- the alt of the line before each b (MZ_NC=indoorsnow: each
            // line's own, at once: a negative control)
            let now = crate::particles::nc("indoorsnow");
            let mut prev: Option<([f32; 3], bool)> = self.player_alt;
            for &(at, p0, poly0, ph) in &rec.sim_alt {
                let use_ = if now { Some((p0, poly0)) } else if ph == b'b' { prev } else { None };
                prev = Some((p0, poly0));
                let Some((p, poly)) = use_ else {
                    inside_at.push((at, self.player_inside));
                    continue;
                };
                let p = &p;
                let poly = &poly;
                if !*poly {
                    self.istats.alt_no_poly += 1;
                } else {
                    match alt(*p) {
                        Ok(hits) => match hits.iter().find(|h| h.pos.iter().zip(p).all(|(a, b)| a.to_bits() == b.to_bits())) {
                            Some(h) => {
                                if std::env::var_os("MZ_INDOORSDBG").is_some() {
                                    eprintln!("[indoors] frame {} at {at} {p:?} flags {:08x} node {}", rec.frame, h.flags, String::from_utf8_lossy(&h.node));
                                }
                                self.istats.alt_found += 1;
                                if h.flags >> 26 & 1 != 0 {
                                    self.istats.taken += 1;
                                    self.player_inside = h.flags >> 23 & 1 != 0;
                                }
                            }
                            None => {
                                self.istats.alt_missing += 1;
                                if self.istats.first_missing.is_none() {
                                    let ys: Vec<f32> = hits.iter().map(|h| h.pos[1]).collect();
                                    self.istats.first_missing = Some(format!("frame {}: {p:?} not among the ground hits {ys:?}", rec.frame));
                                }
                            }
                        },
                        Err(e) => {
                            self.istats.alt_missing += 1;
                            self.istats.first_missing.get_or_insert(e);
                        }
                    }
                }
                inside_at.push((at, self.player_inside));
            }
            self.player_alt = prev;
            if self.player_inside {
                self.istats.inside_frames += 1;
            }
        }
        // lane M17: the camera's ground (CAppCamera::UpdateCameraRegions in the camera's update:
        // CWorld::GetAltitude(origin, 0, characters) -- the highest hit at or under the camera's
        // place, its polygon's inside bit; a SEAL's hit keeps the old). The camera's place the last
        // world frame's (`[ms] W`; MZ_NC=camnow this frame's -- a negative control)
        let cam_indoors = if self.altitude.is_some() { id_of("CAMERA_INDOORS") } else { None };
        // lane M17: CZHudMissionCams::HudTick between the walks -- the camera cleared once its anim
        // no longer runs (the cross's skip and the three held frames: the pad's, not modelled)
        let mission_cam = if self.missioncams.is_empty() { None } else { id_of("HUD_TRIGGER_MISSION_CAM") };
        // HudTick: the cross rising (the controller's input on: taken as on) stops the anim -- the
        // record's stop, as the game's acts are here -- and holds three frames (m_pause_for_frame);
        // the held frames counted down; else the camera cleared once its anim no longer runs
        // (MZ_NC=mcamnoskip: the skip's hold not kept -- a negative control)
        // lane pworld8: the camera's switch commands by the walk's names
        let film_ids = crate::mzfree::FILM_CMDS.map(|n| self.cmd_names.iter().find(|x| x.1 == n).map(|x| *x.0));
        if let Some(f) = self.film.as_mut() {
            f.ids = film_ids;
        }
        // lane pworld8: the free walk's HudTick (mzfree::Film) -- the skip's stop made once the host is up
        let mut film_stop: Option<Vec<u8>> = None;
        if let Some(stop) = self.film_hud.take() {
            film_stop = stop;
        } else if self.free.is_some()
            && let (Some(f), Some(n)) = (self.film.as_mut(), self.hud_cam.clone())
        {
            let running = !self.z.task_anims(&String::from_utf8_lossy(&n)).is_empty();
            match f.hud_tick(running) {
                Some(true) => film_stop = Some(n),
                Some(false) => {
                    self.hud_cam = None;
                    self.istats.mcam_cleared += 1;
                    // CleanupCamera's ReleaseLensFx(1) (lane pworld9: its lens anims, colours and tints before this walk:
                    // `LensFx::release`)
                    if let Some(fr) = self.free.as_mut() {
                        fr.lensfx.release = true;
                    }
                }
                None => {}
            }
        } else if let Some(n) = &self.hud_cam {
            if rec.cross_rising && !crate::particles::nc("mcamnoskip") {
                self.hud_pause = 3;
                self.istats.mcam_skips += 1;
            }
            if self.hud_pause > 0 {
                self.hud_pause -= 1;
            } else if self.z.task_anims(&String::from_utf8_lossy(n)).is_empty() {
                self.hud_cam = None;
                self.istats.mcam_cleared += 1;
            }
        }
        let cam_m = if crate::particles::nc("camnow") { rec.cam } else { prev_cam };
        if let (Some(_), Some(c), Some(alt)) = (cam_indoors, cam_m, self.altitude.as_mut()) {
            let p = [c[12], c[13], c[14]];
            if let Ok(hits) = alt(p) {
                let mut best: Option<&sim::collide::Hit> = None;
                for h in &hits {
                    if h.pos[1] <= p[1] && best.is_none_or(|b| h.pos[1] > b.pos[1]) {
                        best = Some(h);
                    }
                }
                match best {
                    Some(h) => {
                        self.istats.cam_poly += 1;
                        self.cam_inside = h.flags >> 23 & 1 != 0;
                    }
                    None => self.istats.cam_none += 1,
                }
            }
            if self.cam_inside {
                self.istats.cam_inside_frames += 1;
            }
        }
        let wind = id_of("WIND").unwrap_or(u16::MAX);
        // ai::INREGION's censuses: each entity's m_mapLoc computed (CZSealBody::UpdateAiMapLoc:
        // CAiMaps::GetLocation of m_posW, the cell kept while the point is off every map), held
        // to the game's m_mapLoc
        // lane M14: the game activations' node boxes (`[ms] Ab`), by their stand-in's name
        for (p, b) in &rec.ab {
            self.nodes.bboxes.insert(format!("#n{p:x}").into_bytes(), *b);
        }
        let mut census = vec![];
        // MZ_NC=map0: GetLocation over the first map alone (a negative control)
        let nc_map0 = std::env::var("MZ_NC").is_ok_and(|v| v == "map0");
        for c in &rec.census {
            let mut locs = BTreeMap::new();
            for e in &c.ents {
                let l = match self.aimaps.as_ref().and_then(|m| if nc_map0 { m.first.location(e.pos).filter(|&l| m.first.on_run(l)) } else { m.location(e.pos) }) {
                    Some(l) => {
                        self.ent_locs.insert(e.id, l);
                        l
                    }
                    None => match self.ent_locs.get(&e.id) {
                        Some(&l) => l,
                        None => {
                            self.rstats.locs_fed += 1;
                            sim::aimap::Loc::from_word(e.map_loc)
                        }
                    },
                };
                if l.word() == e.map_loc {
                    self.rstats.locs.0 += 1;
                } else {
                    self.rstats.locs.1 += 1;
                    if self.rstats.first.len() < 20 {
                        self.rstats.first.push(format!(
                            "frame {}: {} ({}) at {:?}: m_mapLoc {:?} here, {:?} the game's",
                            rec.frame,
                            e.name,
                            e.id,
                            e.pos,
                            l,
                            sim::aimap::Loc::from_word(e.map_loc)
                        ));
                    }
                }
                locs.insert(e.id, l);
            }
            self.rstats.ents_fed += c.ents.len();
            self.rstats.pickups_fed += c.pickups.len();
            census.push(locs);
        }
        let mut queues: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (i, l) in rec.lines.iter().enumerate() {
            queues.entry(l.anim.clone()).or_default().push(i);
        }
        let feed = std::mem::take(&mut self.feed_types);
        let fanims = std::mem::take(&mut self.feed_anims);
        // anims whose particle sources the record shows shutting off at this frame's tick
        let shut_anims: std::collections::HashSet<usize> = self
            .sources
            .iter()
            .filter(|(_, si)| {
                self.source_ptr.get(si).is_some_and(|p| rec.pt.iter().any(|l| l.ptr == *p && l.before.get(75).is_some_and(|w| w & 0xFF != 0)))
            })
            .map(|(k, _)| k.0)
            .collect();
        // lane pworld2: the game's activations queued with no record (start_free)
        let pend = self.free.as_mut().map(|f| std::mem::take(&mut f.pending)).unwrap_or_default();
        let late = self.late_band && self.free.is_some();
        let mut host = MHost {
            tree,
            assets,
            nodes: &mut self.nodes,
            effect: &mut self.effect,
            rec,
            used: BTreeMap::new(),
            task_seen: BTreeMap::new(),
            queues,
            stats: &mut self.stats,
            // (lane n37) a free walk feeds nothing: no record to feed from (drop_item's weights were answered done, no draw)
            feed_types: if self.free.is_some() { &[] } else { &feed },
            feed_anims: if self.free.is_some() { &[] } else { &fanims },
            ps: &mut self.ps,
            sources: &mut self.sources,
            new_sources: vec![],
            aimaps: self.aimaps.as_mut(),
            materials: self.materials.as_ref(),
            walls: self.walls.as_deref_mut(),
            world_alt: self.altitude.as_deref_mut(),
            rand_used: BTreeMap::new(),
            seed: self.seed,
            di_used: BTreeMap::new(),
            census,
            inregion,
            indoors,
            inside0,
            inside_at,
            indoors_ticks: 0,
            cam_indoors,
            cam_inside: self.cam_inside,
            mission_cam,
            missioncams: &self.missioncams,
            hud_cam: self.hud_cam.take(),
            mcam: (0, 0, 0, 0),
            light_maps: &mut self.light_maps,
            light_ticks: 0,
            wind,
            rstats: &mut self.rstats,
            cues: vec![],
            deferred: vec![],
            fired: vec![],
            task_prio: None,
            after_jb: 0,
            free: self.free.as_mut(),
            sound: self.sound.as_deref_mut(),
            campar: self.campar.as_mut(),
            mpeg: self.mpeg.as_mut(),
            lens: self.lens.as_mut(),
            film: self.film.as_mut(),
            popup_id: if self.popups.is_some() { id_of("HUD_TRIGGER_POPUP") } else { None },
            popups: self.popups.as_mut(),
        };
        // lane pworld8: HudTick's skip (the last frame's: func_002707C0 on the camera's anim -- its cleanup sequence
        // runs, the anims it called with stop-on-exit stopped: otc_init's DYNAMICS_ACQUIRE_CAMERA)
        // lane pworld9: CameraZoom's lens effects with no record -- LoadLensFx before the first walk (CMission::Start),
        // the last HudTick's CleanupCamera ReleaseLensFx(1): RestoreLensFx, the blindplayer anims resumed, the first
        // person's stopped, ResetLensColorsOnly (the lens colours white, the tints white at once)
        if let Some(f) = host.free.as_deref_mut() {
            let mut lf = std::mem::take(&mut f.lensfx);
            if !lf.loaded {
                lf.load(&mut self.z, &mut host);
                // (lane n38) online, OnMissionStart's CHUD::ReInit_Init: CameraZoom::Reset after LoadLensFx
                if lf.net {
                    lf.reset(&mut self.z, &mut host);
                }
            }
            // lane pworld9: CameraZoom::Tick -- HandleNewZoom's lens block on the zoom ticks the caller handed over
            // (`LensFx::zoom`); a weapon's zoom refuses the lens state (TRUE_COLOR_SCALE / SCALE_COLOR after). (lane n38)
            // Taken BEFORE the scheduler: they are the last frame's CameraZoom::Tick, which ran after that frame's walk
            // (CCoreState::Tick: zTaskScheduler.Tick, then CameraZoom::Tick), so an effect it sets runs in THIS walk.
            // After the scheduler they ran a walk late (ckl1: Reset's re-set at frame 2, the record's frame 1).
            for (c, st) in std::mem::take(&mut lf.zoom) {
                if lf.refused.is_none()
                    && let Err(e) = lf.zoom_tick(c, st, &mut self.z, &mut host)
                {
                    lf.refused = Some(e);
                }
            }
            if let Some(e) = &lf.refused
                && let Some(l) = host.lens.as_deref_mut()
                && !l.dropped
            {
                l.dropped = true;
                if let Some(fr) = host.free.as_deref_mut() {
                    *fr.refused.entry(format!("the lens anims: {e}")).or_default() += 1;
                }
            }
            // (lane n39) the next round's start since the last walk (after the last frame's CameraZoom::Tick, above):
            // CMPExitState::Tick's OnMissionStart -- the pool filled, "common" then "mission" started (stopped at the
            // round's end: their activations run), LoadLensFx, online CHUD::ReInit_Init's CameraZoom::Reset -- then its
            // UnInit at the pop: both sets stopped and reset (the nodes' saved states back), started again (the lens
            // effect LoadLensFx activated stopped with them), the pool filled, SetLensFxAnim(0). This walk runs the
            // sets' starts; CameraZoom::Tick after it finds no effect activated and sets it: it runs in the next walk.
            // Not modelled: CNodeAction::Reset, the death camera, the mission fade, the sounds and the HUD's re-init.
            if host.free.as_deref_mut().is_some_and(|f| std::mem::take(&mut f.round_restart)) {
                f_jb(&mut host, true);
                host.ps.fill_pool(2000);
                let sets: Vec<usize> = [&b"common"[..], b"mission"].iter().filter_map(|n| self.z.set_index(n, false)).collect();
                for &si in &sets {
                    self.z.start_set(&mut host, si);
                }
                lf.load(&mut self.z, &mut host);
                if lf.net {
                    lf.reset(&mut self.z, &mut host);
                }
                for &si in &sets {
                    self.z.stop_set(&mut host, si);
                    self.z.reset_set(&mut host, si);
                }
                for &si in &sets {
                    self.z.start_set(&mut host, si);
                }
                host.ps.fill_pool(2000);
                lf.activated = None;
            }
            // (lane n38) the player's OnDeath since the last walk: SetLensFx(1), ResetLensColors (the blindplayer anims
            // stopped, the lens colours white with no alpha, the tints white at once)
            if std::mem::take(&mut lf.died) {
                lf.death(&mut self.z, &mut host);
                host.effect.color0.m_0 = 0;
                host.effect.out[0] = 0;
                if let Some(l) = host.lens.as_deref_mut() {
                    l.color = crate::mzfree::Lens::default().color;
                    l.set_light_tints([1.0, 1.0, 1.0, 0.0], 0.0);
                }
            }
            // the pause menu's HoldLensFx(2) / ReleaseLensFx(2) (CHUD::Tick after the zoom; the walk did not run between):
            // the hold as the film's but no first-person anim; both reset the colours, the hold thePipe's two words
            let mut acts: Vec<(bool, u8)> = std::mem::take(&mut lf.pause).into_iter().map(|h| (h, 2)).collect();
            if std::mem::take(&mut lf.release) {
                acts.push((false, 1));
            }
            for (h, k) in acts {
                let reset = if h {
                    lf.hold_fx(k, &mut self.z, &mut host);
                    host.effect.color0.m_0 = 0;
                    host.effect.out[0] = 0;
                    true
                } else {
                    lf.release_fx(k, &mut self.z, &mut host)
                };
                if reset && let Some(l) = host.lens.as_deref_mut() {
                    l.color = crate::mzfree::Lens::default().color;
                    l.set_light_tints([1.0, 1.0, 1.0, 0.0], 0.0);
                }
            }
            // (lane n39) the round over before this walk's scripts: CMission::Tick's OnMissionComplete, whose
            // _OnMissionComplete stops "common" then "mission" (their sources deleted) and ages every live particle past
            // its life (func_00326FB0). The rest of it (the sounds, the projectiles, the pickups, OnMissionEnd, the
            // camera's zoom) is the caller's or not modelled.
            if host.free.as_deref_mut().is_some_and(|f| std::mem::take(&mut f.round_over)) {
                f_jb(&mut host, false);
                for n in [&b"common"[..], b"mission"] {
                    if let Some(si) = self.z.set_index(n, false) {
                        self.z.stop_set(&mut host, si);
                    }
                }
                host.ps.expire_all();
            }
            host.free.as_deref_mut().unwrap().lensfx = lf;
        }
        if let Some(n) = film_stop {
            for a in self.z.task_anims(&String::from_utf8_lossy(&n)) {
                self.z.stop(&mut host, a);
                *host.stats.stopped.entry(String::from_utf8_lossy(&n).into_owned()).or_default() += 1;
            }
        }
        // the valves the game set since the last walk (records with [fe] v lines)
        let set_valves = |z: &mut Zanim, st: &mut Stats, vs: &[(String, i32)]| {
            for (n, v) in vs {
                let i = match z.valve_by_name(n.as_bytes()) {
                    Some(i) => i,
                    None => z.valve_create(n.as_bytes(), 2),
                };
                if z.valves[i].value as i32 != *v as u16 as i32 {
                    z.set_valve(i, *v);
                    *st.valves_fed.entry(n.clone()).or_default() += 1;
                }
            }
        };
        // (each task's valves are set before it runs: MHost::before_task)
        // the game's activations: an anim the record ticks that no task here runs
        let running: std::collections::HashSet<String> = self.z.task_names();
        let called: std::collections::HashSet<String> = rec
            .lines
            .iter()
            .filter(|l| l.ty == exec::ty::CALL_ANIMATION)
            .filter_map(|l| self.z.call_target(l.anim.as_bytes(), l.seq, l.pc))
            .map(|n| String::from_utf8_lossy(&n).into_owned())
            .collect();
        let mut seen = std::collections::HashSet::new();
        let mut acts: Vec<(usize, String, usize)> = vec![];
        // with [fe] T: a copy the record runs more of than here (the SEALs' ripples, one per SEAL
        // in the water) is the game's activation too
        if !rec.tasks.is_empty() {
            let mut names: Vec<&str> = vec![];
            for t in &rec.tasks {
                if !names.contains(&t.0.as_str()) {
                    names.push(&t.0);
                }
            }
            for n in names {
                if called.contains(n) {
                    continue;
                }
                let want = rec.tasks.iter().filter(|t| t.0 == n).count();
                // (a copy made in the last walk, lane M13: not fresh here)
                let fresh: Vec<usize> = (0..rec.tasks.len())
                    .filter(|&i| rec.tasks[i].0 == n && rec.task_state[i] == 2 && !rec.task_ptr.get(i).is_some_and(|p| self.pre_activated.contains(p)))
                    .collect();
                let old = want - fresh.len();
                let ours = self.z.task_anims(n);
                if ours.len() > old {
                    // copies the game stopped (a SEAL out of the water): each record task of the
                    // name not new matched, in order, to a copy here whose running sequence stands
                    // where the task's first line runs; the copies left over stopped
                    let mut keep = vec![];
                    let mut at = 0;
                    for (ti, _) in rec.tasks.iter().enumerate().filter(|t| t.1.0 == n && !fresh.contains(&t.0)) {
                        let first = rec.lines.iter().find(|l| l.task == Some(ti));
                        while at < ours.len() {
                            let a = ours[at];
                            at += 1;
                            // a copy whose particle sources the record shows shutting off this frame
                            // is the one the game stopped (the SEAL out of the water)
                            let shut = shut_anims.contains(&a);
                            let fits = !shut && first.is_none_or(|l| self.z.seq_running(a, l.seq) && self.z.seq_pc(a, l.seq) == Some(l.pc));
                            if fits {
                                keep.push(a);
                                break;
                            }
                        }
                    }
                    if keep.len() == old {
                        for &a in &ours {
                            if !keep.contains(&a) {
                                self.z.stop(&mut host, a);
                                *host.stats.stopped.entry(n.to_string()).or_default() += 1;
                                // lane M12: its SEAL's anim free to be bound again (a SEAL back in the water)
                                if let Some(p) = self.bound_anim.remove(&a) {
                                    self.hw_bound.remove(&p);
                                }
                            }
                        }
                    }
                }
                // lane M13: the activations made below, in the record's task order (equal priorities
                // run in their activation order)
                for &fi in &fresh {
                    acts.push((fi, n.to_string(), fresh.len()));
                }
                if !fresh.is_empty() || ours.len() > old {
                    seen.insert(n.to_string());
                }
            }
            for p in &rec.task_ptr {
                self.pre_activated.remove(p);
            }
            acts.sort_by_key(|x| x.0);
            for (fi, n, nfresh) in acts {
                let n = n.as_str();
                let Some(a) = self.z.get_anim(n.as_bytes()) else { continue };
                {
                    // a SEAL's water ripple (CZSealBody::HandleWater's ActivateArg) is activated
                    // on the SEAL's m_wateranimnode: its node argument (250), here a stand-in --
                    // bound to the SEAL whose `[ms] Hw` first held a copy of this anim not yet
                    // bound (records with Hw lines), else by place at its sources' first tick
                    let mut bound = None;
                    let args = n.contains("ripple_anim").then(|| {
                        let name = format!("#seal{}", self.seal_arg_n).into_bytes();
                        self.seal_arg_n += 1;
                        // lane M15: the record's `[ms] Aa` names the SEAL's water node: the SEAL
                        // whose `[ms] Hw` holds that node (an old owner's entry may hold a copy at
                        // the same pointer: rec23s's bravo2 at frame 4986, the player's earlier copy)
                        let by_node = rec.task_ptr.get(fi).and_then(|p| self.aa_pool.get(p)).filter(|x| x.anim == n).and_then(|x| {
                            x.args.iter().find_map(|g| match g {
                                AaArg::Node(_, np, _, _) => rec.hw.iter().find(|h| h.node == *np).map(|h| h.seal.clone()),
                                _ => None,
                            })
                        });
                        let by_node = by_node.filter(|_| !std::env::var("MZ_NC").is_ok_and(|v| v == "hwowner"));
                        if let Some(seal) = by_node {
                            self.seal_args.insert(name.clone(), seal);
                            host.stats.hw_by_aa += 1;
                        } else if let Some(&(p, ref seal, _)) = self.hw_owner.iter().find(|o| o.2 == n && !self.hw_bound.contains(&o.0)) {
                            self.hw_bound.insert(p);
                            bound = Some(p);
                            self.seal_args.insert(name.clone(), seal.clone());
                        } else if !self.hw_owner.is_empty() {
                            self.hw_unbound += 1;
                            if std::env::var_os("MZ_HWDBG").is_some() {
                                eprintln!("[mz] frame {}: {n} activated, no SEAL's Hw holds a copy not yet bound", rec.frame);
                            }
                        }
                        host.nodes.named.insert(name.clone(), crate::particles::IDENTITY);
                        vec![exec::Arg::Node(3, host.nodes.id(Place::Named(name)))]
                    });
                    // lane M13: any other game activation with arguments (`[ms] Aa`, matched by
                    // the copy the record's task names): its arguments as the game passed them --
                    // a node the game's (a weapon's fire point, a hit's node: a stand-in placed
                    // where the record's BuildMTW puts it, fed), a point, an integer, a valve
                    let args = match args {
                        Some(x) => Some(x),
                        None if std::env::var("MZ_NC").is_ok_and(|v| v == "noargs") => None,
                        None => rec.task_ptr.get(fi).and_then(|p| self.aa_pool.get(p)).filter(|x| x.anim == n).map(|x| {
                            host.stats.aa_used += 1;
                            aa_to_args(&x.args, &mut self.z, host.nodes)
                        }),
                    };
                    // lane M13: an activation the record's lines put after a task of the walk
                    // (its activation sequence's lines there) is made there
                    if nfresh == 1
                        && let Some(k) = event_at(rec, n)
                    {
                        host.deferred.push((k, Deferred::Activate { anim: a, name: n.to_string(), args, bound }));
                        continue;
                    }
                    if let Some(c) = self.z.activate(&mut host, a, args) {
                        *host.stats.activated.entry(n.to_string()).or_default() += 1;
                        if let Some(p) = bound {
                            self.bound_anim.insert(c, p);
                        }
                    }
                }
            }
        }
        // lane M12: an anim the record's walk ticks no copy of at all -- the game stopped every copy (a
        // SEAL's ripple when it leaves the water, an AI's script anim when the AI dies: CAiSScript's
        // leave). Fed, counted (stats.stopped)
        if !rec.tasks.is_empty() {
            let mut names: Vec<String> = running.iter().cloned().collect();
            names.sort();
            for n in names {
                if rec.tasks.iter().any(|t| t.0 == n) || called.contains(&n) {
                    continue;
                }
                let ours = self.z.task_anims(&n);
                // lane M13: a stop the record's lines put after a task of the walk (its cleanup's
                // lines there) is made there
                let at = if ours.len() == 1 { event_at(rec, &n) } else { None };
                for a in ours {
                    match at {
                        Some(k) => host.deferred.push((k, Deferred::Stop { anim: a, name: n.clone() })),
                        None => {
                            self.z.stop(&mut host, a);
                            *host.stats.stopped.entry(n.clone()).or_default() += 1;
                        }
                    }
                    if let Some(p) = self.bound_anim.remove(&a) {
                        self.hw_bound.remove(&p);
                    }
                }
            }
        }
        for l in rec.lines.iter().filter(|_| rec.tasks.is_empty()) {
            if !seen.insert(l.anim.clone()) || running.contains(&l.anim) || called.contains(&l.anim) {
                continue;
            }
            if let Some(a) = self.z.get_anim(l.anim.as_bytes()) {
                if self.z.activate(&mut host, a, None).is_some() {
                    *host.stats.activated.entry(l.anim.clone()).or_default() += 1;
                }
            }
        }
        // lane M13: a game activation (`[ms] Aa`) in this walk whose task first runs in the next
        // one is made where the record has it (GetAvailable then sees the copies as they stand
        // there: a tracer's last copy still running, a new copy made); its fresh task next walk
        // not activated again
        if !rec.tasks.is_empty() && !std::env::var("MZ_NC").is_ok_and(|v| v == "aalate") {
            for x in &rec.aa {
                if x.copy == 0 || rec.task_ptr.contains(&x.copy) || called.contains(&x.anim) || x.anim.contains("ripple_anim") || !self.names.contains(&x.anim) {
                    continue;
                }
                let Some(a) = self.z.get_anim(x.anim.as_bytes()) else { continue };
                host.stats.aa_used += 1;
                let args = if std::env::var("MZ_NC").is_ok_and(|v| v == "noargs") { None } else { Some(aa_to_args(&x.args, &mut self.z, host.nodes)) };
                self.pre_activated.insert(x.copy);
                host.deferred.push((x.task, Deferred::Activate { anim: a, name: x.anim.clone(), args, bound: None }));
                host.stats.aa_late += 1;
            }
        }
        // the walk's own lines this far (activation sequences) count against the record too
        let start = self.z.trace.as_ref().map_or(0, Vec::len);
        let _ = start;
        for (n, args) in pend {
            if let Some(a) = self.z.get_anim(n.as_bytes())
                && self.z.activate(&mut host, a, args).is_some()
            {
                if let Some(f) = host.free.as_mut() {
                    f.started(&n, a);
                }
                *host.stats.activated.entry(n).or_default() += 1;
            }
        }
        if late {
            self.z.sched_tick_window(&mut host, rec.dt, f32::NEG_INFINITY, LATE_PRIORITY);
        } else {
            self.z.sched_tick(&mut host, rec.dt);
        }
        host.task_prio = None;
        // the game's acts after the walk's last task
        host.fire_deferred(&mut self.z, usize::MAX);
        self.after_jb = std::mem::take(&mut host.after_jb);
        self.istats.ticks += std::mem::take(&mut host.indoors_ticks);
        self.hud_cam = host.hud_cam.take();
        let mc = host.mcam;
        self.istats.light_ticks += host.light_ticks;
        self.istats.mcam = (self.istats.mcam.0 + mc.0, self.istats.mcam.1 + mc.1, self.istats.mcam.2 + mc.2, self.istats.mcam.3 + mc.3);
        for (c, p) in std::mem::take(&mut host.fired) {
            if let (Some(c), Some(p)) = (c, p) {
                self.bound_anim.insert(c, p);
            }
        }
        let made = std::mem::take(&mut host.new_sources);
        self.cues.extend(std::mem::take(&mut host.cues));
        let mine = std::mem::take(self.z.trace.as_mut().unwrap());
        self.feed_types = feed;
        self.feed_anims = fanims;
        if let Some(f) = self.free.as_mut() {
            // lane pworld2: no record -- nothing to compare; the walk's last refusal skipped (counted), the particles
            // ticked on their own stream
            if let Some(r) = self.z.refused.take() {
                *f.refused.entry(r).or_default() += 1;
            }
            self.stats.computed += mine.len();
            if let Some(w) = self.walk_lines.as_mut() {
                w.extend(mine);
            }
            self.after_jb = 0;
            return self.particle_free(tree, rec);
        }
        if let Some(r) = self.z.refused.take() {
            if std::env::var_os("MZ_TAIL").is_some() {
                for l in mine.iter().rev().take(40).rev() {
                    eprintln!("  here: {l}");
                }
            }
            return Err(format!("refused: {r}"));
        }
        // the lines: per anim in order, and the walk's order
        let theirs: Vec<String> = rec.lines.iter().map(RecLine::key).collect();
        self.stats.lines += theirs.len();
        let ord = mine.iter().zip(&theirs).take_while(|(a, b)| a == b).count();
        self.stats.in_order += ord;
        if ord < theirs.len() && std::env::var_os("MZ_ORDERDBG").is_some() {
            eprintln!("[order] frame {}: line {ord} here {:?}, the record's {:?}", rec.frame, mine.get(ord), theirs.get(ord));
        }
        if ord < theirs.len() && self.stats.order_first.is_none() {
            self.stats.order_first = Some(format!("frame {}: line {ord} here {:?}, the record's {:?}", rec.frame, mine.get(ord), theirs.get(ord)));
        }
        let mut per: BTreeMap<&str, (Vec<&str>, Vec<&str>)> = BTreeMap::new();
        for l in &mine {
            per.entry(l.split(' ').next().unwrap_or("")).or_default().0.push(l);
        }
        for l in &theirs {
            per.entry(l.split(' ').next().unwrap_or("")).or_default().1.push(l);
        }
        for (a, (m, t)) in &per {
            if m != t {
                let k = m.iter().zip(t).take_while(|(x, y)| x == y).count();
                if std::env::var_os("MZ_TAIL").is_some() {
                    eprintln!("  here {m:?}\n  there {t:?}");
                }
                return Err(format!(
                    "anim {a}: line {k} here {:?}, the record's {:?} ({} here, {} there)",
                    m.get(k),
                    t.get(k),
                    m.len(),
                    t.len()
                ));
            }
        }
        let fed: usize = 0;
        let _ = fed;
        self.stats.computed += mine.len();

        set_valves(&mut self.z, &mut self.stats, &rec.valves_after);
        // the sources made this walk are the record's new pointers this frame, in order
        let mut fresh: Vec<u32> = vec![];
        for l in &rec.pt {
            if !self.ptrs_seen.contains(&l.ptr) && !fresh.contains(&l.ptr) {
                fresh.push(l.ptr);
            }
        }
        if fresh.len() == made.len() {
            for (k, p) in made.iter().zip(&fresh) {
                self.source_ptr.insert(*k, *p);
            }
        } else {
            self.pstats.unmatched += made.len();
        }
        self.ptrs_seen.extend(fresh);
        let r = self.particle_frame(tree, assets, rec);
        self.after_jb = 0;
        r
    }
}
/// The particles against the record (lane M10).
#[derive(Clone, Debug, Default)]
pub struct PStats {
    /// Sources made here not matched to a record pointer.
    pub unmatched: usize,
    /// Source ticks whose words before / after agree (known bits), and differ.
    pub before: (usize, usize),
    pub after: (usize, usize),
    /// Ticks whose rand draws (before, after) agree, and differ.
    pub draws: (usize, usize),
    /// Ticks refused (a word not known: the reason in `first`), and sources set to the record's
    /// words after a refusal or a difference (fed, counted).
    pub refused: usize,
    pub resynced: usize,
    /// Frames whose source list differs from the record's (order, count).
    pub list_bad: usize,
    /// Render: frames whose buffer agrees whole, differs; elements equal, differing.
    pub frames: (usize, usize),
    pub elems: (usize, usize),
    pub render_refused: usize,
    /// Elements not compared: their instance pulled toward a wind not known.
    pub elems_unknown: usize,
    /// The rand state set from the record (frames); the ripple nodes' places fed (ticks).
    pub rand_fed: usize,
    /// Lane M16: the stream at the first overlay computed from the seed (not set from the record).
    pub rand_seeded: usize,
    pub seals_bound: usize,
    /// The overlay's place in the stream (`[ms] Zr`) as this side's census reached it: equal,
    /// differing; the draws of other callers fed (`[ms] Zc`: the AI's, the jukebox's, the walk's).
    pub zr: (usize, usize),
    pub others_fed: u64,
    /// Sources shut off where the record shows the game's code did it after the walk.
    pub shut_fed: usize,
    /// Lane M13 (`[pt] N`): sources on a game's node placed from the record (fed); sources on a
    /// node of this side's whose world matrix equals the record's, differs.
    pub node_fed: usize,
    pub node_eq: usize,
    pub node_bad: usize,
    /// Lane M13: rotated instances' first angle (the heap's word) taken from the record's buffer.
    pub angle_fed: usize,
    /// Lane M14: frames whose zVid_Swap changed the lodLevel (`lod_swap`: fed).
    pub lod_fed: usize,
    /// The first divergences, in order.
    pub first: Vec<String>,
}

impl PStats {
    fn note(&mut self, s: String) {
        if self.first.len() < 30 {
            self.first.push(s);
        }
    }
}

/// (lane n40) the jukebox at the round's end (_OnMissionComplete's CSndJukebox::Stop, before the scripts) or the next
/// round's start (OnMissionStart's Start): taken by `jukebox_free_tick` before the walk's cues -- its Tick then finds the
/// stopped sequence done and plays at random (ckl1: the joiner's 2120, the host's 2121).
fn f_jb(host: &mut MHost, start: bool) {
    if let Some(f) = host.free.as_deref_mut() {
        f.jb_round.push(start);
    }
}

impl Mission {
    /// The frame's sound-group picks the vocal queue made (`[rand]` lines whose caller is
    /// CSndGroup::PickSound and a frame above it CSndVocalQueueEntry::Play).
    fn vocal_picks(&self, rec: &RecFrame) -> u64 {
        let named = |a: u32, p: &str| self.zn.get(&a).is_some_and(|n| n.starts_with(p));
        rec.rand.iter().filter(|r| named(r[0], "_ZN9CSndGroup9PickSound") && (named(r[1], "_ZN19CSndVocalQueueEntry") || named(r[2], "_ZN19CSndVocalQueueEntry"))).count() as u64
    }

    /// Lane M17: the frame's `[rand]` lines tallied by what makes them (`ZStats::rand_by_caller`).
    fn rand_tally(&mut self, rec: &RecFrame) {
        for r in &rec.rand {
            let names: Vec<String> = r
                .iter()
                .map(|a| if *a == 0 { "-".to_string() } else { self.zn.get(a).map_or("?".to_string(), |n| n.split('<').next().unwrap_or(n).to_string()) })
                .collect();
            let any = |p: &str| names.iter().any(|n| n.contains(p));
            let class = if any("zAnim") {
                "walk"
            } else if names[0].starts_with("_ZN11CSndJukebox") {
                "jukebox"
            } else if names[0].starts_with("_ZL10WindOffset") {
                "wind"
            } else if any("AttackTick") || any("func_00565B80") || any("func_00565D30") {
                "ai-attack"
            } else {
                "fed"
            };
            *self.zstats.rand_by_caller.entry(format!("{class} {}", names.join(" < "))).or_default() += 1;
        }
    }

    /// The census's callers not computed here, by name.
    fn zp_others(&self, callers: &[(u32, u64)]) -> BTreeMap<String, u64> {
        let mut o = BTreeMap::new();
        for (a, n) in callers {
            let name = self.zn.get(a).cloned().unwrap_or(format!("{a:x}"));
            if !zc_computed(&name) {
                *o.entry(name).or_default() += n;
            }
        }
        o
    }

    /// The jukebox as the record's state lines show it, against this side's: `None` when they
    /// agree, else what differs. `lines` a tick's `[ms] Js`/`Ji` (before or after it).
    fn jukebox_differs(j: &crate::jukebox::Jukebox, l: &JbLine, lines: &[JsLine], after: bool) -> Option<String> {
        let seq_line = lines.iter().find_map(|x| if let JsLine::Seq { .. } = x { Some(x) } else { None });
        let voice_line = lines.iter().find_map(|x| if let JsLine::Voice(v) = x { Some(v) } else { None });
        if !after && (j.current as i32 != l.current || j.queued_mode as i32 != l.queued || j.sequence.is_some() != (l.sequence != 0) || j.instance.is_some() != (l.instance != 0)) {
            return Some(format!(
                "current {} queued {} sequence {:?} voice {} here, {} {} {:x} {:x} the record's",
                j.current, j.queued_mode, j.sequence, j.instance.is_some(), l.current, l.queued, l.sequence, l.instance
            ));
        }
        if l.dt.is_none() {
            // lane M11's records: no Js / Ji lines
            return None;
        }
        if after && j.queued.is_some() != l.queued_after.is_some_and(|q| q != 0) {
            return Some(format!("queued {:?} here, {:x?} the record's", j.queued, l.queued_after));
        }
        match (j.sequence, seq_line) {
            (None, None) => {}
            (Some((li, ii)), Some(JsLine::Seq { list, idx, current, done, fading, n, entry })) => {
                let q = &j.playlists[li][ii];
                if li as i32 != *list || ii as i32 != *idx || q.current != *current || q.done != *done || q.fading != *fading || q.entries.len() != *n {
                    return Some(format!(
                        "sequence {li}:{ii} at {} done {} fading {} of {} here, {list}:{idx} at {current} done {done} fading {fading} of {n} the record's",
                        q.current, q.done, q.fading, q.entries.len()
                    ));
                }
                match (q.current_entry(), entry) {
                    (None, None) => {}
                    (Some((snd, t, p, v)), Some((sp, rt, rp, rv))) => {
                        let rvoice = rv.ptr != 0;
                        if snd != (*sp != 0) || t.to_bits() != rt.to_bits() || p.to_bits() != rp.to_bits() || v != rvoice {
                            return Some(format!("entry sound {snd} timer {t} pause {p} voice {v} here, {sp:x} {rt} {rp} {rvoice} the record's"));
                        }
                        if let Some(vv) = q.voices[q.current as usize].as_ref() {
                            if vv.pending != (rv.handle == 0xffff_ffff) || vv.fade.to_bits() != rv.fade.to_bits() {
                                return Some(format!("entry voice {vv:?} here, {rv:?} the record's"));
                            }
                        }
                    }
                    (m, r) => return Some(format!("entry {m:?} here, {r:?} the record's")),
                }
            }
            (m, r) => return Some(format!("sequence {m:?} here, {r:?} the record's")),
        }
        match (&j.instance, voice_line) {
            (None, None) => {}
            (Some(v), Some(rv)) if v.pending == (rv.handle == 0xffff_ffff) && v.fade.to_bits() == rv.fade.to_bits() => {}
            (m, r) => return Some(format!("voice {m:?} here, {r:?} the record's")),
        }
        None
    }

    /// The walk's music cues before the jukebox's tick `k` of the frame (the record's `[ms] Jp`
    /// lines say where), each held to its Jp line.
    fn jukebox_cues(&mut self, rec: &RecFrame, k: usize) {
        if rec.jp.is_empty() {
            // a record without Jp lines (lane M11's): the cues played before the frame's first tick
            while !self.cues.is_empty() && k == 0 {
                let (m, name) = self.cues.remove(0);
                if let Some(j) = self.jukebox.as_mut() {
                    let mut n = 0;
                    if let Err(e) = j.play(m, name, &mut n, &mut || None) {
                        self.zstats.note(format!("frame {}: the cue Play({m}): {e}", rec.frame));
                        self.zstats.jb_cues.1 += 1;
                    } else {
                        self.zstats.jb_cues_unheld += 1;
                    }
                }
            }
            return;
        }
        while self.cue_at < rec.jp.len() && rec.jp[self.cue_at].jb_at <= k && !self.cues.is_empty() {
            let (m, name) = self.cues.remove(0);
            let jp = &rec.jp[self.cue_at];
            self.cue_at += 1;
            let Some(j) = self.jukebox.as_mut() else { continue };
            let mut n = 0;
            let r = j.play(m, name, &mut n, &mut || None);
            let ok = r.is_ok()
                && jp.mode == m as i32
                && j.current as i32 == jp.current
                && j.queued_mode as i32 == jp.queued_mode
                && j.queued.is_some() == (jp.queued != 0)
                && j.sequence.is_some() == (jp.sequence != 0)
                && j.instance.is_some() == (jp.instance != 0);
            if ok {
                self.zstats.jb_cues.0 += 1;
            } else {
                self.zstats.jb_cues.1 += 1;
                let f = format!("frame {}: the cue Play({m}) {r:?} left current {} queued {} here, the record's {jp:?}", rec.frame, j.current, j.queued_mode);
                self.zstats.note(f);
            }
        }
    }

    /// The jukebox's ticks of the frame (`[ms] Jb`), lane M12: the jukebox made at its first line
    /// (the mission's playlists, weighted `1 / n` -- zero for a record whose port stored every float
    /// weight as 0, lane M11's: it has no dT on its lines), the mode and the stopped flag the game's
    /// code sets (SetIntensity, Start/Stop) fed where they differ, the walk's music cues played
    /// (`jukebox_cues`), the voices answered (the sound task's flush before the tick), its state held
    /// to the record's (`[ms] Js`/`Ji`), then `Jukebox::tick` -- PlayRandom's draws given their
    /// values from the stream at their place: `a` the draws of others before the jukebox in this
    /// window (the census's split, `zp_split`), known when the window is this frame's alone; else
    /// the place is the record's (fed, counted). After the tick the draws, the state, the weights
    /// (`[ms] Jw`) and the place against the record's. MZ_NC=jbplace: every draw one place early.
    fn jukebox_frame(&mut self, rec: &RecFrame, a: Option<u64>) -> u64 {
        let mut total = 0;
        let nc_place = std::env::var("MZ_NC").is_ok_and(|v| v == "jbplace");
        let mut place: Option<(u64, u64)> = a.filter(|_| self.jb_pending == 0).map(|a| (self.ps.rand.draws + a, crate::tick::lcg_jump(self.ps.rand.state, a)));
        let mut prev_d1: Option<u64> = None;
        for (k, l) in rec.jb.iter().enumerate() {
            if self.jukebox.is_none() {
                let mut j = crate::jukebox::Jukebox::with_playlists(self.playlists.clone().unwrap_or_default());
                if l.dt.is_none() || std::env::var("MZ_NC").is_ok_and(|v| v == "jbzero") {
                    // lane M11's records: the port's push_back stored 0 for every weight (MZ_NC=jbzero:
                    // so on any record, a negative control)
                    j.weights = std::array::from_fn(|m| vec![0.0; j.weights[m].len()]);
                }
                let sizes: [u32; 4] = std::array::from_fn(|m| j.weights[m].len() as u32);
                if sizes != l.weights {
                    self.zstats.note(format!("frame {}: the playlists' sizes {sizes:?} here, {:?} the record's", rec.frame, l.weights));
                    self.zstats.jb_state.1 += 1;
                }
                j.stopped = l.stopped;
                j.mode = l.mode as i8;
                j.current = l.current as i8;
                j.queued_mode = l.queued as i8;
                j.changed = l.changed;
                self.zstats.jb_fed += 1;
                self.jukebox = Some(j);
            }
            self.jukebox_cues(rec, k);
            let j = self.jukebox.as_mut().unwrap();
            if j.mode as i32 != l.mode || j.stopped != l.stopped || j.changed != l.changed {
                // SetIntensity (the mode, its changed flag), Start / Stop
                j.mode = l.mode as i8;
                j.stopped = l.stopped;
                j.changed = l.changed;
                self.zstats.jb_fed += 1;
            }
            j.answer_voices();
            match Self::jukebox_differs(j, l, &l.before, false) {
                None => self.zstats.jb_state.0 += 1,
                Some(d) => {
                    self.zstats.jb_state.1 += 1;
                    self.zstats.note(format!("frame {}: the jukebox before its tick: {d}", rec.frame));
                }
            }
            // the place of the tick's first draw
            let here = match (place, prev_d1) {
                (Some(p), Some(d1)) if k > 0 && d1 == l.d0 => Some(p),
                (Some(p), None) if k == 0 => Some(p),
                _ => None,
            };
            let (pd, mut st) = match here {
                Some(p) if l.d1 == l.d0 => p,
                Some(p) => {
                    if p.0 == l.d0 {
                        self.zstats.jb_place.0 += 1;
                        self.zstats.jb_place_picks += self.pick_window as usize;
                    } else {
                        self.zstats.jb_place.1 += 1;
                        self.zstats.note(format!("frame {}: the jukebox's first draw at {} here, {} the record's", rec.frame, p.0, l.d0));
                    }
                    p
                }
                None => {
                    // the place is the record's (a window of several frames: the others' order
                    // among them is not split)
                    if l.d1 > l.d0 {
                        self.zstats.jb_place_fed += 1;
                        if std::env::var_os("MZ_JBDBG").is_some() {
                            eprintln!("[jb] frame {}: place fed (a {a:?}, pending {}, k {k}, prev {prev_d1:?} d0 {})", rec.frame, self.jb_pending, l.d0);
                        }
                    }
                    (l.d0, crate::tick::lcg_jump(self.ps.rand.state, l.d0.wrapping_sub(self.ps.rand.draws)))
                }
            };
            if nc_place {
                st = crate::tick::lcg_jump(st, u64::MAX);
            }
            let want = l.d1 - l.d0;
            // CSnd::Tick's dT: the walk's (the frame's dT), else the line's (fed, counted)
            let dt = match l.dt {
                Some(d) if d.to_bits() == rec.dt.to_bits() => {
                    self.zstats.jb_dt.0 += 1;
                    rec.dt
                }
                Some(d) => {
                    self.zstats.jb_dt.1 += 1;
                    d
                }
                None => rec.dt,
            };
            let mut drawn = 0u64;
            let r = {
                let mut draw = || {
                    st = st.wrapping_mul(crate::tick::LCG_A).wrapping_add(1);
                    drawn += 1;
                    Some(((st >> 32) & 0x7FFF_FFFF) as i32)
                };
                j.tick(dt, &mut draw)
            };
            place = Some((pd + drawn, st));
            prev_d1 = Some(l.d1);
            match r {
                Ok(n) => {
                    self.zstats.jb_picks += j.sequence.is_some() as usize * n.min(1) as usize;
                    if n as u64 == want {
                        self.zstats.jb.0 += 1;
                    } else {
                        self.zstats.jb.1 += 1;
                        let f = format!("frame {}: the jukebox drew {n} here, {want} in the record", rec.frame);
                        self.zstats.note(f);
                    }
                    total += n as u64;
                    if l.dt.is_some() {
                        // lane M13: a SNDNAME CSnd::GetSoundByName does not find (the mission's sound
                        // list: `jukebox::sound_list`) is an entry without a sound -- computed; the
                        // record's entry with no sound where this side has one is a difference
                        // (`jukebox_differs`; MZ_NC=sndall: every name a sound, lane M12's model)
                        if let (Some((li, ii)), Some(JsLine::Seq { entry: Some((0, ..)), .. })) =
                            (j.sequence, l.after.iter().find(|x| matches!(x, JsLine::Seq { .. })))
                        {
                            let q = &j.playlists[li][ii];
                            if let Ok(c) = usize::try_from(q.current)
                                && c < q.entries.len()
                                && q.entries[c].sound.is_none()
                                && q.entries[c].name.is_some()
                            {
                                self.zstats.jb_sounds_none += 1;
                            }
                        }
                        match Self::jukebox_differs(j, l, &l.after, true) {
                            None => self.zstats.jb_after.0 += 1,
                            Some(d) => {
                                self.zstats.jb_after.1 += 1;
                                self.zstats.note(format!("frame {}: the jukebox after its tick: {d}", rec.frame));
                            }
                        }
                        for (list, w) in &l.weights_after {
                            let mine: Vec<u32> = j.weights.get(*list).map(|v| v.iter().map(|x| x.to_bits()).collect()).unwrap_or_default();
                            if &mine == w {
                                self.zstats.jb_weights.0 += 1;
                            } else {
                                self.zstats.jb_weights.1 += 1;
                                self.zstats.note(format!("frame {}: list {list}'s weights {mine:08x?} here, {w:08x?} the record's", rec.frame));
                            }
                        }
                    }
                }
                Err(e) => {
                    self.zstats.jb_refused += 1;
                    let f = format!("frame {}: the jukebox refused: {e}", rec.frame);
                    self.zstats.note(f);
                    total += want;
                }
            }
        }
        // cues after the frame's last tick
        self.jukebox_cues(rec, rec.jb.len());
        self.cue_at = 0;
        self.zstats.jb_draws += total;
        total
    }

    /// The first frame with `[ms] Zp`: the B draws taken as the window's others past its Zc
    /// (none before the record), so the next window's split starts from them.
    fn zp_start(&mut self, rec: &RecFrame) {
        let Some((_, _, callers)) = &rec.zp else { return };
        let zp = self.zp_others(callers);
        let zc = self.zp_others(&rec.zc);
        self.zp_b = zp.iter().map(|(k, v)| (k.clone(), v.saturating_sub(zc.get(k).copied().unwrap_or(0)))).collect();
        self.zp_pending.clear();
        self.jb_pending = 0;
    }

    /// One particle tick's window of the stream (`[ms] Zp`), from the last particle tick's end:
    /// the draws before the wind (A: the walk's commands after the particle task, the AI's, the
    /// jukebox's -- computed), the wind's three per RenderWorld (computed), the overlay's
    /// (computed; its place against `[ms] Zr`), the draws after it (B: the walk's commands before
    /// the particle task), the stream then held to Zp's. The callers not modelled are fed by count;
    /// which of them fall after the overlay is the census's algebra: a caller's draws in the
    /// overlay window (Zc: B of the last overlay frame, every frame's since, A of this one) less
    /// the earlier windows' are this frame's A, its Zp count less A its B. MZ_NC=zporder: the
    /// others all placed after the wind (a negative control).
    /// The census's split of a window's others (`zp_window`'s algebra, unchanged): the draws
    /// before the wind (A), after the overlay (B), the next window's B by caller, the callers whose
    /// split came out negative. MZ_NC=zporder: the others all after the wind.
    fn zp_split(&self, rec: &RecFrame) -> Option<(u64, u64, Option<BTreeMap<String, u64>>, Vec<String>)> {
        let (_, _, callers) = rec.zp.as_ref()?;
        let zp = self.zp_others(callers);
        let (mut a, mut b) = (0u64, 0u64);
        let mut bad = vec![];
        let mut nbo = None;
        if rec.zr.is_some() {
            let zc = self.zp_others(&rec.zc);
            let mut nb = BTreeMap::new();
            let keys: std::collections::BTreeSet<String> = zp.keys().chain(zc.keys()).chain(self.zp_b.keys()).chain(self.zp_pending.keys()).cloned().collect();
            for k in keys {
                let g = |m: &BTreeMap<String, u64>| m.get(&k).copied().unwrap_or(0) as i64;
                let ac = g(&zc) - g(&self.zp_b) - g(&self.zp_pending);
                let bc = g(&zp) - ac;
                if ac < 0 || bc < 0 {
                    bad.push(format!("frame {}: {k}: {ac} draws before the wind, {bc} after the overlay", rec.frame));
                }
                a += ac.max(0) as u64;
                b += bc.max(0) as u64;
                if bc > 0 {
                    nb.insert(k, bc as u64);
                }
            }
            nbo = Some(nb);
        } else {
            a = zp.values().sum();
        }
        if std::env::var("MZ_NC").is_ok_and(|v| v == "zporder") {
            b += a;
            a = 0;
        }
        Some((a, b, nbo, bad))
    }

    fn zp_window(&mut self, rec: &RecFrame) {
        let Some((zd, zst, callers)) = rec.zp.clone() else { return };
        let zp = self.zp_others(&callers);
        // the jukebox's ticks since the last particle tick (frames without one -- a stretch the
        // scheduler skips -- hand theirs on)
        let jb = std::mem::take(&mut self.jb_pending);
        let jb_rec: u64 = callers.iter().filter(|(a, _)| self.zn.get(a).is_some_and(|n| n.starts_with("_ZN11CSndJukebox"))).map(|x| x.1).sum();
        if jb == jb_rec {
            self.zstats.jb_window.0 += 1;
        } else {
            self.zstats.jb_window.1 += 1;
            let f = format!("frame {}: the jukebox's draws {jb} here, Zp's {jb_rec}", rec.frame);
            self.zstats.note(f);
        }
        let (a, b, nb, bad) = self.zp_split(rec).unwrap();
        for f in bad {
            self.zstats.split_bad += 1;
            self.zstats.note(f);
        }
        match nb {
            Some(nb) => {
                self.zp_b = nb;
                self.zp_pending.clear();
            }
            None => {
                for (k, v) in &zp {
                    *self.zp_pending.entry(k.clone()).or_default() += v;
                }
            }
        }
        // lane M16: the AI's AttackTick draws in the window computed (`sim::airand::frame_draws`, by
        // their places in the record's stream: before the overlay in A, after it in B): the census's
        // count of them (the At lines' nd) taken off the fed and the model's put in
        let (mut a, mut b) = (a, b);
        if let Some(ai) = &self.ai {
            let lo = self.ps.rand.draws;
            let mid = rec.zr.map_or(zd, |z| z.0);
            let (da, nda, oa, fa) = ai.window(lo, mid);
            let (db, ndb, ob, fb) = ai.window(mid, zd);
            if nda > a || ndb > b {
                self.zstats.ai_split_bad += 1;
                self.zstats.note(format!("frame {}: the AI's draws {nda} + {ndb}, the census's others {a} + {b}", rec.frame));
            }
            a = (a as i64 + da).max(0) as u64;
            b = (b as i64 + db).max(0) as u64;
            self.zstats.ai_ours += oa + ob;
            self.zstats.ai_fed += fa + fb;
            self.zstats.ai_nd += nda + ndb;
            self.zstats.fed_a += a.saturating_sub(oa + fa);
            self.zstats.fed_b += b.saturating_sub(ob + fb);
        } else {
            self.zstats.fed_a += a;
            self.zstats.fed_b += b;
        }
        let mut r = self.ps.rand.clone();
        r.state = crate::tick::lcg_jump(r.state, a + jb);
        r.draws += a + jb;
        let dts = std::mem::take(&mut self.wind_dt);
        for dt in dts {
            if self.ps.wind_known {
                if let Err(e) = self.ps.wind.tick(dt, &mut r) {
                    self.pstats.note(format!("frame {}: the wind refused: {e}", rec.frame));
                    self.ps.wind_known = false;
                }
            } else {
                for _ in 0..3 {
                    r.next();
                }
            }
        }
        if let Some((d, st, px)) = rec.zr {
            if r.draws == d && r.state == st {
                self.zstats.zr.0 += 1;
                self.pstats.zr.0 += 1;
            } else {
                self.zstats.zr.1 += 1;
                self.pstats.zr.1 += 1;
                self.zstats.note(format!("frame {}: the overlay at draw {} here, {d} in the record", rec.frame, r.draws));
                r = crate::particles::Rand { state: st, draws: d };
            }
            r.state = crate::tick::lcg_jump(r.state, px);
            r.draws += px;
        }
        r.state = crate::tick::lcg_jump(r.state, b);
        r.draws += b;
        if r.draws == zd && r.state == zst {
            self.zstats.zp.0 += 1;
        } else {
            self.zstats.zp.1 += 1;
            self.zstats.note(format!("frame {}: the particle tick at draw {} here, {zd} in the record", rec.frame, r.draws));
            r = crate::particles::Rand { state: zst, draws: zd };
        }
        self.ps.rand = r;
    }

    /// The mission's AI maps (ai::INREGION's regions and GetLocation).
    /// Lane M17: the player's camera_effects node's local matrix as camera_jiggle left it (None
    /// before the anim first looked for it) -- what CAppCamera multiplies the camera's matrix by
    /// (camera.cpp: `sceVu0MulMatrix(tmp, camMatrix, m_camera_effects->m_matrix)`).
    pub fn camera_effects(&self) -> Option<[f32; 16]> {
        self.nodes.named.get(&b"player/camera_effects"[..]).copied()
    }

    /// The mission's AI maps (ai::INREGION's regions and GetLocation).
    pub fn set_aimaps(&mut self, m: sim::aimap::AiMaps) {
        self.aimaps = Some(m);
    }

    /// What the record's lines allow (lane M14): a record with the game activations' node boxes
    /// (`[ms] Ab`: rec22v on) has drop_item's OBJECT_MOTION computed (no longer fed, unless
    /// MZ_FEED_ANIMS names it), and is made by a port whose rotated particles start at angle 0
    /// (the decomp's Z_PORT fix: a fresh pool slot's m_10 cleared) -- computed, not fed.
    pub fn prepare(&mut self, rec: &[RecFrame]) {
        if rec.iter().any(|f| !f.ab.is_empty()) {
            self.motion_on = true;
            if std::env::var_os("MZ_FEED_ANIMS").is_none() {
                self.feed_anims.retain(|a| a != "drop_item");
            }
            // MZ_NC=angle1: the fresh angle 1.0 (a negative control)
            self.ps.fresh_angle = Some(if crate::particles::nc("angle1") { 1.0f32.to_bits() } else { 0 });
        }
        // lane M16: whether the record's [rand] lines carry their callers' callers (the port's frame
        // walk: rec24a's build answers 0 past the first return address on 105,385 of its 105,615
        // lines) -- the sound-group picks' split needs them
        let (n, with) = rec.iter().flat_map(|f| f.rand.iter()).fold((0usize, 0usize), |a, r| (a.0 + 1, a.1 + usize::from(r[1] != 0)));
        self.rand_callers = n == 0 || 2 * with > n;
        // lane M17: PLAYER_INDOORS is computed only on a record with the player's altitude lines
        // (PLAT_SIM_TRACE=1: `[sim] a`-`e`); on one without, fed
        if !rec.iter().any(|f| !f.sim_alt.is_empty()) {
            self.altitude = None;
        }
    }

    /// Lane M15: the world's collision for OBJECT_MOTION's walls (`CGrid::GetIntersect` over a
    /// set); without it a wall's answer is the record's `[di] I` line (fed).
    pub fn set_walls(&mut self, w: Box<WallsFn>) {
        self.walls = Some(w);
    }

    /// The mission's materials (lane M14: OBJECT_MOTION's ground).
    pub fn set_materials(&mut self, m: sim::material::Materials) {
        self.materials = Some(m);
    }

    /// The mission's jukebox playlists (`crate::jukebox::playlists` of its sndjukeboxm.rdr).
    pub fn set_playlists(&mut self, p: [Vec<crate::jukebox::Seq>; 4]) {
        self.playlists = Some(p);
    }

    /// The image's tables the particles read: func_0032AB20's range defaults, SetDynamicLOD's.
    pub fn set_image(&mut self, ftscore: &overlay::Overlay) {
        self.ps.defaults = crate::particles::range_defaults(ftscore);
        self.age_rates = crate::particles::age_rates(ftscore);
    }

    /// The frame's particles after its walk: Particle::Render (RenderWorld's) against `[ms] Pe`,
    /// then Particle::Tick (CCoreState's: the instances, then every source) against `[pt] M`.
    pub fn particle_frame(&mut self, tree: &mut Node, _assets: &mut gamez::world::Assets, rec: &RecFrame) -> Result<(), String> {
        // lane M12: past the first shot (`first_shot`) the frame's particles, rand stream and jukebox are
        // not held -- the weapons' sources (muzzle flashes, impacts) and their draws are not modelled
        if let Some(v) = rec.lod_swap {
            self.lod_level = Some(v);
            self.pstats.lod_fed += 1;
        }
        if self.hold_until.is_some_and(|h| rec.frame >= h) {
            self.unheld += 1;
            return Ok(());
        }
        use crate::particles::off;
        // the SEALs' ripple nodes (`[ms] Hw`): the last frame's lines that followed its particle
        // tick, then this frame's that precede this one; the anims they hold, for the binding
        // (rec19v: every Hw line follows its pass's particle tick -- the sources read the node the
        // SEAL's last pass placed. MZ_NC=hwearly: this pass's lines before its tick, a frame early --
        // a negative control)
        let early = std::env::var("MZ_NC").is_ok_and(|v| v == "hwearly");
        let hw_after = rec.hw.iter().filter(|h| h.after_pt && !early).cloned().collect::<Vec<_>>();
        let hw_now: Vec<HwLine> = std::mem::take(&mut self.hw_pending).into_iter().chain(rec.hw.iter().filter(|h| !h.after_pt || early).cloned()).collect();
        for h in &hw_now {
            self.seal_mat.insert(h.seal.clone(), h.matrix);
        }
        for h in rec.hw.iter() {
            for (p, n) in [&h.inw, &h.below] {
                if *p != 0 && !self.hw_owner.iter().any(|o| o.0 == *p && o.1 == h.seal) {
                    self.hw_owner.push((*p, h.seal.clone(), n.clone()));
                }
            }
        }
        self.hw_pending = hw_after;
        // the jukebox's ticks (`[ms] Jb`, the sound task's: before this frame's RenderWorld)
        // (lane M12: with the window this frame's alone, the place of its first draw is the
        // window's start and the census's A -- the draws before it in the frame)
        if !rec.jb.is_empty() && !self.zn.is_empty() {
            let chain = rec.zp.is_some() && !std::env::var("MZ_RAND").is_ok_and(|v| v == "rec") && self.rand_chain;
            // a sound group's pick in the window (CSndGroup::PickSound): the vocal queue's, after the
            // jukebox in the sound task, or an AI's sound before it -- the census's caller is the same,
            // so the jukebox's place in such a window is the record's (fed, counted)
            let picks = rec.zp.as_ref().is_some_and(|(_, _, c)| c.iter().any(|(a, n)| *n > 0 && self.zn.get(a).is_some_and(|x| x.starts_with("_ZN9CSndGroup"))));
            // lane M13: the picks split by their callers (`[rand]`'s return addresses): the vocal
            // queue's (CSndVocalQueueEntry::Play) come after the jukebox in the sound task -- taken
            // off the draws before it; the rest (an AI's sound) before it. Counts by caller fed,
            // as every other caller's (MZ_NC=pickall: every pick before the jukebox)
            let split = !rec.rand.is_empty() && self.rand_callers;
            let vq = if picks && split && !std::env::var("MZ_NC").is_ok_and(|v| v == "pickall") { self.vocal_picks(rec) } else { 0 };
            // lane M13: and the walk's draws in tasks after CSnd::PostTick's (an anim of priority 15:
            // a muzzle flash's RANDOM_WEIGHTs) come after the jukebox
            let late = std::mem::take(&mut self.after_jb);
            self.zstats.jb_walk_after += late;
            let a = if chain && (!picks || split) { self.zp_split(rec).map(|x| x.0.saturating_sub(vq + late)) } else { None };
            if picks && split {
                self.zstats.jb_picks_split += 1;
                self.zstats.jb_vocal += vq;
            }
            self.pick_window = picks && split;
            self.jb_pending += self.jukebox_frame(rec, a);
        }
        self.walk_cam = self.nodes.named.get(&b"camera"[..]).copied();
        let Some(cam) = rec.cam else { return Ok(()) };
        if std::env::var("MZ_PT").is_ok_and(|v| v == "0") {
            return Ok(());
        }
        self.ps.far = rec.cam_far;
        // the node universe's camera: the frame's (fed)
        self.nodes.named.insert(b"camera".to_vec(), cam);
        let campos = [cam[12], cam[13], cam[14]];
        // RenderWorld's CWorld::Update: the wind ticked by zVid.frameTime, its three draws the
        // stream's last before the frame's RandomizeOverlay (MZ_WIND_AT=n: n draws earlier)
        // RenderWorld's CWorld::Update: the wind ticked by zVid.frameTime (`[ms] Ce`), three draws
        // each. In a frame with a RandomizeOverlay the frame's ticks are the stream's last draws
        // before it (`[ms] Zr`); in a paused stretch (no overlay) each RenderWorld's tick is queued
        // and they are placed as the last draws before the next particle tick (`[pt] M`) or overlay
        // -- the order the records show (AI, jukebox, then the wind). MZ_WIND_AT=n: n draws earlier
        if let Some(t) = rec.frame_time {
            self.wind_dt.push(t);
        }
        let rec_rand = std::env::var("MZ_RAND").is_ok_and(|v| v == "rec");
        let back: u64 = std::env::var("MZ_WIND_AT").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
        let ticks = self.wind_dt.len() as u64;
        // where the frame's wind draws start: the per-frame census (default) continues this side's
        // stream -- the draws since the last particle tick that are not this side's (the AI's, the
        // jukebox's, the walk's random commands: `[ms] Zc` by caller, fed) then the wind's; at
        // the record's first overlay, after a paused stretch, or with MZ_RAND=rec the stream is
        // set from the record
        // lane M11: with `[ms] Zp` (the census at every particle tick) and the callers named
        // (`[ms] Zn`), once this side's stream runs: each frame's window computed (`zp_window`)
        if self.rand_chain && !self.zn.is_empty() {
            self.rand_tally(rec);
        }
        if rec.zp.is_some() && !rec_rand && self.rand_chain && !self.zn.is_empty() {
            self.zp_window(rec);
        } else {
        let start = match rec.zr {
            Some((zd, zst, _)) => {
                // the callers this path computes, by the record's names ([ms] Zn): the overlay, the
                // wind, the particles' (a record without the names: the stream set at each overlay)
                let computed = |a: &u32| self.zn.get(a).is_some_and(|n| zc_computed(n) && !n.starts_with("_ZN11CSndJukebox"));
                let others: u64 = rec.zc.iter().filter(|x| !computed(&x.0)).map(|x| x.1).sum::<u64>().saturating_sub(std::mem::take(&mut self.others_after_overlay));
                if !rec_rand && self.rand_chain && !self.zn.is_empty() {
                    let d = self.ps.rand.draws + others;
                    self.pstats.others_fed += others;
                    Some((d, crate::tick::lcg_jump(self.ps.rand.state, others)))
                } else {
                    let n = 3 * ticks + back;
                    // lane M16: the first overlay before any quiet draw -- the stream there the seed's
                    // (computed from the RTC) stepped by the record's count; the record's where not
                    let seeded = match (rec.zr_abs, rec.seed_at, self.seed) {
                        (Some(za), Some((sc, sv)), Some(seed)) if !rec_rand => {
                            let st = crate::tick::lcg_jump(seed, za - sc);
                            if seed == u64::from(sv) {
                                self.stats.seed_eq.0 += 1;
                            } else {
                                self.stats.seed_eq.1 += 1;
                            }
                            if (za, st) == (zd, zst) {
                                self.pstats.rand_seeded += 1;
                                Some((za - n, crate::tick::lcg_jump(st, n.wrapping_neg())))
                            } else {
                                self.pstats.note(format!("frame {}: the seed's stream at the first overlay: draw {za} state {st:016x}, the record's {zd} {zst:016x}", rec.frame));
                                None
                            }
                        }
                        _ => None,
                    };
                    seeded.or_else(|| {
                        self.pstats.rand_fed += 1;
                        Some((zd - n, crate::tick::lcg_jump(zst, n.wrapping_neg())))
                    })
                }
            }
            None => rec.pt.first().map(|f| {
                // a paused stretch's particle tick: the record's place (the AI's and the jukebox's
                // draws of the stretch are not split by frame)
                self.pstats.rand_fed += 1;
                self.rand_chain = false;
                let n = 3 * ticks + back;
                let st = crate::tick::lcg_jump(self.ps.rand.state, f.d0.wrapping_sub(self.ps.rand.draws));
                (f.d0 - n, crate::tick::lcg_jump(st, n.wrapping_neg()))
            }),
        };
        if let Some((d, st)) = start {
            let dts = std::mem::take(&mut self.wind_dt);
            let mut r = crate::particles::Rand { state: st, draws: d };
            if self.ps.wind_known {
                if dts.len() > 1 {
                    self.pstats.note(format!("frame {}: {} wind ticks placed before draw {}", rec.frame, dts.len(), d + 3 * dts.len() as u64));
                }
                for dt in dts {
                    if let Err(e) = self.ps.wind.tick(dt, &mut r) {
                        self.pstats.note(format!("frame {}: the wind refused: {e}", rec.frame));
                        self.ps.wind_known = false;
                    }
                }
            } else {
                for _ in 0..3 * dts.len() {
                    r.next();
                }
            }
            match rec.zr {
                Some((zd, zst, px)) => {
                    // the overlay's draws (CPipe::RandomizeOverlay: one per pixel)
                    if r.draws == zd && r.state == zst {
                        self.pstats.zr.0 += 1;
                    } else {
                        self.pstats.zr.1 += 1;
                        self.pstats.note(format!("frame {}: {} draws here at the overlay, {zd} in the record", rec.frame, r.draws));
                        r = crate::particles::Rand { state: zst, draws: zd };
                    }
                    self.rand_chain = true;
                    r.state = crate::tick::lcg_jump(r.state, px);
                    r.draws += px;
                    // others' draws between the overlay and the particle tick (an AI's: Zc lumps
                    // them with the next window's) -- fed, and taken off the next window's
                    if let Some(f) = rec.pt.first() {
                        if f.d0 > r.draws && !rec_rand {
                            let gap = f.d0 - r.draws;
                            self.others_after_overlay = gap;
                            self.pstats.others_fed += gap;
                            r.state = crate::tick::lcg_jump(r.state, gap);
                            r.draws += gap;
                        }
                    }
                    self.ps.rand = r;
                }
                None => self.ps.rand = r,
            }
        }
        // the frame's particle tick: with [ms] Zp the stream is the record's there (the first
        // frame's B draws: the walk's before the tick)
        if let (Some((d, st, _)), false) = (&rec.zp, self.zn.is_empty()) {
            if self.ps.rand.draws != *d || self.ps.rand.state != *st {
                self.pstats.rand_fed += 1;
                self.ps.rand = crate::particles::Rand { state: *st, draws: *d };
            }
            self.zp_start(rec);
        }
        }
        // Particle::Render
        match self.ps.render(campos, &mut |_| None) {
            Err(e) => {
                self.pstats.render_refused += 1;
                self.pstats.note(format!("frame {}: render refused: {e}", rec.frame));
            }
            Ok(el) => {
                self.drawn = Some((rec.frame, self.ps.drawn(&el)));
                let mut ok = el.len() == rec.pe.len();
                if !ok {
                    self.pstats.note(format!("frame {}: {} particles buffered here, {} in the record", rec.frame, el.len(), rec.pe.len()));
                }
                for (i, (e, r)) in el.iter().zip(&rec.pe).enumerate() {
                    // lane M13: a rotated instance's angle the heap left (a slot new to the pool):
                    // the record's at its first draw (fed, counted; MZ_NC=angle0: taken as 0)
                    if ok && self.ps.sources[e.source].byte(off::DRAW_TYPE) == 1 && r.0 == 1 && self.ps.insts[e.inst].m10[0].is_none() {
                        let w = if std::env::var("MZ_NC").is_ok_and(|v| v == "angle0") { 0 } else { r.3.get(6).copied().unwrap_or(0) };
                        self.ps.insts[e.inst].m10[0] = Some(w);
                        self.pstats.angle_fed += 1;
                    }
                    let it = &self.ps.insts[e.inst];
                    if !it.known {
                        self.pstats.elems_unknown += 1;
                        continue;
                    }
                    let src = &self.ps.sources[e.source];
                    let ty = src.byte(off::DRAW_TYPE) as i32;
                    let tex = e.tex.as_ref().map_or("-".to_string(), |t| String::from_utf8_lossy(t).into_owned());
                    let mut mine: Vec<Option<u32>> = e.color.iter().map(|c| Some(c.to_bits())).collect();
                    mine.push(Some(e.scale.to_bits()));
                    mine.push(Some(e.depth.to_bits()));
                    for k in 0..4 {
                        // m_10: read by a streaked or rotated draw only (xyz)
                        mine.push(if (ty == 1 || ty == 3) && k < 3 { it.m10[k] } else { None });
                    }
                    for k in 0..4 {
                        mine.push((k < 3).then(|| it.pos[k].to_bits()));
                    }
                    let eq = ty == r.0
                        && src.i(off::TINT) == r.1
                        && tex == r.2
                        && mine.iter().zip(&r.3).all(|(a, b)| a.is_none_or(|a| a == *b));
                    if eq {
                        self.pstats.elems.0 += 1;
                    } else {
                        self.pstats.elems.1 += 1;
                        if ok {
                            self.pstats.note(format!(
                                "frame {} element {i}: here ty {ty} {tex} {:08x?}, the record's ty {} {} {:08x?}",
                                rec.frame,
                                mine.iter().map(|x| x.unwrap_or(0)).collect::<Vec<_>>(),
                                r.0,
                                r.2,
                                &r.3[..r.3.len().min(14)]
                            ));
                        }
                        ok = false;
                    }
                }
                if ok {
                    self.pstats.frames.0 += 1;
                } else {
                    self.pstats.frames.1 += 1;
                }
            }
        }
        // Particle::Tick
        let Some(first) = rec.pt.first() else { return Ok(()) };
        self.ps.ref_pos = campos;
        // lane M14: SetDynamicLOD's level as this frame's zVid_Swap left it (before RenderWorld),
        // the record's (`lod_swap`, fed); MZ_NC=lodlate: the lodLevel valve as the walk's lines
        // left it (the level a frame late -- lane M13's)
        let lod = match self.lod_level {
            Some(v) if !crate::particles::nc("lodlate") => Some(v),
            _ => self.z.valve_by_name(b"lodLevel").map(|v| self.z.valves[v].value as i32),
        };
        if let (Some(t), Some(val)) = (self.age_rates, lod) {
            if let Some(&(_, f)) = t.iter().find(|x| x.0 == val) {
                self.ps.age_factor = if crate::particles::nc("age1") { 1.0 } else { f };
            }
        }
        let dt = first.dt;
        if let Err(e) = self.ps.instances_tick(dt) {
            self.pstats.note(format!("frame {}: the instances' tick refused: {e}", rec.frame));
            return Ok(());
        }
        let ptr_of: BTreeMap<u32, usize> = self.source_ptr.iter().map(|(&s, &p)| (p, s)).collect();
        let order: Vec<usize> = (0..self.ps.sources.len()).filter(|&s| !self.ps.sources[s].deleted).collect();
        let theirs: Vec<Option<usize>> = rec.pt.iter().map(|l| ptr_of.get(&l.ptr).copied()).collect();
        if theirs.iter().map(|x| x.unwrap_or(usize::MAX)).collect::<Vec<_>>() != order {
            self.pstats.list_bad += 1;
            self.pstats.note(format!("frame {}: the source list {order:?} here, the record's {theirs:?}", rec.frame));
        }
        for (l, s) in rec.pt.iter().zip(theirs) {
            let Some(s) = s else { continue };
            // the game's code stopped the source's anim after the walk (a SEAL out of the water:
            // its ripple's StopRipple), before this tick: the shut-off fed
            if l.before.get(75).is_some_and(|w| w & 0xFF != 0) && self.ps.sources[s].byte(off::SHUTTING_OFF) == 0 && self.ps.live_source(s) {
                self.ps.shut_off(s);
                self.pstats.shut_fed += 1;
            }
            let d = self.ps.sources[s].differs(&l.before);
            if d.is_empty() {
                self.pstats.before.0 += 1;
            } else {
                self.pstats.before.1 += 1;
                let src = &self.ps.sources[s];
                let pairs: Vec<String> = d.iter().map(|&o| format!("{o:x}:{:08x}/{:08x}", src.w[o / 4], l.before[o / 4])).collect();
                self.pstats.note(format!("frame {}: source {s} ({:x}) before its tick: {}", rec.frame, l.ptr, pairs.join(" ")));
            }
            if self.ps.rand.draws != l.d0 {
                self.pstats.draws.1 += 1;
                self.pstats.note(format!("frame {}: source {s}: {} draws here before its tick, {} in the record", rec.frame, self.ps.rand.draws, l.d0));
                self.ps.rand.state = crate::tick::lcg_jump(self.ps.rand.state, l.d0.wrapping_sub(self.ps.rand.draws));
                self.ps.rand.draws = l.d0;
            }
            // the node's world matrix; a SEAL's stand-in bound by place on its first tick
            let node = self.ps.sources[s].node;
            if let Some(n) = node {
                if let Some(Place::Named(k)) = self.nodes.places.get(n).cloned() {
                    if k.starts_with(b"#seal") && let Some(seal) = self.seal_args.get(&k) {
                        // the SEAL's ripple node as its last HandleWater left it (`[ms] Hw`: fed)
                        match self.seal_mat.get(seal) {
                            Some(m) => {
                                self.nodes.named.insert(k.clone(), *m);
                                self.pstats.seals_bound += 1;
                            }
                            None => {
                                self.nodes.named.remove(&k);
                            }
                        }
                    } else if k.starts_with(b"#seal") {
                        // the game's ripple node (the SEAL's x and z, the water's height: the SEAL
                        // simulation's): placed where the record's m_oldPosW after the tick says, less
                        // the offset, unrotated (fed, counted)
                        let off3 = self.ps.sources[s].p3(off::OFFSET);
                        match l.after.as_ref() {
                            Some(a) => {
                                let mut m = crate::particles::IDENTITY;
                                for c in 0..3 {
                                    let want = f32::from_bits(a[1 + c]);
                                    let mut t = want - off3[c];
                                    for _ in 0..4 {
                                        let got = off3[c] + t;
                                        if got == want {
                                            break;
                                        }
                                        t = if got < want { f32::from_bits(t.to_bits().wrapping_add(if t >= 0.0 { 1 } else { u32::MAX })) } else { f32::from_bits(t.to_bits().wrapping_add(if t >= 0.0 { u32::MAX } else { 1 })) };
                                    }
                                    m[12 + c] = t;
                                }
                                self.nodes.named.insert(k.clone(), m);
                                self.pstats.seals_bound += 1;
                            }
                            None => {
                                self.nodes.named.remove(&k);
                            }
                        }
                    }
                }
            }
            // lane M13: a source on a game's node handed by an activation (`#n<ptr>`: a weapon's
            // fire point) -- the node where the record's `[pt] N` has it at this tick (fed); a
            // source on a node of this side's, its world matrix held to the record's
            if let (Some(n), Some((_, m))) = (node, &l.node) {
                match self.nodes.places.get(n).cloned() {
                    Some(Place::Named(k)) if k.starts_with(b"#n") => {
                        self.nodes.named.insert(k, *m);
                        self.pstats.node_fed += 1;
                    }
                    // the camera, a SEAL's ripple stand-in: fed by other lines
                    Some(Place::Named(_)) => {}
                    _ => match node_world_matrix(tree, &self.nodes, n) {
                        Some(w) if w.iter().zip(m).all(|(a, b)| a.to_bits() == b.to_bits()) => self.pstats.node_eq += 1,
                        w => {
                            self.pstats.node_bad += 1;
                            if self.pstats.node_bad <= 5 {
                                let here: Vec<u32> = w.map(|w| w.iter().map(|x| x.to_bits()).collect()).unwrap_or_default();
                                let there: Vec<u32> = m.iter().map(|x| x.to_bits()).collect();
                                self.pstats.note(format!("frame {}: source {s}'s node {:?} here {here:08x?}, the record's {there:08x?}", rec.frame, self.nodes.places.get(n)));
                            }
                        }
                    },
                }
            }
            let mtw = node.and_then(|n| node_world_matrix(tree, &self.nodes, n));
            let shutting = l.after.is_none();
            match self.ps.source_tick(s, dt, mtw) {
                Err(e) => {
                    self.pstats.refused += 1;
                    self.pstats.note(format!("frame {}: source {s} ({:x}) refused: {e}", rec.frame, l.ptr));
                    self.resync(s, l);
                }
                Ok(()) => {
                    if let Some(d1) = l.d1 {
                        if self.ps.rand.draws == d1 {
                            self.pstats.draws.0 += 1;
                        } else {
                            self.pstats.draws.1 += 1;
                            self.pstats.note(format!("frame {}: source {s} ({:x}): {} draws here after its tick, {} in the record", rec.frame, l.ptr, self.ps.rand.draws, d1));
                        }
                    }
                    if let Some(a) = &l.after {
                        let d = self.ps.sources[s].differs(a);
                        if d.is_empty() {
                            self.pstats.after.0 += 1;
                        } else {
                            self.pstats.after.1 += 1;
                            let src = &self.ps.sources[s];
                            let pairs: Vec<String> = d.iter().map(|&o| format!("{o:x}:{:08x}/{:08x}", src.w[o / 4], a[o / 4])).collect();
                            self.pstats.note(format!("frame {}: source {s} ({:x}) after its tick: {}", rec.frame, l.ptr, pairs.join(" ")));
                            self.resync(s, l);
                        }
                    } else if !shutting {
                        self.pstats.after.0 += 1;
                    }
                }
            }
            if let Some(d1) = l.d1 {
                if self.ps.rand.draws != d1 {
                    self.ps.rand.state = crate::tick::lcg_jump(self.ps.rand.state, d1.wrapping_sub(self.ps.rand.draws));
                    self.ps.rand.draws = d1;
                }
            }
        }
        Ok(())
    }

    /// A source set to the record's words after its tick (fed: counted in `resynced`).
    fn resync(&mut self, s: usize, l: &PtLine) {
        let Some(a) = &l.after else { return };
        let src = &mut self.ps.sources[s];
        for k in 0..crate::particles::WORDS {
            let m = crate::particles::compare_mask(k);
            src.w[k] = src.w[k] & !m | a[k] & m;
            src.known[k] |= m;
        }
        self.pstats.resynced += 1;
    }
}

/// Instances this side made, compared with the record's `[ms] I` tree: (equal nodes, differing).
pub fn compare_instances(tree: &Node, rec: &RecFrame) -> (usize, Vec<String>) {
    compare_instances_in(tree, &Default::default(), rec)
}

/// `compare_instances` with the children taken out of the world again left out (lane M13).
pub fn compare_instances_in(tree: &Node, detached: &std::collections::BTreeSet<usize>, rec: &RecFrame) -> (usize, Vec<String>) {
    let mut eq = 0;
    let mut bad = vec![];
    let roots: Vec<usize> = (0..rec.zinst.len()).filter(|&i| rec.zinst[i].0 == 0).collect();
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    for (k, &r) in roots.iter().enumerate() {
        let end = roots.get(k + 1).copied().unwrap_or(rec.zinst.len());
        let want = &rec.zinst[r..end];
        // lane M13: several instances of one name (two weapons' muzzle flashes): the k-th of the
        // name in the record's order the k-th world child of the name
        let nth = seen.entry(want[0].1.as_str()).or_default();
        let at = *nth;
        *nth += 1;
        let Some(n) = tree.children.iter().enumerate().filter(|(i, c)| !detached.contains(i) && c.name == want[0].1.as_bytes()).map(|x| x.1).nth(at) else {
            bad.push(format!("{}: not made here", want[0].1));
            continue;
        };
        let mut mine: Vec<&Node> = vec![];
        n.walk(&mut |x| mine.push(unsafe { &*(x as *const Node) }));
        for (x, w) in mine.iter().zip(want) {
            let m: [u32; 16] = x.matrix().map(f32::to_bits);
            let act = x.flags() & gamez::node::F_ACTIVE != 0;
            if m == w.4 && act == w.2 && x.opacity.to_bits() == w.3 {
                eq += 1;
            } else {
                bad.push(format!(
                    "{}: active {} / {}, opacity {:08x} / {:08x}, matrix {:08x?} / {:08x?}",
                    w.1,
                    act,
                    w.2,
                    x.opacity.to_bits(),
                    w.3,
                    &m[12..15],
                    &w.4[12..15]
                ));
            }
        }
    }
    (eq, bad)
}
