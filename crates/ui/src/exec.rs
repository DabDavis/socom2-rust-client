//! The menu's ZAnim interpreter, as the decomp runs it (`zanim/anim_main.cpp` CZAnimMain,
//! `zanim_anim.cpp` CZAnim, `zanim_set.cpp` CZAnimSet, `zanim_cmd_tick.cpp` the core commands,
//! `zvalve/valve_main.cpp` the VALVE commands, `zsys/zsys_sched.cpp` CSched_Manager): the sets a
//! menu's design loads, each anim's sequences ticked by the scheduler, each sequence's commands run
//! from its program counter over the sequence data's own bytes -- which the commands write into
//! (a WAIT's drawn time, a UI command's cached type, a from-to's computed velocity), as the game's
//! do in place.
//!
//! What the commands do to the scene goes through [`Host`]: the node lookups (`GetDatabaseNode`,
//! `FindChild`), the node state (active, opacity, position), the UI commands (`zAnimUIMenuTick`).
//! A command this module does not model is refused ([`Zanim::refused`]): the run stops being
//! the game's there, and says so rather than guessing.
//!
//! The trace ([`Zanim::trace`]) is the port's `PLAT_ZANIM_TRACE=4` record of CmdTick, line for
//! line: `<anim> <seq> <pc> <type> <done>` (the port's adds the registered name).

use crate::zanim::Set as SetData;

/// A node of the host's scene.
pub type NodeId = usize;

/// The scene the scripts work on, and the UI commands (zanim_menu.cpp's handlers).
pub trait Host {
    /// `GetDatabaseNode(name, scope)`: GLOBAL 0, LOCAL 1, MODEL 2, WORLD 3, MENU 4.
    fn database_node(&mut self, name: &[u8], scope: u8) -> Option<NodeId>;
    /// `parent->FindChild(name, true)`.
    fn find_child(&mut self, parent: NodeId, name: &[u8]) -> Option<NodeId>;
    fn set_active(&mut self, n: NodeId, on: bool);
    fn active(&self, n: NodeId) -> bool;
    fn opacity(&self, n: NodeId) -> f32;
    fn set_opacity(&mut self, n: NodeId, o: f32);
    /// The translation row (`m_matrix.m_matrix[3]`).
    fn position(&self, n: NodeId) -> [f32; 3];
    fn set_position(&mut self, n: NodeId, p: [f32; 3]);
    /// `CNode::GetRotation(CQuat *)` (`CMatrix::ToQuat`); `None` where the host keeps no matrix.
    fn rotation(&self, _n: NodeId) -> Option<[f32; 4]> {
        None
    }
    /// `CNode::SetRotation(const CQuat &)` (`CQuat::ToMatrix`: the 3x3 part).
    fn set_rotation(&mut self, _n: NodeId, _q: [f32; 4]) {}
    /// `CNode::GetScale(CPnt3D *)`: the matrix's diagonal; `None` where the host keeps no matrix
    /// (lane M13).
    fn scale(&self, _n: NodeId) -> Option<[f32; 3]> {
        None
    }
    /// `CNode::SetScale(CPnt3D *)`: the diagonal set.
    fn set_scale(&mut self, _n: NodeId, _s: [f32; 3]) {}
    /// `CNode::SetMatrix`: the whole matrix (lane M13); whether the host keeps it.
    fn set_matrix(&mut self, _n: NodeId, _m: [f32; 16]) -> bool {
        false
    }
    /// Whether the node's first visual is a 2D object (`GetCommandC2D`).
    fn has_c2d(&self, n: NodeId) -> bool;
    /// `c2d->TickZAnimCmd(cmd, dT, &done)`: `Some(done)` when the object took the command.
    /// The command's record is given whole (`rec`: the pop-up's reads its own layout).
    fn c2d_command(&mut self, z: &mut Zanim, n: NodeId, rec: &[u8]) -> Option<bool>;
    /// `RunUICommand`: the handler the command's name registers; its result (done), or `None` to
    /// refuse a handler not modelled.
    fn ui_command(&mut self, z: &mut Zanim, verb: Option<&[u8]>, arg: Option<&[u8]>) -> Option<bool>;
    /// The node's name.
    fn node_name(&self, _n: NodeId) -> Option<Vec<u8>> {
        None
    }
    /// `FindClones`' walk: every node below the world's children (each child, then its subtree,
    /// in order) named so.
    fn nodes_named(&mut self, _name: &[u8]) -> Vec<NodeId> {
        vec![]
    }
    /// `new CNode` named so (an anim's `<anim>::created_root`), in no tree.
    fn new_node(&mut self, _name: &[u8]) -> Option<NodeId> {
        None
    }
    /// `CWorld::GetModel(name)`: an instancing anim's root (a model, not a node of the scene).
    fn world_model(&mut self, _name: &[u8]) -> Option<NodeId> {
        None
    }
    /// `CreateInstanceNode`: a `CreateInstance` copy (`copy`) or a `CreateXRef` of the model, named
    /// `<model>:zanim_instance`, not yet in the world.
    fn create_instance(&mut self, _model: NodeId, _copy: bool) -> Option<NodeId> {
        None
    }
    /// `Activate`'s auto-add: the node made a world child unless its top is the world already
    /// (whether it was added).
    fn add_to_world(&mut self, _n: NodeId) -> bool {
        false
    }
    /// `CNode::TransformToWorld(p)`: the point through the node's matrix and each parent's in turn
    /// (lane M13: not the world matrix's product -- the rounding differs).
    fn to_world(&self, n: NodeId, p: [f32; 3]) -> Option<[f32; 3]> {
        self.world_matrix(n).map(|m| transform_point(&m, p))
    }
    /// Whether a particle source of the anim still goes (`CZAnim::Running`'s second half: a source
    /// emitting or fading out keeps a done anim "running" -- GetAvailable copies past it).
    fn sources_live(&self, _a: usize) -> bool {
        false
    }
    /// `CWorld::DeleteChild` of a root an anim added (`State(5 | 1)`: lane M13 -- a muzzle flash's
    /// copy done, its instance out of the world).
    fn remove_from_world(&mut self, _n: NodeId) {}
    /// `BuildMTW`: the node's world matrix (row-major, the translation last), `None` unknown.
    fn world_matrix(&self, _n: NodeId) -> Option<[f32; 16]> {
        None
    }
    /// The bounding box `GetBBox` gives (min, max), `None` unknown.
    fn bbox(&self, _n: NodeId) -> Option<[f32; 6]> {
        None
    }
    /// The node's whole matrix (`m_matrix`).
    fn matrix(&self, _n: NodeId) -> Option<[f32; 16]> {
        None
    }
    /// Lane M14: `ftsGetAltitudeApprox(pos, h, false)` with OBJECT_MOTION's material test -- the
    /// ground under `pos` raised by `h` (the node `n` out of the world's test): its point, normal
    /// and whether its material is a liquid (`CMaterialEx::GetLiquid`), and the material
    /// (`IntersectStruct::GetMaterial`: lane M15, the surfaces' list); `Ok(None)` for none, `Err`
    /// where the host cannot answer (refused).
    fn ground(&mut self, _n: NodeId, _pos: [f32; 3], _h: f32) -> Result<Option<([f32; 3], [f32; 3], bool, u32)>, String> {
        Err("no ground here".into())
    }
    /// Lane M15: `CWorld::GetIntersect(from, to, characters)` with the node `n` out of the test
    /// (SetActive(false)): the nearest hit; `Err` where the host cannot answer (refused).
    fn intersect(&mut self, _z: &Zanim, _n: NodeId, _from: [f32; 3], _to: [f32; 3], _characters: bool) -> Result<Option<WallHit>, String> {
        Err("no walls here".into())
    }
    /// Lane M15: OBJECT_MOTION's bounce sound (flag 0x20: `GetSoundRef(sound)->PlaySound3D(&to,
    /// true, vol, 0, 0, 255)`), the anim `a`'s name index `sound`.
    fn motion_sound(&mut self, _z: &mut Zanim, _a: usize, _sound: usize, _at: [f32; 3], _vol: f32) {}
    /// Lane M14: after an OBJECT_MOTION tick (the anim's record at `pc` as the tick left it).
    fn motion_after(&mut self, _z: &Zanim, _pc: usize) {}
    /// The game's `rand()` (the one stream every caller draws from), `None` where the host has none.
    fn rand(&mut self, _z: &Zanim) -> Option<i32> {
        None
    }
    /// `CZAnim::State(5 or 1)`'s particle sources let go of (func_00329AB0: each one still
    /// emitting or fading shut off), before its sounds, lights and called anims.
    fn stop_particles(&mut self, _z: &mut Zanim, _a: usize) {}
    /// (lane n39) `CZAnim::DeleteParticleSources` (CZAnimSet::Stop): the anim's sources deleted -- their instances
    /// gone at once -- and its slots emptied (the next PARTICLE command makes a new source).
    fn delete_particles(&mut self, _z: &mut Zanim, _a: usize) {}
    /// Before an anim's scheduler task runs (`AnimSchedulerTick`): what the game's code did to it
    /// since (a record's pause, its valves).
    fn before_task(&mut self, _z: &mut Zanim, _a: usize) {}
    /// Whether a command this module could run is to take the host's result instead
    /// ([`Host::other`]): a negative control, or an anim on nodes the host does not have.
    fn feeds(&mut self, _z: &Zanim, _ty: u16) -> bool {
        false
    }
    /// A command this module does not run (its type and the record at `pc` in the current anim):
    /// the host's (`Some(done)`), else refused.
    fn other(&mut self, _z: &mut Zanim, _ty: u16, _pc: usize, _dt: &mut f32) -> Option<bool> {
        None
    }
    /// A begin this module does not run: whether the host took it (else refused).
    /// A SOUND command's tick (`zAnimSoundTick`, the anim `a`'s record at `pc`): nothing here --
    /// a host that models the music hears its cues (flags 0x400/0x800: CSndJukebox::Play).
    fn sound(&mut self, _z: &mut Zanim, _a: usize, _pc: usize) {}
    fn other_begin(&mut self, _z: &mut Zanim, _ty: u16, _pc: usize) -> bool {
        false
    }
    /// The begin of a command whose begin this module has no case for (the mission's own: lane
    /// M17's HUD_TRIGGER_MISSION_CAM): the host's, if it runs one.
    fn begin_hook(&mut self, _z: &mut Zanim, _ty: u16, _pc: usize) {}
    /// A command's End (`CZAnimMain::CmdTick`: `if (done && cmd->end) cmd->end(hdr)`) for a command this module
    /// does not run (lane ai3: the AI's tasks, `sim::aitask::end` -- HOLD's RestoreAiMode).
    fn cmd_end(&mut self, _z: &mut Zanim, _ty: u16, _pc: usize) {}
}

/// The core commands' types (`InitCommands`' registrations, index + 1) this module runs.
pub mod ty {
    pub const QUAD_ALIGN: u16 = 0x01;
    pub const IF: u16 = 0x02;
    pub const ELSEIF: u16 = 0x03;
    pub const ELSE: u16 = 0x04;
    pub const ENDIF: u16 = 0x05;
    pub const NODE_ACTIVE: u16 = 0x07;
    pub const RANGE_TEST: u16 = 0x09;
    pub const RANDOM_WEIGHT: u16 = 0x0A;
    pub const FAIL: u16 = 0x0B;
    pub const LOOP: u16 = 0x0E;
    pub const WAIT: u16 = 0x0F;
    pub const OBJECT_ACTIVE_STATE: u16 = 0x11;
    pub const OBJECT_TRANSLATE_STATE: u16 = 0x12;
    pub const OBJECT_ROTATE_STATE: u16 = 0x13;
    pub const OBJECT_MOTION: u16 = 0x15;
    pub const OBJECT_MOTION_FROM_TO: u16 = 0x16;
    pub const OBJECT_OPACITY_FROM_TO: u16 = 0x19;
    pub const OBJECT_MOTION_SI_SCRIPT: u16 = 0x1A;
    pub const SOUND: u16 = 0x1E;
    pub const WHILE: u16 = 0x27;
    pub const END_WHILE: u16 = 0x28;
    pub const EXPRESSION: u16 = 0x2B;
    pub const BREAK: u16 = 0x2C;
    pub const CALL_ANIMATION: u16 = 0x2D;
    pub const STOP_ANIMATION: u16 = 0x2E;
    pub const PAUSE_ANIMATION: u16 = 0x2F;
    pub const RESUME_ANIMATION: u16 = 0x30;
    pub const INVALIDATE_ANIMATION: u16 = 0x31;
    pub const CALL_SEQUENCE: u16 = 0x32;
    pub const STOP_SEQUENCE: u16 = 0x33;
    pub const DEBUG: u16 = 0x34;
    /// `CValve::RegisterCommands`' three, registered in a row (the port's trace names 0x3D VALVE).
    pub const VALVE: u16 = 0x3D;
    pub const VBIT: u16 = 0x3E;
    pub const VWATCH: u16 = 0x3F;
    pub const UI_COMMAND: u16 = 0x101;
    pub const UI_APP_COMMAND: u16 = 0x102;
}

/// A valve (`CValve`): its name and 16-bit value, in `CValve::m_list`'s order.
#[derive(Clone, Debug, PartialEq)]
pub struct Valve {
    pub name: Vec<u8>,
    pub value: u16,
    pub ty: u8,
}

/// `CZAnimArg`: what an activation passes.
#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    /// TYPE_CHARP (8): a string.
    Str(Vec<u8>),
    /// A node (2 or TYPE_NODE).
    Node(u8, NodeId),
    Valve(usize),
    Int(u8, i32),
    Pnt(u8, [f32; 3]),
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
struct CallRef {
    name_index: u8,
    local: u8,
    stop_on_exit: bool,
    base: Option<usize>,
    exec: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct NodeRef {
    word: u32,
    node: Option<NodeId>,
}

impl NodeRef {
    fn parent(&self) -> usize {
        (self.word & 0xFF) as usize
    }
    fn name(&self) -> usize {
        (self.word >> 8 & 0x7FF) as usize
    }
    fn search(&self) -> u8 {
        (self.word >> 19 & 7) as u8
    }
    fn is_light(&self) -> bool {
        self.word >> 22 & 1 != 0
    }
    fn created_here(&self) -> bool {
        self.word >> 23 & 1 != 0
    }
    fn save_translation(&self) -> bool {
        self.word >> 26 & 1 != 0
    }
    fn save_rotation(&self) -> bool {
        self.word >> 27 & 1 != 0
    }
    fn save_active(&self) -> bool {
        self.word >> 28 & 1 != 0
    }
    fn save_parent(&self) -> bool {
        self.word >> 29 & 1 != 0
    }
    fn set_inactive(&self) -> bool {
        self.word >> 31 & 1 != 0
    }
    fn is_local_light(&self) -> bool {
        self.word >> 30 & 1 != 0
    }
}

/// A `CZAnim` at run time.
#[derive(Clone, Debug, PartialEq)]
pub struct Anim {
    pub set: usize,
    pub name_index: u8,
    root_node_index: u8,
    pub paused: bool,
    pub state: u8,
    activation: u8,
    auto_copy: bool,
    clone_anim: bool,
    create_root: bool,
    create_instance: bool,
    copy_instance: bool,
    auto_add: bool,
    max_copies: u8,
    /// `m_instance_node` and `m_added_to_world_internally`.
    pub instance: Option<NodeId>,
    added_to_world: bool,
    nest_error: bool,
    pub timer: f32,
    pub priority: f32,
    activation_off: u16,
    execution_off: u16,
    cleanup_off: u16,
    /// `m_nameindex_table`: indices into the set's names.
    names: Vec<u16>,
    node_refs: Vec<NodeRef>,
    pub seq: Vec<u8>,
    valve_refs: Vec<(i32, Option<usize>)>,
    calls: Vec<CallRef>,
    pub args: Option<Vec<Arg>>,
    sibling: Option<usize>,
    invalid: bool,
    in_cleanup: bool,
    /// (lane n37) `m_health->m_health_node_index` (CZAnim::Load: Anim_Health's first byte, the root's when the key is
    /// there but short); None: no `m_health`.
    health_node: Option<u8>,
    /// (lane n37) `m_animEx` made: OnWeaponHitInit put an extension on a node (Copy arms a copy only then).
    armed: bool,
}

/// (lane n37) A node's `CZAnimEx` (OnWeaponHitInit): a weapon hit on exactly this node reaches the anim.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponHitEx {
    pub anim: usize,
    pub node: NodeId,
    /// the node's name (`Host::node_name`), for the impact's walk, which names the node it met
    pub name: Option<Vec<u8>>,
}

/// A `CZAnimSet`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Set {
    pub name: Option<Vec<u8>>,
    pub names: Vec<Vec<u8>>,
    pub anims: Vec<usize>,
    pub started: bool,
    pub was_started: bool,
    pub available: bool,
    /// `m_si_script` (`CZAnimSet::LoadSIScript`): OBJECT_MOTION_SI_SCRIPT's scripts (lane pworld9).
    pub si_scripts: Vec<crate::zanim::SiScript>,
    /// (lane n39) `m_node_states` (`CZAnimSetSave`): what the set's first Start found on the nodes that save a state,
    /// put back by its Reset.
    pub node_saves: Vec<NodeSave>,
}

/// (lane n39) A `_zanim_node_save`: the node, and each state its reference saves (`save_active`, `save_translation`,
/// `save_rotation`: the matrix's three rows' x, y, z). `save_parent` is refused where it is met (no reparenting here).
#[derive(Clone, Debug, PartialEq)]
pub struct NodeSave {
    pub node: NodeId,
    pub active: Option<bool>,
    pub translation: Option<[f32; 3]>,
    pub rotation: Option<[[f32; 3]; 3]>,
}

#[derive(Clone, Debug, PartialEq)]
struct Task {
    name: Option<Vec<u8>>,
    priority: f32,
    anim: usize,
    remove: bool,
}

/// `CZAnimMain` (the menu's: one scheduler, `zUIScheduler`, for every set it loads).
#[derive(Clone, Debug, Default)]
pub struct Zanim {
    pub sets: Vec<Set>,
    pub anims: Vec<Anim>,
    pub valves: Vec<Valve>,
    tasks: Vec<Task>,
    task_at: usize,
    /// Inside the host's `before_task` (lane M13: the game's code acting mid-walk).
    in_walk: bool,
    /// (lane n14) The tasks `sched_tick` has visited, ever: CSched_Manager::Tick reads EE timer 0 twice a task
    /// (`m_startTime`, `m_stopTime`), each read a microsecond of the port's virtual clock (`net::census`).
    pub sched_visits: u64,
    cur_set: Option<usize>,
    pub cur_anim: Option<usize>,
    /// `m_CurSeq`: the current sequence's offset in the current anim's data.
    cur_seq: Option<usize>,
    anim_complete: bool,
    /// The CmdTick record, when on.
    pub trace: Option<Vec<String>>,
    /// The first thing refused.
    pub refused: Option<String>,
    /// (lane n37) the nodes OnWeaponHitInit extended (`node->m_nodeEx`), in the order made
    pub weapon_hit: Vec<WeaponHitEx>,
    /// The UI command being run's whole record (a parsed command's own fields: CompareValues').
    pub ui_rec: Vec<u8>,
    /// Lane M16: GetAvailable's passes over an anim not running whose particle source still goes
    /// (CZAnim::Running's second half deciding).
    pub busy_by_sources: usize,
    /// (lane n50) GetAvailable's answer as the game found it at the activation instant (the anim's chain members busy
    /// then), for an activation the walk runs later: `queue_busy`. Control N50_GA_WALK=1 (the walk's own answer)
    pub queued_busy: std::collections::BTreeMap<usize, Vec<usize>>,
    /// Lane pworld11: valves whose value is not known here (their index, why): a VALVE test reading one refuses.
    pub unknown_valves: Vec<(usize, String)>,
}

fn rd32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn rd16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
/// Lane M16: MZ_NC=rangenode -- RANGE_TEST's ends without their nodes' TransformToWorld (a negative
/// control; read at each test, which are few: the tests set it mid-process).
fn nc_range_node() -> bool {
    std::env::var("MZ_NC").is_ok_and(|v| v == "rangenode")
}

/// Lane pworld9: MZ_NC=sistill -- OBJECT_MOTION_SI_SCRIPT's frames played without the node moved (a negative
/// control: the film's camera then stands where the last command left it).
fn nc_si_still() -> bool {
    std::env::var("MZ_NC").is_ok_and(|v| v == "sistill")
}

fn rdf(b: &[u8], o: usize) -> f32 {
    f32::from_bits(rd32(b, o))
}
fn wr32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}
fn wrf(b: &mut [u8], o: usize, v: f32) {
    wr32(b, o, v.to_bits())
}

/// A point through a row-major matrix (the translation in the last row): `TransformToWorld`.
/// `ZAnim.m_CurAnimSet->m_gravity`: CZAnimMain::Open's -98, copied into each set (lane M14).
pub const SET_GRAVITY: f32 = -98.0;

/// `CPnt3D * s` (Scale: each lane).
fn vmul(v: [f32; 3], s: f32) -> [f32; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

/// `CPnt3D::Length`: sqrtf(x*x + y*y + z*z).
fn vlen(v: [f32; 3]) -> f32 {
    let d = v[0] * v[0] + v[1] * v[1];
    (d + v[2] * v[2]).sqrt()
}

/// `CPnt3D::Reflect(n)`: n * (-2 * Dot(v, n)), then v added.
fn reflect(v: [f32; 3], n: [f32; 3]) -> [f32; 3] {
    let d = {
        let a = v[0] * n[0] + v[1] * n[1];
        a + v[2] * n[2]
    };
    let r = vmul(n, -2.0 * d);
    [r[0] + v[0], r[1] + v[1], r[2] + v[2]]
}

fn vadd(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn vsub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// `CPnt3D::Normalize()`: by 1 / its length; a zero vector left as it is.
fn normalize(v: [f32; 3]) -> [f32; 3] {
    let len = vlen(v);
    if len == 0.0 {
        return v;
    }
    let inv = 1.0 / len;
    [v[0] * inv, v[1] * inv, v[2] * inv]
}

/// `zAnimHeadingToDir(dir, heading, pitch)`: the heading (degrees) a direction on the ground,
/// pitched by the second angle over 90 degrees and shortened by as much.
pub fn heading_to_dir(heading: f32, pitch: f32) -> [f32; 3] {
    let a = 0.017453292f32 * heading;
    let x = -a.sin();
    let z = -a.cos();
    let y = 0.011111111f32 * pitch;
    let s = if y >= 0.0 { 1.0 - y } else { 1.0 + y };
    [x * s, y, z * s]
}

/// `func_00269170(dir, node)`: a direction in the node's frame turned into the world's (the point
/// and the origin through BuildMTW, their difference), normalised.
fn dir_through(host: &dyn Host, n: NodeId, d: [f32; 3]) -> Option<[f32; 3]> {
    let m = host.world_matrix(n)?;
    let p = transform_point(&m, d);
    let o = transform_point(&m, [0.0; 3]);
    Some(normalize(vsub(p, o)))
}

/// `CQuat::MakeYXZRot(ry, rx, rz)` (x, y, z, w).
fn make_yxz_rot(ry: f32, rx: f32, rz: f32) -> [f32; 4] {
    let h = 0.5 * ry;
    let (sy, cy) = (h.sin(), h.cos());
    let h = 0.5 * rx;
    let (sx, cx) = (h.sin(), h.cos());
    let cysx = cy * sx;
    let cycx = cy * cx;
    let sycx = sy * cx;
    let sysx = sy * sx;
    let h = 0.5 * rz;
    let (sz, cz) = (h.sin(), h.cos());
    [cysx * cz + sycx * sz, sycx * cz - cysx * sz, -sysx * cz + cycx * sz, cycx * cz + sysx * sz]
}

/// `CQuat::Mul(b, out)` as libvu0 computes it (sim::body::Quat::mul's).
fn quat_mul(t: &[f32; 4], b: &[f32; 4]) -> [f32; 4] {
    let mut o = [t[1] * b[2] - b[1] * t[2], t[2] * b[0] - b[2] * t[0], t[0] * b[1] - b[0] * t[1], 0.0f32];
    for i in 0..4 {
        o[i] += t[i] * b[3];
    }
    let tmp: [f32; 4] = std::array::from_fn(|i| b[i] * t[3]);
    for i in 0..4 {
        o[i] += tmp[i];
    }
    let inner = {
        let x = t[0] * b[0];
        let y = t[1] * b[1];
        let z = t[2] * b[2];
        (x + y) + z
    };
    o[3] -= tmp[3] + inner;
    o
}

/// An SI script frame's length: its 16-byte header and 80 bytes for each track (flags 1, 2, 4).
fn frame_len(flags: u32) -> usize {
    16 + 80 * ((flags & 1) + (flags >> 1 & 1) + (flags >> 2 & 1)) as usize
}

/// The flags of the frame at `off`, `None` where the frame and its tracks are not all within the
/// script's data (the game would read past its buffer; the disc's tile -- `si_census`).
fn frame_flags(s: &crate::zanim::SiScript, off: usize) -> Option<u32> {
    let f = u32::from_le_bytes(s.data.get(off..off + 4)?.try_into().unwrap());
    (off + frame_len(f) <= s.data.len()).then_some(f)
}

/// `CQuat::Exp(axis)`: (axis * sinf(|axis|) / |axis|, cosf(|axis|)); the unit quaternion at 0.
fn quat_exp(v: [f32; 3]) -> [f32; 4] {
    let len2 = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
    if len2 == 0.0 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let len = len2.sqrt();
    let s = len.sin();
    let w = len.cos();
    let k = s / len;
    [v[0] * k, v[1] * k, v[2] * k, w]
}

/// `CQuat::Normalize()`: every word by 1 / sqrtf(w*w + the vector's inner product).
fn quat_normalize(q: [f32; 4]) -> [f32; 4] {
    let inner = {
        let x = q[0] * q[0];
        let y = q[1] * q[1];
        let z = q[2] * q[2];
        (x + y) + z
    };
    let s = 1.0 / (q[3] * q[3] + inner).sqrt();
    std::array::from_fn(|i| q[i] * s)
}

/// `CMatrix::SetRotate(euler)`: the 3x3 part from angles (x, y, z).
fn set_rotate(m: &mut [f32; 16], e: [f32; 3]) {
    let (sx, cx) = (e[0].sin(), e[0].cos());
    let (sy, cy) = (e[1].sin(), e[1].cos());
    let (sz, cz) = (e[2].sin(), e[2].cos());
    m[0] = cz * cy + sz * (sy * sx);
    m[1] = sz * cx;
    m[2] = -cz * sy + cy * sz * sx;
    m[4] = -(cy * sz) + cz * (sy * sx);
    m[5] = cz * cx;
    m[6] = sz * sy + sx * (cz * cy);
    m[8] = cx * sy;
    m[9] = -sx;
    m[10] = cx * cy;
}

/// OBJECT_MOTION's surfaces' list entry (`zanim_motion_surface`: the bit-field word -- has_fade,
/// has_bounce, the material, the sound, the sequence, from the low bit -- then a fade and an
/// elasticity).
#[derive(Clone, Debug)]
struct Surface {
    material: u32,
    sound: u8,
    seq: u8,
    fade: Option<f32>,
    bounce: Option<f32>,
}

/// Lane M15: `CWorld::GetIntersect`'s nearest hit for OBJECT_MOTION's walls: the point, the normal,
/// the polygon's material (`GetMaterial`) and whether that material is a liquid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WallHit {
    pub pos: [f32; 3],
    pub norm: [f32; 3],
    pub material: u32,
    pub liquid: bool,
}

/// `CZAnimMain::InvExp(x)`: the table Open fills (41 entries, x from 0 by 0.25:
/// 1 - (expf(x) - 1) / (expf(10) - 1)), indexed by (int)(40 x), clamped.
pub fn inv_exp(x: f32) -> f32 {
    let i = ((40.0f32 * x) as i32).clamp(0, 40);
    let mut v = 0.0f32;
    for _ in 0..i {
        v += 0.25;
    }
    1.0 - (v.exp() - 1.0) / (10.0f32.exp() - 1.0)
}

pub fn transform_point(m: &[f32; 16], p: [f32; 3]) -> [f32; 3] {
    let mut o = [0.0; 3];
    for (k, x) in o.iter_mut().enumerate() {
        *x = p[0] * m[k] + p[1] * m[4 + k] + p[2] * m[8 + k] + m[12 + k];
    }
    o
}

/// A direction through a matrix's 3x3 part (`TransformVectors`).
pub fn transform_vector(m: &[f32; 16], p: [f32; 3]) -> [f32; 3] {
    let mut o = [0.0; 3];
    for (k, x) in o.iter_mut().enumerate() {
        *x = p[0] * m[k] + p[1] * m[4 + k] + p[2] * m[8 + k];
    }
    o
}

fn running(state: u8) -> bool {
    matches!(state, 2..=4)
}

impl Zanim {
    /// `Open`: eight free sets.
    pub fn new() -> Zanim {
        let mut z = Zanim::default();
        for _ in 0..8 {
            z.sets.push(Set {
                name: Some(b"None".to_vec()),
                available: true,
                ..Set::default()
            });
        }
        z
    }

    fn refuse(&mut self, why: String) {
        if self.refused.is_none() {
            self.refused = Some(why);
        }
    }

    // ---- valves ------------------------------------------------------------------------------

    /// `CValve::GetByName` (strcmp).
    pub fn valve_by_name(&self, name: &[u8]) -> Option<usize> {
        self.valves.iter().position(|v| v.name == name)
    }

    /// `CValve::Create(name, type)`: made at 0 and listed when new; an existing one's type raised.
    pub fn valve_create(&mut self, name: &[u8], ty: u8) -> usize {
        if let Some(i) = self.valve_by_name(name) {
            let v = &mut self.valves[i];
            if ty == 1 && v.ty != 3 {
                v.ty = 1;
            }
            if ty == 3 {
                v.ty = 3;
            }
            return i;
        }
        self.valves.push(Valve {
            name: name.to_vec(),
            value: 0,
            ty,
        });
        self.valves.len() - 1
    }

    /// `SetValue` / `SetValveValue` (no callbacks are registered in the front end's valves here).
    pub fn set_valve(&mut self, v: usize, value: i32) {
        self.valves[v].value = value as u16;
    }

    // ---- sets and anims ----------------------------------------------------------------------

    /// `GetAnimSetIndex(name, create)`.
    pub fn set_index(&mut self, name: &[u8], create: bool) -> Option<usize> {
        if let Some(i) = self
            .sets
            .iter()
            .position(|s| s.name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(name)))
        {
            return Some(i);
        }
        if !create {
            return None;
        }
        let i = match self.sets.iter().position(|s| s.available) {
            Some(i) => i,
            None => {
                self.sets.push(Set {
                    name: Some(b"None".to_vec()),
                    available: true,
                    ..Set::default()
                });
                self.sets.len() - 1
            }
        };
        self.sets[i].available = false;
        self.sets[i].name = Some(name.to_vec());
        Some(i)
    }

    /// `LoadZAR(zar, set_name)`: the set of that name (ignoring case) loaded from the disc's.
    pub fn load_set(&mut self, data: &[SetData], name: &[u8]) {
        for d in data.iter().filter(|d| d.name.eq_ignore_ascii_case(name)) {
            let Some(si) = self.set_index(&d.name, true) else { continue };
            self.cur_set = Some(si);
            self.cur_anim = None;
            self.cur_seq = None;
            self.sets[si].names = d.names.clone();
            // CZAnimSet::Load: LoadSIScript grows the set's list (realloc'd onto what it had)
            self.sets[si].si_scripts.extend(d.si_scripts.iter().cloned());
            for a in &d.anims {
                let p = &a.params;
                let w = |o: usize| p.get(o..o + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()));
                let bits = w(4);
                let mut node_refs: Vec<NodeRef> =
                    a.node_refs.iter().map(|&word| NodeRef { word, node: None }).collect();
                if node_refs.is_empty() {
                    node_refs.clear();
                }
                let anim = Anim {
                    set: si,
                    name_index: p.first().copied().unwrap_or(0),
                    root_node_index: p.get(1).copied().unwrap_or(0),
                    paused: p.get(2).copied().unwrap_or(0) != 0,
                    state: 1,
                    activation: (bits & 7) as u8,
                    health_node: a.health.as_ref().map(|h| h.first().copied().unwrap_or(p.get(1).copied().unwrap_or(0))),
                    armed: false,
                    auto_copy: bits >> 7 & 1 != 0,
                    create_instance: bits >> 9 & 1 != 0,
                    copy_instance: bits >> 10 & 1 != 0,
                    auto_add: bits >> 8 & 1 != 0,
                    instance: None,
                    added_to_world: false,
                    clone_anim: bits >> 11 & 1 != 0,
                    create_root: bits >> 12 & 1 != 0,
                    max_copies: (bits >> 13 & 0x3F) as u8,
                    nest_error: bits >> 19 & 1 != 0,
                    timer: f32::from_bits(w(8)),
                    priority: f32::from_bits(w(12)),
                    activation_off: (w(16) >> 16) as u16,
                    execution_off: w(20) as u16,
                    cleanup_off: (w(20) >> 16) as u16,
                    names: a.name_index.clone(),
                    node_refs,
                    seq: a.seq_data.clone(),
                    valve_refs: vec![],
                    calls: vec![],
                    args: None,
                    sibling: None,
                    invalid: false,
                    in_cleanup: false,
                };
                self.anims.push(anim);
                let id = self.anims.len() - 1;
                self.sets[si].anims.push(id);
                // CZAnim::Load: State(1) (nothing runs yet)
            }
        }
    }

    /// `CZAnimSet::Stop` then `Unload`: every anim stopped, the set free again.
    pub fn unload_set(&mut self, host: &mut dyn Host, name: &[u8]) {
        let Some(si) = self.set_index(name, false) else { return };
        let list = self.sets[si].anims.clone();
        for a in list {
            let mut x = Some(a);
            while let Some(i) = x {
                self.stop_anim(host, i, false);
                x = self.anims[i].sibling;
            }
        }
        self.sets[si] = Set {
            name: None,
            available: true,
            ..Set::default()
        };
        if self.cur_set == Some(si) {
            // m_CurAnimSet keeps pointing at the slot (the game's pointer)
        }
    }

    /// `CZAnimNameIndexTable::GetName`.
    pub fn name(&self, a: usize, i: usize) -> Option<&[u8]> {
        let an = &self.anims[a];
        let k = *an.names.get(i)? as usize;
        self.sets[an.set].names.get(k).map(Vec::as_slice)
    }

    pub fn anim_name(&self, a: usize) -> Option<&[u8]> {
        self.name(a, self.anims[a].name_index as usize)
    }

    /// `CZAnimSet::Anim(name)` (ignoring case).
    fn anim_in_set(&self, s: usize, name: &[u8]) -> Option<usize> {
        self.sets
            .get(s)?
            .anims
            .iter()
            .copied()
            .find(|&a| self.anim_name(a).is_some_and(|n| n.eq_ignore_ascii_case(name)))
    }

    /// `CZAnimMain::GetAnim(name, 0)`: `set::anim`, else the current set first, then the rest.
    pub fn get_anim(&mut self, name: &[u8]) -> Option<usize> {
        let (set, an) = match name.windows(2).position(|w| w == b"::") {
            Some(p) => (self.set_index(&name[..p], true).unwrap_or(0), &name[p + 2..]),
            None => (self.cur_set.unwrap_or(0), name),
        };
        if let Some(a) = self.anim_in_set(set, an) {
            return Some(a);
        }
        (0..self.sets.len()).filter(|&i| i != set).find_map(|i| self.anim_in_set(i, an))
    }

    /// `CZAnimSet::Start`: every anim started (clones are refused).
    pub fn start_set(&mut self, host: &mut dyn Host, si: usize) {
        if self.sets[si].available || self.sets[si].started {
            return;
        }
        self.sets[si].started = true;
        self.cur_set = Some(si);
        self.cur_anim = None;
        self.cur_seq = None;
        let list = self.sets[si].anims.clone();
        for &a in &list {
            let mut x = Some(a);
            while let Some(i) = x {
                self.anims[i].invalid = self.anims[i].nest_error;
                x = self.anims[i].sibling;
            }
        }
        for &a in &list {
            if self.anims[a].clone_anim {
                if self.sets[si].was_started {
                    // (lane n39) RestartClones: the anim and its chain started again, unless it activates on a hit
                    if self.anims[a].activation != 3 {
                        let mut x = Some(a);
                        while let Some(i) = x {
                            self.start(host, i);
                            x = self.anims[i].sibling;
                        }
                    }
                } else {
                    self.make_clones(host, a);
                }
                continue;
            }
            let mut x = Some(a);
            while let Some(i) = x {
                self.start(host, i);
                x = self.anims[i].sibling;
            }
        }
        self.sets[si].was_started = true;
    }

    /// (lane n39) `CZAnim::SaveNodeStates(false)`: each reference with a node that saves a state handed to its set
    /// (`CZAnimSet::SaveNodeStates`: `set_inactive` makes the node inactive first).
    fn save_node_states(&mut self, host: &mut dyn Host, a: usize) {
        let si = self.anims[a].set;
        for i in 0..self.anims[a].node_refs.len() {
            let r = self.anims[a].node_refs[i];
            if !(r.save_active() || r.save_parent() || r.save_rotation() || r.save_translation()) {
                continue;
            }
            let Some(n) = r.node else { continue };
            if r.set_inactive() {
                host.set_active(n, false);
            }
            if r.save_parent() {
                self.refuse("SaveNodeStates' parent (no reparenting modelled)".into());
            }
            let rotation = if r.save_rotation() {
                match host.matrix(n) {
                    Some(m) => Some([[m[0], m[1], m[2]], [m[4], m[5], m[6]], [m[8], m[9], m[10]]]),
                    None => {
                        self.refuse("SaveNodeStates' rotation (the host keeps no matrix)".into());
                        None
                    }
                }
            } else {
                None
            };
            let save = NodeSave {
                node: n,
                active: r.save_active().then(|| host.active(n)),
                translation: r.save_translation().then(|| host.position(n)),
                rotation,
            };
            self.sets[si].node_saves.push(save);
        }
    }

    /// (lane n39) `CZAnimSet::Stop`: every anim and every anim it chains to stopped (func_002707C0(anim, false)), its
    /// lights put out (none modelled) and its particle sources deleted; the set not started.
    pub fn stop_set(&mut self, host: &mut dyn Host, si: usize) {
        let list = self.sets[si].anims.clone();
        for a in list {
            let mut x = Some(a);
            while let Some(i) = x {
                self.stop_anim(host, i, false);
                host.delete_particles(self, i);
                x = self.anims[i].sibling;
            }
        }
        self.sets[si].started = false;
    }

    /// (lane n39) `CZAnimSet::Reset`: the saved node states put back (`CZAnimSetSave::Reset`: the activity -- fully
    /// opaque when active --, the translation, the rotation's rows around the node's place), the extensions reset
    /// (their health is not kept here: nothing), every anim reset ([`Zanim::reset_anim`]).
    pub fn reset_set(&mut self, host: &mut dyn Host, si: usize) {
        for k in 0..self.sets[si].node_saves.len() {
            let sv = self.sets[si].node_saves[k].clone();
            if let Some(on) = sv.active {
                host.set_active(sv.node, on);
                if on {
                    host.set_opacity(sv.node, 1.0);
                }
            }
            if let Some(p) = sv.translation {
                host.set_position(sv.node, p);
            }
            if let Some(rows) = sv.rotation
                && let Some(mut m) = host.matrix(sv.node)
            {
                for (r, row) in rows.iter().enumerate() {
                    m[4 * r..4 * r + 3].copy_from_slice(row);
                }
                host.set_matrix(sv.node, m);
            }
        }
        let list = self.sets[si].anims.clone();
        for a in list {
            self.reset_anim(host, a);
        }
    }

    /// (lane n39) `CZAnim::Reset`: with health (full again: health is not kept here) the chain's anim reset first;
    /// the extension's from it (not kept); State(1).
    fn reset_anim(&mut self, host: &mut dyn Host, a: usize) {
        if self.anims[a].health_node.is_some()
            && let Some(s) = self.anims[a].sibling
        {
            self.reset_anim(host, s);
        }
        self.set_state(host, a, 1);
    }

    /// `MakeClones`: the anim made the root of every node in the world named like its root -- the
    /// root itself this anim's, each other a copy's chained after the last -- each started.
    fn make_clones(&mut self, host: &mut dyn Host, a: usize) {
        self.refresh(host, a);
        let Some(root) = self.root_node(host, a, false) else { return };
        let Some(name) = host.node_name(root) else { return };
        let mut last = a;
        while let Some(s) = self.anims[last].sibling {
            last = s;
        }
        for n in host.nodes_named(&name) {
            if n == root {
                self.set_root(host, a, n);
                self.start(host, a);
            } else {
                if self.anims[a].activation != 3 {
                    let c = self.copy(host, last);
                    self.anims[last].sibling = Some(c);
                    last = c;
                } else {
                    self.anims[a].auto_copy = true;
                }
                self.set_root(host, last, n);
                self.start(host, last);
            }
        }
    }

    /// `func_00270460`: a node made the anim's root, the references looked up again.
    fn set_root(&mut self, host: &mut dyn Host, a: usize, n: NodeId) {
        let r = self.anims[a].root_node_index as usize;
        if r == 0 {
            return;
        }
        let clone = self.anims[a].clone_anim;
        for i in 0..self.anims[a].node_refs.len() {
            if i == r && clone {
                continue;
            }
            if !self.anims[a].node_refs[i].created_here() {
                self.anims[a].node_refs[i].node = None;
            }
        }
        if self.anims[a].instance.take().is_some() {
            self.refuse("func_00270460 deleting an instance".into());
        }
        self.anims[a].node_refs[r].node = Some(n);
        self.get_nodes(host, a);
    }

    /// `CZAnim::Start`.
    fn start(&mut self, host: &mut dyn Host, a: usize) {
        self.refresh(host, a);
        // (lane n39) SaveNodeStates(false) the first time the anim's set starts
        if !self.sets[self.anims[a].set].was_started {
            self.save_node_states(host, a);
        }
        let st = self.anims[a].state;
        if (st == 1 || st == 5) && self.anims[a].activation == 1 {
            self.activate(host, a, None);
        } else if (st == 1 || st == 5) && self.anims[a].activation == 3 {
            self.on_weapon_hit_init(host, a);
        }
    }

    /// (lane n37) `CZAnim::OnWeaponHitInit`: an extension on the health's node (else the root) unless that node has one
    /// already -- a weapon hit on exactly that node then reaches the anim (`CZAnimEx::OnWeaponHit`, the caller's to
    /// refuse: not modelled). Its health, armour and shield are not kept (nothing reads them before a hit).
    fn on_weapon_hit_init(&mut self, host: &mut dyn Host, a: usize) {
        let mut node = None;
        if let Some(i) = self.anims[a].health_node {
            node = self.get_node(host, a, i as usize, false);
        }
        if node.is_none() {
            node = self.root_node(host, a, false);
        }
        let Some(n) = node else { return };
        if self.weapon_hit.iter().any(|x| x.node == n) {
            return;
        }
        let name = host.node_name(n);
        self.weapon_hit.push(WeaponHitEx { anim: a, node: n, name });
        self.anims[a].armed = true;
    }

    /// (lane n37) The extension a weapon hit on the node named `name` would reach (exact node in the game; by name here:
    /// the impact names its node), if any.
    pub fn weapon_hit_on(&self, name: &[u8]) -> Option<&WeaponHitEx> {
        self.weapon_hit.iter().find(|x| x.name.as_deref() == Some(name))
    }

    /// `CZAnim::Refresh(false)` from the game's code (lane pworld8: CZHudMissionCams::PlayCamera's).
    pub fn refresh_anim(&mut self, host: &mut dyn Host, a: usize) {
        self.refresh(host, a);
    }

    /// `CZAnim::Refresh(false)`: the nodes looked up again, the valves forgotten.
    fn refresh(&mut self, host: &mut dyn Host, a: usize) {
        for r in &mut self.anims[a].node_refs {
            if !r.created_here() {
                r.node = None;
            }
        }
        self.get_nodes(host, a);
        for v in &mut self.anims[a].valve_refs {
            v.1 = None;
        }
    }

    /// `GetNodes`: a root made first when the anim makes its own (`<anim>::created_root`, its name
    /// added to the anim's names), then `CreateInstanceNode`.
    fn get_nodes(&mut self, host: &mut dyn Host, a: usize) {
        if self.anims[a].create_root {
            if self.anims[a].root_node_index == 0 {
                self.anims[a].node_refs.push(NodeRef { word: 0, node: None });
                self.anims[a].root_node_index = (self.anims[a].node_refs.len() - 1) as u8;
            }
            let r = self.anims[a].root_node_index as usize;
            while r >= self.anims[a].node_refs.len() {
                self.anims[a].node_refs.push(NodeRef { word: 0, node: None });
            }
            if self.anims[a].node_refs[r].node.is_none() {
                let mut name = self.anim_name(a).map(<[u8]>::to_vec).unwrap_or_default();
                name.extend_from_slice(b"::created_root");
                let n = host.new_node(&name);
                if n.is_none() {
                    self.refuse("an anim creating its root (the host makes no node)".into());
                    return;
                }
                // m_nameindex_table.AddName: the set's names grow, the anim's table points at it
                let si = self.anims[a].set;
                self.sets[si].names.push(name);
                let k = (self.sets[si].names.len() - 1) as u16;
                self.anims[a].names.push(k);
                let ni = (self.anims[a].names.len() - 1) as u32;
                let rf = &mut self.anims[a].node_refs[r];
                rf.node = n;
                rf.word = rf.word & !(0x7FF << 8) | (ni & 0x7FF) << 8 | 1 << 23;
            }
        }
        let root = self.anims[a].root_node_index as usize;
        if root != 0 {
            self.get_node(host, a, root, true);
        }
        for i in 0..self.anims[a].node_refs.len() {
            if self.anims[a].node_refs[i].node.is_none() {
                self.get_node(host, a, i, true);
            }
        }
        self.create_instance_node(host, a);
    }

    /// `GetRootNode(create)`: the instance, else the root reference's node.
    pub fn root_node(&mut self, host: &mut dyn Host, a: usize, create: bool) -> Option<NodeId> {
        if self.anims[a].instance.is_some() {
            return self.anims[a].instance;
        }
        let r = self.anims[a].root_node_index as usize;
        if r == 0 {
            return None;
        }
        if create && self.anims[a].node_refs.get(r).is_none_or(|x| x.node.is_none()) {
            self.get_node(host, a, r, true);
        }
        self.anims[a].node_refs.get(r).and_then(|x| x.node)
    }

    /// `CreateInstanceNode`: the root model's instance (a copy, or a cross reference) made the root
    /// reference's node, the other references looked up again under it; the anim then adds itself
    /// to the world.
    fn create_instance_node(&mut self, host: &mut dyn Host, a: usize) {
        if !self.anims[a].create_instance || self.anims[a].instance.is_some() {
            return;
        }
        let Some(model) = self.root_node(host, a, true) else { return };
        let Some(inst) = host.create_instance(model, self.anims[a].copy_instance) else { return };
        self.anims[a].instance = Some(inst);
        let r = self.anims[a].root_node_index as usize;
        if r != 0 {
            self.anims[a].node_refs[r].node = Some(inst);
            self.anims[a].node_refs[r].word |= 1 << 23;
        }
        let clone = self.anims[a].clone_anim;
        for i in 0..self.anims[a].node_refs.len() {
            if i == r && clone {
                continue;
            }
            if !self.anims[a].node_refs[i].created_here() {
                self.anims[a].node_refs[i].node = None;
            }
        }
        // GetNodes again (the instance is made: CreateInstanceNode returns at once)
        if r != 0 {
            self.get_node(host, a, r, true);
        }
        for i in 0..self.anims[a].node_refs.len() {
            if self.anims[a].node_refs[i].node.is_none() {
                self.get_node(host, a, i, true);
            }
        }
        self.anims[a].auto_add = true;
    }

    /// `CZAnim::GetNode(index, lookup)`.
    pub fn get_node(&mut self, host: &mut dyn Host, a: usize, index: usize, lookup: bool) -> Option<NodeId> {
        if index == 0 {
            return None;
        }
        if index == 250 {
            // CZAnimArgList::GetNode(250): the first TYPE_NODE (3) argument (lane M13: a muzzle's
            // fire node, a ripple's water node -- and a called anim's copies of them)
            return self.anims[a].args.as_ref().and_then(|l| {
                l.iter().find_map(|x| match x {
                    Arg::Node(3, n) => Some(*n),
                    _ => None,
                })
            });
        }
        if index == 249 {
            if self.anims[a].instance.is_some() {
                return self.anims[a].instance;
            }
            let r = self.anims[a].root_node_index as usize;
            return if r == 0 { None } else { self.anims[a].node_refs.get(r).and_then(|x| x.node) };
        }
        while index >= self.anims[a].node_refs.len() {
            self.anims[a].node_refs.push(NodeRef { word: 0, node: None });
        }
        let r = self.anims[a].node_refs[index];
        let mut node = r.node;
        if lookup && node.is_none() && (!r.is_light() || r.is_local_light()) {
            let root = self.anims[a].root_node_index as usize;
            let name = self.name(a, r.name()).map(<[u8]>::to_vec);
            if r.parent() != 0 {
                if let (Some(p), Some(n)) = (self.get_node(host, a, r.parent(), lookup), &name) {
                    node = host.find_child(p, n);
                }
            } else {
                if index != root {
                    if let (Some(p), Some(n)) = (self.get_node(host, a, root, lookup), &name) {
                        node = host.find_child(p, n);
                    }
                }
                if node.is_none() && !(r.search() == 1 && index != root && root != 0) {
                    if self.anims[a].create_instance && index == root {
                        node = name.as_deref().and_then(|n| host.world_model(n));
                    } else if let Some(n) = &name {
                        node = host.database_node(n, r.search());
                    }
                }
            }
            self.anims[a].node_refs[index].node = node;
        }
        node
    }

    /// `CZAnim::GetValve(name_index)`.
    fn get_valve(&mut self, a: usize, name_index: i32) -> Option<usize> {
        let k = match self.anims[a].valve_refs.iter().position(|v| v.0 == name_index) {
            Some(k) => k,
            None => {
                self.anims[a].valve_refs.push((name_index, None));
                self.anims[a].valve_refs.len() - 1
            }
        };
        if self.anims[a].valve_refs[k].1.is_none() {
            let name = self.name(a, name_index as usize).map(<[u8]>::to_vec);
            // CValve::Create(GetName(..), 2): a null name is no valve found, one made unnamed
            let v = match name {
                Some(n) => self.valve_create(&n, 2),
                None => {
                    self.valves.push(Valve { name: vec![], value: 0, ty: 2 });
                    self.valves.len() - 1
                }
            };
            self.anims[a].valve_refs[k].1 = Some(v);
        }
        self.anims[a].valve_refs[k].1
    }

    /// The args' valve `i` (`CZAnimArgList::GetValve`: the i-th valve argument).
    fn arg_valve(&self, a: usize, i: i32) -> Option<usize> {
        self.anims[a]
            .args
            .as_ref()?
            .iter()
            .filter_map(|x| match x {
                Arg::Valve(v) => Some(*v),
                _ => None,
            })
            .nth(i as usize)
    }

    /// `CZAnimArgList::GetCharP(0)`: the first string argument.
    pub fn arg_str(&self, a: usize) -> Option<&[u8]> {
        self.anims[a].args.as_ref()?.iter().find_map(|x| match x {
            Arg::Str(s) => Some(s.as_slice()),
            _ => None,
        })
    }

    /// (lane n50) The chain members of `a` busy now (`CZAnim::Running`: the state, or a source `live` says still goes):
    /// GetAvailable's view at the activation instant, kept for the walk that runs the activation (`queued_busy`).
    pub fn queue_busy(&mut self, a: usize, live: &dyn Fn(usize) -> bool) {
        let mut v = vec![];
        let mut y = Some(a);
        while let Some(x) = y {
            if running(self.anims[x].state) || live(x) {
                v.push(x);
            }
            y = self.anims[x].sibling;
        }
        self.queued_busy.insert(a, v);
    }

    /// `GetAvailable`: the anim or a sibling not running (copies refused).
    fn available(&mut self, host: &mut dyn Host, a: usize) -> Option<usize> {
        if self.anims[a].invalid {
            return None;
        }
        // CZAnim::Running: the state, or a particle source still going (lane M13)
        let pre = self.queued_busy.remove(&a);
        let busy = |z: &Self, h: &dyn Host, x: usize| match &pre {
            Some(b) => b.contains(&x),
            None => running(z.anims[x].state) || h.sources_live(x),
        };
        {
            let mut y = Some(a);
            while let Some(x) = y {
                if !running(self.anims[x].state) && host.sources_live(x) {
                    self.busy_by_sources += 1;
                }
                y = self.anims[x].sibling;
            }
        }
        let mut x = a;
        while busy(self, host, x) {
            match self.anims[x].sibling {
                Some(s) => x = s,
                None => break,
            }
        }
        if busy(self, host, x) {
            if self.anims[x].auto_copy {
                let mut count = 1;
                let mut y = a;
                while let Some(s) = self.anims[y].sibling {
                    y = s;
                    count += 1;
                }
                let max = self.anims[a].max_copies as usize;
                if max != 0 && count >= max {
                    return None;
                }
                let c = self.copy(host, x);
                self.anims[x].sibling = Some(c);
                return Some(c);
            }
            return None;
        }
        Some(x)
    }

    /// `CZAnim::Copy`: the anim's parameters, names, node references (those it made let go) and
    /// sequence data as they stand, State(1), its instance made.
    fn copy(&mut self, host: &mut dyn Host, x: usize) -> usize {
        let mut c = self.anims[x].clone();
        c.instance = None;
        c.added_to_world = false;
        c.sibling = None;
        c.args = None;
        c.calls = self.anims[x].calls.iter().map(|r| CallRef { exec: None, ..*r }).collect();
        for r in &mut c.node_refs {
            if r.created_here() {
                r.word &= !(1 << 23);
                r.node = None;
            }
        }
        self.anims.push(c);
        let id = self.anims.len() - 1;
        let si = self.anims[id].set;
        let _ = si;
        self.anims[id].armed = false;
        self.set_state(host, id, 1);
        self.create_instance_node(host, id);
        // the health copied (made full: not kept here), then OnWeaponHitInit when the source made an extension
        if self.anims[x].armed {
            self.on_weapon_hit_init(host, id);
        }
        id
    }

    /// `CZAnim::Activate` / `ActivateArg(.., 8, text, 0)`: an available copy started.
    pub fn activate(&mut self, host: &mut dyn Host, a: usize, args: Option<Vec<Arg>>) -> Option<usize> {
        if !self.sets[self.anims[a].set].started {
            return None;
        }
        let x = self.available(host, a)?;
        if let Some(args) = args {
            // (lane n50) ActivateArgV: a node of type 2 is also handed to func_00270460 -- made the anim's root, its
            // references looked up again (a body callback's anim on the SEAL's node: vomit_blood's `head` under it).
            // Control N72_NO_ARG_ROOT=1
            let roots: Vec<NodeId> = args.iter().filter_map(|x| match x {
                Arg::Node(2, n) => Some(*n),
                _ => None,
            }).collect();
            self.anims[x].args = Some(args);
            if std::env::var_os("N72_NO_ARG_ROOT").is_none() {
                for n in roots {
                    self.set_root(host, x, n);
                }
            }
        }
        self.set_state(host, x, 2);
        if self.execute_special(host, x, self.anims[x].activation_off as usize) {
            let name = self.anim_name(x).map(<[u8]>::to_vec);
            self.add_task(name, self.anims[x].priority, x);
            if self.anims[x].auto_add && !self.anims[x].added_to_world {
                if let Some(root) = self.root_node(host, x, false) {
                    if host.add_to_world(root) {
                        self.anims[x].added_to_world = true;
                    }
                }
            }
            Some(x)
        } else {
            self.set_state(host, x, 5);
            None
        }
    }

    /// `CSched_Manager::AddTask`: before the first of a higher priority.
    fn add_task(&mut self, name: Option<Vec<u8>>, priority: f32, anim: usize) {
        let t = Task {
            name,
            priority,
            anim,
            remove: false,
        };
        match self.tasks.iter().position(|o| priority < o.priority) {
            Some(i) => {
                self.tasks.insert(i, t);
                // a task put before the walk's place (the current task's too: lane M13, the game's
                // code activating an anim mid-walk) is not reached in this walk
                if i <= self.task_at && self.in_walk {
                    self.task_at += 1;
                } else if i < self.task_at {
                    self.task_at += 1;
                }
            }
            None => self.tasks.push(t),
        }
    }

    /// `CSched_Manager::Tick` (zUIScheduler.Tick): each task's anim ticked, the done ones dropped;
    /// tasks added during the walk are reached in it, as the list's are.
    pub fn sched_tick(&mut self, host: &mut dyn Host, dt: f32) {
        self.task_at = 0;
        while self.task_at < self.tasks.len() {
            self.sched_visits += 1;
            let t = self.tasks[self.task_at].clone();
            if !t.remove {
                // lane M13: the host may act for the game's code here (an activation, a stop): the
                // walk's place kept on this task (add_task), its removal re-read
                self.in_walk = true;
                host.before_task(self, t.anim);
                self.in_walk = false;
            }
            let remove = self.tasks[self.task_at].remove;
            let done = remove || self.tick(host, t.anim, dt);
            if done {
                self.tasks.remove(self.task_at);
            } else {
                self.task_at += 1;
            }
        }
    }

    /// (lane n37) Whether a task of priority `lo` or more is on the list.
    pub fn tasks_from(&self, lo: f32) -> bool {
        self.tasks.iter().any(|t| t.priority >= lo)
    }

    /// (lane n37) One band of `CSched_Manager::Tick`: only the tasks of priority `lo <= p < hi`, in the list's order.
    /// The game's scheduler is one list holding the anims and the engine's own tasks (st_core.cpp: entity_pre_tick
    /// 1.0, weapon_pre_tick 3.0, entity_tick 4.6, entity_post_tick 6.0, weapon_post_tick 8.0, sound_post_tick 11.0,
    /// appCamera_tick 12.0): a host that runs those between two bands (the walk's below 4.6, the rest after the
    /// camera) walks the list as the game does. A task added during a band lands where `add_task` puts it: one of a
    /// later band is reached by that band, one of an earlier band not before the next tick.
    pub fn sched_tick_window(&mut self, host: &mut dyn Host, dt: f32, lo: f32, hi: f32) {
        self.task_at = 0;
        while self.task_at < self.tasks.len() {
            let pr = self.tasks[self.task_at].priority;
            if pr < lo || pr >= hi {
                self.task_at += 1;
                continue;
            }
            self.sched_visits += 1;
            let t = self.tasks[self.task_at].clone();
            if !t.remove {
                self.in_walk = true;
                host.before_task(self, t.anim);
                self.in_walk = false;
            }
            let remove = self.tasks[self.task_at].remove;
            let done = remove || self.tick(host, t.anim, dt);
            if done {
                self.tasks.remove(self.task_at);
            } else {
                self.task_at += 1;
            }
        }
    }

    /// (lane n14) `CSched_Manager::ClearFreeList(true)` (CGameMenu::Clear's last step): the tasks flagged for removal
    /// erased unvisited -- each visit is two EE timer reads, so a switch's stopped scripts move the virtual clock only
    /// if they are still on the list at the next tick (the port's: 2,900 of 2,903 lobby updates agreed without it, the
    /// three switches' 3 and 4 stopped tasks the difference).
    pub fn drop_removed(&mut self) {
        let before = self.tasks[..self.task_at.min(self.tasks.len())].iter().filter(|t| t.remove).count();
        self.tasks.retain(|t| !t.remove);
        self.task_at -= before;
    }

    /// `CZAnim::State(state)`.
    fn set_state(&mut self, host: &mut dyn Host, a: usize, state: u8) {
        let mut cleanup = false;
        if state == 5 && running(self.anims[a].state) {
            cleanup = true;
        }
        if state == 5 || state == 1 {
            // the particle sources shut off (the host's); sounds, lights: none modelled; the
            // called anims stopped
            host.stop_particles(self, a);
            self.stop_anims(host, a);
            // a root it added taken out of the world (lane M13)
            if self.anims[a].added_to_world {
                if let Some(root) = self.root_node(host, a, false) {
                    host.remove_from_world(root);
                    self.anims[a].added_to_world = false;
                }
            }
        }
        if matches!(state, 1 | 2 | 5) {
            self.anims[a].paused = false;
            if state == 2 {
                self.anims[a].in_cleanup = false;
            }
        }
        if cleanup && !self.anims[a].in_cleanup {
            self.anims[a].in_cleanup = true;
            self.execute_special(host, a, self.anims[a].cleanup_off as usize);
            self.anims[a].in_cleanup = false;
        }
        self.anims[a].state = state;
    }

    /// `StopAnims`: the calls made to stop on exit stopped.
    fn stop_anims(&mut self, host: &mut dyn Host, a: usize) {
        for i in 0..self.anims[a].calls.len() {
            let r = self.anims[a].calls[i];
            if let Some(e) = r.exec {
                if r.stop_on_exit {
                    if running(self.anims[e].state) {
                        self.stop_anim(host, e, false);
                    }
                    self.anims[a].calls[i].stop_on_exit = false;
                }
                self.anims[a].calls[i].exec = None;
            }
        }
    }

    /// `func_002707C0` (stop): off the scheduler, State(5).
    fn stop_anim(&mut self, host: &mut dyn Host, a: usize, _now: bool) {
        if !running(self.anims[a].state) {
            return;
        }
        if let Some(t) = self.tasks.iter_mut().find(|t| t.anim == a) {
            t.remove = true;
        }
        let (ca, cs) = (self.cur_anim, self.cur_seq);
        self.cur_anim = Some(a);
        self.cur_seq = None;
        self.set_state(host, a, 5);
        self.cur_anim = ca;
        self.cur_seq = cs;
    }

    /// `ExecuteSpecialSequence(offset)`: the sequence at that offset run whole at dT 1.
    fn execute_special(&mut self, host: &mut dyn Host, a: usize, off: usize) -> bool {
        if off == 0 {
            return true;
        }
        let (ca, cs) = (self.cur_anim, self.cur_seq);
        self.cur_seq = Some(off);
        self.cur_anim = Some(a);
        self.seq_set_state(2);
        self.seq_tick(host, 1.0);
        let done = !running(self.seq_state());
        self.seq_set_state(1);
        self.cur_anim = ca;
        self.cur_seq = cs;
        done
    }

    /// `CZAnim::Tick(dT)`.
    fn tick(&mut self, host: &mut dyn Host, a: usize, dt: f32) -> bool {
        if self.anims[a].paused {
            return false;
        }
        let (ca, cs) = (self.cur_anim, self.cur_seq);
        self.anim_complete = true;
        self.cur_anim = Some(a);
        self.cur_seq = None;
        if self.execute_special(host, a, self.anims[a].execution_off as usize) {
            if self.anims[a].state == 2 {
                self.activate_begin(host, a);
            }
            let mut s = 0;
            while s + 0x1C <= self.anims[a].seq.len() && self.anims[a].state != 5 && !self.anims[a].paused {
                self.cur_seq = Some(s);
                self.seq_tick(host, dt);
                if running(self.seq_state()) {
                    self.anim_complete = false;
                }
                s += rd32(&self.anims[a].seq, s + 0xC) as usize;
            }
            self.anims[a].timer += dt;
            if self.anim_complete && !self.anims[a].paused {
                self.set_state(host, a, 5);
            }
        } else {
            self.anim_complete = false;
        }
        self.cur_anim = ca;
        self.cur_seq = cs;
        self.anim_complete
    }

    /// `ActivateBegin`.
    fn activate_begin(&mut self, host: &mut dyn Host, a: usize) {
        self.cur_anim = Some(a);
        self.set_state(host, a, 2);
        self.anims[a].timer = 0.0;
        let mut s = 0;
        while s + 0x1C <= self.anims[a].seq.len() {
            self.cur_seq = Some(s);
            if self.seq_state() != 0 {
                let act = (rd32(&self.anims[a].seq, s + 4) >> 1 & 0x7F) as u8;
                self.seq_set_state(if act == 1 { 2 } else { 1 });
            }
            s += rd32(&self.anims[a].seq, s + 0xC) as usize;
        }
        self.cur_seq = None;
        self.set_state(host, a, 4);
    }

    // ---- the current sequence's fields --------------------------------------------------------

    fn seq(&self) -> (&[u8], usize) {
        (&self.anims[self.cur_anim.unwrap()].seq, self.cur_seq.unwrap())
    }
    fn seq_mut(&mut self) -> (&mut Vec<u8>, usize) {
        let s = self.cur_seq.unwrap();
        (&mut self.anims[self.cur_anim.unwrap()].seq, s)
    }
    fn seq_word(&self) -> u32 {
        let (b, s) = self.seq();
        rd32(b, s + 4)
    }
    fn set_seq_word(&mut self, f: impl FnOnce(u32) -> u32) {
        let (b, s) = self.seq_mut();
        let w = f(rd32(b, s + 4));
        wr32(b, s + 4, w);
    }
    fn seq_state(&self) -> u8 {
        (self.seq_word() >> 8) as u8
    }
    fn set_seq_state_raw(&mut self, st: u8) {
        self.set_seq_word(|w| w & !0xFF00 | (st as u32) << 8);
    }
    fn seq_paused(&self) -> bool {
        self.seq_word() & 1 != 0
    }
    fn set_seq_paused(&mut self, p: bool) {
        self.set_seq_word(|w| w & !1 | p as u32);
    }
    fn cmd_state(&self) -> u8 {
        (self.seq_word() >> 16) as u8
    }
    fn set_cmd_state(&mut self, st: u8) {
        self.set_seq_word(|w| w & !0xFF0000 | (st as u32) << 16);
    }
    fn nest(&self) -> u8 {
        (self.seq_word() >> 24) as u8
    }
    fn set_nest(&mut self, n: u8) {
        self.set_seq_word(|w| w & 0xFFFFFF | (n as u32) << 24);
    }
    fn seq_f(&self, o: usize) -> f32 {
        let (b, s) = self.seq();
        rdf(b, s + o)
    }
    fn set_seq_f(&mut self, o: usize, v: f32) {
        let (b, s) = self.seq_mut();
        wrf(b, s + o, v);
    }
    fn seq_size(&self) -> usize {
        let (b, s) = self.seq();
        rd32(b, s + 0xC) as usize
    }
    /// `cmd_pc`, an offset into the anim's data (the game's a pointer).
    fn pc(&self) -> usize {
        let (b, s) = self.seq();
        rd32(b, s + 8) as usize
    }
    fn set_pc(&mut self, pc: usize) {
        let (b, s) = self.seq_mut();
        wr32(b, s + 8, pc as u32);
    }
    fn hdr(&self) -> u32 {
        let (b, _) = self.seq();
        let pc = self.pc();
        if pc + 4 > b.len() {
            return 0;
        }
        rd32(b, pc)
    }
    fn hdr_type(&self) -> u16 {
        self.hdr() as u16
    }
    fn cmd_valid(&self) -> bool {
        self.pc() < self.cur_seq.unwrap() + self.seq_size()
    }
    fn cmd_next(&mut self) {
        let n = (self.hdr() >> 18) as usize;
        self.set_pc(self.pc() + n);
        self.set_cmd_state(2);
    }
    fn cmd_next_by(&mut self, n: usize) {
        self.set_pc(self.pc() + n);
        self.set_cmd_state(2);
    }
    fn cmd_set(&mut self, off: usize) {
        self.set_pc(self.cur_seq.unwrap() + off);
        self.set_cmd_state(2);
    }

    /// `SeqSetState`.
    fn seq_set_state(&mut self, st: u8) {
        if self.cur_seq.is_none() {
            return;
        }
        self.set_seq_state_raw(st);
        if matches!(st, 1 | 2 | 5) {
            self.set_seq_paused(false);
        }
    }

    /// `func_002681C0`: the IF nesting moved.
    fn nest_by(&mut self, d: i32) -> i32 {
        let l = self.nest() as i32 + d;
        if !(0..=255).contains(&l) {
            let a = self.cur_anim.unwrap();
            self.anims[a].nest_error = true;
        } else {
            self.set_nest(l as u8);
        }
        self.nest() as i32
    }

    /// `SeqTick(dT)`.
    fn seq_tick(&mut self, host: &mut dyn Host, mut dt: f32) -> u8 {
        let a = self.cur_anim.unwrap();
        let st = self.seq_state();
        if st == 2 {
            self.set_seq_f(0x18, 0.0);
            self.set_seq_word(|w| w);
            let (b, s) = self.seq_mut();
            let w0 = rd32(b, s) & 0xFFFF;
            wr32(b, s, w0);
            self.set_nest(0);
        }
        if st == 2 || st == 3 {
            self.set_seq_f(0x10, 0.0);
            self.seq_set_state(4);
            let s = self.cur_seq.unwrap();
            self.set_pc(s + 0x1C);
            self.set_cmd_state(2);
            if !self.cmd_valid() {
                self.set_seq_state_raw(5);
                return 5;
            }
        }
        if (2..=4).contains(&st) && !self.seq_paused() {
            let mut done = true;
            while done
                && (dt > 0.0 || self.hdr() >> 17 & 1 != 0)
                && (self.anims[a].state != 5 || running(self.anims[a].state))
                && !self.anims[a].paused
            {
                let t = dt;
                done = self.cmd_tick(host, &mut dt);
                if self.refused.is_some() {
                    return self.seq_state();
                }
                let v = self.seq_f(0x10) + (t - dt);
                self.set_seq_f(0x10, v);
                if !done {
                    break;
                }
                self.cmd_next();
                if !self.cmd_valid() {
                    self.set_seq_state_raw(5);
                    break;
                }
            }
        }
        self.seq_state()
    }

    /// `CmdTick(dT)`: begun on its first frame, ticked, its trace line.
    fn cmd_tick(&mut self, host: &mut dyn Host, dt: &mut f32) -> bool {
        let a = self.cur_anim.unwrap();
        let s = self.cur_seq.unwrap();
        let pc = self.pc();
        let ty = self.hdr_type();
        let mut done = true;
        let fed = !flow(ty) && host.feeds(self, ty);
        if self.cmd_state() == 2 {
            self.set_seq_f(0x14, 0.0);
            if !fed {
                self.begin(host, ty, pc);
            }
            self.set_cmd_state(4);
        }
        let mut early = false;
        if self.cmd_state() == 4 && has_tick(ty) {
            let t = *dt;
            done = if fed { host.other(self, ty, pc, dt).unwrap_or(true) } else { self.cmd(host, ty, pc, dt) };
            if self.seq_state() == 5 {
                done = false;
                early = true;
            } else {
                let v = self.seq_f(0x14) + (t - *dt);
                self.set_seq_f(0x14, v);
            }
        }
        if let Some(tr) = self.trace.as_mut() {
            let name = {
                let an = &self.anims[a];
                an.names
                    .get(an.name_index as usize)
                    .and_then(|&k| self.sets[an.set].names.get(k as usize))
                    .map(|n| String::from_utf8_lossy(n).into_owned())
                    .unwrap_or("?".into())
            };
            let mut k = 0;
            let mut o = 0;
            while o < s {
                o += rd32(&self.anims[a].seq, o + 0xC) as usize;
                k += 1;
            }
            tr.push(format!("{name} {k} {} {ty:x} {}", pc - s, done as u8));
        }
        let _ = early;
        if done && ty >> 8 == 2 {
            host.cmd_end(self, ty, pc);
        }
        done
    }

    /// The begin functions InitCommands registers.
    fn begin(&mut self, host: &mut dyn Host, ty: u16, pc: usize) {
        let a = self.cur_anim.unwrap();
        match ty {
            ty::WAIT => {
                let b = &mut self.anims[a].seq;
                let flags = rd16(b, pc + 4);
                if flags & 0x10 != 0 {
                    b[pc + 6..pc + 8].copy_from_slice(&0u16.to_le_bytes());
                }
                if flags & 0x20 != 0 {
                    // the time drawn from its range: value[i] + value[i + 1] * rand01
                    match host.rand(self) {
                        Some(r) => {
                            let i = if flags & 0x10 != 0 { 2 } else { 1 };
                            let b = &mut self.anims[a].seq;
                            let v = rdf(b, pc + 8 + 4 * i) + rdf(b, pc + 12 + 4 * i) * (r as f32 * 4.656613e-10);
                            wrf(b, pc + 8, v);
                        }
                        None => {
                            if !host.other_begin(self, ty, pc) {
                                self.refuse("WAIT with a random range (rand)".into());
                            }
                        }
                    }
                }
            }
            ty::OBJECT_OPACITY_FROM_TO => {
                let node = rd16(&self.anims[a].seq, pc + 4) as usize;
                let from = rdf(&self.anims[a].seq, pc + 8);
                if let Some(n) = self.get_node(host, a, node, false) {
                    host.set_opacity(n, from);
                }
            }
            ty::OBJECT_MOTION_FROM_TO => self.from_to_begin(host, pc),
            ty::CALL_ANIMATION => self.call_begin(host, pc),
            ty::OBJECT_MOTION => self.motion_begin(host, pc),
            // zAnimMultiObjectMotionScriptBegin: each node's offset, time and frames cleared
            ty::OBJECT_MOTION_SI_SCRIPT => {
                let b = &mut self.anims[a].seq;
                let count = rd16(b, pc + 4) as usize;
                for i in 0..count {
                    let r = pc + 8 + 0x3C * i;
                    wr32(b, r + 0x10, 0);
                    wrf(b, r + 0xC, 0.0);
                    wr32(b, r + 0x38, 0);
                }
            }
            0x14 | 0x17 | 0x18 | 0x1C | 0x29 => {
                if !host.other_begin(self, ty, pc) {
                    self.refuse(format!("the begin of command {ty:#x}"));
                }
            }
            _ => host.begin_hook(self, ty, pc),
        }
    }

    /// `zAnimMultiObjectMotionScriptTick` (lane pworld9): each node's script run from the same
    /// dT; done when all are, the least time left handed back.
    fn multi_script_tick(&mut self, host: &mut dyn Host, pc: usize, dt: &mut f32) -> bool {
        let a = self.cur_anim.unwrap();
        let count = rd16(&self.anims[a].seq, pc + 4) as usize;
        if count == 0 {
            return true;
        }
        let t = *dt;
        let mut left = t;
        let mut done = true;
        for i in 0..count {
            *dt = t;
            if !self.script_tick(host, a, pc + 8 + 0x3C * i, dt) {
                done = false;
            }
            if *dt < left {
                left = *dt;
            }
        }
        *dt = left;
        done
    }

    /// `zAnimObjectMotionScriptTick`: one node's script (the record at `r`), frame after frame until
    /// dT or the script runs out. A missing node or script is done, as the game's.
    fn script_tick(&mut self, host: &mut dyn Host, a: usize, r: usize, dt: &mut f32) -> bool {
        let node = self.anims[a].seq[r + 5] as usize;
        if node == 0 {
            return true;
        }
        let Some(n) = self.get_node(host, a, node, false) else { return true };
        let index = self.anims[a].seq[r + 7] as usize;
        let set = self.anims[a].set;
        let Some(script) = self.sets.get(set).and_then(|s| s.si_scripts.get(index)).cloned() else {
            return true;
        };
        let mut t = self.cmd_timer();
        let mut done = false;
        if rd32(&self.anims[a].seq, r + 0x10) as i32 >= script.size {
            return true;
        }
        loop {
            let off = rd32(&self.anims[a].seq, r + 0x10) as usize;
            let Some(flags) = frame_flags(&script, off) else {
                self.refuse(format!("OBJECT_MOTION_SI_SCRIPT: a frame past its script's data ({off:#x})"));
                return true;
            };
            match self.apply_script_frame(host, a, r, n, &script, off, t, dt) {
                Some(u) => t += u,
                None => return true,
            }
            if *dt > 0.0 {
                let b = &mut self.anims[a].seq;
                let f = rd32(b, r + 0x38).wrapping_add(1);
                wr32(b, r + 0x38, f);
                wr32(b, r + 0x10, (off + frame_len(flags)) as u32);
                wrf(b, r + 0xC, 0.0);
                if (off + frame_len(flags)) as i32 >= script.size {
                    done = true;
                }
            }
            if !(*dt > 0.0 && !done) {
                break;
            }
        }
        done
    }

    /// `apply_script_frame`: the frame at `off` played from `t` for up to dT -- waiting for its
    /// start, then the node moved along it (on into the next frame without a stop when that one
    /// has the same tracks and starts by then). The time used; `None` refused.
    #[allow(clippy::too_many_arguments)]
    fn apply_script_frame(
        &mut self,
        host: &mut dyn Host,
        a: usize,
        r: usize,
        n: NodeId,
        script: &crate::zanim::SiScript,
        off: usize,
        mut t: f32,
        dt: &mut f32,
    ) -> Option<f32> {
        let d = &script.data;
        let flags = rd32(d, off);
        let start = rdf(d, off + 4);
        let end = rdf(d, off + 8);
        let mut used = 0.0f32;
        if t + *dt < start {
            let wait = *dt;
            *dt = 0.0;
            return Some(wait);
        }
        if t < start {
            used = start - t;
            t = start;
            *dt -= used;
        }
        let step;
        if t + *dt > end {
            let next = off + frame_len(flags);
            if (next as i32) < script.size {
                let Some(nf) = frame_flags(script, next) else {
                    self.refuse(format!("OBJECT_MOTION_SI_SCRIPT: a frame past its script's data ({next:#x})"));
                    return None;
                };
                if nf == flags && t + *dt > rdf(d, next + 4) {
                    let left = end - t;
                    *dt -= left;
                    used += left;
                    // the record's time the frame's end and its offset as it was -- its frames
                    // count keeps the ++ (the game restores only the offset)
                    let b = &mut self.anims[a].seq;
                    wrf(b, r + 0xC, end);
                    let f = rd32(b, r + 0x38).wrapping_add(1);
                wr32(b, r + 0x38, f);
                    return Some(used);
                }
            }
            step = end - t;
        } else {
            step = *dt;
        }
        let b = &mut self.anims[a].seq;
        let time = rdf(b, r + 0xC) + step;
        wrf(b, r + 0xC, time);
        let cflags = b[r + 4];
        let origin = [rdf(b, r + 0x14), rdf(b, r + 0x18), rdf(b, r + 0x1C)];
        let mut k = off + 16;
        let cubic = |k: usize, axis: usize| {
            let c = |i: usize| rdf(d, k + 0x20 + 16 * axis + 4 * i);
            c(0) + time * (c(1) + time * (c(2) + time * c(3)))
        };
        if flags & 1 != 0 {
            let mut p = if cflags & 0x10 != 0 {
                if script.spline {
                    [rdf(d, k + 0x20), rdf(d, k + 0x30), rdf(d, k + 0x40)]
                } else {
                    [rdf(d, k), rdf(d, k + 4), rdf(d, k + 8)]
                }
            } else if script.spline {
                [cubic(k, 0), cubic(k, 1), cubic(k, 2)]
            } else {
                std::array::from_fn(|i| rdf(d, k + 4 * i) + rdf(d, k + 0x10 + 4 * i) * time)
            };
            if cflags & 1 != 0 {
                for i in 0..3 {
                    p[i] += origin[i];
                }
            }
            if !nc_si_still() {
                host.set_position(n, p);
            }
            k += 80;
        }
        if flags & 2 != 0 {
            let key: [f32; 4] = std::array::from_fn(|i| rdf(d, k + 4 * i));
            let q = if cflags & 0x10 != 0 {
                key
            } else {
                let v = if script.spline {
                    [cubic(k, 0), cubic(k, 1), cubic(k, 2)]
                } else {
                    std::array::from_fn(|i| rdf(d, k + 0x10 + 4 * i) * time)
                };
                quat_normalize(quat_mul(&quat_exp(v), &key))
            };
            if host.rotation(n).is_none() {
                self.refuse("OBJECT_MOTION_SI_SCRIPT turning a node the host keeps no matrix for".into());
                return None;
            }
            if !nc_si_still() {
                host.set_rotation(n, q);
            }
        }
        used += step;
        *dt -= step;
        Some(used)
    }

    /// `zAnimCallAnimBegin`: the call's arguments gathered -- the anim's own (1), two nodes (2, 4),
    /// a point through a node and an offset (8, 0x10, 0x20), a direction (0x40, through a node
    /// 0x80), a velocity (a random one, 0x400, refused) -- and the called anim activated with them.
    fn call_begin(&mut self, host: &mut dyn Host, pc: usize) {
        let a = self.cur_anim.unwrap();
        let b = &self.anims[a].seq;
        let flags = rd16(b, pc + 4);
        let (local, index) = (b[pc + 6], b[pc + 7]);
        let (node_arg, node_arg2, pos_node, dir_node) = (b[pc + 8], b[pc + 9], b[pc + 0xA], b[pc + 0xB]);
        let (pos, dir, vel) = (rd16(b, pc + 0xC) as usize, rd16(b, pc + 0xE) as usize, rd16(b, pc + 0x10) as usize);
        let vel_node = b[pc + 0x12];
        let Some(r) = self.call_ref2(a, index, local) else { return };
        let Some(base) = self.anims[a].calls[r].base else { return };
        let mut args: Vec<Arg> = vec![];
        if flags & 1 != 0 {
            if let Some(l) = &self.anims[a].args {
                args.extend(l.iter().cloned());
            }
        }
        if flags & 2 != 0 {
            if let Some(n) = self.get_node(host, a, node_arg as usize, false) {
                args.push(Arg::Node(2, n));
            }
        }
        if flags & 4 != 0 {
            if let Some(n) = self.get_node(host, a, node_arg2 as usize, false) {
                args.push(Arg::Node(3, n));
            }
        }
        let rp = |s: &Self, o: usize| {
            let b = &s.anims[a].seq;
            [rdf(b, pc + o), rdf(b, pc + o + 4), rdf(b, pc + o + 8)]
        };
        let mut p = [0.0f32; 3];
        let mut placed = false;
        if flags & 8 != 0 {
            if let Some(n) = self.get_node(host, a, pos_node as usize, false) {
                if flags & 0x10 != 0 && pos > 0 {
                    p = rp(self, pos);
                }
                let Some(m) = host.world_matrix(n) else {
                    self.refuse("CALL_ANIMATION: a point through a node without its world matrix".into());
                    return;
                };
                p = transform_point(&m, p);
                placed = true;
            }
        }
        if flags & 0x20 != 0 && pos > 0 {
            let q = rp(self, pos);
            p = [p[0] + q[0], p[1] + q[1], p[2] + q[2]];
            placed = true;
        }
        if placed {
            args.push(Arg::Pnt(5, p));
        }
        if flags & 0x40 != 0 && dir > 0 {
            let mut d = rp(self, dir);
            if flags & 0x80 != 0 {
                if let Some(n) = self.get_node(host, a, dir_node as usize, false) {
                    let Some(m) = host.world_matrix(n) else {
                        self.refuse("CALL_ANIMATION: a direction through a node without its world matrix".into());
                        return;
                    };
                    d = transform_vector(&m, d);
                }
            }
            args.push(Arg::Pnt(7, d));
        }
        if vel > 0 {
            if flags & 0x400 != 0 {
                self.refuse("CALL_ANIMATION: a random velocity (rand)".into());
                return;
            }
            let mut v = rp(self, vel);
            if vel_node > 0 {
                if let Some(n) = self.get_node(host, a, vel_node as usize, false) {
                    let Some(m) = host.world_matrix(n) else {
                        self.refuse("CALL_ANIMATION: a velocity through a node without its world matrix".into());
                        return;
                    };
                    v = transform_vector(&m, v);
                }
            }
            args.push(Arg::Pnt(6, v));
        }
        let args = if args.is_empty() { None } else { Some(args) };
        let exec = self.activate(host, base, args);
        self.anims[a].calls[r].exec = exec;
        self.anims[a].calls[r].stop_on_exit = flags & 0x100 != 0;
    }

    /// `GetCallAnimRef(name_index, local_index)`.
    fn call_ref2(&mut self, a: usize, name: u8, local: u8) -> Option<usize> {
        let found = self.anims[a].calls.iter().rposition(|c| c.name_index == name && c.local == local);
        match found {
            Some(i) => Some(i),
            None => {
                self.anims[a].calls.push(CallRef {
                    name_index: name,
                    local,
                    ..CallRef::default()
                });
                self.resolve_call(a, self.anims[a].calls.len() - 1)
            }
        }
    }

    /// `GetCallAnimRef(name_index)`: a local index first, then a name.
    fn call_ref1(&mut self, a: usize, name: u8) -> Option<usize> {
        let c = &self.anims[a].calls;
        let found = c.iter().rposition(|c| c.local == name).or_else(|| c.iter().rposition(|c| c.name_index == name));
        match found {
            Some(i) => Some(i),
            None => {
                self.anims[a].calls.push(CallRef {
                    name_index: name,
                    ..CallRef::default()
                });
                self.resolve_call(a, self.anims[a].calls.len() - 1)
            }
        }
    }

    /// `ResolveCallAnim`.
    fn resolve_call(&mut self, a: usize, i: usize) -> Option<usize> {
        if self.anims[a].calls[i].base.is_none() {
            let n = self.name(a, self.anims[a].calls[i].name_index as usize).map(<[u8]>::to_vec)?;
            let base = self.get_anim(&n)?;
            self.anims[a].calls[i].base = Some(base);
        }
        Some(i)
    }

    /// `zAnimObjectRotateStateTick` (lane M13): the node's matrix the reference's (its own, 4, or
    /// its world matrix), the rotation set from the record's angles (1) or turned by them from the
    /// node's own (2: `GetRotation` -- `CMatrix::ToEuler` -- and `SetRotation` -- `SetRotate`), the
    /// node's place kept. `None` where the host keeps no matrix for the node (the caller feeds it).
    fn rotate_state(&mut self, host: &mut dyn Host, pc: usize) -> Option<bool> {
        let a = self.cur_anim.unwrap();
        let b = &self.anims[a].seq;
        let flags = rd16(b, pc + 4);
        let (node, rf) = (b[pc + 6] as usize, b[pc + 7] as usize);
        let rot = [rdf(b, pc + 8), rdf(b, pc + 12), rdf(b, pc + 16)];
        let n = self.get_node(host, a, node, false);
        let r = self.get_node(host, a, rf, false);
        let Some(n) = n else { return Some(true) };
        let mut m = host.matrix(n)?;
        let (x, y, z) = (m[12], m[13], m[14]);
        if let Some(r) = r {
            let rm = if flags & 4 != 0 { host.matrix(r) } else { host.world_matrix(r) };
            let Some(rm) = rm else {
                self.refuse("OBJECT_ROTATE_STATE from a node without its matrix".into());
                return Some(true);
            };
            m = rm;
        }
        if flags & 1 != 0 {
            let e = [0.0 + rot[0], 0.0 + rot[1], 0.0 + rot[2]];
            crate::menu::set_rotate(&mut m, e);
        }
        if flags & 2 != 0 {
            let c = to_euler(&m);
            let e = [c[0] + rot[0], c[1] + rot[1], c[2] + rot[2]];
            crate::menu::set_rotate(&mut m, e);
        }
        m[12] = x;
        m[13] = y;
        m[14] = z;
        if !host.set_matrix(n, m) {
            return None;
        }
        Some(true)
    }

    /// `zAnimObjectMotionFromToBegin`: the timing and the translation (node rotation and scale,
    /// and the speed profiles, refused).
    fn from_to_begin(&mut self, host: &mut dyn Host, pc: usize) {
        let a = self.cur_anim.unwrap();
        let b = &self.anims[a].seq;
        let flags = rd16(b, pc + 4);
        let node = b[pc + 6] as usize;
        let pos = rd16(b, pc + 0xC) as usize;
        let Some(n) = self.get_node(host, a, node, false) else { return };
        if flags & 0x1800 != 0 {
            self.refuse("OBJECT_MOTION_FROM_TO along a speed profile".into());
            return;
        }
        let p = if pos != 0 { Some(pc + pos) } else { None };
        let to_node = p.is_some_and(|p| self.anims[a].seq[p] & 2 != 0);
        if flags & 0x418 != 0 || to_node {
            let mut set = false;
            let p = p.unwrap_or(0);
            let has = pos != 0;
            if has && self.anims[a].seq[p] & 1 != 0 {
                self.refuse("OBJECT_MOTION_FROM_TO from a node".into());
                return;
            } else if flags & 4 != 0 {
                self.refuse("OBJECT_MOTION_FROM_TO from an argument".into());
                return;
            } else if flags & 2 == 0 && has {
                set = true;
                let q = host.position(n);
                let s = &mut self.anims[a].seq;
                for k in 0..3 {
                    wrf(s, p + 4 + 4 * k, q[k]);
                }
            }
            if has {
                let s = &self.anims[a].seq;
                host.set_position(n, [rdf(s, p + 4), rdf(s, p + 8), rdf(s, p + 12)]);
            }
            if to_node || flags & 0x10 != 0 {
                self.refuse("OBJECT_MOTION_FROM_TO to a node or an argument".into());
                return;
            } else if flags & 0x400 != 0 {
                if has {
                    for k in 0..3 {
                        let vn = self.anims[a].seq[pc + 9 + k] as usize;
                        let v = self.name(a, vn).and_then(|n| self.valve_by_name(n));
                        let x = v.map_or(0.0, |v| self.valves[v].value as f32);
                        wrf(&mut self.anims[a].seq, p + 0x10 + 4 * k, x);
                    }
                }
                set = true;
            }
            let by_speed = has && self.anims[a].seq[p] & 4 != 0;
            let s = &self.anims[a].seq;
            let from = [rdf(s, p + 4), rdf(s, p + 8), rdf(s, p + 12)];
            let mut to = [rdf(s, p + 0x10), rdf(s, p + 0x14), rdf(s, p + 0x18)];
            if flags & 1 != 0 {
                to = [from[0] + to[0], from[1] + to[1], from[2] + to[2]];
            }
            if by_speed {
                let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
                let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                let t = len / rdf(s, p + 0x28);
                wrf(&mut self.anims[a].seq, pc + 0x34, t);
            }
            if (flags & 2 == 0 || by_speed || set) && has {
                let rate = 1.0 / rdf(&self.anims[a].seq, pc + 0x34);
                for k in 0..3 {
                    wrf(&mut self.anims[a].seq, p + 0x1C + 4 * k, (to[k] - from[k]) * rate);
                }
            }
        }
        if flags & 0x40 != 0 {
            // the start: the node's own rotation, or (0x20) the record's set on it
            if flags & 1 == 0 && flags & 0x20 != 0 {
                let s = &self.anims[a].seq;
                let q = [rdf(s, pc + 0x10), rdf(s, pc + 0x14), rdf(s, pc + 0x18), rdf(s, pc + 0x1C)];
                host.set_rotation(n, q);
            } else {
                let Some(q) = host.rotation(n) else {
                    self.refuse("OBJECT_MOTION_FROM_TO turning a node the host keeps no matrix for".into());
                    return;
                };
                for k in 0..4 {
                    wrf(&mut self.anims[a].seq, pc + 0x10 + 4 * k, q[k]);
                }
            }
            if flags & 0x80 != 0 {
                self.refuse("OBJECT_MOTION_FROM_TO to a node's rotation".into());
                return;
            }
        }
        let so = rd16(&self.anims[a].seq, pc + 0x30) as usize;
        if flags & 0x200 != 0 && so != 0 {
            // the scale (lane M13: a muzzle flash's): from the record's (0x100) or the node's
            // diagonal, its rate to the goal (relative to the start: 1) over the time
            let sp = pc + so;
            if flags & 0x100 != 0 {
                let s = &self.anims[a].seq;
                host.set_scale(n, [rdf(s, sp), rdf(s, sp + 4), rdf(s, sp + 8)]);
            } else if let Some(f) = host.scale(n) {
                for k in 0..3 {
                    wrf(&mut self.anims[a].seq, sp + 4 * k, f[k]);
                }
            }
            if flags & 0x100 == 0 {
                let s = &self.anims[a].seq;
                let rate = 1.0 / rdf(s, pc + 0x34);
                let from = [rdf(s, sp), rdf(s, sp + 4), rdf(s, sp + 8)];
                let mut to = [rdf(s, sp + 0xC), rdf(s, sp + 0x10), rdf(s, sp + 0x14)];
                if flags & 1 != 0 {
                    to = [from[0] * to[0], from[1] * to[1], from[2] * to[2]];
                }
                for k in 0..3 {
                    wrf(&mut self.anims[a].seq, sp + 0x18 + 4 * k, (to[k] - from[k]) * rate);
                }
            }
        }
    }

    /// One command's tick (its registered function), `None` where none is.
    fn cmd(&mut self, host: &mut dyn Host, ty: u16, pc: usize, dt: &mut f32) -> bool {
        let a = self.cur_anim.unwrap();
        match ty {
            ty::QUAD_ALIGN | ty::DEBUG => true,
            ty::SOUND => {
                // zAnimSoundTick: always done; the host hears the command (lane M12: its music cues)
                host.sound(self, a, pc);
                true
            }
            ty::FAIL => false,
            ty::IF => self.if_tick(host, dt),
            ty::ELSEIF | ty::ELSE => {
                self.goto_endif();
                true
            }
            ty::ENDIF => {
                self.nest_by(-1);
                true
            }
            ty::NODE_ACTIVE => {
                let b = &self.anims[a].seq;
                // zanim_cmd_nodetest: the mode at 4, the node at 6
                let (mode, node) = (rd16(b, pc + 4), rd16(b, pc + 6) as usize);
                let n = self.get_node(host, a, node, false);
                match n {
                    Some(n) => host.active(n) == (mode == 1),
                    None => false,
                }
            }
            ty::LOOP => {
                let b = &self.anims[a].seq;
                let flags = rd32(b, pc + 4);
                let count = rd32(b, pc + 8) as i32;
                let time = rdf(b, pc + 8);
                let (bb, s) = self.seq_mut();
                let w0 = rd32(bb, s);
                let lc = ((w0 >> 16) as i16).wrapping_add(1);
                wr32(bb, s, w0 & 0xFFFF | (lc as u16 as u32) << 16);
                let lt = self.seq_f(0x18) + (*dt + self.seq_f(0x10));
                self.set_seq_f(0x18, lt);
                if flags & 1 != 0 {
                    if count != -1 && count == lc as i32 {
                        return true;
                    }
                } else if flags & 2 != 0 && !(time < 0.0) && !(lt < time) {
                    return true;
                }
                self.seq_set_state(3);
                false
            }
            ty::WAIT => {
                let b = &self.anims[a].seq;
                let flags = rd16(b, pc + 4);
                let v0 = rdf(b, pc + 8);
                let mut done = true;
                if flags & 8 != 0 {
                    let t = if flags & 4 != 0 {
                        self.anims[a].timer
                    } else if flags & 2 != 0 {
                        self.seq_f(0x10)
                    } else {
                        self.seq_f(0x14)
                    };
                    if !(t + *dt <= v0) {
                        let left = (v0 - t).max(0.0);
                        *dt -= left;
                    } else {
                        *dt = 0.0;
                        done = false;
                    }
                }
                if flags & 0x10 != 0 {
                    let b = &mut self.anims[a].seq;
                    let c = rd16(b, pc + 6).wrapping_add(1);
                    b[pc + 6..pc + 8].copy_from_slice(&c.to_le_bytes());
                    if done {
                        let lim = rd32(b, pc + 8 + 4 * (flags & 8 != 0) as usize) as i32;
                        if (c as i32) <= lim {
                            done = false;
                        }
                    }
                }
                done
            }
            ty::OBJECT_ACTIVE_STATE => {
                let b = &self.anims[a].seq;
                // zanim_cmd_nodetest: the mode at 4, the node at 6
                let (mode, node) = (rd16(b, pc + 4), rd16(b, pc + 6) as usize);
                if let Some(n) = self.get_node(host, a, node, false) {
                    host.set_active(n, mode == 1);
                }
                true
            }
            ty::OBJECT_OPACITY_FROM_TO => {
                let b = &self.anims[a].seq;
                let node = rd16(b, pc + 4) as usize;
                let (to, rate, time) = (rdf(b, pc + 0xC), rdf(b, pc + 0x10), rdf(b, pc + 0x14));
                let Some(n) = self.get_node(host, a, node, false) else { return true };
                let mut step = *dt;
                let t = self.seq_f(0x14);
                let done;
                if !(step + t <= time) {
                    done = true;
                    step = time - t;
                    *dt -= step;
                } else {
                    *dt = 0.0;
                    done = false;
                }
                if done {
                    host.set_opacity(n, to);
                } else {
                    let o = host.opacity(n) + rate * step;
                    host.set_opacity(n, o);
                }
                done
            }
            ty::OBJECT_MOTION_FROM_TO => self.from_to_tick(host, pc, dt),
            ty::OBJECT_TRANSLATE_STATE => self.translate_state(host, pc),
            ty::OBJECT_ROTATE_STATE => match self.rotate_state(host, pc) {
                Some(d) => d,
                // a node the host keeps no matrix for: the host's (fed)
                None => host.other(self, ty, pc, dt).unwrap_or(true),
            },
            ty::OBJECT_MOTION => self.motion_tick(host, pc, dt),
            ty::OBJECT_MOTION_SI_SCRIPT => self.multi_script_tick(host, pc, dt),
            // lane M16: zAnimRangeTestTick (a node the host cannot place: the host's answer, fed)
            ty::RANGE_TEST => match self.range_test(host, pc) {
                Some(d) => d,
                None => host.other(self, ty, pc, dt).unwrap_or(true),
            },
            // lane M16: zAnimRandomWeightTick -- `rand() * 4.656613e-10f <= weight` (the weight at +4),
            // the draw the host's stream (a host with none: its answer, fed)
            ty::RANDOM_WEIGHT => match host.rand(self) {
                Some(r) => r as f32 * 4.656613e-10 <= rdf(&self.anims[a].seq, pc + 4),
                None => host.other(self, ty, pc, dt).unwrap_or(true),
            },
            ty::WHILE => {
                let b = &self.anims[a].seq;
                if b[pc + 4] & 1 == 0 {
                    let target = rd16(b, pc + 6) as usize;
                    self.cmd_next_by(8);
                    if !self.proc_expr(host, dt) {
                        self.cmd_set(target);
                    }
                }
                true
            }
            ty::END_WHILE => {
                let target = rd16(&self.anims[a].seq, pc + 6) as usize;
                self.cmd_set(target);
                false
            }
            ty::BREAK => {
                loop {
                    self.cmd_next();
                    if self.cmd_valid() && self.hdr_type() == ty::ENDIF {
                        let l = self.anims[a].seq[self.pc() + 4] as i32;
                        if l == self.nest_by(0) {
                            self.nest_by(-1);
                        }
                    }
                    if !self.cmd_valid() || self.hdr_type() == ty::END_WHILE {
                        break;
                    }
                }
                true
            }
            ty::CALL_ANIMATION => {
                let b = &self.anims[a].seq;
                let flags = rd16(b, pc + 4);
                let (local, index) = (b[pc + 6], b[pc + 7]);
                if flags & 0x200 != 0 {
                    if let Some(r) = self.call_ref2(a, index, local) {
                        if let Some(e) = self.anims[a].calls[r].exec {
                            if running(self.anims[e].state) {
                                return false;
                            }
                        }
                    }
                }
                true
            }
            ty::STOP_ANIMATION => {
                let b = &self.anims[a].seq;
                let (index, flags) = (b[pc + 4], b[pc + 5]);
                if let Some(r) = self.call_ref1(a, index) {
                    let c = self.anims[a].calls[r];
                    if let Some(e) = c.exec {
                        if running(self.anims[e].state) {
                            self.stop_anim(host, e, flags & 1 == 1);
                        }
                        self.anims[a].calls[r].exec = None;
                    } else if let Some(b) = c.base {
                        if running(self.anims[b].state) {
                            self.stop_anim(host, b, flags & 1 == 1);
                        }
                    }
                }
                true
            }
            ty::INVALIDATE_ANIMATION => {
                let index = self.anims[a].seq[pc + 4];
                if index == 0 {
                    self.anims[a].invalid = true;
                } else if let Some(r) = self.call_ref1(a, index) {
                    if let Some(b) = self.anims[a].calls[r].base {
                        self.anims[b].invalid = true;
                    }
                }
                true
            }
            ty::PAUSE_ANIMATION | ty::RESUME_ANIMATION => {
                // zAnimPauseAnimTick / zAnimResumeAnimTick: the anim itself (index 0, pause only)
                // or a called one, running (func_00270BE0 / func_002709B0 without the chain)
                let index = self.anims[a].seq[pc + 4];
                let target = if index == 0 && ty == ty::PAUSE_ANIMATION {
                    Some(a)
                } else {
                    self.call_ref1(a, index).and_then(|r| {
                        let c = self.anims[a].calls[r];
                        match c.exec {
                            Some(e) => running(self.anims[e].state).then_some(e),
                            None => c.base.filter(|&b| running(self.anims[b].state)),
                        }
                    })
                };
                if let Some(t) = target {
                    if ty == ty::PAUSE_ANIMATION {
                        if running(self.anims[t].state) {
                            self.anims[t].paused = true;
                        }
                    } else {
                        self.anims[t].paused = false;
                    }
                }
                true
            }
            ty::CALL_SEQUENCE | ty::STOP_SEQUENCE => {
                let n = self.anims[a].seq[pc + 4] as usize;
                let name = self.name(a, n).map(<[u8]>::to_vec);
                if let Some(name) = name {
                    let save = self.cur_seq;
                    let mut s = 0;
                    while s + 0x1C <= self.anims[a].seq.len() {
                        self.cur_seq = Some(s);
                        let sn = rd16(&self.anims[a].seq, s) as usize;
                        if self.name(a, sn) == Some(&name[..]) {
                            if ty == ty::CALL_SEQUENCE {
                                if !running(self.seq_state()) {
                                    self.seq_set_state(2);
                                    self.anim_complete = false;
                                    break;
                                }
                            } else {
                                self.set_seq_paused(false);
                                if running(self.seq_state()) {
                                    self.seq_set_state(5);
                                    break;
                                }
                            }
                        }
                        s += rd32(&self.anims[a].seq, s + 0xC) as usize;
                    }
                    self.cur_seq = save;
                }
                true
            }
            ty::VALVE | ty::VBIT => self.valve_compare(pc + 4),
            ty::VWATCH => true,
            ty::UI_COMMAND => self.ui_tick(host, pc, dt),
            ty::UI_APP_COMMAND => true,
            _ => match host.other(self, ty, pc, dt) {
                Some(d) => d,
                None => {
                    self.refuse(format!(
                        "command {ty:#x} in {:?}",
                        self.anim_name(a).map(String::from_utf8_lossy)
                    ));
                    true
                }
            },
        }
    }

    /// `zAnimObjectTranslateStateTick`: a node put at a point (1), moved by one (4), by the call's
    /// point argument (2), through another node's frame; 8, 0x10, 0x20 keep its x, y, z.
    fn translate_state(&mut self, host: &mut dyn Host, pc: usize) -> bool {
        let a = self.cur_anim.unwrap();
        let b = &self.anims[a].seq;
        let flags = rd16(b, pc + 4);
        let (node, rf) = (b[pc + 6] as usize, b[pc + 7] as usize);
        let rec = [rdf(b, pc + 8), rdf(b, pc + 12), rdf(b, pc + 16)];
        let n = self.get_node(host, a, node, false);
        let r = self.get_node(host, a, rf, false);
        let Some(n) = n else { return true };
        let mut pos = [0.0f32; 3];
        let mut moved = false;
        if flags & 4 != 0 {
            let c = host.position(n);
            pos = [c[0] + rec[0], c[1] + rec[1], c[2] + rec[2]];
            moved = true;
        } else if flags & 1 != 0 {
            pos = [pos[0] + rec[0], pos[1] + rec[1], pos[2] + rec[2]];
            moved = true;
        }
        if flags & 2 != 0 {
            if let Some(p) = self.arg_pnt(a, 5) {
                pos = [pos[0] + p[0], pos[1] + p[1], pos[2] + p[2]];
                moved = true;
            }
        }
        if moved || r.is_some() {
            if let Some(r) = r {
                let Some(q) = host.to_world(r, pos) else {
                    self.refuse("OBJECT_TRANSLATE_STATE through a node without its world matrix".into());
                    return true;
                };
                pos = q;
            }
            let mut cur = host.position(n);
            if flags & 8 == 0 {
                cur[0] = pos[0];
            }
            if flags & 0x10 == 0 {
                cur[1] = pos[1];
            }
            if flags & 0x20 == 0 {
                cur[2] = pos[2];
            }
            host.set_position(n, cur);
        }
        true
    }

    /// Lane M16: `zAnimRangeTestTick` (zanim_cmd_range: the flags at 4, the nodes at 8 and 9, the
    /// offsets at 12 and 24, the squared range at 36): each end from its offset (2 / 0x10), the
    /// anim's point argument (4 / 0x20: TYPE_PNT3D) and its node's TransformToWorld (1 / 8); the
    /// squared distance against the range by the first comparison flag set (0x40 <, 0x80 <=, 0x100 >,
    /// 0x200 >=, 0x400 ==, 0x800 !=; none: false). `None` where a node is not this side's to place
    /// (the host's answer then).
    fn range_test(&mut self, host: &mut dyn Host, pc: usize) -> Option<bool> {
        let a = self.cur_anim?;
        let b = &self.anims[a].seq;
        let flags = rd32(b, pc + 4);
        let (na, nb) = (b[pc + 8] as usize, b[pc + 9] as usize);
        let off = |o: usize| [rdf(b, o), rdf(b, o + 4), rdf(b, o + 8)];
        let (oa, ob, range) = (off(pc + 12), off(pc + 24), rdf(b, pc + 36));
        let add = |p: [f32; 3], q: [f32; 3]| [p[0] + q[0], p[1] + q[1], p[2] + q[2]];
        let arg = self.arg_pnt(a, 5);
        let end = |z: &mut Zanim, host: &mut dyn Host, of: u32, af: u32, nf: u32, o: [f32; 3], node: usize| -> Option<[f32; 3]> {
            let mut p = [0.0f32; 3];
            if flags & of != 0 {
                p = add(o, p);
            }
            if flags & af != 0
                && let Some(g) = arg
            {
                p = add(p, g);
            }
            if flags & nf != 0 && !nc_range_node() {
                let n = z.get_node(host, a, node, false)?;
                p = host.to_world(n, p)?;
            }
            Some(p)
        };
        let pa = end(self, host, 2, 4, 1, oa, na)?;
        let pb = end(self, host, 0x10, 0x20, 8, ob, nb)?;
        let d = [pa[0] - pb[0], pa[1] - pb[1], pa[2] - pb[2]];
        let d2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
        Some(if flags & 0x40 != 0 {
            d2 < range
        } else if flags & 0x80 != 0 {
            d2 <= range
        } else if flags & 0x100 != 0 {
            d2 > range
        } else if flags & 0x200 != 0 {
            d2 >= range
        } else if flags & 0x400 != 0 {
            d2 == range
        } else if flags & 0x800 != 0 {
            d2 != range
        } else {
            false
        })
    }

    /// The first point argument of a type (`CZAnimArgList::GetPnt3D(type)`).
    pub fn arg_pnt(&self, a: usize, ty: u8) -> Option<[f32; 3]> {
        self.anims[a].args.as_ref()?.iter().find_map(|x| match x {
            Arg::Pnt(t, p) if *t == ty => Some(*p),
            _ => None,
        })
    }

    /// `zAnimObjectMotionBegin` (zanim_cmd_motion): the time cleared unless kept (1); the random
    /// spread (the offset at 0x7A: heading, pitch and two speeds, four draws); a velocity (8) from
    /// the anim's velocity argument (0x1000), its direction argument (0x2000; reflected in its plane,
    /// 0x4000; normalised, 0x8000) or the record's direction through the reference node; a random
    /// heading (0x10: four draws, through the reference node -- lane M15); gravity (2: the set's,
    /// ZAnim's -98 copied in at Init and Load -- lane M14); the spin's (0x100: the node's Euler
    /// angles), the roll's (0x200, 0x400) and the scale's (0x10000) rates copied; the direction
    /// argument's push (0x800). Refused: a direction taken into the node's frame (0x20000: the
    /// inverse with uniform scale) -- no OBJECT_MOTION on the disc sets it (lane M16's
    /// `client --example motion_census`: 193 ZAnim archives, 28 flag words, none with 0x20000), so no
    /// record can reach it and a model of it could not be held to one.
    fn motion_begin(&mut self, host: &mut dyn Host, pc: usize) {
        let a = self.cur_anim.unwrap();
        let b = &self.anims[a].seq;
        let flags = rd32(b, pc + 4);
        let node = b[pc + 8] as usize;
        let rf = b[pc + 9] as usize;
        let spread_off = rd16(b, pc + 0x7A) as i16;
        let Some(n) = self.get_node(host, a, node, false) else { return };
        if flags & 1 == 0 {
            wrf(&mut self.anims[a].seq, pc + 0x7C, 0.0);
        }
        if flags & 0x20000 != 0 {
            self.refuse(format!("OBJECT_MOTION flags {flags:#x}: a direction into the node's frame (0x20000)"));
            return;
        }
        let r3 = |z: &Zanim, o: usize| {
            let s = &z.anims[a].seq;
            [rdf(s, o), rdf(s, o + 4), rdf(s, o + 8)]
        };
        let w3 = |z: &mut Zanim, o: usize, v: [f32; 3]| {
            let s = &mut z.anims[a].seq;
            for (k, x) in v.iter().enumerate() {
                wrf(s, o + 4 * k, *x);
            }
        };
        // four draws, each `v[i] + r[i] * Rand01()` in turn
        let draws = |z: &mut Zanim, host: &mut dyn Host, v: usize, r: usize| -> Option<[f32; 4]> {
            let mut o = [0.0f32; 4];
            for (k, x) in o.iter_mut().enumerate() {
                let Some(d) = host.rand(z) else {
                    z.refuse("OBJECT_MOTION's random heading (rand)".into());
                    return None;
                };
                let s = &z.anims[a].seq;
                *x = rdf(s, v + 4 * k) + rdf(s, r + 4 * k) * (d as f32 * 4.656613e-10f32);
            }
            Some(o)
        };
        let mut spread: Option<([f32; 3], f32, f32)> = None;
        if spread_off > 0 {
            let v = pc + spread_off as usize;
            let Some(d) = draws(self, host, v, v + 16) else { return };
            spread = Some((heading_to_dir(d[0], d[1]), d[2], d[3]));
        }
        let vel_rand = pc + rd16(&self.anims[a].seq, pc + 0x20) as i16 as isize as usize;
        let vr = |z: &Zanim, k: usize| rdf(&z.anims[a].seq, vel_rand + 4 * k);
        let set_va = |z: &mut Zanim, d: [f32; 3], s: f32, t: f32| {
            w3(z, pc + 0x24, vmul(d, s));
            w3(z, pc + 0x30, vmul(d, t));
        };
        if flags & 8 != 0 {
            if flags & 0x1000 != 0 {
                if let Some(arg) = self.arg_pnt(a, 7) {
                    match spread {
                        Some((sd, sa, sb)) => {
                            let p = vadd(arg, sd);
                            set_va(self, p, vr(self, 2) + sa, vr(self, 3) + sb);
                        }
                        None => set_va(self, arg, vr(self, 2), vr(self, 3)),
                    }
                }
            } else if flags & (0x2000 | 0x4000) != 0 {
                if let Some(arg) = self.arg_pnt(a, 6) {
                    let mut d = arg;
                    if flags & 0x8000 != 0 {
                        d = normalize(d);
                    }
                    if flags & 0x4000 != 0
                        && let Some(plane) = self.arg_pnt(a, 7)
                    {
                        d = reflect(d, plane);
                    }
                    match spread {
                        Some((sd, sa, sb)) => {
                            let e = vmul(sd, vlen(d));
                            let d = vadd(d, e);
                            set_va(self, d, vr(self, 2) + sa, vr(self, 3) + sb);
                        }
                        None => set_va(self, d, vr(self, 2), vr(self, 3)),
                    }
                }
            } else if rf != 0
                && let Some(r) = self.get_node(host, a, rf, false)
            {
                let Some(d) = dir_through(host, r, r3(self, pc + 0x54)) else {
                    self.refuse("OBJECT_MOTION: a direction through a node without its world matrix".into());
                    return;
                };
                match spread {
                    Some((sd, sa, sb)) => set_va(self, vadd(d, sd), vr(self, 2) + sa, vr(self, 3) + sb),
                    None => set_va(self, d, vr(self, 2), vr(self, 3)),
                }
            }
            let s = &mut self.anims[a].seq;
            let v: Vec<u8> = s[pc + 0x24..pc + 0x3C].to_vec();
            s[pc + 0x3C..pc + 0x54].copy_from_slice(&v);
        }
        if flags & 0x10 != 0 {
            let hr = pc + rd16(&self.anims[a].seq, pc + 0x22) as i16 as isize as usize;
            let Some(h) = draws(self, host, vel_rand, hr) else { return };
            let dir = heading_to_dir(h[0], h[1]);
            w3(self, pc + 0x54, dir);
            let mut d = dir;
            if rf != 0
                && let Some(r) = self.get_node(host, a, rf, false)
            {
                let Some(x) = dir_through(host, r, d) else {
                    self.refuse("OBJECT_MOTION: a heading through a node without its world matrix".into());
                    return;
                };
                d = x;
            }
            match spread {
                Some((sd, sa, sb)) => set_va(self, vadd(sd, d), h[2] + sa, h[3] + sb),
                None => set_va(self, d, h[2], h[3]),
            }
            let s = &mut self.anims[a].seq;
            let v: Vec<u8> = s[pc + 0x24..pc + 0x3C].to_vec();
            s[pc + 0x3C..pc + 0x54].copy_from_slice(&v);
        }
        if flags & 2 != 0 {
            // cmd->cur_acc.y += cmd->gravity * CurSetGravity()
            let s = &mut self.anims[a].seq;
            let y = rdf(s, pc + 0x4C) + rdf(s, pc + 0x10) * SET_GRAVITY;
            wrf(s, pc + 0x4C, y);
        }
        if flags & 0x100 != 0 {
            let q0 = rd16(&self.anims[a].seq, pc + 0x76) as i16 as isize as usize;
            let s = &mut self.anims[a].seq;
            let v: Vec<u8> = s[pc + q0..pc + q0 + 12].to_vec();
            s[pc + q0 + 24..pc + q0 + 36].copy_from_slice(&v);
            // GetRotation(CPnt3D *): the matrix's Euler angles into cmd->rot
            let Some(m) = host.matrix(n) else {
                self.refuse("OBJECT_MOTION spinning a node the host keeps no matrix for".into());
                return;
            };
            w3(self, pc + 0x68, to_euler(&m));
        }
        if flags & (0x200 | 0x400) != 0 {
            let q0 = rd16(&self.anims[a].seq, pc + 0x74) as i16 as isize as usize;
            let s = &mut self.anims[a].seq;
            let v: Vec<u8> = s[pc + q0..pc + q0 + 4].to_vec();
            s[pc + q0 + 8..pc + q0 + 12].copy_from_slice(&v);
        }
        if flags & 0x800 != 0
            && let Some(arg) = self.arg_pnt(a, 6)
        {
            let k = rdf(&self.anims[a].seq, pc + 0x18);
            let v = vadd(r3(self, pc + 0x3C), vmul(arg, k));
            w3(self, pc + 0x3C, v);
        }
        if flags & 0x10000 != 0 {
            let q0 = rd16(&self.anims[a].seq, pc + 0x78) as i16 as isize as usize;
            let s = &mut self.anims[a].seq;
            let v: Vec<u8> = s[pc + q0..pc + q0 + 12].to_vec();
            s[pc + q0 + 24..pc + q0 + 36].copy_from_slice(&v);
        }
    }

    /// `zAnimObjectMotionTick`: the node flown one step, the ground (0x40) and the walls (0x80)
    /// bouncing it -- lane M14: ftsGetAltitudeApprox under it (the host's `ground`), sized by its box
    /// through its matrix, the bounce off the ground's normal by the record's elasticity; lane M15:
    /// the walls (`CWorld::GetIntersect` from the node to its step's end, the host's `intersect`:
    /// a fall steeper than its sideways travel tests the ground, else the walls), the surfaces' list
    /// (an elasticity and a sound by the hit's material), the bounce's sound (0x20: the host's
    /// `motion_sound`) -- and its velocity stepped, gravity's (2) drag by ZAnim's InvExp table; then
    /// the spin (0x100: the quaternion turned by YXZ angles), the roll from its travel (0x200) or its
    /// velocity (0x400: Euler angles) and the scale (0x10000). A bounce's sequence refused.
    fn motion_tick(&mut self, host: &mut dyn Host, pc: usize, dt: &mut f32) -> bool {
        let a = self.cur_anim.unwrap();
        let b = &self.anims[a].seq;
        let flags = rd32(b, pc + 4);
        let node = b[pc + 8] as usize;
        let time = rdf(b, pc + 0x7C);
        let Some(n) = self.get_node(host, a, node, false) else { return true };
        let t = self.seq_f(0x14);
        let (mut done, step);
        if flags & 1 != 0 && !(*dt + t <= time) {
            step = time - t;
            done = true;
            *dt -= step;
        } else {
            done = false;
            step = *dt;
            *dt = 0.0;
        }
        let mut left = step;
        let mut vel_step = step;
        let mut delta = [0.0f32; 3];
        if flags & (8 | 0x10 | 0x800) != 0 {
            let s = &self.anims[a].seq;
            let r3 = |o: usize| [rdf(s, o), rdf(s, o + 4), rdf(s, o + 8)];
            let mut vel = r3(pc + 0x3C);
            let mut acc = r3(pc + 0x48);
            let (gravity, drag, bounce0, probe0) = (rdf(s, pc + 0x10), rdf(s, pc + 0x14), rdf(s, pc + 0x60), rdf(s, pc + 0x64));
            let (seq0, sound0, fade0) = (s[pc + 0xA], s[pc + 0xB], rdf(s, pc + 0xC));
            let (surf_count, surfaces) = (s[pc + 0x1D] as i8, rd16(s, pc + 0x1E) as i16);
            // the surfaces' list: (material, sound, sequence, a fade, an elasticity)
            let surf: Vec<Surface> = if surfaces > 0 {
                (0..surf_count.max(0) as usize)
                    .map(|i| {
                        let o = pc + surfaces as usize + 12 * i;
                        let w = rd32(s, o);
                        Surface {
                            material: w >> 2 & 0xFF,
                            sound: (w >> 10 & 0xFF) as u8,
                            seq: (w >> 18 & 0xFF) as u8,
                            fade: (w & 1 != 0).then(|| rdf(s, o + 4)),
                            bounce: (w & 2 != 0).then(|| rdf(s, o + 8)),
                        }
                    })
                    .collect()
            } else {
                vec![]
            };
            let find = |m: u32| surf.iter().find(|x| x.material == m).cloned();
            let characters = flags & 0x40000 != 0;
            // delta = cmd->cur_vel * left, before the ground's test
            delta = vmul(vel, left);
            let (mut hit_ground, mut hit_wall) = (false, false);
            let (mut surf_a, mut surf_b): (Option<Surface>, Option<Surface>) = (None, None);
            let mut speed = 0.0f32;
            // CPnt3D pos: the node's own row 3
            let mut pos = host.position(n);
            if flags & (0x40 | 0x80) != 0 {
                // the node's box through its matrix: half its height, the probe a part of it
                let (Some(bb), Some(m)) = (host.bbox(n), host.matrix(n)) else {
                    self.refuse("OBJECT_MOTION on a node whose box or matrix the host has not".into());
                    return true;
                };
                let ext = [bb[3] - bb[0], bb[4] - bb[1], bb[5] - bb[2]];
                let size: [f32; 3] = std::array::from_fn(|k| {
                    let acc = m[k] * ext[0] + m[4 + k] * ext[1];
                    acc + m[8 + k] * ext[2]
                });
                let mut half = size[1].abs();
                let probe = half * probe0;
                half *= 0.5;
                while left > 0.01 {
                    let mut moved = false;
                    let mut stop = false;
                    let mut steep = false;
                    let xz = delta[0] * delta[0] + delta[2] * delta[2];
                    if flags & 0x80 != 0 && (delta[1] >= 0.0 || xz > delta[1] * delta[1] || xz > 0.1) {
                        steep = true;
                    }
                    if flags & 0x40 != 0 && vel[1] < 0.0 && !steep {
                        moved = true;
                        let hit = match host.ground(n, pos, half) {
                            Ok(h) => h,
                            Err(e) => {
                                self.refuse(format!("OBJECT_MOTION's ground: {e}"));
                                return true;
                            }
                        };
                        match hit {
                            Some((hp, norm, false, material)) => {
                                let hy = hp[1] + probe;
                                if pos[1] < hy - probe {
                                    done = true;
                                    left = 0.0;
                                    pos = [hp[0], hy, hp[2]];
                                    delta = [0.0; 3];
                                } else if hy >= pos[1] + delta[1] {
                                    hit_ground = true;
                                    speed = vlen(vel);
                                    surf_a = find(material);
                                    let len = vlen(vel);
                                    if len == 0.0 {
                                        self.refuse("OBJECT_MOTION's bounce at rest (Normalize leaves its out unwritten)".into());
                                        return true;
                                    }
                                    let inv = 1.0 / len;
                                    let nn = [vel[0] * inv, vel[1] * inv, vel[2] * inv];
                                    let cosine = {
                                        let d = nn[0] * norm[0] + nn[1] * norm[1];
                                        (d + nn[2] * norm[2]).abs()
                                    };
                                    left *= 1.0 - (hy - pos[1]) / delta[1];
                                    vel = reflect(vel, norm);
                                    let mut bounce = surf_a.as_ref().and_then(|x| x.bounce).unwrap_or(bounce0);
                                    if bounce < 1.0 {
                                        bounce = (1.0 - bounce) * cosine;
                                        vel = vmul(vel, 1.0 - bounce);
                                    } else {
                                        vel = vmul(vel, bounce);
                                    }
                                    pos = [hp[0], hy, hp[2]];
                                    if vlen(vel) < 0.08 * vlen(acc) {
                                        done = true;
                                        delta = [0.0; 3];
                                    } else {
                                        delta = vmul(vel, left);
                                        vel_step = left;
                                        acc[1] = gravity * SET_GRAVITY;
                                    }
                                } else {
                                    stop = true;
                                    left = 0.0;
                                }
                            }
                            _ => {
                                stop = true;
                                left = 0.0;
                            }
                        }
                    }
                    if !done && (flags & 0x80 != 0 || steep) && !stop {
                        moved = true;
                        let to = vadd(pos, delta);
                        let hit = match host.intersect(self, n, pos, to, characters) {
                            Ok(h) => h,
                            Err(e) => {
                                self.refuse(format!("OBJECT_MOTION's walls: {e}"));
                                return true;
                            }
                        };
                        match hit {
                            Some(h) if !h.liquid => {
                                let y0 = vel[1];
                                hit_wall = true;
                                surf_b = find(h.material);
                                if flags & 0x20 != 0 {
                                    speed = vlen(vel);
                                }
                                vel = reflect(vel, h.norm);
                                let bounce = surf_b.as_ref().and_then(|x| x.bounce).unwrap_or(bounce0);
                                vel = vmul(vel, bounce);
                                let to_hit = vsub(h.pos, pos);
                                let th = vlen(to_hit);
                                left *= 1.0 - th / vlen(delta);
                                let mut tt = 1.0 - half / th;
                                if tt > 1.0 {
                                    tt = 1.0;
                                }
                                pos = vadd(pos, vmul(to_hit, tt));
                                let len_acc = vlen(acc);
                                let len_vel = vlen(vel);
                                if h.norm[1] > 0.3 && y0 <= 0.0 && len_vel < 0.08 * len_acc {
                                    done = true;
                                    delta = [0.0; 3];
                                } else {
                                    delta = vmul(vel, left);
                                    if h.norm[1] > 0.3 {
                                        vel_step = left;
                                        acc[1] = gravity * SET_GRAVITY;
                                    }
                                }
                            }
                            _ => left = 0.0,
                        }
                    }
                    if !moved {
                        left = 0.0;
                    }
                }
            }
            let to = vadd(pos, delta);
            host.set_position(n, to);
            if hit_ground || hit_wall {
                let sf = surf_a.clone().or(surf_b.clone());
                if sf.as_ref().is_some_and(|x| x.seq != 0) || seq0 != 0 {
                    self.refuse("OBJECT_MOTION's bounce sequence".into());
                    return true;
                }
                if flags & 0x20 != 0 {
                    let snd = match &sf {
                        Some(x) if x.sound != 0 => x.sound,
                        _ => sound0,
                    };
                    if snd != 0 {
                        let fade = sf.as_ref().and_then(|x| x.fade).unwrap_or(fade0);
                        let mut vol = 1.0f32;
                        if !(fade < 0.0) && speed < fade {
                            vol = speed / fade;
                        }
                        host.motion_sound(self, a, snd as usize, to, vol);
                    }
                }
            }
            if flags & 2 != 0 && vel[1] < 0.0 {
                let e = inv_exp(vel[1] * drag);
                vel[1] += step * (acc[1] * e);
                vel[0] += acc[0] * step;
                vel[2] += acc[2] * step;
            } else {
                for k in 0..3 {
                    vel[k] += acc[k] * vel_step;
                }
            }
            let s = &mut self.anims[a].seq;
            for k in 0..3 {
                wrf(s, pc + 0x3C + 4 * k, vel[k]);
                wrf(s, pc + 0x48 + 4 * k, acc[k]);
            }
        }
        if flags & 0x100 != 0 {
            let o = pc + rd16(&self.anims[a].seq, pc + 0x76) as i16 as isize as usize;
            let s = &self.anims[a].seq;
            let r = vmul([rdf(s, o + 24), rdf(s, o + 28), rdf(s, o + 32)], step);
            let Some(cur) = host.rotation(n) else {
                self.refuse("OBJECT_MOTION spinning a node the host keeps no matrix for".into());
                return true;
            };
            let d = make_yxz_rot(r[1], r[0], r[2]);
            let q = quat_normalize(quat_mul(&cur, &d));
            host.set_rotation(n, q);
            let s = &mut self.anims[a].seq;
            for k in 0..3 {
                let v = rdf(s, o + 24 + 4 * k) + rdf(s, o + 12 + 4 * k) * step;
                wrf(s, o + 24 + 4 * k, v);
            }
        }
        if flags & 0x200 != 0 {
            let o = pc + rd16(&self.anims[a].seq, pc + 0x74) as i16 as isize as usize;
            let s = &self.anims[a].seq;
            let a2 = rdf(s, o + 8);
            let r = [a2 * delta[2], 0.0, -(a2 * delta[0])];
            if !self.roll(host, a, n, pc, r) {
                return true;
            }
        }
        if flags & 0x400 != 0 {
            let o = pc + rd16(&self.anims[a].seq, pc + 0x74) as i16 as isize as usize;
            let s = &self.anims[a].seq;
            let a2 = rdf(s, o + 8);
            let d = normalize([rdf(s, pc + 0x3C), rdf(s, pc + 0x40), rdf(s, pc + 0x44)]);
            let r = [step * (a2 * d[2]), 0.0, -(step * (a2 * d[0]))];
            if !self.roll(host, a, n, pc, r) {
                return true;
            }
            let s = &mut self.anims[a].seq;
            let v = rdf(s, o + 8) + rdf(s, o + 4) * step;
            wrf(s, o + 8, v);
        }
        if flags & 0x10000 != 0 {
            let o = pc + rd16(&self.anims[a].seq, pc + 0x78) as i16 as isize as usize;
            let Some(sc) = host.scale(n) else {
                self.refuse("OBJECT_MOTION scaling a node the host keeps no matrix for".into());
                return true;
            };
            let s = &self.anims[a].seq;
            let sc = vadd(sc, vmul([rdf(s, o + 24), rdf(s, o + 28), rdf(s, o + 32)], step));
            host.set_scale(n, sc);
            let s = &mut self.anims[a].seq;
            for k in 0..3 {
                let v = rdf(s, o + 24 + 4 * k) + rdf(s, o + 12 + 4 * k) * step;
                wrf(s, o + 24 + 4 * k, v);
            }
        }
        host.motion_after(self, pc);
        done
    }

    /// OBJECT_MOTION's roll: `cmd->rot.Add(&r, &cmd->rot)`, `node->SetRotation(&cmd->rot)` (the
    /// Euler angles into the matrix's 3x3 part).
    fn roll(&mut self, host: &mut dyn Host, a: usize, n: NodeId, pc: usize, r: [f32; 3]) -> bool {
        let s = &mut self.anims[a].seq;
        let rot: [f32; 3] = std::array::from_fn(|k| rdf(s, pc + 0x68 + 4 * k) + r[k]);
        for (k, x) in rot.iter().enumerate() {
            wrf(s, pc + 0x68 + 4 * k, *x);
        }
        let Some(mut m) = host.matrix(n) else {
            self.refuse("OBJECT_MOTION rolling a node the host keeps no matrix for".into());
            return false;
        };
        set_rotate(&mut m, rot);
        if !host.set_matrix(n, m) {
            self.refuse("OBJECT_MOTION rolling a node the host keeps no matrix for".into());
            return false;
        }
        true
    }

    /// `zAnimObjectMotionFromToTick`: the timing and the translation.
    fn from_to_tick(&mut self, host: &mut dyn Host, pc: usize, dt: &mut f32) -> bool {
        let a = self.cur_anim.unwrap();
        let b = &self.anims[a].seq;
        let flags = rd16(b, pc + 4);
        let node = b[pc + 6] as usize;
        let pos = rd16(b, pc + 0xC) as usize;
        let time = rdf(b, pc + 0x34);
        let Some(n) = self.get_node(host, a, node, false) else { return true };
        let mut step = *dt;
        let t = self.seq_f(0x14);
        let done;
        if !(step + t <= time) {
            done = true;
            step = time - t;
            *dt -= step;
        } else {
            *dt = 0.0;
            done = false;
        }
        let p = if pos != 0 { Some(pc + pos) } else { None };
        let to_node = p.is_some_and(|p| self.anims[a].seq[p] & 2 != 0);
        let s = &self.anims[a].seq;
        // the turn's goal: the record's, or (1) it after the start
        let quat = |o: usize| [rdf(s, pc + o), rdf(s, pc + o + 4), rdf(s, pc + o + 8), rdf(s, pc + o + 12)];
        let (qfrom, qto) = (quat(0x10), quat(0x20));
        let goal = if flags & 1 != 0 { gamez::chars::quat_mul(&qto, &qfrom) } else { qto };
        let so = rd16(s, pc + 0x30) as usize;
        let sc = |s: &[u8], o: usize| [rdf(s, pc + so + o), rdf(s, pc + so + o + 4), rdf(s, pc + so + o + 8)];
        if done {
            if flags & 0x200 != 0 && so != 0 {
                let (from, to) = (sc(s, 0), sc(s, 0xC));
                host.set_scale(n, if flags & 1 != 0 { [from[0] * to[0], from[1] * to[1], from[2] * to[2]] } else { to });
            }
            if flags & 0x40 != 0 {
                host.set_rotation(n, goal);
            }
            if (flags & 0x418 != 0 || to_node) && flags & 0x2000 == 0 {
                if let Some(p) = p {
                    let from = [rdf(s, p + 4), rdf(s, p + 8), rdf(s, p + 12)];
                    let to = [rdf(s, p + 0x10), rdf(s, p + 0x14), rdf(s, p + 0x18)];
                    let q = if flags & 1 != 0 { [from[0] + to[0], from[1] + to[1], from[2] + to[2]] } else { to };
                    host.set_position(n, q);
                }
            }
        } else if flags & 0x18 != 0 || to_node {
            if let Some(p) = p {
                let v = [rdf(s, p + 0x1C), rdf(s, p + 0x20), rdf(s, p + 0x24)];
                let c = host.position(n);
                host.set_position(n, [c[0] + v[0] * step, c[1] + v[1] * step, c[2] + v[2] * step]);
            }
        }
        if !done && flags & 0x40 != 0 {
            // CQuat::Slerp of the start towards the goal at the command's time
            let at = step + t;
            host.set_rotation(n, gamez::motion::slerp(&qfrom, &goal, at / time));
        }
        if !done && flags & 0x200 != 0 && so != 0 {
            if let Some(c) = host.scale(n) {
                let r = sc(&self.anims[a].seq, 0x18);
                host.set_scale(n, [c[0] + r[0] * step, c[1] + r[1] * step, c[2] + r[2] * step]);
            }
        }
        done
    }

    /// `VALVE_CMD_DATA::Compare` at `d`.
    fn valve_compare(&mut self, d: usize) -> bool {
        let a = self.cur_anim.unwrap();
        let b = &self.anims[a].seq;
        let r = rd32(b, d) as i32;
        let value = rd32(b, d + 4) as i32;
        let op = b[d + 8];
        let fl = b[d + 9];
        let v = if fl & 1 != 0 {
            self.arg_valve(a, r)
        } else if fl & 2 != 0 {
            self.get_valve(a, r)
        } else {
            self.refuse("a valve by pointer".into());
            None
        };
        let Some(v) = v else { return false };
        if let Some((_, why)) = self.unknown_valves.iter().find(|u| u.0 == v) {
            let why = why.clone();
            self.refuse(why);
            return false;
        }
        let x = self.valves[v].value;
        let mut c = value;
        if fl & 0x10 != 0 {
            let w = if fl & 4 != 0 {
                self.arg_valve(a, c)
            } else if fl & 8 != 0 {
                self.get_valve(a, c)
            } else {
                None
            };
            c = w.map_or(0, |w| self.valves[w].value as i32);
        }
        let c = c as u16;
        let (x32, c32) = (x as i32, c as i32);
        let set = |z: &mut Zanim, n: i32| {
            z.set_valve(v, n);
            true
        };
        match op {
            0 => true,
            1 => x != c,
            2 => x == c,
            3 => x > c,
            4 => x < c,
            5 => x >= c,
            6 => x <= c,
            7 => (x32 | c32) != 0,
            8 => (x32 & c32) != 0,
            9 => (x32 | !c32) != 0,
            10 => (x32 & !c32) != 0,
            11 => set(self, c32),
            12 => set(self, x32 + c32),
            13 => set(self, if x >= c { x32 - c32 } else { 0 }),
            14 => set(self, x32 * c32),
            15 => set(self, x32 | c32),
            16 => set(self, x32 & c32),
            17 => set(self, x32 | !c32),
            18 => set(self, x32 & !c32),
            _ => false,
        }
    }

    /// `zAnimUIMenuTick`.
    fn ui_tick(&mut self, host: &mut dyn Host, pc: usize, dt: &mut f32) -> bool {
        let a = self.cur_anim.unwrap();
        let b = &self.anims[a].seq;
        let node_ref = rd16(b, pc + 4) as usize;
        let (verb, arg) = (b[pc + 6], rd16(b, pc + 8));
        let rec = b[pc..pc + (rd32(b, pc) >> 18) as usize].to_vec();
        if node_ref != 0 {
            // GetCommandC2D: the anim refreshed, its node's 2D object
            self.refresh(host, a);
            if let Some(n) = self.get_node(host, a, node_ref, false) {
                if host.has_c2d(n) {
                    if let Some(done) = host.c2d_command(self, n, &rec) {
                        return done;
                    }
                }
            }
        }
        let _ = dt;
        // RunUICommand: the type cached at 0xA, else looked up by the verb's name and kept
        let mut ty = self.anims[a].seq[pc + 0xA];
        let v = self.name(a, verb as usize).map(<[u8]>::to_vec);
        if ty == 0 {
            let t = match &v {
                None => 232,
                Some(n) if n.is_empty() => 0,
                Some(n) => UI_COMMANDS
                    .iter()
                    .find(|(_, c)| c.as_bytes().eq_ignore_ascii_case(n))
                    .map_or(0, |c| c.0 as i32),
            };
            // 232 (no name: a 2D object's command whose node is not there) reads
            // UICommandTable[232], past the table's 208 records, then scans the table for id 232
            // and finds none: done, as the port's trace has it (`?(NA) -> done`)
            ty = t as u8;
            self.anims[a].seq[pc + 0xA] = ty;
        }
        let Some(&(_, handler)) = UI_COMMANDS.iter().find(|c| c.0 == ty) else {
            return true;
        };
        let g = self.name(a, arg as usize).map(<[u8]>::to_vec);
        self.ui_rec = rec.clone();
        match host.ui_command(self, Some(handler.as_bytes()), g.as_deref()) {
            Some(d) => d,
            None => {
                self.refuse(format!(
                    "UI command {handler}({:?}) in {:?}",
                    g.as_deref().map(String::from_utf8_lossy),
                    self.anim_name(a).map(String::from_utf8_lossy)
                ));
                true
            }
        }
    }

    /// `zAnimIfTick`.
    fn if_tick(&mut self, host: &mut dyn Host, dt: &mut f32) -> bool {
        let a = self.cur_anim.unwrap();
        self.nest_by(1);
        loop {
            self.cmd_next_by(8);
            if self.proc_expr(host, dt) {
                return true;
            }
            loop {
                self.cmd_next();
                if !self.cmd_valid() {
                    break;
                }
                let t = self.hdr_type();
                if t == ty::ELSE || t == ty::ELSEIF || t == ty::ENDIF {
                    let l = self.anims[a].seq[self.pc() + 4] as i32;
                    if l == self.nest_by(0) {
                        if t == ty::ENDIF {
                            self.nest_by(-1);
                        }
                        break;
                    }
                }
            }
            if !self.cmd_valid() || self.hdr_type() != ty::ELSEIF {
                return true;
            }
        }
    }

    /// `zAnimGoToEndIf`.
    fn goto_endif(&mut self) {
        let a = self.cur_anim.unwrap();
        loop {
            self.cmd_next();
            if !self.cmd_valid() {
                return;
            }
            if self.hdr_type() == ty::ENDIF {
                let l = self.anims[a].seq[self.pc() + 4] as i32;
                if l == self.nest_by(0) {
                    self.nest_by(-1);
                    return;
                }
            }
        }
    }

    /// `CZAnimExpression::ProcExpr`.
    fn proc_expr(&mut self, host: &mut dyn Host, dt: &mut f32) -> bool {
        let a = self.cur_anim.unwrap();
        let mut start = self.pc();
        let mut op = 0u8;
        let mut negate = false;
        let mut have = false;
        let mut result = false;
        let apply = |op: u8, a: bool, b: bool| match op {
            1 => !b,
            2 => a && b,
            3 => a || b,
            _ => false,
        };
        loop {
            if self.refused.is_some() {
                return false;
            }
            if self.hdr_type() != ty::EXPRESSION {
                if op != 0 {
                    let mut r = self.cmd_tick(host, dt);
                    if negate {
                        negate = false;
                        r = !r;
                    }
                    result = apply(op, result, r);
                    have = true;
                    op = 0;
                } else if !have {
                    result = self.cmd_tick(host, dt);
                    have = true;
                    if negate {
                        negate = false;
                        result = !result;
                    }
                } else {
                    self.set_pc(start);
                    return result;
                }
            } else {
                let token = self.anims[a].seq[self.pc() + 4];
                if token == 4 {
                    self.cmd_next();
                    let mut r = self.proc_expr(host, dt);
                    if negate {
                        negate = false;
                        r = !r;
                    }
                    if !have {
                        result = r;
                        have = true;
                    } else {
                        result = apply(op, result, r);
                        have = true;
                        op = 0;
                    }
                } else if token == 5 {
                    return result;
                } else if token == 1 {
                    negate = true;
                } else {
                    op = token;
                }
            }
            start = self.pc();
            self.cmd_next();
        }
    }

    /// The command being run: its anim's name, its sequence's index in the anim's data and its
    /// offset in the sequence (the trace's `<anim> <seq> <pc>`).
    pub fn cur_cmd(&self) -> Option<(String, usize, usize)> {
        let a = self.cur_anim?;
        let s = self.cur_seq?;
        let name = self.anim_name(a).map(|n| String::from_utf8_lossy(n).into_owned()).unwrap_or("?".into());
        let mut k = 0;
        let mut o = 0;
        while o < s {
            o += rd32(&self.anims[a].seq, o + 0xC) as usize;
            k += 1;
        }
        Some((name, k, self.pc() - s))
    }

    /// The current command's offset in its sequence.
    pub fn cur_pc_rel(&self) -> Option<usize> {
        Some(self.pc() - self.cur_seq?)
    }

    /// The anim a CALL_ANIMATION at `pc` of sequence `seq` of the anim so named calls (by its
    /// name in the anim's names).
    pub fn call_target(&self, anim: &[u8], seq: usize, pc: usize) -> Option<Vec<u8>> {
        let a = (0..self.anims.len()).find(|&a| self.anim_name(a) == Some(anim))?;
        let b = &self.anims[a].seq;
        let mut o = 0;
        for _ in 0..seq {
            o += rd32(b, o + 0xC) as usize;
        }
        let at = o + pc;
        if at + 8 > b.len() || rd16(b, at) != ty::CALL_ANIMATION {
            return None;
        }
        self.name(a, b[at + 7] as usize).map(<[u8]>::to_vec)
    }

    /// The offset of the anim's k-th sequence.
    fn seq_at(&self, a: usize, k: usize) -> Option<usize> {
        let b = &self.anims[a].seq;
        let mut o = 0;
        for _ in 0..k {
            if o + 0x1C > b.len() {
                return None;
            }
            let n = rd32(b, o + 0xC) as usize;
            if n == 0 {
                return None;
            }
            o += n;
        }
        (o + 0x1C <= b.len()).then_some(o)
    }

    /// Whether the anim's k-th sequence runs (its state 2-4).
    pub fn seq_running(&self, a: usize, k: usize) -> bool {
        self.seq_at(a, k).is_some_and(|o| running((rd32(&self.anims[a].seq, o + 4) >> 8) as u8))
    }

    /// `CZAnim::PauseSequence` for one sequence (the game's code pausing it by name: an AI script's
    /// own sequence when a response sequence starts, CAiSScript::ActivateSequence): its paused flag
    /// set when it runs; whether it did.
    pub fn pause_seq(&mut self, a: usize, k: usize) -> bool {
        let Some(o) = self.seq_at(a, k) else { return false };
        if !self.seq_running(a, k) {
            return false;
        }
        let b = &mut self.anims[a].seq;
        let w = rd32(b, o + 4) | 1;
        b[o + 4..o + 8].copy_from_slice(&w.to_le_bytes());
        true
    }

    /// Whether the anim's k-th sequence is paused.
    pub fn seq_is_paused(&self, a: usize, k: usize) -> bool {
        self.seq_at(a, k).is_some_and(|o| rd32(&self.anims[a].seq, o + 4) & 1 != 0)
    }

    /// `CZAnim::ActivateSequence` for one sequence (the game's code starting it by name):
    /// SeqSetState(2) unless it runs.
    pub fn start_seq(&mut self, a: usize, k: usize) {
        let Some(o) = self.seq_at(a, k) else { return };
        if self.seq_running(a, k) {
            return;
        }
        let (ca, cs) = (self.cur_anim, self.cur_seq);
        self.cur_anim = Some(a);
        self.cur_seq = Some(o);
        self.seq_set_state(2);
        self.cur_anim = ca;
        self.cur_seq = cs;
    }

    /// Lane ai7: the first of the anim's sequences named `name` that `pred` takes (CZAnimMain's loops by name over
    /// SeqFirst / SeqNext), its index.
    fn seq_named(&self, a: usize, name: &[u8], pred: impl Fn(&Self, usize) -> bool) -> Option<usize> {
        let mut k = 0;
        while let Some(o) = self.seq_at(a, k) {
            if self.name(a, rd16(&self.anims[a].seq, o) as usize) == Some(name) && pred(self, k) {
                return Some(k);
            }
            k += 1;
        }
        None
    }

    /// Lane ai7: `CZAnim::SequenceExists(name)`.
    pub fn seq_exists(&self, a: usize, name: &[u8]) -> bool {
        self.seq_named(a, name, |_, _| true).is_some()
    }

    /// Lane ai7: `CZAnim::SequenceRunning(name)`: one of the name runs.
    pub fn seq_running_named(&self, a: usize, name: &[u8]) -> bool {
        self.seq_named(a, name, |z, k| z.seq_running(a, k)).is_some()
    }

    /// Lane ai7: `CZAnim::PauseSequence(name)`: the first of the name that runs paused.
    pub fn pause_named(&mut self, a: usize, name: &[u8]) {
        if let Some(k) = self.seq_named(a, name, |z, k| z.seq_running(a, k)) {
            self.pause_seq(a, k);
        }
    }

    /// Lane ai7: `CZAnim::ResumeSequence(name)`: the first of the name's pause cleared.
    pub fn resume_named(&mut self, a: usize, name: &[u8]) {
        if let Some(o) = self.seq_named(a, name, |_, _| true).and_then(|k| self.seq_at(a, k)) {
            let b = &mut self.anims[a].seq;
            let w = rd32(b, o + 4) & !1;
            b[o + 4..o + 8].copy_from_slice(&w.to_le_bytes());
        }
    }

    /// Lane ai7: `CZAnim::StopSequence(name)`: each of the name's pause cleared up to the first that runs, which
    /// is stopped (SeqSetState(5)).
    pub fn stop_named(&mut self, a: usize, name: &[u8]) {
        let mut k = 0;
        while let Some(o) = self.seq_at(a, k) {
            if self.name(a, rd16(&self.anims[a].seq, o) as usize) == Some(name) {
                let b = &mut self.anims[a].seq;
                let w = rd32(b, o + 4) & !1;
                b[o + 4..o + 8].copy_from_slice(&w.to_le_bytes());
                if self.seq_running(a, k) {
                    let (ca, cs) = (self.cur_anim, self.cur_seq);
                    self.cur_anim = Some(a);
                    self.cur_seq = Some(o);
                    self.seq_set_state(5);
                    self.cur_anim = ca;
                    self.cur_seq = cs;
                    return;
                }
            }
            k += 1;
        }
    }

    /// Lane ai7: `CZAnim::ActivateSequence(name)`: the first of the name not running started (SeqSetState(2),
    /// m_anim_complete cleared).
    pub fn activate_named(&mut self, a: usize, name: &[u8]) {
        if let Some(k) = self.seq_named(a, name, |z, k| !z.seq_running(a, k)) {
            self.start_seq(a, k);
            self.anim_complete = false;
        }
    }

    /// Lane ai7: the anim's own state running (CZAnim::Running's first half; the particle sources are the host's).
    pub fn anim_running(&self, a: usize) -> bool {
        running(self.anims[a].state)
    }

    /// The anims' sequence a CALL_SEQUENCE at `pc` of sequence `seq` names (its index).
    pub fn call_seq_target(&self, a: usize, seq: usize, pc: usize) -> Option<usize> {
        let o = self.seq_at(a, seq)?;
        let b = &self.anims[a].seq;
        if o + pc + 8 > b.len() || rd16(b, o + pc) != ty::CALL_SEQUENCE {
            return None;
        }
        let name = self.name(a, b[o + pc + 4] as usize)?.to_vec();
        let mut k = 0;
        let mut x = 0;
        while x + 0x1C <= b.len() {
            if self.name(a, rd16(b, x) as usize) == Some(&name[..]) {
                return Some(k);
            }
            x += rd32(b, x + 0xC) as usize;
            k += 1;
        }
        None
    }

    /// Lane M17: an anim's node reference's word (`_zanim_node_ref`: parent, name, search, the light
    /// bits 22 and 30, created-here 23), None past its references.
    pub fn node_ref_word(&self, a: usize, i: usize) -> Option<u32> {
        self.anims.get(a)?.node_refs.get(i).map(|r| r.word)
    }

    /// The current sequence's `cmd_timer` (0x14).
    pub fn cmd_timer(&self) -> f32 {
        self.seq_f(0x14)
    }

    /// The scheduler's tasks' anim names.
    pub fn task_names(&self) -> std::collections::HashSet<String> {
        self.tasks
            .iter()
            .filter(|t| !t.remove)
            .filter_map(|t| self.anim_name(t.anim).map(|n| String::from_utf8_lossy(n).into_owned()))
            .collect()
    }

    /// The anims the scheduler's tasks of this name run, in the scheduler's order.
    pub fn task_anims(&self, name: &str) -> Vec<usize> {
        self.tasks
            .iter()
            .filter(|t| !t.remove && self.anim_name(t.anim).is_some_and(|n| n == name.as_bytes()))
            .map(|t| t.anim)
            .collect()
    }

    /// The anim's k-th sequence's command offset (`cmd_pc` less the sequence's start).
    pub fn seq_pc(&self, a: usize, k: usize) -> Option<usize> {
        let o = self.seq_at(a, k)?;
        Some(rd32(&self.anims[a].seq, o + 8) as usize - o)
    }

    /// `func_00270BE0(anim, chain)` (CZAnim::Pause with SOCOM II's flag): a running anim paused, the chain's too when
    /// asked; whether any was. (Running's particle half is the host's: the anim's own state here.)
    pub fn pause_chain(&mut self, a: usize, chain: bool) -> bool {
        let mut paused = false;
        if running(self.anims[a].state) {
            self.anims[a].paused = true;
            paused = true;
        }
        if chain && let Some(s) = self.anims[a].sibling {
            paused |= self.pause_chain(s, chain);
        }
        paused
    }

    /// `func_002709B0(anim, chain)` (CZAnim::Resume): the anim unpaused, the chain's too when asked; whether any runs.
    pub fn resume_chain(&mut self, a: usize, chain: bool) -> bool {
        self.anims[a].paused = false;
        let mut r = running(self.anims[a].state);
        if chain && let Some(s) = self.anims[a].sibling {
            r |= self.resume_chain(s, chain);
        }
        r
    }

    /// `func_002707C0`: a running anim stopped (the game's code: its owner's), off the scheduler.
    pub fn stop(&mut self, host: &mut dyn Host, a: usize) {
        self.stop_anim(host, a, false);
    }

    /// `func_00270960(anim, false)`: the anim stopped, and the one it chains to (`m_sibling_anim`).
    pub fn stop_sibling(&mut self, host: &mut dyn Host, a: usize) {
        self.stop(host, a);
        if let Some(s) = self.anims[a].sibling {
            self.stop(host, s);
        }
    }

    /// How many of the scheduler's tasks run an anim of this name.
    pub fn task_count(&self, name: &str) -> usize {
        self.tasks.iter().filter(|t| !t.remove && self.anim_name(t.anim).is_some_and(|n| n == name.as_bytes())).count()
    }

    /// Whether any anim is on the scheduler.
    pub fn busy(&self) -> bool {
        !self.tasks.is_empty()
    }
}

/// `CMatrix::ToEuler`: the rotation's angles (x, y, z); at the poles (|m21| >= 1) z folded into y.
pub fn to_euler(m: &[f32; 16]) -> [f32; 3] {
    let s = m[9] as f64;
    if s.abs() < 1.0 {
        [((-s) as f32).asin(), m[8].atan2(m[10]), m[1].atan2(m[5])]
    } else {
        // -SIGN(1.5707964, s): |a| with s's sign, negated
        let sg = if (s as f32) >= 0.0 { 1.5707964f32 } else { -1.5707964f32 };
        [-sg, (-m[2]).atan2(m[0]), 0.0]
    }
}

/// The commands that steer the sequence (its conditions, loops, calls and nesting): never fed.
fn flow(ty: u16) -> bool {
    matches!(
        ty,
        ty::IF
            | ty::ELSEIF
            | ty::ELSE
            | ty::ENDIF
            | ty::LOOP
            | ty::WHILE
            | ty::END_WHILE
            | ty::BREAK
            | ty::EXPRESSION
            | ty::CALL_ANIMATION
            | ty::STOP_ANIMATION
            | ty::PAUSE_ANIMATION
            | ty::RESUME_ANIMATION
            | ty::INVALIDATE_ANIMATION
            | ty::CALL_SEQUENCE
            | ty::STOP_SEQUENCE
            | ty::VALVE
            | ty::VBIT
            | ty::VWATCH
    )
}

/// The commands registered with a tick function.
fn has_tick(ty: u16) -> bool {
    ty != ty::EXPRESSION
}

/// `UICommandTable` (zanim_menu.cpp, the image's 0x3DD4D0): each record's id and name, in order (a
/// zero record ends it).
pub const UI_COMMANDS: [(u8, &str); 207] = [
    (1, "SetMission"),
    (2, "IsMissionSuccessful"),
    (3, "ChooseEquipment"),
    (4, "ChoosePrimary"),
    (5, "ChooseSecondary"),
    (6, "ChooseEquip1"),
    (7, "ChooseEquip2"),
    (8, "ChooseEquip3"),
    (9, "UpdateSelItemValves"),
    (10, "ChooseDefaultEquipment"),
    (11, "RemoveEquipment"),
    (12, "IsEquipmentSelected"),
    (13, "SwitchMenu"),
    (14, "PopUpDialog"),
    (15, "KillPopUp"),
    (16, "ActivateButton"),
    (17, "ClearGameState"),
    (18, "GetTextInput"),
    (19, "EnableButton"),
    (20, "DisableButton"),
    (21, "StoreOptions"),
    (22, "InitOptions"),
    (23, "PlayMPEG"),
    (24, "IsTerrorist"),
    (25, "SwitchSides"),
    (31, "SendChatText"),
    (75, "VCButton"),
    (26, "ToggleAutoMessages"),
    (27, "SetFilters"),
    (28, "ReadyToLoad"),
    (29, "SetMenuState"),
    (32, "IsSessionMaster"),
    (33, "InitNetwork"),
    (34, "UnInitNetwork"),
    (35, "ConnectToGameServer"),
    (73, "JoinGameServer"),
    (36, "DisconnectFromGameServer"),
    (37, "LobbyRegister"),
    (38, "GetAcctInfo"),
    (39, "LobbyLogin"),
    (41, "RefreshGameList"),
    (42, "RefreshRoomList"),
    (43, "RefreshRoomPlayerList"),
    (44, "CreateMPGame"),
    (45, "JoinMPGame"),
    (74, "CheckJoinMP"),
    (46, "MediusEnabled"),
    (40, "LobbyLogout"),
    (84, "LobbyBailout"),
    (47, "JoinMPRoom"),
    (48, "SendMediusChat"),
    (49, "GetMediusAnnouncements"),
    (50, "CreateClan"),
    (51, "DisbandClan"),
    (52, "IsMemberOfClan"),
    (53, "IsLeaderOfClan"),
    (54, "GetClan"),
    (55, "IsMemCardInserted"),
    (56, "IsMemCardFormatted"),
    (57, "IsSpaceForSaveGameFile"),
    (58, "FormatMemCard"),
    (59, "DoesSlotHaveGame"),
    (60, "LoadSavedGame"),
    (61, "SaveSavedGame"),
    (62, "ListSavedGames"),
    (63, "LoadConfig"),
    (64, "SaveConfig"),
    (65, "MC_ChDir"),
    (66, "MC_ChPort"),
    (67, "MC_ChSlot"),
    (68, "MC_Exists"),
    (69, "MC_MkDir"),
    (70, "MC_CreateIconFiles"),
    (71, "ReplayMission"),
    (72, "CloseAndSwitch"),
    (76, "InvitePlayerToClan"),
    (77, "RevokeInvite"),
    (78, "RemovePlayerFromClan"),
    (79, "GetInvitedPlayers"),
    (80, "GetClanRoster"),
    (81, "SendClanMessage"),
    (82, "IsClanChallengeGame"),
    (83, "AdvanceMPMission"),
    (85, "CheckMyInvites"),
    (86, "HaveBeenBannedFromGame"),
    (87, "GameStatePopCommand"),
    (88, "SetDefaultMenuScreen"),
    (89, "BanSelfFromGame"),
    (90, "ChangeCharacterType"),
    (93, "GetNumSavedGames"),
    (94, "RefreshGamePlayerList"),
    (91, "QuitClan"),
    (92, "GetLadderInfo"),
    (95, "TestUIVar"),
    (96, "SetControllerConfig"),
    (97, "AbortLoad"),
    (98, "ForceMPLaunch"),
    (99, "CheckForcedLaunch"),
    (100, "IsNetwork"),
    (101, "SetPlayerDescription"),
    (102, "UpdateClanStats"),
    (103, "NotOnCorrectClanTeam"),
    (104, "IsSwitchTeamsOK"),
    (105, "NetCnfInit"),
    (106, "NetCnfUninit"),
    (107, "NetCnfOpen"),
    (108, "NetCnfClose"),
    (109, "NetCnfCurrCombo"),
    (110, "NetGetInterfaceList"),
    (111, "NetCnfSelectCombo"),
    (112, "ForceMediusStatusReport"),
    (113, "AcceptInvitation"),
    (114, "DeclineInvitation"),
    (115, "TransferLeadership"),
    (116, "PasswordSecurity"),
    (117, "SetTtySpeedFactor"),
    (118, "SetCounterSpeedFactor"),
    (119, "SetMPMissionSeq"),
    (120, "SetStickPreset"),
    (121, "RebootIOP"),
    (122, "GameHasPassword"),
    (171, "GameHasSpectatorPassword"),
    (123, "NetCensorText"),
    (124, "ClanHasInvitations"),
    (125, "SwitchProgressiveVideo"),
    (126, "CheckVideoMode"),
    (127, "StopAllSounds"),
    (128, "FadeAllSounds"),
    (129, "SysPostInit"),
    (130, "HasClanInvitations"),
    (131, "SysLoadIRX"),
    (132, "FlushMenuHistory"),
    (133, "InvitePlayerToClanWithArg"),
    (134, "PlayMPEGNoFade"),
    (135, "VagStreaming"),
    (136, "BackgroundMPEG"),
    (137, "AutoAim"),
    (138, "GetClanMessages"),
    (139, "PruneUIVarSpaces"),
    (140, "GetUsagePolicy"),
    (141, "MC_Changed"),
    (142, "DoAllSelCharsHaveWeapon"),
    (143, "ChooseDefaultEquipmentOnly"),
    (144, "ClearUIVar"),
    (145, "UpdateMpFinalStatsUiVars"),
    (146, "CleanupMissionMemory"),
    (147, "CheckTeamStatus"),
    (148, "SelectLocale"),
    (149, "DMEInit"),
    (150, "MediusInit"),
    (151, "GetServerList"),
    (152, "LobbyConnect"),
    (153, "LobbyDisconnect"),
    (154, "UpdateAcctInfo"),
    (155, "UpdateServerInfo"),
    (156, "ClanGameClosed"),
    (157, "GetFriendsList"),
    (158, "RemoveFriend"),
    (159, "GetLeaderMessages"),
    (160, "ModifyClanMessage"),
    (161, "DeleteClanMessage"),
    (162, "GetClanRanking"),
    (163, "AddFriend"),
    (164, "GetFriendInfo"),
    (165, "GetIgnoreList"),
    (166, "RemoveFromIgnore"),
    (167, "AddToIgnore"),
    (168, "ConfirmFriend"),
    (169, "RejectFriend"),
    (170, "AddFriendDirectly"),
    (172, "GetGameInfo"),
    (173, "GetPlayerInfo"),
    (174, "GetClanMemberInfo"),
    (175, "GetMUISPersonaInfo"),
    (176, "DeleteMUISPersona"),
    (177, "CompareValues"),
    (178, "MUISPersonaExists"),
    (179, "GetAvailableMPMissions"),
    (180, "DoAllSelCharsHaveEquip1"),
    (181, "DoAllSelCharsHaveEquip2"),
    (182, "DoAllSelCharsHaveEquip3"),
    (183, "HostLANGame"),
    (184, "ClanGameSwapSides"),
    (185, "CanJoinRoom"),
    (186, "CharacterProfile"),
    (187, "SuspendMenuInput"),
    (188, "GetMissionInformation"),
    (189, "CopyUIVar"),
    (190, "CanInviteMorePlayersToClan"),
    (191, "ClearCareerStats"),
    (192, "GameRejectsRank"),
    (194, "SetCareerStatsUIVars"),
    (193, "IsControllerConnected"),
    (195, "DownloadPatch"),
    (196, "DeletePatch"),
    (197, "VerifyPatchLevel"),
    (198, "RemoveNonSuppressionMaps"),
    (199, "DNASAuthenticate"),
    (200, "SetScreenOrigin"),
    (201, "DoAllSelCharsHaveLockedEquip1"),
    (202, "DoAllSelCharsHaveLockedEquip2"),
    (203, "DoAllSelCharsHaveLockedEquip3"),
    (204, "IsMemcardSaveOK"),
    (205, "HardDriveOperation"),
    (206, "GetFriendInvitations"),
    (207, "CanCharactersSelectUIWeapon"),
    (208, "InitializeOnlineArmory"),
];
