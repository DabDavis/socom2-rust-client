//! Lane pplayer: the player SEAL's frame closed on itself -- [`Player::tick`] runs the chain the
//! staged runners (`crate::mrun`, `crate::step`) hold to the record piece by piece, but with every
//! input the player's own state or the pad:
//!
//! - `CPad::Tick` (`crate::pad`) and `CSealCtrl::ThrottlesPreTick` (`crate::ctrl`) on the pad's
//!   bytes; the stance button (`crate::stance`) on its KEY_STATE and pressure;
//! - `CZSealBody::PreTick` (seal.cpp 0x5521E0: UpdateStance with OKToStand's and func_0054D620's
//!   rays cast here, the peek's step, WeaponsTick, the throttle cuts);
//! - `CZSealBody::Tick` (seal.cpp: the anim step, Tick_0 with the pose, Tick's turn `m_velR.y =
//!   turn_maxRate * m_23c`, func_00576860's run-down, ComputeNextPosition -- `m_next_quat`,
//!   `m_next_velw = m_next_quat.Apply(m_velM)`, `m_f44`, the foot pin, `cnp_tail`);
//! - `CZSealBody::PostPreTick` (seal.cpp 0x54AA30: the delayed probes off the posed parts,
//!   `crate::ppt`, through the world's batch);
//! - `CZSealBody::PrePostTick` (seal.cpp: func_005483D0's step, `crate::step`, its end -- the
//!   node set to `m_gunner_pos` (its height func_0059AFD0's), `m_quat = m_next_quat`, `m_velW =
//!   m_next_velw`; func_005B0840's ground probe queued; OrientParts and func_00548090's tilt);
//! - `CZSealBody::PostTick` (func_005B0800's batch, func_005B0420's ground answer with
//!   func_0059AD30 and func_0054A8B0 -- `m_alt`, `m_last_altitude`, `m_1100`, the node's height).
//!
//! What it holds from its seed (`Player::seed`, a record's frame) and does not compute -- the
//! gap, each refused when the frame would need it to change: the kit (the item, the weapon, the
//! weapon-up's weight: no swap, reload or shot), the look and lean and recoil (`Look`), the gate
//! (menu state, zoom: no pause menu or scope), the cut's `m_1368`/`m_f7c`/carry/ladder, the peek's
//! `m_desiredStance` (no d-pad), the jump (refused when asked), the wall step's ray (refused when the
//! aim's points are set), the water.
//!
//! (lane pplayer6) From a mission start (`Player::start`, `gate_computed`) the gate
//! ([`constructed_gate`]: the zoom buttons refused), the cut's held fields ([`constructed_cut`]), the
//! look's flags (UpdateLODFlags' own, the constructor's look) and the wall step's / foot pin's
//! m_interp1, m_animate_footsteps, m_is_turning and m_weapon_id are computed; still the template's:
//! m_recoilParam's start, the weapon-up's sequence where no kit weapon-up is traced, the aim's points
//! where the aim does not run, and the template's first tick itself. While the body does not tick
//! (the game paused, the controllers off) the controller's PreTick is not run.
//!
//! (lane pplayer7) [`Player::created`] needs no record at all: the player before its first tick as
//! its creation and the mission's start leave it (the kit [`crate::kit::Kit::created`], the setup
//! [`Setup::load_created`]); the first tick is then the record's frame 0, bit for bit on every record.

use crate::body::{Quat, Vu0};
use crate::collide::{Collide, Hit, Set};
use crate::machine::{Body, Ctx, Env};
use crate::material::Materials;
use crate::mrun::{FallDyn, PoseEnv, PoseState};
use crate::record::{self, ib};

type P = [f32; 3];
type R<T> = Result<T, &'static str>;

/// The run's constants: the machine's context, the layout, dynamics.rdr's values, the materials,
/// the OVL1/OVL2 numbers the chain reads.
pub struct Statics<'a> {
    pub cx: &'a Ctx<'a>,
    pub layout: crate::ctrl::Layout,
    pub aim: crate::ctrl::AimLimits,
    pub dy: crate::step::Dyn,
    pub fall: FallDyn,
    pub mats: &'a Materials,
    /// dynamics.rdr's `turn_maxrate`.
    pub turn_rate: f32,
    /// `data_003F3430` (OVL1): the foot pin's spot along the foot.
    pub along: Option<f32>,
    /// `data_0064FCE8` (OVL2): the forward probe's stretch.
    pub fwd_scale: f32,
    /// The x span of each item's gear part's box (`m_item_gear[m_item].m_part->m_node->GetBBox()`:
    /// the kit's weapon model hung there), by `m_item` (1 the rifle, 2 the pistol): func_0054E8F0's
    /// wall-step ray reaches twice it ahead. `None` refuses the ray.
    pub item_box_w: [Option<f32>; 3],
    /// `data_003DF1C8` (OVL1, a byte): func_005B0420 with no ground puts the SEAL back on its last
    /// ground (else keeps the ground where it stands).
    pub back_on_ground: bool,
    /// The kit's weapon models' aim and fire points (`crate::aim::Points`): PrePostTick's
    /// UpdateAimParams (`m_curr_firepos`, which the next frame's probes reach by). `None` keeps the
    /// seed's.
    pub points: Option<crate::aim::Points>,
    /// Lane pplayer2: the kit's weapon list (zweapon.rdr's, `crate::kit::KitWeapon`) and the
    /// layout's SwapWeapon1, SwapWeapon2, Fire and Reload buttons. Empty: the kit is not run (held
    /// from the seed, as before).
    pub kit_weapons: &'a [crate::kit::KitWeapon],
    pub kit_buttons: Option<[u8; 4]>,
    /// (lane pplayer3) theCharacterDynamics' aim limits (`crate::aim::Limits`): WeaponsTick's
    /// UpdateAimDir and the camera's SetAimPointW. `None`: the aim not run (held from the seed).
    pub aim_lim: Option<crate::aim::Limits>,
    /// (lane pplayer8) the zoom's inputs: the mission's view preferences (mission.rdr's
    /// weapon_overrides) and the world's `NightMission` (`crate::zoom`).
    pub zoom_prefs: crate::zoom::Prefs,
    pub night: bool,
    /// (lane aibody2) the look's tables and the prone look's anim 82 (an AI body's Tick_0 look); `None` refuses it.
    pub look_tables: Option<&'a crate::pose::LookTables>,
    pub prone: Option<&'a gamez::motion::Common>,
    /// (lane ai4) theCharacterDynamics' m_maxBlinkRate and m_maxBlinkAngle (dynamics.rdr's max_blink_rate/_angle in
    /// degrees, else the image's 300 deg/s and -34 deg): CBlink::Blink's look
    pub blink: (f32, f32),
}

/// Lane pplayer2: what the kit's controller and its shot read -- a record's `W` lines' `tr`/`ws`
/// groups when fed. (lane pplayer5) Each `None` is computed here: m_258's bit 0 ([`Player::m258`]),
/// the scope (`IsZoomed() && !IsUsingBinocs()` = the gate's scope), m_aim_point_valid and
/// func_005DEE90 (`m_aim_dir . m_aim_goal`, when the aim runs) -- all but m_targetSum (the player's
/// targets seen, CSealCtrl::SensorTick's count of the enemies flagged 0x200: the perception's rays and
/// visibility, the AI's, not computed here): `None` refuses where the controller reads it (the trigger
/// up, no grenade, no scope). The default: everything computed, m_targetSum refused, no infinite
/// ammunition.
#[derive(Clone, Copy, Debug, Default)]
pub struct FireFeed {
    /// m_258's bit 0 at PreTick (the weapon state's) and at the kit's Tick (the shot's).
    pub may_fire: Option<bool>,
    pub tick_may_fire: Option<bool>,
    pub target_sum: Option<u32>,
    pub scoped: Option<bool>,
    pub aim_valid: Option<bool>,
    pub aim_dot: Option<f32>,
    pub infinite: bool,
}

/// (lane n50) HandleBloodDrip's inputs and state: `m_blooddriptexhandles`' count (decals.rdr's BLOOD_DRIP_DECALS entries
/// whose TEXTURENAME resolves: InitDecalHandles) and `m_blooddriptimer` (CZSealBody 0x214, the constructor's 0).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BloodDrip {
    pub textures: usize,
    pub timer: f32,
    /// the decals applied (ApplyDecal is not modelled: counted)
    pub drips: usize,
}

/// `m_last_altitude`: the ground the SEAL stands on (its polygon's flag word, 0 for none; its first
/// word, the region the next probe searches).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ground {
    pub pos: P,
    pub norm: P,
    pub flags: u32,
    pub region: u32,
}

/// The pose's flags the chain holds from the seed (Tick_0's look and lean, the recoil's kick).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub animate_me: bool,
    pub interpolate: bool,
    pub lean: bool,
    pub recoil_on: bool,
    pub recoil: f32,
    pub look_dir: P,
    pub look_done: bool,
}

/// (lane pplayer9) `hackPitchFactor` and `CSealCtrl::m_bobbing1stperson_enabled` as the image's data
/// holds them (1.0, 1: OVL1 0x3DF198, 0x3DF190): what a run that never stores the options screen
/// (UIStoreOptions) plays with -- the DEPLOY path does not.
pub const IMAGE_OPTIONS: (f32, bool) = (1.0, true);

/// One frame's input: the pad as CPad::Tick reads it.
#[derive(Clone, Debug)]
pub struct Input {
    /// (lane pplayer9) The options the controller reads (`hackPitchFactor`, the first-person
    /// bobbing; a record's `O` line): `None` refuses a pitch stick and a first-person bob.
    pub options: Option<(f32, bool)>,
    /// The sticks' bytes (right x, right y, left x, left y as the pad sends them).
    pub raw: [u8; 4],
    /// Each button's KEY_STATE (0 up, 1 pressed, 2 down, 3 released), by the pad's index.
    pub state: Vec<u8>,
    /// The stance button's pressure (`m_held[6]`, 0..1).
    pub held: f32,
    pub dt: f32,
    /// The controller's PreTick ran (`m_doPostTick`): false while the mission holds the player.
    pub ticks: bool,
    /// The controllers' switch (`CSealCtrl::SetEnabled`: off under a mission camera).
    pub switch: bool,
    /// PickVariant's draws for PreTick and Tick (the world's `rand()` stream, not the player's):
    /// a record's, or `None` for the live stream in [`Player::rand`].
    pub draws: Option<[crate::machine::Draws; 2]>,
    /// The other SEALs' sets in the world's two batches the player's sets go in (GetIntersectBatch
    /// answers a set by its companions too: the record's s8-stance-1 frame 1002 ground probe hits
    /// alone and misses in its batch), with the player's place among them: PostPreTick's delayed
    /// probes (`probes`, the player's sets in at the place in order) and func_005B0800's ground
    /// probes (`down`). Empty: the player's alone (no other SEAL simulated).
    pub probes: (Vec<Set>, usize),
    /// The game's menu state (`CSealCtrl::m_menustate`: the pause menu's, the HUD's), `None` the
    /// last one's.
    pub menu: Option<i32>,
    pub down: (Vec<Set>, usize),
    /// The kit's inputs from the world (`FireFeed`).
    pub fire: Option<FireFeed>,
    /// `m_action_selection`: the actions the world offers the SEAL (doors, ladders, ...: the
    /// actions.rdr's, not run here); 0 none.
    pub action_selection: u32,
    /// (lane pplayer3) The camera's CheckDIShoot after every entity's tick: its SetAimPointW calls
    /// (the reticle's point, its normal, keep) -- the world's (a record's `Ap` lines after the `e`
    /// line); `None`: none made (live: the reticle not cast here).
    pub aim_points: Option<Vec<(Option<P>, Option<P>, bool)>>,
    /// (lane pplayer5) The camera's direction (its matrix's row 2) for `aim_points`' UpdateAimDir
    /// (the prone aim's attainability reads it with m_1344): a record's `Ac` line's; `None` refuses
    /// a prone SEAL's still aim there.
    pub aim_cam_z: Option<P>,
    /// (lane pplayer4) The reticle cast here: the camera's CheckDIShoot (`crate::shoot`) from the
    /// camera this frame (`ShootCam`), its SetAimPointW calls computed -- taken when `aim_points` is
    /// `None`.
    pub shoot: Option<ShootCam>,
    /// (lane ai9) An AI-driven SEAL (CSealCtrlAi): its controller's `m_throttle` after its PreTick's ramp and
    /// the stance its PostTick's DoSetStance asked (`m_desiredStance`), in place of the pad's ThrottlesPreTick
    /// and the stance button. The body's tick (CZSealBody) is the same class for the player and an AI.
    /// (lane ai10) and the controller's m_fudge_velM (ComputeNextPosition's: PathFollowTick's push).
    pub ai: Option<([f32; 4], Option<i32>, [f32; 3], [f32; 3])>,
    /// (lane aibody2) An AI SEAL's `m_look` as its controller left it this frame when the controller wrote it
    /// (CLook::SetDir / SetDefaultLookParams: ScanTick's, lane ai15's) -- `None`, the body's own (LookTick's) kept.
    pub ai_look: Option<crate::pose::LookState>,
    /// (lane aibody2) An AI SEAL's aim as Tick_0's PitchAnim reads it (IsAi's branch: GetAP/GetFP, m_1464,
    /// the aim goal -- the controller's); `None` refuses PitchAnim when the weapon is up.
    pub ai_pitch: Option<crate::pose::AiPitch>,
    /// (lane aiframe1) The AI's controller stopped after its PreTick (StopThrottles in the walk: a film's
    /// SetAiEnabled(false)): `ai`'s throttles are PreTick's; PrePostTick's footstep reads m_throttle zeroed.
    pub ai_stopped: bool,
    /// (lane ai8) ComputeNextPosition's tail for an AI that pushes: `m_do_aimap_collide` on, its off-map bit clear and
    /// its alert stamp's bit 0 clear (the caller's tests) -- the AI map's repel on `m_gunner_pos` from the SEAL's
    /// m_mapLoc (UpdateAiMapLoc's at entity_pre_tick), capped; `None` asks none.
    pub ai_repel: Option<AiRepel>,
}

/// (lane ai8) The AI map's repel the step asks (`Input::ai_repel`): `CAiMaps::GetCellRepelParams(m_mapLoc,
/// &m_gunner_pos, data_0064FD18, ...)`, the push scaled to data_0064FD20 when longer.
#[derive(Clone, Copy, Debug)]
pub struct AiRepel {
    pub cell: crate::aimap::RepelCell,
    pub range: f32,
    pub cap: f32,
    /// the AI's alert stamp known (its controller's words carried): a push on an unknown stamp refuses
    pub known: bool,
    /// (lane n50) the stamp's bit 0 as the frame's start left it: the gate when the caller does not give the one
    /// CollidePlayers' raises leave inside PrePostTick (`Mid::repel_bit0`)
    pub bit0: bool,
}

/// (lane pplayer4) The world camera's `m_mid_plane` as LoadWorld leaves it: tag_CAMERA_PARAMS' word
/// 11 (the `cameras` key read over the constructor's), the constructor's 300 with no key; `None` for a
/// key shorter than the read. The game changes it after: the mission ZAnim's CAMERA_PARAMS commands
/// (clip / clip_all) and SeeFarther (the scope's zoom) -- a caller that runs neither must say so.
/// (lane ai13) A tick split at CollidePlayers (the scheduler's "body_collide_tick", between every SEAL's
/// entity_tick -- ComputeNextPosition's motion `m_f44` set -- and any entity_preposttick): `Done` a tick
/// that ends before it (the controllers off), `Mid` the tick's state there.
pub enum Half {
    Done(Frame),
    Mid(Box<Mid>),
}

/// (lane pplayer18) A tick split after its PreTick (entity_pre_tick): `Done` a frame that ends there (the controllers
/// off at PreTick), `Pre` the state for the Tick.
pub enum PreHalf {
    Done(Frame),
    Pre(Box<PreMid>),
}

/// (lane pplayer18) The tick's state after PreTick.
pub struct PreMid {
    out: Frame,
    g: record::Gate,
    feed: FireFeed,
    hips: Option<P>,
    head: Option<P>,
    body_dead: bool,
}

/// (lane ai13) The tick's state at CollidePlayers.
pub struct Mid {
    out: Frame,
    f44: P,
    feed: FireFeed,
    g: record::Gate,
    f50: f32,
    next_quat: crate::body::Quat,
    next_velw: P,
    vel_r: P,
    ibits: u32,
    top: crate::blend::Blend,
    wlin: Option<f32>,
    /// m_altitude_characters as CollidePlayers left it (false when it did not run: SetCollisionBits)
    pub alt_chars: bool,
    /// no other SEAL's body box reaches this one's down probe (the caller's, with the collide)
    pub chars_far: bool,
    /// (lane ai14) the other SEALs' bodies posed for the collision (`crate::aipose::char_node`) as the down probes'
    /// batch meets them -- every SEAL's as the last frame's end left them (the PostTick batch runs before any
    /// SEAL's SetPosition: hitbox_record's early rays) -- this SEAL's own left out (its set's m_Node marks the
    /// set done for its whole tree). The caller's, when `alt_chars` and not `chars_far`; None refuses then.
    pub chars: Option<Vec<gamez::node::Node>>,
    /// (lane n50) for each of `chars`, whether its SEAL is down or dead (m_state 2 or 8): SealProcessAltitude stands
    /// only on such a SEAL's parts
    pub chars_stand: Vec<bool>,
    /// (lane pplayer16) the body dead at PreTick: its Tick returned early (m_f40 0), PrePostTick returns at once
    pub dead: bool,
    /// (lane n50) the AI's stamp bit 0 as this PrePostTick's CollidePlayers left it (its own meetings and those earlier
    /// SEALs' raised on it this frame, func_00558440): the repel's gate, read after them (seal.cpp's func_005483D0).
    /// The caller's; None takes `AiRepel::bit0`
    pub repel_bit0: Option<bool>,
}

pub fn world_mid_plane(world: &gamez::world::World) -> Option<f32> {
    match &world.camera {
        Some(Ok(p)) => Some(f32::from_le_bytes(p[44..48].try_into().unwrap())),
        Some(Err(())) => None,
        None => Some(300.0),
    }
}

/// (lane pplayer4) What the camera hands CheckDIShoot (`CZSealBody::CheckDIShoot(from, mat)`), and
/// the options it reads: the eye and matrix (`sim::camera`'s, or a record's `Ac` line), the far
/// plane `m_mid_plane`, theNetwork+1, `_AutoAim` (the pause menu's option), `GetCurReticule()`.
#[derive(Clone, Copy, Debug)]
pub struct ShootCam {
    pub from: P,
    pub mat: [f32; 16],
    pub mid_plane: f32,
    pub net: bool,
    pub auto_aim: bool,
    pub reticule: i32,
    /// func_005AB1C0's answer when the assist is asked (the target's point or none: a record's `Aa`
    /// line); `None`: not known -- the assist asked refuses. The viewer computes it (`check_di_shoot_with`).
    pub assist: Option<Option<P>>,
}

/// (lane n5) The shared stream ([`Player::stream`]) on a phase's live draws.
fn attach_stream(cx: &crate::machine::Ctx, stream: &Option<std::rc::Rc<std::cell::RefCell<crate::machine::Stream>>>) {
    if let Some(d) = cx.draws.borrow_mut().as_mut().filter(|d| d.live.is_some()) {
        d.stream = stream.clone();
    }
}

impl Input {
    /// A frame of a live pad: every phase runs.
    pub fn live(raw: [u8; 4], state: Vec<u8>, held: f32, dt: f32) -> Input {
        Input { raw, state, held, dt, ticks: true, switch: true, draws: None, probes: (vec![], 0), down: (vec![], 0), menu: None, fire: None, action_selection: 0, aim_points: None, aim_cam_z: None, shoot: None, options: Some(IMAGE_OPTIONS), ai: None, ai_look: None, ai_pitch: None, ai_stopped: false, ai_repel: None }
    }
}

/// What a phase leaves, for the comparison with the record's lines.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snap {
    pub pos: P,
    pub quat: [f32; 4],
    pub vel_m: P,
    pub vel_w: P,
    pub st: i32,
    pub sthr: P,
    /// (lane n30) The node's z row while the node holds a matrix of its own (`node_m`: a teleport's, until the next
    /// PrePostTick rebuilds it from the quaternion) -- what UpdateLocalSeal's heading reads (`m_node->m_20`); None: the
    /// quaternion's.
    pub node_z: Option<[f32; 3]>,
}

/// A frame's account: each phase's snapshot (a after PreTick, b after Tick, d after PrePostTick, e
/// at the end), the controller's throttles, the step's and the ground's values.
#[derive(Clone, Debug, Default)]
pub struct Frame {
    /// (lane aibody14) func_00550A80's reading at PrePostTick's start (`aievent::foot_range`'s inputs): the controller's
    /// throttles 0 and 1, m_velW (the LAST frame's m_next_velw: func_005483D0 writes it after), and the soil --
    /// m_last_altitude's polygon's MaterialEx (its raw material byte, the first past the table) STEALTH_FACTOR, None
    /// with no polygon. Held by tests/foot_record.rs (phase c of the frame before the Q line's).
    pub foot: ([f32; 2], P, Option<f32>),
    /// (lane ai14) the down probe asked with the bodies near in its batch (`Mid::chars`): the set as asked (no hits)
    /// and the hits it met, each (point's bits, node name) -- for the caller to ask again on the frame's end bodies
    pub down_chars: Option<(Set, Vec<([u32; 3], Vec<u8>)>)>,
    pub thr: [f32; 4],
    pub desired_state: i32,
    pub a: Option<Snap>,
    pub b: Option<Snap>,
    pub d: Option<Snap>,
    pub e: Snap,
    /// ComputeNextPosition's: m_velR, m_next_quat, m_next_velw, m_f44 (before PostPreTick).
    pub vel_r: P,
    pub next_quat: [f32; 4],
    pub next_velw: P,
    pub f44: P,
    /// PostPreTick's probes (tail, tip).
    pub rays: Vec<(P, P)>,
    /// (lane pplayer4) The camera's CheckDIShoot when cast here (`Input::shoot`).
    pub shoot: Option<crate::shoot::Out>,
    /// (lane pplayer4) PostPreTick's probes this frame were a prone strafe's / a roll's.
    pub ppt_strafe: bool,
    pub ppt_roll: bool,
    /// `m_gunner_pos` after the step, `m_alt` after PostTick, the ground probe's tail and mask.
    pub gunner: P,
    pub m_alt: f32,
    pub down: Option<(P, u32)>,
    /// The record's PickVariant draws not met as the port made them (a pick differing, draws left).
    pub draws_diff: Option<String>,
    /// (lane pplayer5) The fire inputs as this side computed them, whether fed or not: m_258's bit 0
    /// at the controller's PreTick and at the kit's Tick, func_005DEE90 (the aim's direction against
    /// its goal) and m_aim_point_valid at the kit's Tick (`None`: the aim not run).
    pub may_fire: [Option<bool>; 2],
    pub aim_dot: Option<f32>,
    pub aim_valid: Option<bool>,
    /// (lane pplayer6) `m_interp1` at ComputeNextPosition (Tick's last: the b line's).
    pub interp1_cnp: f32,
    /// (lane hud4) What the kit's TickReticule reads (CZKit::Tick's first call, PrePostTick's kit
    /// Tick): `None` when the kit's Tick did not run.
    pub ret_in: Option<RetIn>,
    /// (lane hud4) `m_burst_count` at each CZKit::Recoil this frame (Fire's last call, one per
    /// pull's Fire: the projectiles' loop calls Fire each time).
    pub recoils: Vec<i32>,
    /// (lane ai8) the cell the AI map's repel pushed from (`Input::ai_repel`): the caller's func_00558030(&m_stamp, ai,
    /// &cell, false, dT) on the controller
    pub repelled: Option<crate::aimap::Loc>,
}

/// (lane hud4) CZKit::TickReticule's reads off the SEAL (the mover's -- a worked turret's refused:
/// `m_eb8` is not written here): `m_velM`, `m_velR`, `m_unk60` (TickAimPitch's pitch rate), the
/// airborne bit and `m_1350`, GetStance(true).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RetIn {
    pub vel_m: P,
    pub vel_r: P,
    pub m_60: f32,
    pub airborne: bool,
    pub m_1350: P,
    pub stance: i32,
}

/// [`Player::start`]'s: the player, the template's next frame (the pad's and the draws' run on from
/// it), whether the template was moved to another place (a stand-in: see `start`).
pub struct Start {
    pub player: Player,
    pub next: usize,
    pub moved: bool,
}

/// (lane aibody10) CEntity::TeleportTo(const CMatrix *m)'s place and turn: UpdatePosW (m's row 3) and
/// `m->ToQuat(&m_quat); m_quat.Normalize()` (rows 0-2 the rotation, as CQuat::ToMatrix writes them).
pub fn teleport_place(m: &[f32; 16]) -> (P, Quat) {
    let r = [[m[0], m[1], m[2]], [m[4], m[5], m[6]], [m[8], m[9], m[10]]];
    ([m[12], m[13], m[14]], Quat::from_matrix(&r).normalize())
}

/// (lane aibody10) `CNode::BuildMTW(m)` for a node whose parent is the world (type 6: a SEAL's node), `m` the
/// unit matrix first (CAiSSuspended::OnSignal(0)): `m.Multiply(GetMatrix(), &m)` -- sceVu0MulMatrix(m, node, unit),
/// each row of the unit taking the node's rows in turn (`acc = node[0] * u.x; acc += node[1] * u.y; ..`). The values
/// are the node's, but a -0 the node holds comes out +0 unless every row's word in its column is negative (the
/// other rows' `x * +0` added): the woken SEAL's quaternion is ToQuat of THIS (s17-meetC: x, z +0, not -0).
pub fn build_mtw_world(node: &[f32; 16]) -> [f32; 16] {
    let mut o = [0.0f32; 16];
    for i in 0..4 {
        let u = |k: usize| if k == i { 1.0f32 } else { 0.0 };
        for j in 0..4 {
            let mut acc = node[j] * u(0);
            acc += node[4 + j] * u(1);
            acc += node[8 + j] * u(2);
            acc += node[12 + j] * u(3);
            o[4 * i + j] = acc;
        }
    }
    o
}

/// (lane pplayer6) The gate as the mission start leaves it, computed: CSealCtrl's constructor
/// (`m_menustate` stateNone, `m_input_enabled` true), CZSealBody's (`m_eb8` 0 -- only the turret's
/// mount sets it, not written here --, `m_zoomval` 500, `m_zoomstate` third person), the kit's zoom
/// 1 with neither the binoculars nor the scope in use (both need a zoom state past third person:
/// CSealCtrl's zoom buttons, `pad->m_state[4]` / `[5]`, which [`Player::tick`] refuses), the look
/// latch (`data_0066B3D8`) 0. Every record's gate is this on every frame but the pause menu's
/// `m_menustate` (fed by `Input::menu`).
pub fn constructed_gate() -> record::Gate {
    record::Gate { menustate: 0, input_enabled: true, eb8: false, zoom: 1.0, binocs: false, scope: false, zoomval: 500.0, look_latch: 0 }
}

/// (lane pplayer6) PreTick's cut inputs this side does not take from the body, as the mission start
/// leaves them, computed: CZSealBody's constructor's `m_1368` 1 (func_00553DC0 sets it online only:
/// CSealCtrl's network countdown), `m_f7c` 0 (func_00543F70 counts it online only, while the SEAL's
/// network life is not up), `m_am_stunned` false (seal_body.cpp's damage stun: no damage reaches the
/// player here), `m_carry` none (the body pickup's action: not written), `m_ladder` none
/// (`data_003F3438`: the ladder's grab not written). Offline. The rest of the group (airborne,
/// CanTurn, the blends) is the body's each frame.
pub fn constructed_cut() -> record::Cut {
    record::Cut {
        m_1368: 1.0,
        m_f7c: 0.0,
        stunned: false,
        airborne: false,
        carry: false,
        blend_eae0: false,
        buddy_carry_pickup: false,
        buddy_carried_pickup: false,
        blend_46: false,
        blend_ef08: false,
        can_turn: true,
        ladder: crate::body::NO_LADDER,
    }
}

/// The record's mission start: the first frame the player's machine ticks (its PreTick with the
/// stance and the post tick, its Tick, its k line, the pad) -- the frame a seed takes.
pub fn mission_start(rec: &record::Record) -> Option<usize> {
    rec.frames.iter().position(|f| {
        f.phases[0].as_ref().is_some_and(|a| a.stance.is_some() && a.do_post_tick == Some(true))
            && f.phases[1].is_some()
            && f.machine[0].is_some()
            && f.pad.is_some()
    })
}

/// (lane pplayer7) What [`Player::created`] takes: the SEAL's parts as made and the kit's first frame
/// put them, LoadVehicle's place and turn, the mission's `init_aim_pitch` in radians (`None`: 0, the
/// controller keeps theCharacterDynamics'), the kit as PostCreateSeal and PostSetupItems leave it,
/// and whether the aim runs (the camera's CheckDIShoot each tick).
#[derive(Clone)]
pub struct Created {
    pub parts: crate::pose::Parts,
    pub place: P,
    pub quat: [f32; 4],
    pub aim_pitch: Option<f32>,
    pub kit: crate::kit::Kit,
    pub aim_on: bool,
    /// CZKit::FirstFrame's hand (`Player::first_frame`); `None` no item 0 or 1 (FirstFrame changes nothing).
    pub first_frame: Option<i32>,
}

/// The player SEAL.
#[derive(Clone)]
pub struct Player {
    pub body: Body,
    pub btn: crate::stance::Button,
    pub ps: PoseState,
    pub pad: crate::pad::Pad,
    pub ctrl: crate::ctrl::Ctrl,
    /// (lane aibody2) An AI SEAL's `m_look` (CLook: LookTick's state, Tick_0's look); `None` for the player
    /// (its look straight ahead, `Look::look_dir`) and an AI seeded without one.
    pub ai_look: Option<crate::pose::LookState>,
    /// (lane ai4) CZSealBody's m_blink and m_blink_eyes (Tick_0's blink clock, its `rand()`); `None` not modelled
    /// (no draw: a record-seeded body)
    pub blink: Option<crate::pose::Blink>,
    /// `m_posW` (the node's place between frames), `m_quat`, `m_velW`.
    pub pos: P,
    pub quat: Quat,
    pub vel_w: P,
    pub m_1344: P,
    pub alt: Ground,
    /// `m_1100` (the step's held ground hit: its point and normal), `m_1120`'s node set.
    pub h1100: Option<(P, P)>,
    pub h1120: bool,
    /// (lane n50) `m_1120` as this side keeps it live (func_005B0BB0 from func_0054D620's first ray, let go by
    /// func_0054A3D0 or the prone probe): its point and normal. `h1120` stays a record's word for the record paths.
    pub m1120: Option<(P, P)>,
    pub look: Look,
    pub gate: record::Gate,
    pub cut: record::Cut,
    /// The wall step's and the foot pin's state (the record's `ws` group, held from the seed).
    pub ws: Option<record::Ws>,
    /// The frames run.
    pub frames: usize,
    /// The aim's state (`crate::aim::Aim`: UpdateAimParams' points; the rest not run here).
    pub aim: crate::aim::Aim,
    /// The live `rand()` stream PickVariant draws from when the input brings no draws.
    pub rand: crate::ai::Lcg,
    /// (lane n5) The console's shared stream as the record prints it ([`crate::machine::Stream`]): each live draw
    /// re-seeded to the record's state before it, checked. None: `rand` alone (every other caller).
    pub stream: Option<std::rc::Rc<std::cell::RefCell<crate::machine::Stream>>>,
    /// (lane pplayer3) Tick_0's `RootPrev` height: the posed root part's height the last tick
    /// left (func_0059B870 moves `m_alt` by its fall to this tick's). The seed's: its `d` pose's root.
    pub root_prev_y: f32,
    /// A negative control's switch: func_0059B870's follow of the root skipped (m_alt not moved).
    pub ctl_no_root_follow: bool,
    /// (lane pplayer11) The dive control: func_00584B00 answered false (a hard press running goes prone
    /// as a still SEAL's would).
    pub ctl_no_dive: bool,
    /// (lane pplayer3) The aim runs (WeaponsTick's UpdateAimDir and AimWeapon, the camera's
    /// SetAimPointW, PitchAnim reading it): set when the seed's aim is known (the record's `A` lines
    /// at the seed: the aim starts as the allocator left it) or for a live run.
    pub aim_on: bool,
    /// A negative control's switch: the prone aim's limits not tilted by the ground (m_1344 up).
    pub ctl_no_tilt: bool,
    /// (lane pplayer4) Negative controls' switches for PostPreTick's crosswise probes: bit 0 the
    /// roll not turned (m_260 the unit), bit 1 the strafe's side the other (velM.x negated there).
    pub ctl_ppt: u8,
    /// (lane pplayer5) m_258's bit 0 (the shot allowed): the constructor's 1, PostPreTick sets it, the
    /// player's PitchAnim (a wall steeper than the slope limit at the reticle) and ComputeNextPosition's
    /// func_00549F30 / func_00549C30 (the weapon's line or points behind such a wall) clear it. The
    /// seed's from its `W` line's `tr` group.
    pub m258: bool,
    /// A negative control's switch (lane pplayer5): m_258's clears not applied.
    pub ctl_no_258_clear: bool,
    /// (lane pplayer5) `m_inside` (bit 2 of 0x1060): the ground polygon's inside bit, kept by
    /// func_0059B440's stand when the polygon is flagged 26 -- `None` until then (the seed's is not
    /// traced). PLAYER_INDOORS reads it.
    pub inside: Option<bool>,
    /// A negative control's switch (lane pplayer5): m_1344 and m_inside not kept (the seed's held).
    pub ctl_no_ground_keep: bool,
    /// (lane pplayer5) The world camera's direction as its last CheckDIShoot saw it (the next
    /// PreTick's UpdateAimDir reads the camera before it ticks again); `None` before the first.
    pub cam_z: Option<P>,
    /// (lane pplayer6) The gate is [`constructed_gate`]'s (a mission start), not a seed record's:
    /// the zoom buttons refused (IncrZoomState / DecrZoomState, CanZoom: not written).
    pub gate_computed: bool,
    /// A negative control's switch (lane pplayer6): the controller's PreTick run while the body does
    /// not tick (the pause's early return not taken).
    pub ctl_pause_ctrl: bool,
    /// (lane pplayer16) ComputeNextPosition's words as its last run left them (m_f44, f50, m_next_quat, m_next_velw,
    /// m_velR, m_wep_seq's linear weight): what PostPreTick reads on a frame the dead body's Tick returns early.
    pub cnp_last: Option<(P, f32, Quat, P, P, Option<f32>)>,
    /// (lane pplayer16) func_005483D0's gunner place as its last run left it (the `d` line's: held while dead).
    pub gunner_last: Option<P>,
    /// (lane ai2) The node's matrix as CEntity::TeleportTo set it (`m_node->SetMatrix(&m_next_matrix)`: `m` itself, not
    /// ToMatrix of the quaternion ToQuat made of it) -- held until the body's tick sets the node again. A second
    /// TeleportTo(BuildMTW(node)) of a SEAL that has not ticked between (the films' clean-ups) reads THIS: ToQuat of
    /// the rebuilt matrix rounds w otherwise (every record's quat rows at 121, SEALs 12-36).
    pub node_m: Option<[f32; 16]>,
    /// (lane n36) The death's kit drop for this tick (`crate::pickup::KitDrop`: the owner's pickups and the SEAL's
    /// online inputs), run where the death anim's callback lands; `None`: the owner runs it after the tick.
    pub kit_drop: Option<crate::pickup::KitDrop>,
    /// (lane aiframe1) An AI body's m_animate_footsteps as the camera SEAL's UpdateLODFlags left it this frame (awake, within
    /// 500 of it and among the first `data_0064FC78`; `None` the body's own UpdateLODFlags': true). It gates
    /// ComputeNextPosition's foot pin (func_0054EA80) and PrePostTick's: the woken enemies far off turn in place
    /// (cb-shoot-3's Road2/Road4/Informant had been pivoted on a foot, 0.007 off, at frame 1)
    pub ai_steps: Option<bool>,
    /// (lane pplayer16) A negative control's switch: the dead body ticked as a living one (PreTick's post-mortem arm,
    /// Tick's early return and PrePostTick's m_f40 test not taken).
    pub ctl_dead_ticks: bool,
    /// (lane n36) theMission's clock (data_004365C0, `theMission+0xE0`) as this tick reads it -- the caller's, online
    /// (the LAN round's): None offline, where nothing here reads it.
    pub clock: Option<f32>,
    /// (lane n36) `m_420`: the clock when the ground probe's answer last gave the SEAL its ground (func_005B0420's
    /// take; the carry's two too, not run here). The constructor never writes it: a respawn keeps the dead body's.
    pub m420: f32,
    /// (lane pplayer7) CZKit::FirstFrame still to run (the first PreTick's kit PreTick, a created
    /// player): ChangeItemModel(now)'s func_0057D5E0 hand -- 1 the rifle's, 2 the pistol's.
    pub first_frame: Option<i32>,
    /// (lane pplayer8) The body's zoom state (`crate::zoom`): stepped by the zoom buttons (pad slots
    /// 4 and 5) from a mission start; a seeded player's is the default (third person).
    pub zoom: crate::zoom::Zoom,
    /// (lane pplayer10) A probe of the player's ticks hit a ladder's polygon (`Collide::ladder_hits`
    /// grew inside [`Player::tick`]): the held wall hit `m_1090` may then be a ladder's.
    pub ladder_met: bool,
    /// (lane ai13) m_altitude_characters as the last CollidePlayers left it (func_0054F7E0 its only writer)
    pub alt_chars: bool,
    /// (lane n4) The body is a remote SEAL's (its controller a `CRemoteCtrl`: `IsRemote()` true, `IsPlayer()`
    /// false): func_005483D0's step takes no deepest wall's push (the player's alone). Set by `lan::seal`.
    pub remote: bool,
    /// (lane n4) The node's rotation where it is not `m_quat`: a remote SEAL's controller PreTick slerps `m_quat`
    /// toward the network's and leaves the node as the last PrePostTick set it, and what reads the node's matrix
    /// before this frame's PrePostTick (func_005B56C0's slope share, OKToStand's and func_0054D620's rays) reads that.
    /// `None`: the node's is `m_quat` (every other SEAL).
    pub node_quat: Option<Quat>,
    /// (lane n6) An online game's frame: ComputeNextPosition runs func_0054F7E0 itself on these targets (the
    /// `crate::step::Online` the tick fills with this SEAL's state at the call). Set by the caller each frame (`lan::seal`);
    /// `None` offline (CollidePlayers is body_collide_tick's, the caller's split).
    pub online: Option<OnlineTargets>,
    /// (lane n6) The frames an online CollidePlayers moved this SEAL's motion (counted).
    pub online_moved: usize,
    /// (lane snd7) HandleSealStep's footfalls (an observation: nothing in the simulation reads them).
    pub steps: Steps,
    /// (lane n50) HandleBloodDrip's state ([`BloodDrip`]); `None`: not modelled (no draws -- a record-seeded body).
    pub blood: Option<BloodDrip>,
    /// (lane n50) the caller runs HandleBloodDrip itself (`blood_drip_later`), after the other bodies' Ticks: the game ticks
    /// every entity's Tick (entity_tick) before any PrePostTick, and the drip's draws come after theirs (p14-lift-2 1517:
    /// SEAL 23's ScanTick draw, then the player's drip). False: in the tick, as before.
    pub blood_later: bool,
    /// (lane n50) PrePostTick reached its HandleBloodDrip this frame (its dT): the caller's `blood_drip_later` runs only then
    /// -- PrePostTick returns early on many frames (m_f40, a dead body: p12's player after its landing death)
    pub blood_due: Option<f32>,
    /// (lane n50) an AI's aim noise as its kit's pull needs it ([`crate::aifire::AimCount`], set by the caller before the
    /// tick): CZKit::Fire's PerturbAimVector draws come at the pull, inside the body's Tick -- before what the Tick draws
    /// after it (corpseC 1549: Road1's two `81fcbe4`, then its own HandleBloodDrip's three). The pull's draws are taken
    /// off `rand` there and the stream's state before them kept in `fire_marks` (with their count) for the caller's
    /// rounds. None: the caller draws them after the tick (the player, a record-seeded body).
    pub ai_aim: Option<crate::aifire::AimCount>,
    /// (lane n50) each pull's stream state and the aim draws taken after it ([`Self::ai_aim`]), the caller's to use
    pub fire_marks: Vec<(crate::ai::Lcg, u32)>,
    /// (lane n50, WIP 53) the caller takes the pulls' aim draws itself ([`Self::pre_post_later`]), at this body's turn in
    /// the PrePostTick pass: CZKit::Tick -- where an AI's HandleFireWeapon draws its PerturbAimVector -- is PrePostTick's
    /// (seal.cpp: UpdateAimParams, the controller's PostTick, the grenades, m_kit.Tick, TickStun, HandleSealStep,
    /// HandleBloodDrip), and PostTickAll runs every entity's PrePostTick after every Tick, in the entity list's order.
    /// cb-die-1 1595: the player's drip (its PrePostTick: entity 2) before Road1's pull (entity 6). False: drawn at the
    /// pull, in the tick (`fire_marks` there).
    pub aim_later: bool,
    /// (lane n50, WIP 53) the pulls' aim draw counts the tick left for [`Self::pre_post_later`]
    pub aim_due: Vec<u32>,
    /// (lane n50) func_0054D620's bodies: the other SEALs' posed trees its two rays walk (the word's bit 16, the record's
    /// `[di] B 50002 64`), as the frame's PreTickAll finds them -- every PreTick runs before any Tick, so the last frame's
    /// poses and places. Set by the caller each frame (`Err`: a body near not posed here, refused when the probe is
    /// asked); `None`: no caller gives them (the rays walk no body, as before). p11-dive-hf 1167: SEAL 3's hips 2.9
    /// ahead refused SEAL 4's crouch for a frame.
    pub pre_chars: Option<Result<Vec<gamez::node::Node>, &'static str>>,
    /// (lane ai7) HandleWater's ripple anims as SealProcessAltitude asks them since the caller last drained them (the
    /// anims are the mission's ZAnim's: `client::mzfree`'s `seal_water`).
    pub water: Vec<Water>,
}

/// (lane ai7) What `CZSealBody::HandleWater` (seal_env.cpp, OVL2 0x5B52B0) and SealProcessAltitude's end ask of the
/// SEAL's two ripple anims (`m_inwateranim`, `m_belowwateranim`, run on `m_wateranimnode`) and the fall's splash.
#[derive(Clone, Debug, PartialEq)]
pub enum Water {
    /// A liquid hit: its point (`m_wateranimnode.SetPosition`), GetSpeedState's gait (0 still, 1 slow, 2 fast: the
    /// ripple anims' index), the band (0 the surface between the box's bottom and top: StopRipple(below), the big
    /// ripple; 1 within 10 over its top: StopRipple(in), the small; 2 deeper, 3 under the feet: neither), the fall's
    /// splash (`m_airborne && !wasin`, band 0 only) and `m_isAlive` (dead: both stopped).
    Hit { pos: P, gait: u8, band: u8, splash: bool, alive: bool },
    /// SealProcessAltitude's `wasin && !m_inwater`: both ripples stopped.
    Left,
}

/// (lane snd7) `CZSealBody::HandleSealStep` (seal_env.cpp, OVL2 0x5A3570; PrePostTick's last but one call) as
/// the sound hears it: the latches (`m_didlstep`, `m_didrstep`), `m_onMaterial` (PostCheckDIDown's: the held
/// ground's polygon's material, kept while there is none; the constructor's 0) and the footfalls the steps
/// made since the caller last drained them. It observes the body: no state the simulation reads is written
/// (the footfall anims' ActivateArg and the footprint decals are not run).
#[derive(Clone, Debug, Default)]
pub struct Steps {
    pub left: bool,
    pub right: bool,
    pub on_material: usize,
    /// `m_posW` before this frame's PostTick (the place the step started from).
    pub pos_w: P,
    pub falls: Vec<Footfall>,
}

/// A footfall (HandleFootfallSound's inputs): where, the material underfoot, the gait's sound (0 STEPSOUND, 1
/// STEALTH_STEPSOUND, 2 CRAWLSOUND), and whether the player hears it flat (its own, looking through its eyes).
#[derive(Clone, Debug)]
pub struct Footfall {
    pub pos: P,
    pub material: usize,
    pub gait: u8,
    pub flat: bool,
}

/// (lane n6) A SEAL's node box's longest corner from its place: the constructor's CDIBBox (seal.cpp 0x553EA0: x -12..12,
/// y 0..20, z -14..14), sqrt(12^2 + 20^2 + 14^2).
pub const SEAL_BOX_REACH: f32 = 27.202942;

/// (lane n6) The targets an online frame's CollidePlayers walks: the target list as it stood (`m_distSq` the last
/// UpdateTargetList's), `m_check_player_collision` (the controller's PreTick's) and two AIs' share of their radii.
#[derive(Clone, Debug)]
pub struct OnlineTargets {
    pub targets: Vec<crate::players::Target>,
    pub check: bool,
    pub meet: f32,
}

fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(a: P, s: f32) -> P {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn normalize(v: P) -> P {
    // CPnt3D::Normalize: the length's reciprocal, nothing for a zero vector
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l == 0.0 {
        return v;
    }
    let inv = 1.0 / l;
    [v[0] * inv, v[1] * inv, v[2] * inv]
}

/// `IntersectStruct::GetRegion()`: the hit polygon's first word, every bit for none.
pub fn region(h: &Hit) -> u32 {
    if h.node_ptr.is_null() {
        return u32::MAX;
    }
    // SAFETY: a hit's node is the world's, which outlives the query's answer
    let n = unsafe { &*h.node_ptr };
    match n.dis.get(h.index) {
        Some(d) => u32::from_le_bytes(d.head[0..4].try_into().unwrap()),
        None => u32::MAX,
    }
}

/// `DiIntersect::SetMask`.
fn set_mask(m: u32) -> u32 {
    if m != 0 { m | 1 } else { u32::MAX }
}

/// The blend tests the step and ComputeNextPosition ask (the record's `ib` bits, socom-port's
/// port_trace_sim.cpp order): IsCurrentBlend 1, 8, 9, 19, 26, 27, 28, 36, 46, ProneRStrafe,
/// ProneLStrafe, ClimbOver, 0x3DEF08, 0x3DEAD8, 0x3DEC58; func_0057B510 (the top's script takes
/// the root's vertical velocity), func_00587FE0 (0x3DEEE8, 0x3DEEF0), func_00587F10 (10, 11),
/// func_00587F50 (8, 9), func_00588030 (0x3DEED0, 0x3DEED8).
pub fn ib_bits(b: &Body, cx: &Ctx) -> R<u32> {
    let cur = |t: i32| b.is_current(cx, t);
    let mut bits = 0u32;
    let mut k = 0;
    for t in [1, 8, 9, 19, 26, 27, 28, 36, 46] {
        bits |= (cur(t) as u32) << k;
        k += 1;
    }
    for name in ["ProneRStrafe", "ProneLStrafe", "ClimbOver", "EF08", "EAD8", "EC58"] {
        bits |= (cur(cx.t(name)) as u32) << k;
        k += 1;
    }
    let top = b.stack.top().ok_or("an empty stack")?;
    let c = cx.common(top.anims[0].script.ok_or("ib_bits: the top anim without a script")?)?;
    bits |= (c.tune.use_vel_y as u32) << k;
    bits |= ((cur(cx.t("EEE8")) || cur(cx.t("EEF0"))) as u32) << (k + 1);
    bits |= ((cur(10) || cur(11)) as u32) << (k + 2);
    bits |= ((cur(8) || cur(9)) as u32) << (k + 3);
    bits |= ((cur(cx.t("EED0")) || cur(cx.t("EED8"))) as u32) << (k + 4);
    Ok(bits)
}

/// The world as the machine asks it, cast here: OKToStand's ray (PartInSpace of the hips 2 up, to
/// 12 or 19 over the SEAL, the camera's polygons), func_0054D620's two rays (the facing tilted onto
/// the ground by CQuat::Align), the slope by the ground's normal, the body's quaternion on VU0.
struct PlayEnv<'a, 'w> {
    col: &'a mut Collide<'w>,
    vu0: &'a mut Vu0,
    motion: &'a gamez::motion::Motion,
    water: [f32; 2],
    /// data_003F3428 (func_005B56C0's still test; lane aibody2: was mrun's thread-local, 0.03 unless mrun's
    /// replay had set it -- the AIs' small throttles were slowed by the slope the game leaves alone)
    slack: f32,
    quat: [f32; 4],
    pos: P,
    norm: P,
    /// The parts (the last frame's pose: Tick's PartInSpace before this frame's pose).
    hips: Option<P>,
    /// The head part's PartInSpace (the last pose's), for func_0057F150.
    head: Option<P>,
    /// func_0054D620's first hit kept as `m_1120` (func_005B0BB0): `Some(hit)` once a probe ran (its first ray's first
    /// solid hit, point and normal, or none), for the caller to keep ([`Player::m1120`]).
    hit_1120: std::rc::Rc<std::cell::Cell<Option<Option<(P, P)>>>>,
    rays: usize,
    /// (lane n50) func_0054D620's bodies ([`Player::pre_chars`]).
    chars: Option<Result<Vec<gamez::node::Node>, &'static str>>,
}

impl Env for PlayEnv<'_, '_> {
    fn ok_to_stand(&mut self, _b: &Body, state: i32) -> R<bool> {
        let h = if state == 1 { 12.0 } else { 19.0 };
        let hips = self.hips.ok_or("OKToStand: the hips' PartInSpace (no pose)")?;
        let y = hips[1] + 2.0;
        // from = (0, y, 0) + m_posW; to = (from.x, h + m_posW.y, from.z)
        let from = [0.0 + self.pos[0], y + self.pos[1], 0.0 + self.pos[2]];
        let to = [from[0], h + self.pos[1], from[2]];
        let mut s = Set { word0: 0, tail: from, tip: to, buf: 256, mask: u32::MAX, ignore: None, hits: vec![] };
        self.col.camera_flag = true;
        self.col.intersect(self.vu0, &mut s, std::ptr::null());
        self.col.camera_flag = false;
        self.rays += 1;
        Ok(match s.nearest() {
            Some(hit) => (hit.flags >> 18) & 3 == 1,
            None => true,
        })
    }
    /// func_0057F150 (seal_body.cpp, lane pplayer2): room over the head -- from 1 over the head's
    /// PartInSpace on the SEAL's axis (the node's matrix on (0, y, 0): its translation, the axis
    /// level), 20 up, camera-flagged; clear unless the nearest polygon's camera type is other than 1.
    fn head_room(&mut self, _b: &Body) -> R<bool> {
        let head = self.head.ok_or("func_0057F150: the head's PartInSpace (no pose)")?;
        let y = head[1] + 1.0;
        let from = [0.0 + self.pos[0], y + self.pos[1], 0.0 + self.pos[2]];
        let to = [from[0], 20.0 + from[1], from[2]];
        let mut s = Set { word0: 0, tail: from, tip: to, buf: 256, mask: u32::MAX, ignore: None, hits: vec![] };
        self.col.camera_flag = true;
        self.col.intersect(self.vu0, &mut s, std::ptr::null());
        self.col.camera_flag = false;
        self.rays += 1;
        Ok(match s.nearest() {
            Some(hit) => (hit.flags >> 18) & 3 == 1,
            None => true,
        })
    }
    fn probe_54d620(&mut self, _b: &Body, back: f32, ahead: f32, rise: f32) -> R<bool> {
        let mut m = [0.0f32; 16];
        gamez::chars::quat_to_matrix(&self.quat, &mut m);
        let fwd = normalize([m[8], m[9], m[10]]);
        let rev = scale([-fwd[0], -fwd[1], -fwd[2]], back);
        let fwd = scale(fwd, ahead);
        let mut pos = self.pos;
        pos[1] += rise;
        let from = pos;
        let tip0 = add(pos, rev);
        let tip1 = add(from, fwd);
        let q = crate::pose::align([0.0, 1.0, 0.0], self.norm);
        let d0 = [tip0[0] - pos[0], tip0[1] - pos[1], tip0[2] - pos[2]];
        let d1 = [tip1[0] - from[0], tip1[1] - from[1], tip1[2] - from[2]];
        let d0 = self.vu0.apply(&Quat(q), d0).ok_or("CQuat::Apply")?;
        let d1 = self.vu0.apply(&Quat(q), d1).ok_or("CQuat::Apply")?;
        let tip0 = add(pos, d0);
        let tip1 = add(from, d1);
        // (lane n50) di0/di1 as the record's `[di] B 50002 64`: type 2 with the characters' bit (16) -- the other SEALs'
        // bodies are met (p11-dive-hf 1167: SEAL 3's hips) -- in a 64-hit buffer; m_Node the SEAL's own (left out of
        // `chars`). Without bodies from the caller (`None`) the rays walk none, as before
        let control = std::env::var_os("N50_NO_PROBE_CHARS").is_some();
        let word0 = if control { 2 } else { 0x50002 };
        let buf = if control { 256 } else { 64 };
        let chars = match self.chars.as_ref().filter(|_| !control) {
            Some(Ok(n)) => Some(n.clone()),
            Some(Err(e)) => return Err(e),
            None => None,
        };
        let mut sets = vec![
            Set { word0, tail: pos, tip: tip0, buf, mask: u32::MAX, ignore: Some(b"player".to_vec()), hits: vec![] },
            Set { word0, tail: from, tip: tip1, buf, mask: u32::MAX, ignore: Some(b"player".to_vec()), hits: vec![] },
        ];
        let held = chars.map(|n| {
            let before = std::mem::take(&mut self.col.chars);
            self.col.set_chars(n);
            before
        });
        self.col.batch(self.vu0, &mut sets, &[std::ptr::null(), std::ptr::null()]);
        if let Some(before) = held {
            self.col.chars = before;
        }
        self.rays += 2;
        let m = self.col.materials.ok_or("the materials")?;
        let solid = |h: &Hit| {
            let mat = m.ex(m.of_poly(h.material()));
            !(mat.volumetric || mat.liquid || (mat.penetration == 1.0 && !mat.pickup))
        };
        // func_005AB590: each ray's FIRST solid hit in the walk's order (its nearest-so-far is never kept)
        let h0 = sets[0].hits.iter().find(|h| solid(h)).map(|h| (h.pos, h.norm));
        let h1 = sets[1].hits.iter().any(solid);
        self.hit_1120.set(Some(h0));
        Ok(h0.is_some() || h1)
    }
    fn clear_1120(&mut self) {
        self.hit_1120.set(Some(None));
    }
    fn slope(&mut self, b: &Body, z: &mut f32, x: &mut f32) -> R<()> {
        crate::mrun::slope(b, self.quat, self.norm, self.water, self.slack, z, x)
    }
    fn root_pos(&mut self, _b: &Body, top: &crate::blend::Blend) -> R<P> {
        crate::mrun::root_pos(self.motion, top)
    }
    fn root_below(&mut self, _b: &Body, _y: f32) -> R<bool> {
        Err("the root's height without the pose")
    }
    fn into_body(&mut self, _b: &Body, v: P) -> R<P> {
        let q = self.quat;
        let inv = Quat([-q[0], -q[1], -q[2], q[3]]);
        self.vu0.apply(&inv, v).ok_or("the VU0 program at 0x50")
    }
    fn stats(&self) -> [usize; 3] {
        [self.rays, 0, 0]
    }
}

/// (lane aibody19) CTPlay::Tick's state 1: func_00588BC0 asked unless the anim is the top blend's m_animType already (a
/// CQB anim is the caller's) -- held to rec25a by `tests/animate_order_record.rs`
pub fn walk_push_asked(top: i32, anim: i32) -> bool {
    anim != -1 && anim != top
}

impl Player {
    /// (lane pplayer10) GetThirdPersonCamPos's `func_0054F6E0(player, true, true, true) ||
    /// player->CanClimbLadder()` (camera.cpp): on a ladder -- the state or the top blend's state
    /// stateClimbLadder (5), the anim 46 or one of the three ladder anims (seal.cpp's data_003DEF40/50/60,
    /// looked up by name: "Ladder -> slide", "Ladderslide", "Ladderslide land") current -- or able to climb
    /// one: CanTraverse(2) on the held wall hit `m_1090`, which this side does not keep; with no probe
    /// of the player's ever on a ladder's polygon ([`Player::ladder_met`]) it is no ladder's and the
    /// answer false. Refused once one was met (the climb's tests -- HasClimbs, LadderNodeFree, the
    /// facing and the edge -- not written) or a ladder anim's name is not the set's.
    pub fn mounted_or_ladder(&self, cx: &Ctx) -> Result<bool, &'static str> {
        if self.on_ladder(cx)? {
            return Ok(true);
        }
        if self.ladder_met {
            return Err("CanClimbLadder: a ladder's polygon met (m_1090 and the climb's tests not written)");
        }
        Ok(false)
    }

    /// func_0054F6E0(seal, true, true, true) (seal.cpp): the state or the top blend's state stateClimbLadder
    /// (5), the anim 46 or one of the three ladder anims (data_003DEF40/50/60, by name) current.
    pub fn on_ladder(&self, cx: &Ctx) -> Result<bool, &'static str> {
        let b = &self.body;
        let mut on = b.stack.state == 5 || b.stack.top().is_some_and(|t| t.state == 5) || b.is_current(cx, 46);
        // (`kit::var_types`' keys: InitializeAnimNames' statics by address)
        for n in ["EF40", "EF50", "EF60"] {
            let t = cx.types.get(n).copied().filter(|&t| t >= 0).ok_or("a ladder anim's type (func_0054F6E0's data_003DEF40/50/60) not known")?;
            on |= b.is_current(cx, t);
        }
        Ok(on)
    }

    /// (lane ai13) The player's m_check_player_collision as CSealCtrl::PreTick writes it (seal_control.cpp:
    /// true but on a ladder -- func_0054F6E0(seal, 1, 1, 1) -- or with m_eb8); a PreTick that returned early
    /// (paused, the controllers off) leaves the last one (`last`).
    pub fn ctl_check_collision(&self, cx: &Ctx, ticked: bool, last: bool) -> Result<bool, &'static str> {
        if !ticked {
            return Ok(last);
        }
        Ok(!(self.on_ladder(cx)? || self.gate.eb8))
    }

    /// (lane ai13) This SEAL as CollidePlayers reads it, at the split (`mid`): its motion m_f44, m_23c,
    /// m_1350, life, m_check_player_collision (`check`, its controller's), states, top blend, anim 46,
    /// m_wep_seq.Weight(), node place, m_curr_firepos.
    pub fn collide_me(&mut self, cx: &Ctx, mid: &Mid, id: u32, check: bool, player: bool) -> Result<crate::players::Me, &'static str> {
        let weight = self.body.wep_weight().unwrap_or(self.body.wep_w);
        let b = &self.body;
        let top = b.stack.top().ok_or("an empty stack")?;
        Ok(crate::players::Me {
            id,
            f44: mid.f44,
            t23c: b.m_23c,
            m1350: b.fall.m_1350,
            alive: b.alive,
            check,
            state: b.stack.state as i32,
            top_state: top.state as i32,
            cur46: b.is_current(cx, 46),
            top_flags: top.flags as u32,
            weight,
            pos: self.pos,
            firepos: b.firepos,
            player,
            ai: !player,
        })
    }

    /// (lane ai13) This SEAL as another's CollidePlayers reads it (a target): its node's m_active (a made
    /// SEAL's node is active), state, m_wep_seq.Weight(), node place, whether an AI drives it; no carry
    /// (the free loop carries no one).
    pub fn collide_other(&mut self, ai: bool) -> crate::players::Other {
        let weight = self.body.wep_weight().unwrap_or(self.body.wep_w);
        crate::players::Other { active: true, state: self.body.stack.state as i32, weight, pos: self.pos, ai, carries_me: false, carried_by_me: false }
    }

    /// (lane ai13) CollidePlayers' answer written back: m_f44 into the split tick, m_1350 into the body.
    /// `o` None: the call skipped (body_collide_tick's gates) -- m_altitude_characters keeps its last value (only
    /// func_0054F7E0 writes it). `others` every other SEAL's node place and its node tree's box's reach from it (the
    /// longest corner: a vertical probe farther than that from the place, horizontally, cannot meet the box the
    /// character walk culls by) -- `chars_far`.
    pub fn collide_apply(&mut self, mid: &mut Mid, o: Option<&crate::players::Out>, others: &[(P, f32)]) {
        if let Some(o) = o {
            mid.f44 = o.f44;
            self.body.fall.m_1350 = o.m1350;
            self.alt_chars = o.alt_chars;
        }
        mid.alt_chars = self.alt_chars;
        let f = mid.f44;
        let step = (f[0] * f[0] + f[2] * f[2]).sqrt();
        mid.chars_far = others.iter().all(|(q, r)| {
            let (dx, dz) = (q[0] - self.pos[0], q[2] - self.pos[2]);
            let reach = r + step;
            !(dx * dx + dz * dz <= reach * reach)
        });
    }

    /// (lane ai13) The motion at the split (m_f44 after ComputeNextPosition).
    pub fn mid_f44(mid: &Mid) -> P {
        mid.f44
    }

    /// (lane pplayer8) GetFirstPersonCamPos's test, `func_005A78D0 || func_005A77E0(seal, 1, 1, 1)`
    /// (seal_env.cpp): one of the anims 42, ClimbMedium (0x3DEC90), 33, ClimbOver (0x3DECA0), StepUp
    /// (0x3DEC80), 44 current; or hanging, the top blend in state 33, the anims 36 or 35 current.
    pub fn fp_no_pullback(&self, cx: &Ctx) -> Option<bool> {
        let b = &self.body;
        let ty = |n: &str| cx.types.get(n).copied();
        for t in [Some(42), ty("ClimbMedium"), Some(33), ty("ClimbOver"), ty("StepUp"), Some(44)] {
            if b.is_current(cx, t?) {
                return Some(true);
            }
        }
        let top = b.stack.top()?;
        Some(b.stack.state == 4 || top.state == 33 || b.is_current(cx, 36) || b.is_current(cx, 35))
    }

    /// The player as the record's frame `prev` leaves it (its end: the `e` line, `ke`, the last
    /// `d` pose, the last `q` pose's flags), the pad and the controller run from the record's start
    /// to that frame on its own bytes. `None` when the frame lacks a group the seed needs.
    pub fn seed(rec: &record::Record, at: usize, st: &Statics, gear: [Option<(P, [f32; 4])>; 3]) -> Option<Player> {
        Self::seed_with(rec, at, st, gear, false)
    }

    /// (lane aibody) [`Player::seed`] for an AI SEAL's lines (`record::seal_pose_record`): no pad and no controller
    /// gate are printed for it -- the controller is its `a` line's throttles (CSealCtrlAi's, fed by the caller each
    /// frame after), the gate and the cut the constructor's (`constructed_gate`, `constructed_cut`) where the line
    /// prints none.
    pub fn seed_ai(rec: &record::Record, at: usize, st: &Statics, gear: [Option<(P, [f32; 4])>; 3]) -> Option<Player> {
        let mut p = Self::seed_with(rec, at, st, gear, true)?;
        p.body.ai = crate::machine::AiCtl(true);
        // (lane aibody2) m_look as the seed leaves it: the first pose line after it (`q`: Tick_0's input, before
        // LookTick) -- its look and LookTick's start and axis (`lq`)
        p.ai_look = rec.frames[at + 1..].iter().find_map(|f| f.pose('q')).and_then(|q| {
            let (quat0, cross) = q.look_q?;
            let l = &q.looks[0];
            Some(crate::pose::LookState { curr_dir: l.curr_dir, quat0, cross, delta_t: l.delta_t, frac_t: l.frac_t, done: l.done, goal_dir: l.goal_dir, rate: l.rate })
        });
        Some(p)
    }

    fn seed_with(rec: &record::Record, at: usize, st: &Statics, gear: [Option<(P, [f32; 4])>; 3], ai: bool) -> Option<Player> {
        let prev = rec.frames.get(at)?;
        let e = prev.phases[4].as_ref()?;
        let mut body = prev.machine[4].clone()?;
        body.vel_m = e.vel_m;
        let stance = e.stance.as_ref().or(prev.phases[0].as_ref()?.stance.as_ref())?;
        body.desired_stance = stance.desired_stance;
        body.root_prev = None;
        let btn = crate::stance::Button::of(stance);
        // the pose: the last d line, the last q line's flags
        let d = rec.frames[..=at].iter().rev().find_map(|f| f.pose('d'))?;
        // the pose's flags (Tick_0's lean, the recoil's switch, the look): the first q line from
        // the seed on -- the ones before it are the opening's, before the mission hands the player
        // its controls (s8-walk-1's frame-0 line has the lean and the recoil off, every ticked
        // frame's on)
        let q = rec.frames[at + 1..].iter().find_map(|f| f.pose('q'))?;
        let mut parts = crate::pose::Parts::from_record(&rec.parts, d)?;
        parts.gear = gear;
        let ps = PoseState {
            parts,
            bl: Default::default(),
            pin: Default::default(),
            along: st.along,
            names: rec.parts.clone(),
            turn_rate: Some(st.turn_rate),
            quat: Some(Quat(e.quat)),
            cursor: body.stack.log.0.len(),
            aim: None,
            pts: None,
            // (lane pplayer4) the kit's m_retblocked as the seed leaves it: the first Ac line after it
            // (only CheckDIShoot writes it, so the first call's entry is what the seed left)
            shoot: rec.frames.iter().skip(at + 1).find_map(|f| {
                f.shoot.iter().find_map(|l| match l {
                    record::ShootLine::Enter { blocked, .. } => Some(crate::shoot::Shoot { blocked: *blocked, autoaimed: false }),
                    _ => None,
                })
            }),
            cam: None,
        };
        let i = crate::pose::named(&ps.parts, "skel_root")?;
        body.root_prev = ps.parts.parts[i].as_ref().map(|p| p.pos);
        // the pad and the controller from the record's start
        let mut pad = crate::pad::Pad::centred();
        for k in 0..2 {
            if let Some(t) = rec.stick_types[k] {
                pad.types[k] = t;
            }
        }
        let mut ctrl: Option<crate::ctrl::Ctrl> = None;
        let mut prone = false;
        if ai {
            let a = rec.frames[at].phases[0].as_ref()?;
            ctrl = Some(crate::ctrl::Ctrl { throttle: a.thr?, aim_pitch: a.aim.map_or(0.0, |m| m[0]), m_138: a.aim.map_or(0.0, |m| m[2]), ..Default::default() });
        }
        for f in rec.frames[..=at].iter().filter(|_| !ai) {
            let p = f.pad.as_ref()?;
            let s = pad.tick(p.raw, f.dt);
            if let Some(a) = &f.phases[0] {
                let (thr, am, g) = (a.thr?, a.aim?, a.gate.as_ref()?);
                match &mut ctrl {
                    None => {
                        ctrl = Some(crate::ctrl::Ctrl {
                            throttle: thr,
                            aim_pitch: am[0],
                            m_138: am[2],
                            look_latch: g.look_latch as u8,
                            ..Default::default()
                        })
                    }
                    Some(c) => {
                        let gate = crate::ctrl::Gate {
                            menu_up: (g.menustate > 1 && g.menustate < 6) || !g.input_enabled,
                            zoom: g.zoom,
                            binocs: g.binocs,
                            scope: g.scope,
                            prone,
                            tilt: None,
                            pitch_factor: f.options.map(|o| o.0),
                            eb8: g.eb8,
                            zoomval: g.zoomval,
                            bob: a.zs.map(|z| (f.options.map(|o| o.1 && !g.eb8), z.state, a.st)),
                            netlife_up: None,
                        };
                        c.throttles_pre_tick(&st.layout, s, s, &p.state, &gate, &st.aim, f.dt).ok()?;
                    }
                }
            }
            if let Some(e) = &f.phases[4] {
                prone = e.st == 2;
            }
        }
        let a = prev.phases[0].as_ref()?;
        let (pp, pq, mv) = (e.pp.as_ref()?, e.pq.as_ref()?, e.mv.as_ref()?);
        let fl = e.fl.as_ref();
        body.fall = crate::machine::Fall {
            m_133c: fl.map_or(0.0, |f| f.m_133c),
            m_135c: fl.map_or(0.0, |f| f.m_135c),
            m_1360: fl.map_or(0.0, |f| f.m_1360),
            m_1364: fl.map_or(0.0, |f| f.m_1364),
            m_1350: fl.map_or(mv.m_1350, |f| f.m_1350),
            bit9: fl.is_some_and(|f| f.bit9),
            bit10: fl.is_some_and(|f| f.bit10),
            bit14: false,
            m_1344_y: pq.m_1344[1],
            held_1090: pp.held[3],
            vel_w: e.vel_w,
            max_slope_cos: st.fall.max_slope_cos,
            jump_factor: st.fall.jump_factor,
            gravity: st.fall.gravity,
            carry: false,
            m_alt: pp.alt,
            jumped: fl.is_some_and(|f| f.jumped),
            m_1340: pp.m_1340,
            alt_hit: None,
            ground_touch: st.fall.ground_touch,
            land_speed: st.fall.land_speed,
            land_hard_fall_rate: st.fall.land_hard_fall_rate,
            speed: 0.0,
            m_fac: fl.map_or(0.0, |f| f.m_fac),
            used_vel_y: fl.is_some_and(|f| f.used_vel_y),
            fix_skel_y: pp.fix_skel_y,
        };
        body.airborne = pq.airborne;
        body.firepos = pq.firepos;
        // lane pplayer2: the kit as the seed frame leaves it (its `W` line after PrePostTick), its
        // weapons zweapon.rdr's -- when the record traces it and the statics carry the list
        if let (Some(w), Some(b), false) = (prev.kit[3].as_ref(), st.kit_buttons, st.kit_weapons.is_empty()) {
            body.kit = crate::kit::Kit::from_line(w, &|id| st.kit_weapons.iter().find(|x| x.id == id).copied(), b);
        }
        let root_prev_y = body.root_prev.map_or(0.0, |p| p[1]);
        // (lane pplayer3) the aim the seed leaves: its frame's last A line's after, else the next
        // frame's first line's before
        let seed_aim = prev.aim.last().map(|l| l.after.aim).or_else(|| rec.frames.get(at + 1).and_then(|f| f.aim.first()).map(|l| l.before.aim));
        let aim_on = seed_aim.is_some();
        Some(Player {
            body,
            btn,
            ps,
            pad,
            ctrl: ctrl?,
            pos: e.pos,
            quat: Quat(e.quat),
            vel_w: e.vel_w,
            m_1344: pq.m_1344,
            // the region: the seed frame's own ground probe's mask (SetMask(region) = region | 1)
            alt: Ground {
                pos: e.alt_pos,
                norm: e.alt_norm,
                flags: pq.alt_flags,
                region: prev
                    .di
                    .iter()
                    .filter_map(|(_, l)| crate::collide::parse_di(l, false))
                    .find(|x| x.kind == b'B' && x.set.ty() == 1 && x.set.ignore.as_deref() == Some(b"player".as_slice()))
                    .map_or(u32::MAX, |x| x.set.mask),
            },
            h1100: pp.held[0].then_some((pq.m_1100_pos, pq.m_1100_norm)),
            h1120: pp.held[1],
            m1120: None,
            ai_look: None,
            blink: None,
            look: Look {
                animate_me: q.animate_me,
                interpolate: q.interpolate,
                lean: q.lean,
                recoil_on: q.recoil_on,
                recoil: q.recoil,
                look_dir: q.look_dir,
                look_done: q.looks[0].done,
            },
            gate: e.gate.clone().or(a.gate.clone()).or_else(|| ai.then(constructed_gate))?,
            gate_computed: false,
            ctl_pause_ctrl: false,
            cnp_last: None,
            gunner_last: None,
            node_m: None,
            kit_drop: None,
            ai_steps: None,
            ctl_dead_ticks: false,
            clock: None,
            m420: 0.0,
            cut: e.cut.clone().or(a.cut.clone()).or_else(|| ai.then(constructed_cut))?,
            ws: e.ws.clone().or(a.ws.clone()),
            frames: 0,
            rand: crate::ai::Lcg::srand(1),
            stream: None,
            root_prev_y,
            ctl_no_root_follow: false,
            ctl_no_dive: false,
            aim_on,
            ctl_no_tilt: false,
            ctl_ppt: 0,
            m258: prev.kit[3].as_ref().and_then(|k| k.trigger.as_ref()).is_none_or(|t| t.may_fire),
            ctl_no_258_clear: false,
            inside: None,
            ctl_no_ground_keep: false,
            cam_z: None,
            first_frame: None,
            zoom: Default::default(),
            ladder_met: false,
            alt_chars: false,
            remote: false,
            online: None,
            online_moved: 0,
            steps: Steps::default(),
            blood: None,
            blood_later: false,
            blood_due: None,
            ai_aim: None,
            fire_marks: vec![],
            aim_later: false,
            aim_due: vec![],
            pre_chars: None,
            water: vec![],
            node_quat: None,
            aim: seed_aim.unwrap_or(crate::aim::Aim {
                aimpt: e.ws.as_ref().is_some_and(|w| w.aimpt),
                firept: e.ws.as_ref().is_some_and(|w| w.firept),
                firepos: pq.firepos,
                ..Default::default()
            }),
        })
    }

    /// The player at the mission's start (lane pplayer2): the state the mission's first tick leaves
    /// (the template record's first ticked frame, [`mission_start`] -- its `a` line the place
    /// TeleportTo set, PreTick moving nothing), for a SEAL LoadVehicle put at `place` turned by
    /// `quat` (`sim::mstart`'s `Placed`). Where the place and the turn equal the template's bit for
    /// bit (M51 on every seed: the player's entry has one start, so Randomize's draw is `rand() % 1`),
    /// the template's state is the start as it is, and the run from it is the record's ([`Start::moved`]
    /// false). Elsewhere it is moved rigidly -- the place, the ground's point and normal, the
    /// velocities, the turn, m_alt by the height's change -- a stand-in, flagged by `moved`: the
    /// first tick at the new place is not computed but for its height: `first_y` (the caller's
    /// `sim::world::first_tick_y` at the new place -- lane pworld2's rule, rec25a's 37 first heights
    /// bit for bit, the template's own e-line height among them) sets the place's, the ground point's
    /// and m_alt's y (the template's first tick leaves all three at it); `None` keeps the template's
    /// rise over the cell's centre. The ground's normal, flags and region stay the template's until the
    /// next ticks' ground probe answers for the place.
    ///
    /// `place` is TeleportTo's (the cell's centre, before the first tick's pin), the template's `a`
    /// line's kind -- not the first tick's height.
    pub fn start(tpl: &record::Record, st: &Statics, gear: [Option<(P, [f32; 4])>; 3], place: P, quat: [f32; 4], first_y: Option<f32>) -> Option<Start> {
        let i0 = mission_start(tpl)?;
        let a = tpl.frames[i0].phases[0].as_ref()?;
        let mut p = Player::seed(tpl, i0, st, gear)?;
        let same = place.map(f32::to_bits) == a.pos.map(f32::to_bits) && quat.map(f32::to_bits) == a.quat.map(f32::to_bits);
        if !same {
            // R = quat * conj(a.quat), every world point moved about the template's place
            let c = Quat([-a.quat[0], -a.quat[1], -a.quat[2], a.quat[3]]);
            let r = Quat(quat).mul(&c).normalize();
            let rot = |v: P| -> P {
                let (q, w) = ([r.0[0], r.0[1], r.0[2]], r.0[3]);
                let cr = |a: P, b: P| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
                let t = scale(cr(q, v), 2.0);
                add(add(v, scale(t, w)), cr(q, t))
            };
            let at = |x: P| add(place, rot([x[0] - a.pos[0], x[1] - a.pos[1], x[2] - a.pos[2]]));
            p.pos = at(p.pos);
            p.alt.pos = at(p.alt.pos);
            p.alt.norm = rot(p.alt.norm);
            p.vel_w = rot(p.vel_w);
            p.body.fall.vel_w = rot(p.body.fall.vel_w);
            p.m_1344 = rot(p.m_1344);
            p.body.fall.m_alt += place[1] - a.pos[1];
            p.quat = r.mul(&p.quat).normalize();
            p.ps.quat = Some(p.quat);
            p.node_m = None;
            p.h1100 = p.h1100.map(|(x, n)| (at(x), rot(n)));
            if let Some(y) = first_y {
                p.pos[1] = y;
                p.alt.pos[1] = y;
                p.body.fall.m_alt = y;
            }
        }
        // (lane pplayer6) the gate computed, not the template's
        p.gate = constructed_gate();
        p.gate_computed = true;
        p.ctrl.look_latch = 0;
        p.cut = constructed_cut();
        // (lane pplayer6) the look's flags computed: m_animate_me the constructor's (and every
        // SetAnimate's) true; UpdateLODFlags' own when the node is rendered -- m_interpolate_animations,
        // m_lean_into_turns, m_do_weapon_recoil all on (the player is drawn every frame); m_look_dir
        // the constructor's unit_nz (nothing else writes it); the head's CLook the constructor's done
        // (no look started: CLook's starts not written). m_recoilParam still the template's (the kit's
        // shots move it)
        p.look = Look { animate_me: true, interpolate: true, lean: true, recoil_on: true, recoil: p.look.recoil, look_dir: [0.0, 0.0, -1.0], look_done: true };
        Some(Start { player: p, next: i0 + 1, moved: !same })
    }

    /// (lane pplayer7) The player as its creation and the mission's start leave it, before its first
    /// tick -- no record: ftsCreateSeal's SEAL (CZSealBody's constructor and func_0058C600's bind:
    /// `aipose::created_body`; the parts `c.parts`: `aipose::created_parts` with the kit's first frame
    /// `aipose::kit_first_frame` -- CZKit::FirstFrame runs in the first PreTick, before any pose),
    /// CSealCtrl's constructor (`m_aimPitch` theCharacterDynamics' init, the mission's
    /// `init_aim_pitch` instead when not 0 -- LoadVehicle's; `m_138` 0, no throttle, the look latch 0,
    /// `m_input_enabled`), LoadVehicle's TeleportTo (`place`, `quat`: the node, m_alt and the last
    /// altitude at the place, no polygon -- the normal up, no flags, every region), the mission's
    /// OnMissionStart (CSealCtrl's: `m_desiredState` stateCrouch; the kit's PostSetupItems:
    /// `c.kit`), the pose's flags the constructor's (UpdateLODFlags not run yet: no interpolation,
    /// lean or recoil; m_recoilParam 0 -- seal.cpp's constructor), the stance button unarmed.
    /// [`Player::tick`] on the mission's first frame from here is the record's frame 0
    /// ([`Player::first_tick_done`] after it: the flags UpdateLODFlags sets once the player is drawn).
    pub fn created(st: &Statics, c: Created) -> R<Player> {
        let mut body = crate::aipose::created_body(st.cx)?;
        body.desired_state = 1;
        // (the constructor's m_desiredStance 2)
        body.desired_stance = 2;
        body.kit = c.kit;
        body.fall = crate::machine::Fall {
            m_1350: [0.0; 3],
            max_slope_cos: st.fall.max_slope_cos,
            jump_factor: st.fall.jump_factor,
            gravity: st.fall.gravity,
            ground_touch: st.fall.ground_touch,
            land_speed: st.fall.land_speed,
            land_hard_fall_rate: st.fall.land_hard_fall_rate,
            m_alt: c.place[1],
            m_1340: 0.0,
            ..Default::default()
        };
        let names: Vec<(i32, i32, String)> = c.parts.parts.iter().flatten().map(|p| (p.id, p.parent, p.name.clone())).collect();
        let i = crate::pose::named(&c.parts, "skel_root").ok_or("no skel_root")?;
        body.root_prev = c.parts.parts[i].as_ref().map(|p| p.pos);
        let root_prev_y = body.root_prev.map_or(0.0, |p| p[1]);
        let ps = PoseState {
            parts: c.parts,
            bl: Default::default(),
            pin: Default::default(),
            along: st.along,
            names,
            turn_rate: Some(st.turn_rate),
            quat: Some(Quat(c.quat)),
            cursor: body.stack.log.0.len(),
            aim: None,
            pts: None,
            shoot: Some(crate::shoot::Shoot { blocked: false, autoaimed: false }),
            cam: None,
        };
        Ok(Player {
            body,
            btn: crate::stance::Button { peak: 0.0, ended: false, armed: false },
            ps,
            pad: {
                // (the sticks as a new game's options leave them: `StickType::new_game`)
                let mut p = crate::pad::Pad::centred();
                p.types = [crate::pad::StickType::new_game(0), crate::pad::StickType::new_game(1)];
                p
            },
            ctrl: crate::ctrl::Ctrl { throttle: [0.0; 4], aim_pitch: c.aim_pitch.unwrap_or(st.aim.init), m_138: 0.0, look_latch: 0, ..Default::default() },
            pos: c.place,
            quat: Quat(c.quat),
            vel_w: [0.0; 3],
            m_1344: [0.0, 1.0, 0.0],
            alt: Ground { pos: c.place, norm: [0.0, 1.0, 0.0], flags: 0, region: u32::MAX },
            h1100: None,
            h1120: false,
            m1120: None,
            ai_look: None,
            blink: None,
            look: Look { animate_me: true, interpolate: true, lean: false, recoil_on: false, recoil: 0.0, look_dir: [0.0, 0.0, -1.0], look_done: true },
            gate: constructed_gate(),
            gate_computed: true,
            ctl_pause_ctrl: false,
            cnp_last: None,
            gunner_last: None,
            node_m: None,
            kit_drop: None,
            ai_steps: None,
            ctl_dead_ticks: false,
            clock: None,
            m420: 0.0,
            cut: constructed_cut(),
            // the wall step's and the foot pin's state as the constructor leaves it: no aim or fire
            // point (UpdateAimParams' first run sets them), m_interp1 0, the weapon-up's weights 0
            // (m_wep_seq's constructor: the linear weight's fallback where no weapon-up is traced),
            // m_animate_footsteps true, not turning, weapon 0 -- each tick's own from here
            ws: Some(record::Ws {
                aimpt: false,
                firept: false,
                interp1: 0.0,
                aimpos: [0.0; 3],
                wep_weight: 0.0,
                wep_linear_weight: 0.0,
                animate_footsteps: true,
                is_turning: false,
                weapon_id: 0,
            }),
            frames: 0,
            rand: crate::ai::Lcg::srand(1),
            stream: None,
            root_prev_y,
            ctl_no_root_follow: false,
            ctl_no_dive: false,
            aim_on: c.aim_on,
            ctl_no_tilt: false,
            ctl_ppt: 0,
            m258: true,
            ctl_no_258_clear: false,
            inside: None,
            ctl_no_ground_keep: false,
            cam_z: None,
            first_frame: c.first_frame,
            zoom: Default::default(),
            ladder_met: false,
            alt_chars: false,
            remote: false,
            online: None,
            online_moved: 0,
            steps: Steps::default(),
            blood: None,
            blood_later: false,
            blood_due: None,
            ai_aim: None,
            fire_marks: vec![],
            aim_later: false,
            aim_due: vec![],
            pre_chars: None,
            water: vec![],
            node_quat: None,
            // CZSealBody's constructor: m_aim_dir, m_aim_goal unit_nz; the aim and reticle points not
            // written (the heap's: the port's record shows its 0xAFAFAFAF fill in the first
            // PrePostTick's prev copies, read by nothing before UpdateAimParams / SetAimPointW write them)
            aim: crate::aim::Aim { dir: [0.0, 0.0, -1.0], goal: [0.0, 0.0, -1.0], ..Default::default() },
        })
    }

    /// (lane pplayer7) After the mission's first tick: UpdateLODFlags' own once the player's node is
    /// rendered (the record's frame-0 q line has them off, every later one on).
    /// (lane aibody) The frame of an AI SEAL whose CSealCtrlAi::PreTick answers false (asleep or dozing: bits 8/9):
    /// CZSealBody::PreTick keeps `m_2e0 = dT` and returns before the stance (`m_doPostTick` false); Tick and
    /// PrePostTick return at their tests -- the body, its place and its parts stay (`sim::aipose::asleep_frame`'s rule,
    /// held on pw2a: 43/43 frames). m_424's run-down and the fade are not kept by this body.
    pub fn asleep_tick(&mut self, dt: f32) {
        self.frames += 1;
        self.body.m_2e0 = dt;
    }

    /// (lane aibody) UpdateLODFlags' flags as the camera SEAL's PreTick wrote them on this AI SEAL (its
    /// m_interpolate_animations, m_lean_into_turns, m_do_weapon_recoil; m_blink_eyes is not kept by this body).
    pub fn set_lod(&mut self, interpolate: bool, lean: bool, recoil: bool) {
        self.look.interpolate = interpolate;
        self.look.lean = lean;
        self.look.recoil_on = recoil;
    }

    /// (lane ai21) func_0060FA90 on this (AI) body: `SetAimPointW(point, NULL, false)` -- UpdateAimDir from the body's
    /// place, turn and m_curr_aimpos, the goal in the stance's limits (held by aiaim_record) -- and its answer. Prone
    /// (AimAttainable reads a camera this body has none of) refused.
    pub fn ai_aim_at(&mut self, st: &Statics, vu0: &mut Vu0, point: Option<P>) -> R<bool> {
        let lim = st.aim_lim.ok_or("SetAimPointW: the aim's limits (dynamics.rdr) not read")?;
        let s = &self.body;
        let b = crate::aim::Body { pos_w: self.pos, quat: self.quat.0, state: s.stack.state, base_state: s.peek_base_state(), vel_m: s.vel_m, cam_z: None, ground: Some(self.m_1344) };
        self.aim.ai_aim_at(vu0, &lim, &b, point)
    }

    /// (lane ai24) `CZSealBody::SetAimDirR(dir, reset)` (seal_weapon.cpp, OVL2 0x5DF8B0): CalcAimGoal from the aim's
    /// origin along `dir` (SetSprayTimer's unit -z); with no goal and `reset` the goal the unit -z.
    pub fn ai_aim_dir_r(&mut self, st: &Statics, vu0: &mut Vu0, dir: P, reset: bool) -> R<bool> {
        let lim = st.aim_lim.ok_or("SetAimDirR: the aim's limits (dynamics.rdr) not read")?;
        let s = &self.body;
        let b = crate::aim::Body { pos_w: self.pos, quat: self.quat.0, state: s.stack.state, base_state: s.peek_base_state(), vel_m: s.vel_m, cam_z: None, ground: Some(self.m_1344) };
        let ok = self.aim.calc_aim_goal(vu0, &lim, &b, dir)?;
        if !ok && reset {
            self.aim.goal = [0.0, 0.0, -1.0];
        }
        Ok(ok)
    }

    /// (lane ai21) `CZSealBody::SetWeaponState(state)` asked by the controller (AttackTick, func_00565B80,
    /// FireWhenReady), `m_258`'s bit 0 as the draw's leave.
    pub fn ai_set_weapon_state(&mut self, state: u32) -> R<()> {
        self.body.set_weapon_state(state, self.m258)
    }

    /// (lane aibody12) `CZKit::Reload()` on this body's kit (CAiSReload's Virtual14): whether a reload began.
    pub fn ai_reload(&mut self, cx: &Ctx) -> R<bool> {
        self.body.kit_reload(cx)
    }

    /// (lane ai21) `CanFire(true, true)` on this body (FireWhenReady's).
    pub fn ai_can_fire(&self, cx: &Ctx) -> R<bool> {
        self.body.can_fire(cx, true, true)
    }

    /// (lane ai21) CZKit::WillFireWeapon on this body's kit as AttackTick's end asks it (the weapon-up's Weight, no
    /// infinite ammunition, CanFire(true, not thrown) on the body where the kit asks it).
    pub fn ai_will_fire(&mut self, cx: &Ctx) -> R<bool> {
        let s = &mut self.body;
        let w = s.wep_weight().ok_or("WillFireWeapon: the body's weapon-up not made")?;
        let mut k = s.kit.clone();
        let (t0, r0) = (k.trigger, k.waiting_to_raise);
        let mut cf = None;
        let r = k.will_fire_gate(w, false, &mut |nt| {
            let c = s.can_fire(cx, true, nt);
            cf = Some(format!("{c:?}"));
            c
        });
        if std::env::var_os("AI25_TRACE").is_some() {
            eprintln!(
                "[ai25] WillFireWeapon: trig {t0} -> {} raise {r0} -> {} weight {w} burst {} m_81c {} can_fire {cf:?} state {:?} -> {r:?}",
                k.trigger, k.waiting_to_raise, k.burst_count, k.m_81c, s.kit.wep.as_ref().map(|w| w.state)
            );
        }
        s.kit = k;
        r
    }

    /// (lane ai21) `m_weapon_state` (bit 4 kept: FireWhenReady compares it whole with 1); None: no weapon-up.
    pub fn weapon_state(&self) -> Option<u32> {
        self.body.kit.wep.as_ref().map(|w| w.state)
    }

    pub fn first_tick_done(&mut self) {
        self.look.interpolate = true;
        self.look.lean = true;
        self.look.recoil_on = true;
    }

    /// (lane pplayer6) The mission ZAnim's PLAYER_CONTROLS (CftsPlayer::CmdTickControls): `off` clears
    /// the controller's `m_input_enabled`, else sets it -- for the walk that runs the command (lane
    /// pworld's `client::mzfree`). CSealCtrl::OnMissionEnd's clear is the mission's end (not run here).
    pub fn player_controls(&mut self, off: bool) {
        self.gate.input_enabled = !off;
    }

    /// (lane aibody10) `CZSealBody::TeleportTo(const CMatrix *m)` (seal.cpp 0x546CF0) on the body's words:
    /// ResetAltitude(m's y) -- `m_alt` and bit 8 (the ground probe asked: every SEAL's here); `m_last_altitude` at
    /// m's place, the normal up, no polygon or node (as LoadVehicle's TeleportTo leaves it in [`Player::created`]);
    /// the snake path's points cleared (func_00525200: the caller's, an AI master's `m_snakePath`);
    /// CEntity::TeleportTo (ent_main.cpp): m_velW, m_velM, m_velR, m_next_velw zeroed (m_velR / m_next_velw are
    /// the tick's own, recomputed before read), `m_quat = m->ToQuat().Normalize()`, m_next_quat, the node at m
    /// (here the node is rebuilt from `m_quat` and `m_posW`: [`Player::node_matrix`]), UpdatePosW (m's place),
    /// UpdateAiMapLoc (the caller's cells read `pos`). Not a player: the camera's regions untouched.
    pub fn teleport_to(&mut self, m: &[f32; 16]) {
        let (pos, quat) = teleport_place(m);
        self.body.fall.m_alt = pos[1];
        self.alt = Ground { pos, norm: [0.0, 1.0, 0.0], flags: 0, region: u32::MAX };
        self.vel_w = [0.0; 3];
        self.body.fall.vel_w = [0.0; 3];
        self.body.vel_m = [0.0; 3];
        self.quat = quat;
        self.ps.quat = Some(quat);
        self.pos = pos;
        self.node_m = Some(*m);
    }

    /// (lane pplayer12) `CZSealBody::TeleportTo(pos, NULL)` (seal.cpp): as [`Player::teleport_to`] but the turn
    /// kept -- CEntity::TeleportTo(pos, quat) with no quat leaves m_quat / m_next_quat and the node's rows. The
    /// harness's lift (the port's PLAT_SIM_LIFT, NOT the game) calls it with the place raised.
    pub fn teleport_pos(&mut self, pos: P) {
        self.body.fall.m_alt = pos[1];
        self.alt = Ground { pos, norm: [0.0, 1.0, 0.0], flags: 0, region: u32::MAX };
        self.vel_w = [0.0; 3];
        self.body.fall.vel_w = [0.0; 3];
        self.body.vel_m = [0.0; 3];
        self.pos = pos;
        if let Some(m) = self.node_m.as_mut() {
            m[12..15].copy_from_slice(&pos);
        }
    }

    /// The node's matrix (`m_quat` and `m_posW`), the rows the axes.
    pub fn node_matrix(&self) -> [f32; 16] {
        if let Some(m) = self.node_m {
            return m;
        }
        let mut m = gamez::chars::IDENTITY;
        gamez::chars::quat_to_matrix(&self.quat.0, &mut m);
        m[12..15].copy_from_slice(&self.pos);
        m
    }

    /// (lane n50) `CZSealBody::HandleBloodDrip` (seal_env.cpp, OVL2 0x5A33B0; PrePostTick's last call): a wounded SEAL
    /// (m_health below 1), offline, drips blood on its timer: run down by dT while above 0, else drawn again
    /// (`3 * Rand01()`), a decal picked (`rand() % n` with more than one), and with m_last_altitude's node -- GetVisualNode
    /// of none is none, of any node a node (its visual, or the world's child) -- its size drawn (RandSize's Rand01: the
    /// range lost, `min + r * (max - max)`) and the decal applied (ApplyDecal: not modelled -- it draws nothing). The
    /// altitude's node: none after TeleportTo (no polygon, region -1), a polygon's with a flag word; a ground with no
    /// polygon otherwise (a SEAL's node or none) is refused.
    /// (lane n50) HandleBloodDrip run by the caller at the PrePostTick pass (`blood_later`), on the health the tick left.
    pub fn blood_drip_later(&mut self, health: Option<crate::damage::Health>) -> R<()> {
        let Some(dt) = self.blood_due.take() else { return Ok(()) };
        let keep = std::mem::replace(&mut self.body.fall_health, health);
        let r = self.blood_drip(dt);
        self.body.fall_health = keep;
        r
    }

    /// (lane n50, WIP 53) This body's PrePostTick draws at its turn in the caller's pass: each pull's aim draws
    /// ([`Self::aim_later`]: the stream's state kept in `fire_marks` with their count, for the caller's rounds), then
    /// HandleBloodDrip ([`Self::blood_drip_later`]) on `health`.
    pub fn pre_post_later(&mut self, health: Option<crate::damage::Health>) -> R<()> {
        for d in std::mem::take(&mut self.aim_due) {
            self.fire_marks.push((self.rand, d));
            for _ in 0..d {
                self.rand.rand();
            }
        }
        self.blood_drip_later(health)
    }

    fn blood_drip(&mut self, dt: f32) -> R<()> {
        let Some(b) = self.blood.as_mut() else { return Ok(()) };
        if self.online.is_some() || self.remote {
            return Ok(());
        }
        let h = self.body.fall_health.as_ref().ok_or("HandleBloodDrip: the SEAL's health (m_health) not known")?;
        if !(h.health < 1.0) {
            return Ok(());
        }
        if b.timer > 0.0 {
            b.timer -= dt;
            return Ok(());
        }
        let n = b.textures;
        let node = if self.alt.flags != 0 {
            true
        } else if self.alt.region == u32::MAX {
            false
        } else {
            return Err("HandleBloodDrip: m_last_altitude with no polygon (a SEAL's node or none: GetSeal not modelled)");
        };
        let draw = |p: &mut Player| match &p.stream {
            Some(x) => x.borrow_mut().draw(&mut p.rand),
            None => p.rand.rand(),
        };
        let r = draw(self);
        let timer = 3.0f32 * (4.656_613e-10f32 * r as f32);
        if n > 1 {
            draw(self);
        }
        if n > 0 && node {
            draw(self);
        }
        let b = self.blood.as_mut().unwrap();
        b.timer = timer;
        b.drips += (n > 0 && node) as usize;
        Ok(())
    }

    /// (lane snd7) `CZSealBody::HandleSealStep`: on a looping top blend, the left foot's step as its phase
    /// enters (0, 0.5) and the right's as it enters (0.5, 1), each once, on the ground -- the foot's place
    /// (`PartInSpace`, turned by `m_quat`, at `m_posW` -- the frame's start's: the step moved the node, not yet m_posW) and HandleFootfallSound's choice kept in `steps.falls`
    /// (the left's not in the prone state 2). Still, or in a state other than standing, only with the
    /// controller's third throttle past 0.1 either way, or moving in states 1, 2 and 9.
    fn seal_step(&mut self, st: &Statics, vu0: &mut Vu0, inp: &Input) -> R<()> {
        let s = &self.body;
        let cx = st.cx;
        let animate = self.ws.as_ref().is_some_and(|ws| self.ai_steps.unwrap_or(ws.animate_footsteps || self.gate_computed));
        if !animate {
            return Ok(());
        }
        let parts = &self.ps.parts;
        let (Some(lf), Some(rf)) = (crate::pose::named(parts, "lfoot"), crate::pose::named(parts, "rfoot")) else {
            return Ok(());
        };
        // (an AI stopped: its controller's PostTick zeroed m_throttle before the step reads it)
        let thr = if inp.ai_stopped { [0.0f32; 4] } else { self.ctrl.throttle };
        let v = s.vel_m;
        let moving = !(v[0] * v[0] + v[1] * v[1] + v[2] * v[2] <= 0.25);
        let state = s.stack.state;
        // GetSpeedState: SPEED_STILL (1) below 0.25 (and off the states 0-2), SPEED_SLOW 2, SPEED_FAST 3
        let speed = if matches!(state, 0..=2) && moving { 2 } else { 1 };
        if (state != 0 || speed < 2) && !(matches!(state, 1 | 2 | 9) && moving) && thr[2] < 0.1 && !(thr[2] <= -0.1) {
            return Ok(());
        }
        let Some(top) = s.stack.top() else { return Ok(()) };
        if top.flags & 0x40 == 0 {
            return Ok(());
        }
        let t = top.tfrac - top.tfrac.floor();
        let airborne = s.airborne;
        let prone = s.get_stance(cx, false)? == crate::body::STATE_PRONE;
        let run = [thr[0], thr[1], thr[2]].iter().any(|&x| x > 0.5 || x < -0.5);
        let gait = if prone {
            2
        } else if run {
            0
        } else {
            1
        };
        let flat = !s.ai.0 && !self.remote && self.zoom.state > 0;
        let fall = |vu0: &mut Vu0, part: usize| -> R<Footfall> {
            let (p, _) = parts.part_in_space(vu0, part, None)?;
            let p = vu0.apply(&self.quat, p).ok_or("CQuat::Apply")?;
            let w = self.steps.pos_w;
            let pos = [p[0] + w[0], p[1] + w[1], p[2] + w[2]];
            Ok(Footfall { pos, material: self.steps.on_material, gait, flat })
        };
        let mut falls = vec![];
        let (mut left, mut right) = (self.steps.left, self.steps.right);
        if t > 0.0 && t < 0.5 {
            if !left && !airborne {
                left = true;
                if state != 2 {
                    falls.push(fall(vu0, lf)?);
                }
            }
        } else if left {
            left = false;
        }
        if t > 0.5 && t < 1.0 && !airborne {
            if !right {
                right = true;
                falls.push(fall(vu0, rf)?);
            }
        } else if right {
            right = false;
        }
        self.steps.left = left;
        self.steps.right = right;
        self.steps.falls.extend(falls);
        Ok(())
    }

    fn snap(&self) -> Snap {
        Snap {
            pos: self.pos,
            quat: self.quat.0,
            vel_m: self.body.vel_m,
            vel_w: self.vel_w,
            st: self.body.stack.state,
            sthr: [self.body.m_23c, self.body.m_240, self.body.m_244],
            node_z: self.node_m.map(|m| [m[8], m[9], m[10]]),
        }
    }

    /// One frame of the player (see the module's doc).
    pub fn tick(&mut self, st: &Statics, col: &mut Collide, vu0: &mut Vu0, inp: &Input) -> R<Frame> {
        match self.tick_first(st, col, vu0, inp)? {
            Half::Done(out) => Ok(out),
            Half::Mid(m) => self.tick_second(st, col, vu0, inp, *m),
        }
    }

    /// (lane ai13) The frame up to CollidePlayers (the scheduler's entity_tick): `Half::Done` a frame that
    /// ended before it (whole), `Half::Mid` to be finished by [`Player::tick_second`] on the same input once
    /// every SEAL's CollidePlayers ran.
    pub fn tick_first(&mut self, st: &Statics, col: &mut Collide, vu0: &mut Vu0, inp: &Input) -> R<Half> {
        let ladders = col.ladder_hits;
        let out = self.tick_a(st, col, vu0, inp);
        self.ladder_met |= col.ladder_hits != ladders;
        match out? {
            Half::Done(out) => Ok(Half::Done(self.tick_after(st, col, vu0, inp, out)?)),
            m => Ok(m),
        }
    }

    /// (lane ai13) The frame from CollidePlayers on (entity_preposttick and after).
    pub fn tick_second(&mut self, st: &Statics, col: &mut Collide, vu0: &mut Vu0, inp: &Input, mid: Mid) -> R<Frame> {
        let ladders = col.ladder_hits;
        let out = self.tick_b(st, col, vu0, inp, mid);
        self.ladder_met |= col.ladder_hits != ladders;
        self.tick_after(st, col, vu0, inp, out?)
    }

    fn tick_after(&mut self, st: &Statics, col: &mut Collide, vu0: &mut Vu0, inp: &Input, out: Frame) -> R<Frame> {
        let mut out = out;
        // (lane pplayer4) the reticle cast here: CheckDIShoot from the camera's eye and matrix
        if let (true, Some(lim), None, Some(cam)) = (self.aim_on, st.aim_lim, &inp.aim_points, &inp.shoot) {
            out.shoot = Some(self.check_di_shoot(st, col, vu0, &lim, cam)?);
            return Ok(out);
        }
        // (lane pplayer3) the camera's CheckDIShoot after every entity's tick, the player's held
        // frames too: SetAimPointW with the world's reticle (the feed's calls)
        if let (true, Some(lim), Some(calls)) = (self.aim_on, st.aim_lim, &inp.aim_points) {
            let s = &self.body;
            let b = crate::aim::Body {
                pos_w: self.pos,
                quat: self.quat.0,
                state: s.stack.state,
                base_state: s.peek_base_state(),
                vel_m: s.vel_m,
                cam_z: inp.aim_cam_z,
                ground: Some(self.m_1344),
            };
            self.cam_z = inp.aim_cam_z;
            for &(pt, norm, keep) in calls {
                self.aim.set_aim_point_w(vu0, &lim, &b, pt, norm, keep)?;
            }
        }
        Ok(out)
    }

    /// `CZSealBody::CheckDIShoot(from, mat)` on this side's aim and kit (`crate::shoot`): the
    /// reticle's ray, the SetAimPointW calls, the blocked-reticle probe; `m_retblocked` kept across
    /// frames (`PoseState::shoot`, seeded from a record).
    pub fn check_di_shoot(&mut self, st: &Statics, col: &mut Collide, vu0: &mut Vu0, lim: &crate::aim::Limits, cam: &ShootCam) -> R<crate::shoot::Out> {
        let answer = cam.assist;
        let mut assist = |_: Option<P>| -> R<Option<P>> { answer.ok_or("the aim's assist (func_005AB1C0: the player's targets, their flags, the screen projection): not computed") };
        self.check_di_shoot_with(st, col, vu0, lim, cam, &mut assist)
    }

    /// (lane n49) [`Self::check_di_shoot`] with the assist computed by the caller (func_005AB1C0 given the camera's hit,
    /// then PerturbAim: the aim point, or none).
    pub fn check_di_shoot_with(
        &mut self,
        st: &Statics,
        col: &mut Collide,
        vu0: &mut Vu0,
        lim: &crate::aim::Limits,
        cam: &ShootCam,
        assist: &mut dyn FnMut(Option<P>) -> R<Option<P>>,
    ) -> R<crate::shoot::Out> {
        let mats = st.mats;
        let s = &mut self.body;
        let body = crate::aim::Body {
            pos_w: self.pos,
            quat: self.quat.0,
            state: s.stack.state,
            base_state: s.peek_base_state(),
            vel_m: s.vel_m,
            cam_z: Some([cam.mat[8], cam.mat[9], cam.mat[10]]),
            ground: Some(self.m_1344),
        };
        self.cam_z = Some([cam.mat[8], cam.mat[9], cam.mat[10]]);
        let shoot = self.ps.shoot.as_mut().ok_or("CheckDIShoot without m_retblocked's first state (no record's Ac line at the seed)")?;
        let cur = s.kit.cur();
        let wep = s.kit.wep.as_mut().ok_or("CheckDIShoot without the weapon-up (m_wep_seq)")?;
        let linear = crate::kit::seq_linear_weight(&mut wep.seq);
        let input = crate::shoot::ShootIn {
            from: cam.from,
            mat: cam.mat,
            mid_plane: cam.mid_plane,
            net: cam.net,
            auto_aim: cam.auto_aim,
            reticule: cam.reticule,
            item: cur.map(|w| w.id),
            max_range: cur.map_or(0.0, |w| w.max_range),
            weapon_state: wep.state,
            eb8: self.gate.eb8,
        };
        shoot.check_di_shoot(col, vu0, mats, &mut self.aim, lim, &body, &input, linear, assist)
    }

    /// (lane aibody19) CTPlay::Tick's state 1 on this body as the walk asked it (seal_tasks.cpp, OVL2 0x5D2F30): the
    /// anim pushed by func_00588BC0(type, state, 0, 0) unless it is the top blend's m_animType already, the state the
    /// block's byte 0x21 (11: CBody::m_state). The walk's read of the top (state 4) was the frame's start: a PreTick
    /// that changed it refuses. A push whose PickVariant would draw refuses (its draw is the walk's, earlier in the stream).
    pub fn walk_anims_run(s: &mut Body, cx: &crate::machine::Ctx) -> R<()> {
        if let Some(read) = s.walk_top.take() {
            let now = s.stack.top().map_or(-1, |t| t.anim_type as i32);
            if now != read {
                return Err("ai::ANIMATE: the walk read the top blend before this body's PreTick changed it (the walk runs after entity_pre_tick)");
            }
        }
        for op in std::mem::take(&mut s.walk_anims) {
            let (anim, stance) = match op {
                crate::machine::WalkOp::Anim(a, st) => (a, st),
                crate::machine::WalkOp::Bind(set, keep) => {
                    s.bind_anim_set(cx, set, keep)?;
                    continue;
                }
            };
            let top = s.stack.top().ok_or("ai::ANIMATE: func_00555170's top blend none (the game reads through it)")?.anim_type as i32;
            if !walk_push_asked(top, anim) {
                s.walk_pushed.1 += 1;
                continue;
            }
            let state = if stance == 11 { s.stack.state as i32 } else { stance as i32 };
            let prev = cx.draws.borrow_mut().replace(crate::machine::Draws::any(&[]));
            let r = s.push(cx, anim, state, false);
            *cx.draws.borrow_mut() = prev;
            match r {
                Ok(_) => s.walk_pushed.0 += 1,
                Err("a weighted draw the port's PickVariant did not make") => {
                    return Err("ai::ANIMATE: func_00588BC0's PickVariant draws (the walk's place in the stream, before the body's frame)");
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// What ThrottlesPreTick and TickAimPitch read of the body (`options`: the frame's `[sim] O`).
    fn ctrl_gate(&self, options: Option<(f32, bool)>) -> crate::ctrl::Gate {
        let g = &self.gate;
        crate::ctrl::Gate {
            menu_up: (g.menustate > 1 && g.menustate < 6) || !g.input_enabled,
            zoom: g.zoom,
            binocs: g.binocs,
            scope: g.scope,
            prone: self.body.stack.state == 2,
            tilt: Some({
                let mut m = gamez::chars::IDENTITY;
                gamez::chars::quat_to_matrix(&self.quat.0, &mut m);
                ([-m[8], -m[9], -m[10]], if self.ctl_no_tilt { [0.0, 1.0, 0.0] } else { self.m_1344 })
            }),
            pitch_factor: options.map(|o| o.0),
            eb8: g.eb8,
            zoomval: g.zoomval,
            // the bob reads the zoom state as the last tick left it (sim::zoom steps it after)
            bob: Some((options.map(|o| o.1 && !g.eb8), self.zoom.state as i32, self.body.stack.state)),
            // (lane pplayer16) m_netlife: the constructor's NETLIFE_UP until a death -- SetHealth's OnDeath sets
            // NETLIFE_DOWN (seal.cpp: m_netlife = 2) as it clears m_isAlive; offline nothing else writes it before
            // PostMortemPreTick's respawn (DEAD, the same clamp)
            netlife_up: Some(self.body.alive),
        }
    }

    /// (lane pplayer16) The death camera's head turn (UpdateDeathCamState's func_00594600: CSealCtrl::TickAimPitch(dT,
    /// rate) on the killed SEAL's controller, camera.cpp -- RotateHead to the new pitch, SetThrottle(3, step), m_60).
    pub fn dead_head_turn(&mut self, aim: &crate::ctrl::AimLimits, dt: f32, rate: f32) -> R<()> {
        let gate = self.ctrl_gate(None);
        self.ctrl.tick_aim_pitch_rate(dt, rate, &gate, aim)
    }

    /// (lane pplayer16) `m_fwdlook.vec.x` as RotateHead left it (CQuat::MakeXRot: sin of half the pitch; 0 the identity).
    pub fn fwdlook_x(&self) -> f32 {
        if self.ctrl.aim_pitch != 0.0 { (0.5 * self.ctrl.aim_pitch).sin() } else { 0.0 }
    }

    fn tick_a(&mut self, st: &Statics, col: &mut Collide, vu0: &mut Vu0, inp: &Input) -> R<Half> {
        match self.tick_pre(st, col, vu0, inp)? {
            PreHalf::Done(out) => Ok(Half::Done(out)),
            PreHalf::Pre(p) => self.tick_rest(st, col, vu0, inp, *p),
        }
    }

    /// (lane pplayer18) The frame's PreTick alone (the scheduler's entity_pre_tick, priority 1.0): `PreHalf::Pre` to
    /// be finished by [`Player::tick_first_rest`] once the passes between it and entity_tick (4.6) ran -- the
    /// mission's CZAnims (3.0: the walk, which may switch the controllers off and set the menu state) among them.
    pub fn tick_first_pre(&mut self, st: &Statics, col: &mut Collide, vu0: &mut Vu0, inp: &Input) -> R<PreHalf> {
        let ladders = col.ladder_hits;
        let out = self.tick_pre(st, col, vu0, inp);
        self.ladder_met |= col.ladder_hits != ladders;
        match out? {
            PreHalf::Done(out) => Ok(PreHalf::Done(self.tick_after(st, col, vu0, inp, out)?)),
            p => Ok(p),
        }
    }

    /// (lane pplayer18) The frame from the Tick on (entity_tick) to CollidePlayers, after [`Player::tick_first_pre`]:
    /// `inp` the Tick's input (its `switch` as the walk left it); as [`Player::tick_first`] from there.
    pub fn tick_first_rest(&mut self, st: &Statics, col: &mut Collide, vu0: &mut Vu0, inp: &Input, pre: PreMid) -> R<Half> {
        let ladders = col.ladder_hits;
        let out = self.tick_rest(st, col, vu0, inp, pre);
        self.ladder_met |= col.ladder_hits != ladders;
        match out? {
            Half::Done(out) => Ok(Half::Done(self.tick_after(st, col, vu0, inp, out)?)),
            m => Ok(m),
        }
    }

    fn tick_pre(&mut self, st: &Statics, col: &mut Collide, vu0: &mut Vu0, inp: &Input) -> R<PreHalf> {
        let cx = st.cx;
        let dt = inp.dt;
        let mut out = Frame::default();
        self.frames += 1;
        if let Some(w) = self.body.wep_weight() {
            self.body.wep_w = w;
        }
        // CPad::Tick and the controller's ThrottlesPreTick
        let sticks = self.pad.tick(inp.raw, dt);
        if let Some(m) = inp.menu {
            self.gate.menustate = m;
        }
        // (lane pplayer8) the zoom buttons are stepped after the hot swaps (below)
        let zoom_pressed = self.gate.menustate == 0 && (inp.state.get(4) == Some(&1) || inp.state.get(5) == Some(&1));
        if zoom_pressed && !self.gate_computed {
            return Err("the zoom buttons on a seeded player (its zoom state not traced in the seed): not written");
        }
        let g = self.gate.clone();
        let gate = self.ctrl_gate(inp.options);
        // (lane pplayer6) CSealCtrl::PreTick returns at once while the game is paused (data_0043668C's
        // 1 or 2) or the controllers are off (data_003DF1B0) -- the body's m_doPostTick false
        // (`Input::ticks`): the throttles, the stance button and the jump not run, m_throttle kept
        // (p6-pstrafe-1 843: the pause menu opened on a turn, the port's turn throttle held)
        // (lane n36) CSealCtrl::PreTick online (seal_control.cpp, before ThrottlesPreTick): the ground not taken for
        // more than 0.6 s of theMission's clock (`m_420`) -- TeleportTo(m_last_altitude's place, m_quat), the throttles
        // zeroed and the PreTick over (no ThrottlesPreTick, stance button, jump, kit buttons nor weapon state). A
        // respawn after a long death meets it once (the dead body takes no ground; ReCreate keeps m_420): ckl1's
        // joiner holds weapon state 2 through its first tick after the pause and draws at the second.
        let ground_stop = inp.ticks
            && self.online.is_some()
            && !self.remote
            && inp.ai.is_none()
            && !(self.body.stack.state == 8 && !self.ctl_dead_ticks)
            && match self.clock {
                Some(c) => !(c - self.m420 <= 0.6),
                None => return Err("an online player's PreTick with theMission's clock not given (the 0.6 s ground watch)".into()),
            };
        if ground_stop {
            self.teleport_pos(self.alt.pos);
            // CEntity::TeleportTo's quat: m_quat as it is, the node's rows rebuilt from it
            self.node_m = None;
            self.ctrl.throttle[..3].fill(0.0);
            eprintln!("[n36] the online ground watch: {:.3} s off the ground -- TeleportTo, the PreTick over", self.clock.unwrap_or(0.0) - self.m420);
        } else if inp.ticks || self.ctl_pause_ctrl {
            self.ctrl.throttles_pre_tick(&st.layout, sticks, sticks, &inp.state, &gate, &st.aim, dt)?;
        }
        // (lane aibody2) the controller's look write (its PreTick's SetDir: before Tick_0's LookTick)
        if let Some(l) = inp.ai_look {
            self.ai_look = Some(l);
        }
        if let Some((t, _, fv, fw)) = inp.ai {
            self.ctrl.throttle = t;
            self.body.fudge_m = fv;
            self.body.fudge_w = fw;
        }
        let thr = self.ctrl.throttle;
        out.thr = thr;
        // (lane pplayer16) CZSealBody::PreTick (seal.cpp): the body dead (m_state stateDead) runs the controller's
        // PostMortemPreTick -- ThrottlesPreTick alone offline (above) and the action button, read online only --,
        // TickRumbler and its own PostMortemPreTick (offline the death pending's kit drop, func_005A0040, and the
        // net life DEAD: not this side's) and returns: no stance button, jump, kit buttons, UpdateStance, base step,
        // WeaponsTick nor throttle cuts (m_23c / m_240 / m_244 kept). The top blend dead (SealTop's state 8, the
        // body not yet) skips UpdateStance, func_0057D810 and WeaponsTick alone.
        let body_dead = self.body.stack.state == 8 && !self.ctl_dead_ticks;
        if body_dead && !inp.ticks {
            return Err("a paused frame with the body dead (PostMortemPreTick on a frame the scheduler skips): not written");
        }
        let s = &mut self.body;
        // (lane n36) ThrottlesPreTick's input-off / menu arm (seal_control.cpp's, run by PreTick and -- the body dead -- by
        // PostMortemPreTick alike): past the throttles' zeroing above, SetTrigger(false) and SetWeaponState(2); PreTick then
        // returns (`weapon_ctrl`'s gate). The round's end (OnMissionEnd's m_input_enabled cleared) sends weapon state 2,
        // the dead joiner's too (ckl1's 2119: 1 -> 18 with the body dead).
        if (inp.ticks || self.ctl_pause_ctrl) && !ground_stop && inp.ai.is_none() && gate.menu_up && s.kit.on && s.kit.wep.is_some() {
            s.kit.set_trigger(false);
            s.set_weapon_state(2, true)?;
        }
        s.iszooming = self.zoom.iszooming;
        s.m_2e0 = dt;
        let draws = |p: usize, rand: &mut crate::ai::Lcg| -> Option<crate::machine::Draws> {
            Some(match &inp.draws {
                Some(d) => {
                    let mut x = d[p].clone();
                    x.origin = Some(*rand);
                    x
                }
                None => {
                    let mut d = crate::machine::Draws::default();
                    d.live = Some(*rand);
                    d
                }
            })
        };
        // (lane pplayer11) PreTick's draws from its start: the stance button's dive pushes its anims there
        *cx.draws.borrow_mut() = draws(0, &mut self.rand);
        attach_stream(cx, &self.stream);
        // the stance button (the controller's PreTick)
        let sb = crate::stance::Body {
            desired: s.desired_state,
            top_state: s.stack.top().map_or(0, |t| t.state as i32),
            inwater: s.inwater,
            waterdepth: s.waterdepth,
            vel_m: s.vel_m,
        };
        if body_dead {
        } else if let Some((_, st, _, _)) = inp.ai {
            if let Some(st) = st {
                s.desired_state = st;
            }
        } else if inp.ticks {
            // (lane pplayer11) a hard press running: func_00584B00 asked and the dive (func_0057E540) taken on
            // the body -- m_velW the last tick's, m_root's height the last pose's
            let root_y = self.ps.parts.id("skel_root").and_then(|i| self.ps.parts.part(i)).map(|p| p.pos[1]);
            let vel_w = self.vel_w;
            let no_dive = self.ctl_no_dive;
            let mut dive = || -> Result<bool, &'static str> {
                if no_dive || !s.dive_may(cx)? {
                    return Ok(false);
                }
                s.fall.vel_w = vel_w;
                s.dive(cx, root_y.ok_or("the dive's m_fac: no posed root")?)?;
                Ok(true)
            };
            let d = crate::stance::tick_dive(
                &mut self.btn,
                &sb,
                g.menustate != 0,
                inp.state.get(6).copied().unwrap_or(0),
                inp.held,
                &mut dive,
            )?;
            s.desired_state = d;
        }
        out.desired_state = s.desired_state;
        // lane pplayer2: the controller's jump (CSealCtrl::PreTick, seal_control.cpp): with jump and
        // action on one button (IsJumpAndActionShared), its press (function 0, out of the menus) jumps
        // when the SEAL moves or no action is offered; else function 5's press jumps when
        // func_005B4340(seal, 11) lets it -- either way not with m_action_selection's 0x2000, 0x20000
        // or 0x80 (ExecuteDelayedAction_Jump: m_action_jump, taken by the next Tick)
        let key = |f: usize| -> u8 {
            let b = st.layout.buttons[f];
            if b == crate::ctrl::BUTTON_NONE { 0 } else { inp.state.get(b as usize).copied().unwrap_or(0) }
        };
        if inp.ticks && g.menustate != 1 && !body_dead && !ground_stop {
            let sel = inp.action_selection;
            let sel_ok = sel & 0x2000 == 0 && sel & 0x20000 == 0 && sel & 0x80 == 0;
            if st.layout.buttons[5] == st.layout.buttons[0] {
                if g.menustate == 0 && key(0) == 1 {
                    let jump = !(thr[2].abs() <= 0.0) || !(thr[1].abs() <= 0.0) || sel == 0;
                    if jump && sel_ok {
                        s.action_jump = true;
                    }
                }
            } else if key(5) == 1 && sel_ok && s.act_ok(cx, 11)? {
                s.action_jump = true;
            }
        }
        out.m_alt = s.fall.m_alt;
        if !inp.ticks {
            // (lane ai2) PreTick's draws taken from the record's values move the one stream by their count
            if let Some(d) = cx.draws.borrow_mut().take()
                && d.live.is_none()
            {
                for _ in 0..d.taken {
                    self.rand.rand();
                }
            }
            // PostPreTick runs for every entity (CEntity::PrePostTickAll): m_258's bit 0 set
            self.m258 = true;
            out.e = self.snap();
            return Ok(PreHalf::Done(out));
        }
        // lane pplayer2: the controller's PreTick on the kit (mrun's order): the hot swaps inside
        // `m_menustate != 1`, the reload asked, the trigger by the Fire button, the weapon state
        let feed = inp.fire.unwrap_or_default();
        out.may_fire[0] = Some(self.m258);
        let may = feed.may_fire.unwrap_or(self.m258);
        // (lane ai25) an AI-driven SEAL: CSealCtrlAi::PreTick (seal_ai.cpp) does not call CSealCtrl::PreTick -- no hot
        // swap, zoom, reload button, SetTrigger by the Fire button nor the weapon state's button machine; the AI's
        // trigger and weapon state are its AttackTick's (SetTrigger, SetWeaponState). Run here they let the AI's
        // trigger go every frame (an empty pad), so the kit's Tick never fired what WillFireWeapon granted.
        if s.kit.on && inp.ai.is_none() && !body_dead && !ground_stop {
            let zoomed = g.zoom > 1.01 || g.scope || g.binocs;
            if g.menustate != 1 {
                s.hot_swap(cx, &inp.state, zoomed)?;
            }
            // (lane pplayer8) CSealCtrl's zoom buttons (seal_control.cpp, after the hot swaps): CanZoom, then
            // m_state[5] pressed DecrZoomState, else m_state[4] IncrZoomState, the menu down. The carried
            // body's opacity (m_carry) is not modelled (no carry here: CanZoom refuses one). The kit's gate
            // (GetCurZoom, IsUsingBinocs, IsUsingScope) is read from the new state on the next PreTick.
            if zoom_pressed && s.can_zoom(cx)? {
                let sel = s.kit.selected.max(0) as usize;
                let item = s.kit.items.get(sel).map(|x| x.0).ok_or("the zoom with no current item")?;
                let weapon = s.kit.weapons.get(sel).copied().flatten();
                if item < 0 {
                    return Err("the zoom with no current item");
                }
                let zi = crate::zoom::In {
                    item: item as u8,
                    weapon: weapon.as_ref(),
                    eb8: g.eb8,
                    launcher_mode: s.kit.launcher_mode()?,
                    night: st.night,
                    prefs: st.zoom_prefs,
                    is_player: true,
                };
                if inp.state.get(5) == Some(&1) {
                    self.zoom.decr(&zi);
                } else {
                    self.zoom.incr(&zi);
                }
                s.iszooming = self.zoom.iszooming;
                // (InitializeSniperKick, counted in `sniper_kicks`: m_firerifle_kick_movedist 0 and the baseline
                // the aim pitch -- SniperTick's kick runs only once a scoped shot sets the distance, and that
                // shot is refused (`kit`: a zoomed shot's kick); its AdrenalineIncr feeds the adrenaline the
                // heartbeat and the rumble read, neither this side's)
                self.gate.zoom = self.zoom.cur_zoom(weapon.as_ref());
                self.gate.binocs = self.zoom.binocs();
                self.gate.scope = self.zoom.scope();
            }
            s.kit.binocs = g.binocs;
            s.kit.zoom = g.zoom;
            s.kit.zoomed_gate = zoomed;
            s.reload_ask(cx, &inp.state)?;
            if s.kit.throw_k.is_some() {
                return Err("the throw (the kit's grenade pull) not run here");
            }
            s.trigger_tick(&inp.state);
            if s.kit.wep.is_some() {
                let gate = (g.menustate > 1 && g.menustate < 6) || !g.input_enabled;
                s.weapon_ctrl(dt, feed.target_sum, feed.scoped.unwrap_or(g.scope), may, gate)?;
            }
        }
        let hips = crate::pose::named(&self.ps.parts, "hips")
            .and_then(|i| self.ps.parts.part_in_space(vu0, i, None).ok())
            .map(|x| x.0);
        let head = crate::pose::named(&self.ps.parts, "head")
            .and_then(|i| self.ps.parts.part_in_space(vu0, i, None).ok())
            .map(|x| x.0);
        // PreTick: UpdateStance, the peek's step, WeaponsTick, the throttle cuts
        let top_dead = s.stack.top().is_some_and(|t| t.state == 8);
        let out_1120 = std::rc::Rc::new(std::cell::Cell::new(None));
        if !body_dead && !top_dead {
            let inner = PlayEnv {
                col: &mut *col,
                vu0: &mut *vu0,
                motion: cx.motion,
                water: cx.water,
                slack: cx.slack,
                quat: self.node_quat.unwrap_or(self.quat).0,
                pos: self.pos,
                norm: self.alt.norm,
                hips,
                head,
                hit_1120: out_1120.clone(),
                rays: 0,
                chars: self.pre_chars.clone(),
            };
            let mut env = PoseEnv {
                inner: Box::new(inner),
                ps: &mut self.ps,
                motion: cx.motion,
                interpolate: true,
                posed: true,
                err: None,
                root_tests: 0,
                root_agree: 0,
            };
            // (lane n50) an AI's dive inputs (UpdateStance's func_0057E540): m_velW the last tick's, the root's height the
            // last pose's
            s.dive_in = crate::machine::DiveIn(s.ai.0.then(|| (self.vel_w, env.ps.parts.id("skel_root").and_then(|i| env.ps.parts.part(i)).map(|p| p.pos[1]))));
            s.update_stance(cx, &mut env)?;
            env.ps.sync(&s.stack.log)?;
        }
        if let Some(h) = out_1120.get() {
            self.m1120 = h;
        }
        if !body_dead && !top_dead {
            s.peek_step(cx)?;
        }
        if !body_dead && !top_dead && s.weapons_tick(dt, may)? {
            // (lane pplayer3) WeaponsTick's tail: UpdateAimDir(false), AimWeapon, then the kit's PreTick
            if let (true, Some(lim)) = (self.aim_on, st.aim_lim) {
                let b = crate::aim::Body {
                    pos_w: self.pos,
                    quat: self.quat.0,
                    state: s.stack.state,
                    base_state: s.peek_base_state(),
                    vel_m: s.vel_m,
                    // (lane pplayer5) the world camera as it stands at PreTick: the last frame's
                    // (the camera ticks after the entities)
                    cam_z: self.cam_z,
                    ground: Some(self.m_1344),
                };
                self.aim.update_aim_dir(vu0, &lim, &b)?;
                self.aim.aim_weapon(vu0, &self.ps.parts, s.item as u8)?;
            }
            // (lane pplayer7) the kit's first PreTick: CZKit::FirstFrame's ChangeItemModel(now) --
            // the parts moved at the creation (`aipose::kit_first_frame`), the stack taken over to the hand
            if let Some(h) = self.first_frame.take() {
                // (lane aibody20) ChangeToRifleMode / ChangeToPistolMode leave `m_item` 1 / 2 before func_0057D5E0's
                // remap (the Informant's binoculars: the pistol's arm, item 2 -- pw2a's first ka line)
                s.item = h;
                s.take_over(cx, h)?;
            }
            s.kit_pre_tick(cx)?;
        }
        if !body_dead && s.kit.wep.is_some() && !(self.cut.m_f7c <= 4.0) {
            return Err("PreTick's m_f7c past 4: not written");
        }
        let top = s.stack.top().ok_or("an empty stack")?;
        let mut c = self.cut.clone();
        c.airborne = s.airborne;
        c.can_turn = crate::mrun::can_turn(cx.motion, top)?;
        c.blend_eae0 = s.is_current(cx, cx.t("EAE0"));
        c.blend_46 = s.is_current(cx, 46);
        c.blend_ef08 = s.is_current(cx, cx.t("EF08"));
        c.buddy_carry_pickup = s.is_current(cx, cx.t("BuddyCarryPickup"));
        c.buddy_carried_pickup = s.is_current(cx, cx.t("BuddyCarriedPickup"));
        if !body_dead {
            let cuts = crate::body::pre_tick_cuts(thr, &c, s.stack.state, top.state as i32, g.eb8)?;
            [s.m_23c, s.m_240, s.m_244] = cuts;
        }
        out.a = Some(self.snap());
        Ok(PreHalf::Pre(Box::new(PreMid { out, g, feed, hips, head, body_dead })))
    }

    /// (lane pplayer18) The Tick half of [`Player::tick_a`] (entity_tick on).
    fn tick_rest(&mut self, st: &Statics, col: &mut Collide, vu0: &mut Vu0, inp: &Input, pre: PreMid) -> R<Half> {
        let PreMid { mut out, g, feed, hips, head, body_dead } = pre;
        let cx = st.cx;
        let dt = inp.dt;
        let keep = |rand: &mut crate::ai::Lcg, out: &mut Frame| {
            if let Some(d) = cx.draws.borrow_mut().take() {
                if let Some(l) = d.live {
                    *rand = l;
                } else {
                    // (lane ai2) the record's PickVariant values (`--pad-rec`): each is a draw of the game's one stream
                    // all the same -- the stream moved by their count (cb-die-1/corpseC frame 57: the player's `V 0 8`)
                    for _ in 0..d.taken {
                        rand.rand();
                    }
                }
                if d.made != d.same || !d.queue.is_empty() {
                    out.draws_diff.get_or_insert(format!("{:?}, {} draws left", d.first_diff, d.queue.len()));
                }
            }
        };
        let draws = |p: usize, rand: &mut crate::ai::Lcg| -> Option<crate::machine::Draws> {
            Some(match &inp.draws {
                Some(d) => {
                    let mut x = d[p].clone();
                    x.origin = Some(*rand);
                    x
                }
                None => {
                    let mut d = crate::machine::Draws::default();
                    d.live = Some(*rand);
                    d
                }
            })
        };
        // (lane aibody19) the scheduler's anims (CZAnim at priority 3.0: after entity_pre_tick 1.0 and weapon_pre_tick,
        // before CAiEventTick 4.5 and entity_tick 4.6 -- st_core.cpp's AddTask list) between this body's PreTick and Tick
        Self::walk_anims_run(&mut self.body, cx)?;
        if !inp.switch {
            self.m258 = true;
            out.e = self.snap();
            return Ok(Half::Done(out));
        }
        let s = &mut self.body;
        keep(&mut self.rand, &mut out);
        if body_dead {
            // (lane pplayer16) CZSealBody::Tick for the body dead: m_f40 cleared, the weapon-up's time run down, the
            // controller's Tick, the explosion's shake -- then `m_state == stateDead` returns: no anim step,
            // Tick_0, interpolation's run-down nor ComputeNextPosition (p12-lift-1 from 1355: no Pq / Pr / Aq line,
            // the pose and m_interp1 held). m_f40 stays 0, so PrePostTick returns at once (`Mid::dead`)
            let (f44, f50, next_quat, next_velw, vel_r, wlin) = self.cnp_last.clone().ok_or("the body dead before any ComputeNextPosition (m_f44 unknown)")?;
            let ibits = ib_bits(s, cx)?;
            let top = s.stack.top().ok_or("an empty stack")?.clone();
            out.next_quat = next_quat.0;
            out.next_velw = next_velw;
            out.vel_r = vel_r;
            out.f44 = f44;
            out.interp1_cnp = s.stack.interp1;
            out.b = Some(self.snap());
            return Ok(Half::Mid(Box::new(Mid { out, f44, feed, g, f50, next_quat, next_velw, vel_r, ibits, top, wlin, alt_chars: false, chars_far: true, chars: None, chars_stand: vec![], dead: true, repel_bit0: None })));
        }
        *cx.draws.borrow_mut() = draws(1, &mut self.rand);
        attach_stream(cx, &self.stream);
        // Tick: the fall's state (PostCheckDIDown runs in the anim step), the anim step, Tick_0 (the
        // jump the controller asked taken there)
        // (lane pplayer7) TeleportTo's altitude has no polygon: IntersectStruct::GetMaterial answers 0
        // there, MaterialEx(0)'s offset (the first tick from the creation)
        let foot = if self.alt.flags == 0 && self.alt.region == u32::MAX {
            Some(st.mats.ex(0).foot_step_offset)
        } else {
            (self.alt.flags != 0).then(|| st.mats.ex(st.mats.of_poly((self.alt.flags >> 10) & 0xFF)).foot_step_offset)
        };
        s.fall.m_1344_y = self.m_1344[1];
        s.fall.vel_w = self.vel_w;
        s.fall.alt_hit = Some((self.alt.pos[1], foot));
        s.stood = false;
        s.fall.carry = false;
        // (lane pplayer3) the weapon-up's weight this side's for Tick_0's item overlays (mrun's:
        // WeaponsTick in PreTick changed it)
        if let Some(w) = s.wep_weight() {
            s.wep_w = w;
        }
        let turns0 = s.turn_setups;
        let out_1120 = std::rc::Rc::new(std::cell::Cell::new(None));
        {
            let inner = PlayEnv {
                col: &mut *col,
                vu0: &mut *vu0,
                motion: cx.motion,
                water: cx.water,
                slack: cx.slack,
                quat: self.node_quat.unwrap_or(self.quat).0,
                pos: self.pos,
                norm: self.alt.norm,
                hips,
                head,
                hit_1120: out_1120.clone(),
                rays: 0,
                chars: self.pre_chars.clone(),
            };
            let mut env = PoseEnv {
                inner: Box::new(inner),
                ps: &mut self.ps,
                motion: cx.motion,
                interpolate: self.look.interpolate,
                posed: true,
                err: None,
                root_tests: 0,
                root_agree: 0,
            };
            s.tick_anim(cx, &mut env)?;
            env.ps.sync(&s.stack.log)?;
            s.prevx = s.m_244;
            s.prevz = s.m_240;
            env.posed = false;
            s.tick0(cx, &mut env)?;
            if !env.posed {
                env.posed = true;
                let top = s.stack.top().ok_or("an empty stack")?.clone();
                env.pose(s, &top)?;
            }
            if let Some(e) = env.err.take() {
                return Err(e);
            }
            drop(env);
            // (lane ai4) Tick_0's blink (m_animate_me, the top not dead, m_blink_eyes): a blink begun when its wait has
            // run out -- the next wait drawn, 6 r -- then BlinkTick by m_2e0
            let top_state = s.stack.top().map_or(0, |t| t.state);
            if let Some(b) = self.blink.as_mut().filter(|b| b.eyes && self.look.animate_me && top_state != 8) {
                if b.next_t <= 0.0 {
                    b.blink(vu0, 1, st.blink)?;
                    let mut dd = cx.draws.borrow_mut();
                    let d = dd.as_mut().ok_or("Tick_0's blink: a rand() with no stream")?;
                    d.taken += 1;
                    let v = match (d.live.as_mut(), &d.stream) {
                        (Some(l), Some(x)) => x.borrow_mut().draw(l),
                        (Some(l), None) => l.rand(),
                        // the record's values fed (`--pad-rec`): the stream past the tick's draws so far
                        (None, _) => {
                            let mut g = self.rand;
                            for _ in 1..d.taken {
                                g.rand();
                            }
                            g.rand()
                        }
                    };
                    b.next_t = 6.0f32 * (4.656_613e-10f32 * v as f32);
                }
                b.blink_tick(vu0, s.m_2e0, st.blink)?;
            }
        }
        if let Some(h) = out_1120.get() {
            self.m1120 = h;
        }
        keep(&mut self.rand, &mut out);
        let ps = &mut self.ps;
        ps.sync(&s.stack.log)?;
        let top = s.stack.top().ok_or("an empty stack")?;
        // Tick's turn: m_velR = (0, turn_maxRate * m_23c, 0) (the cut Tick makes of m_23c first)
        let top_flags = top.flags;
        let f57b510 = cx.common(top.anims[0].script.ok_or("func_0057B510: the top anim without a script")?)?.tune.use_vel_y;
        if s.is_current(cx, cx.t("EAE0")) {
            return Err("the blend 0x3DEAE0 holds velR (Tick leaves it)");
        }
        let t23c = crate::body::tick_turn_cut(s.m_23c, top.anim_type as i32, s.stack.state, top.state as i32, s.is_current(cx, 46));
        let vel_r = [0.0f32, st.turn_rate * t23c, 0.0];
        out.vel_r = vel_r;
        let ws_weight = self.ws.as_ref().map_or(0.0, |w| w.wep_weight);
        // (lane pplayer3) the weapon up's pitch: CanPitch and PitchAnim on this side's aim
        let pitch = if self.aim_on {
            Some((
                crate::mrun::can_pitch(cx, s)?,
                crate::pose::Pitch { goal: self.aim.goal, quat: self.quat.0, pos_w: self.pos, aim: self.aim, max_slope_cos: st.fall.max_slope_cos, m203: false, remote: self.remote },
            ))
        } else {
            None
        };
        // (lane aibody2) an AI's Tick_0 look and PitchAnim (IsAi): its m_look ticked (LookTick) and turned
        // (ApplyLookAnim / the prone look), the pitch from the controller's aim; the player's as before
        let top_state = top.state as i32;
        let wep_w = s.wep_weight().unwrap_or(ws_weight);
        let (ai_look_in, ai_pitch) = match (s.ai.0, self.ai_look) {
            (true, Some(state)) => {
                let tables = st.look_tables.ok_or("the look's tables (OVL2's ApplyLookAnim tables) not loaded")?;
                let look = crate::pose::LookIn { state, can_head_look: crate::mrun::can_head_look(cx, s)?, dt: s.m_2e0, tables, prone: st.prone };
                let pitch = match inp.ai_pitch {
                    Some(mut p) => {
                        p.quat = self.quat.0;
                        Some((crate::mrun::can_pitch(cx, s)?, p))
                    }
                    // (lane ai21) the body's own aim run (`aim_on`: WeaponsTick's UpdateAimDir and AimWeapon, the controller's
                    // SetAimPointW through func_0060FA90): PitchAnim's reads are this body's words as Tick_0 finds them --
                    // m_aim_point_valid, GetAP (m_curr_aimpos placed) else GetFP (m_curr_firepos; by name refused), m_1464,
                    // m_aim_goal (the record's `ax` group, read off the same fields)
                    None if wep_w > 0.0 && self.aim_on => {
                        let a = &self.aim;
                        let add = |x: P| [x[0] + self.pos[0], x[1] + self.pos[1], x[2] + self.pos[2]];
                        let ap = if a.aimpt {
                            add(a.aimpos)
                        } else if a.firept {
                            add(a.firepos)
                        } else {
                            return Err("an AI's PitchAnim without the aim or fire point's node (GetFirepointPos by name): not written");
                        };
                        let p = crate::pose::AiPitch { is_ai: true, aim_valid: a.point_valid, ap: Some(ap), m_1464: a.reticle, goal: a.goal, quat: self.quat.0 };
                        Some((crate::mrun::can_pitch(cx, s)?, p))
                    }
                    None if wep_w > 0.0 => return Err("an AI's PitchAnim with the weapon up: its aim (GetAP/GetFP, the controller's) not given"),
                    None => None,
                };
                (Some(look), pitch)
            }
            _ => (None, None),
        };
        let after = crate::pose::After {
            eae0: false,
            animate_me: self.look.animate_me,
            top_state,
            wep_weight: wep_w,
            state: s.stack.state,
            blend_26: s.is_current(cx, 26),
            look_dir: self.look.look_dir,
            look_done: self.look.look_done,
            lean: self.look.lean,
            airborne: s.airborne,
            vel_r_y: vel_r[1],
            vel_m_z: s.vel_m[2],
            recoil_on: self.look.recoil_on,
            // (lane pplayer3) m_recoilParam as the kit's shots left it (the kit's, the seed's first)
            recoil: *s.kit.recoil.get_or_insert(self.look.recoil),
            can_head_look: None,
            pitch,
            recoil_in: Some(crate::pose::RecoilIn {
                on: self.look.recoil_on,
                dt: s.m_2e0,
                state: s.stack.state,
                desired: s.desired_state,
                item: s.item,
                eb8: g.eb8,
            }),
            look: ai_look_in,
            ai_pitch,
        };
        let (_, pout) = crate::pose::after_pose_pitched(&mut ps.parts, &after, Some(&mut *vu0))?;
        if let Some(l) = pout.look {
            self.ai_look = Some(l);
        }
        // (lane pplayer5) PitchAnim's wall steeper than the slope limit at the reticle: m_258 bit 0 off
        if pout.cleared_258 && !self.ctl_no_258_clear {
            self.m258 = false;
        }
        if let Some(k) = pout.recoil {
            self.look.recoil = k;
            s.kit.recoil = Some(k);
        }
        // PitchAnim's aim put back (m_1464)
        if let Some(t) = pout.reticle {
            self.aim.reticle = t;
        }
        // (lane pplayer3) Tick_0's RootPrev and func_0059B870(this, &prev): the root's fall since
        // the last tick kept in m_alt -- with bit 9, and again when the root is followed
        {
            let ri = ps.parts.id("skel_root").ok_or("no root")?;
            let ry = ps.parts.part(ri).ok_or("no root")?.pos[1];
            let prev_y = std::mem::replace(&mut self.root_prev_y, ry);
            let follows = (f57b510 && top_flags & 0x20 == 0) || s.is_current(cx, 46);
            let prev_y = if self.ctl_no_root_follow { ry } else { prev_y };
            let (ef08, ef50) = (s.is_current(cx, cx.t("EF08")), s.is_current(cx, cx.t("EF50")));
            let m_2e0 = s.m_2e0;
            let f = &mut s.fall;
            if ef08 {
                if !(f.m_1360 > 0.0) {
                    f.m_fac += -f.m_133c * m_2e0;
                    if f.m_fac < 2.2 {
                        f.m_fac = 2.2;
                    }
                    if f.bit9 {
                        f.m_alt += prev_y - ry;
                    } else if f.m_fac <= 2.2 {
                        f.m_133c = 0.0;
                        s.airborne = false;
                    }
                }
            } else if ef50 {
                ps.parts.part_mut(ri).ok_or("no root")?.pos[1] = 11.440001;
            } else {
                if f.bit9 {
                    f.m_alt += prev_y - ry;
                }
                if follows {
                    f.m_alt += prev_y - ry;
                }
            }
        }
        let before = (s.stack.interp1, s.m_10d0);
        s.interp_rundown();
        crate::pose::smooth(&mut ps.parts, before, (s.stack.interp1, s.m_10d0), s.stack.interp2)?;
        if s.turn_setups != turns0 {
            ps.pin.turn_setup();
        }
        // ComputeNextPosition
        let f50 = s.cnp_vel(cx)?;
        // (lane n48) m_velW.y dropped with m_velM.y (seal.cpp's ComputeNextPosition: no UseVelY, a top blend that does not
        // loop) until PrePostTick puts m_f50 back: what reads the body between -- the player's SensorTick, run before an AI's
        // PrePostTick, takes the target's |m_velW| (cb-shoot-3: SEAL 6's 0.867, not 1.093, at 1492-1493) -- sees it 0
        if s.cnp_drops_y(cx) {
            self.vel_w[1] = 0.0;
        }
        let next_quat = crate::body::next_quat(&self.quat, vel_r, dt);
        out.next_quat = next_quat.0;
        let mut next_velw = vu0.apply(&next_quat, s.vel_m).ok_or("the VU0 program at 0x50")?;
        // (lane ai12) m_next_velw.Add(&ctrl->m_fudge_velW), then zeroed (seal.cpp's ComputeNextPosition) -- (lane aifirst)
        // always: the Apply's -0 plus the fudge's +0 is +0 (an AI standing turned 90 or 135 degrees: velW (0, -0, 0)
        // where the record has +0)
        let fw = s.fudge_w;
        next_velw = [next_velw[0] + fw[0], next_velw[1] + fw[1], next_velw[2] + fw[2]];
        s.fudge_w = [0.0; 3];
        out.next_velw = next_velw;
        let mut f44 = scale(next_velw, dt);
        let node_m = {
            let mut m = gamez::chars::IDENTITY;
            gamez::chars::quat_to_matrix(&self.quat.0, &mut m);
            m[12..15].copy_from_slice(&self.pos);
            m
        };
        let top = s.stack.top().ok_or("an empty stack")?.clone();
        // (lane pplayer3) m_wep_seq.LinearWeight(): the kit's, else the seed's
        let wlin = s.kit.wep.as_mut().map(|w| crate::kit::seq_linear_weight(&mut w.seq));
        // (lane pplayer6) from a mission start m_animate_footsteps is UpdateLODFlags' own (the SEAL's:
        // true every PreTick); m_wep_seq the kit's (no weapon-up traced: still the seed's)
        if let (Some(ws), Some(along)) = (&self.ws, ps.along)
            && self.ai_steps.unwrap_or(ws.animate_footsteps || self.gate_computed)
        {
            let pin = crate::pose::PinIn {
                gate: top.flags & 0x40 != 0 && s.is_turning && s.stack.state == 0 && s.weapon_id == 0 && wlin.unwrap_or(ws.wep_linear_weight) == 0.0,
                tfrac: top.tfrac,
                node: node_m,
                next_quat: next_quat.0,
                pos_w: self.pos,
                along,
            };
            let fp = crate::pose::foot_pin(&ps.parts, vu0, &mut ps.pin, &pin)?;
            if let Some(p) = fp {
                f44 = p;
            }
        }
        let ibits = ib_bits(s, cx)?;
        // func_0054E8F0 (the player, m_1340 0, not the 0x44D410 set): from m_posW at the root
        // part's height, ahead along the node's -z by twice the item's box, the step added, level.
        // (lane aibody13) `IsPlayer()` gates it (seal.cpp's ComputeNextPosition): CSealCtrlAi::IsPlayer answers false (`body.ai`),
        // so an AI's body takes no wall step (it pushed Road3's plan walk 11 units back off an overhang's plane).
        let mut wall_tail = [0.0f32; 3];
        let wall_ray = match &self.ws {
            // (lane n4) a remote SEAL's too: CRemoteCtrl::IsPlayer answers false
            Some(w) if !s.ai.0 && !self.remote && w.aimpt && w.firept && s.fall.m_1340 == 0.0 => {
                let bw = st
                    .item_box_w
                    .get(s.item as usize)
                    .copied()
                    .flatten()
                    .ok_or("func_0054E8F0: the item's gear part's box (no model for the item)")?;
                let root = crate::pose::named(&ps.parts, "skel_root").and_then(|i| ps.parts.parts[i].as_ref()).ok_or("no root")?;
                let mut pos = self.pos;
                pos[1] += root.pos[1];
                let z = [-node_m[8], -node_m[9], -node_m[10]];
                let k = 2.0 * bw.abs();
                let mut pt = add(add(scale(z, k), pos), f44);
                pt[1] = pos[1];
                wall_tail = pos;
                let mut set = Set { word0: 0x50000, tail: pos, tip: pt, buf: 256, mask: u32::MAX, ignore: None, hits: vec![] };
                col.intersect(vu0, &mut set, std::ptr::null());
                Some(set.hits)
            }
            _ => None,
        };
        // (lane pplayer5) func_0059B440's stand (PostCheckDIDown, in the anim step) on m_last_altitude:
        // not a SEAL's node -- m_1344 its normal and, a polygon flagged 26 (the flag word's bit 26),
        // m_inside its bit 23 (PLAYER_INDOORS' answer)
        if s.stood && !self.ctl_no_ground_keep {
            // (lane pplayer7) TeleportTo's altitude: no node (GetSeal(0) answers none) and no polygon --
            // its normal kept (unit_y), no inside flag
            if self.alt.flags == 0 && self.alt.region != u32::MAX {
                return Err("func_0059B440's stand on a ground with no polygon (a SEAL's node or none: GetSeal not modelled)");
            }
            self.m_1344 = self.alt.norm;
            if self.alt.flags & (1 << 26) != 0 {
                self.inside = Some(self.alt.flags & (1 << 23) != 0);
            }
        }
        out.interp1_cnp = s.stack.interp1;
        let ci = crate::step::CnpIn {
            pos: self.pos,
            f44,
            dt,
            st: s.stack.state,
            ib: ibits,
            airborne: s.airborne,
            m_1340: s.fall.m_1340,
            m_1350: s.fall.m_1350,
            m_2e0: s.m_2e0,
            alt_flags: self.alt.flags,
            alt_pos: self.alt.pos,
            alt_norm: self.alt.norm,
            hit_1100: self.h1100,
            hit_1120: self.h1120,
            hit_1120_at: self.m1120,
            animset_44d410: false,
            vel_w: self.vel_w,
            m_1344: self.m_1344,
            wall_ray,
            wall_tail,
            top_flags: top.flags as u32,
            // (lane pplayer5) the wall step's gates from this side's state where it holds them: the
            // aim and fire points' nodes and m_curr_aimpos (the last UpdateAimParams', when the aim
            // runs), m_wep_seq.Weight() (the kit's); m_interp1 still the seed's
            ws: self.ws.clone().map(|mut w| {
                // (lane pplayer6) from a mission start: m_interp1 the body's (after the rundown)
                if self.gate_computed {
                    w.interp1 = s.stack.interp1;
                    w.is_turning = s.is_turning;
                    w.animate_footsteps = self.ai_steps.unwrap_or(true);
                    w.weapon_id = s.weapon_id;
                    w.wep_linear_weight = wlin.unwrap_or(w.wep_linear_weight);
                }
                if self.aim_on {
                    w.aimpt = self.aim.aimpt;
                    w.firept = self.aim.firept;
                    w.aimpos = self.aim.aimpos;
                }
                if let Some(x) = s.wep_weight() {
                    w.wep_weight = x;
                }
                w
            }),
            firepos: s.firepos,
            // (lane n6) an online game's CollidePlayers, ComputeNextPosition's own
            online: match &self.online {
                Some(on) => Some(crate::step::Online {
                    me: crate::players::Me {
                        id: 0,
                        f44: [0.0; 3],
                        t23c: s.m_23c,
                        m1350: [0.0; 3],
                        alive: s.alive,
                        check: on.check,
                        state: s.stack.state,
                        top_state: top.state as i32,
                        cur46: s.is_current(cx, 46),
                        top_flags: top.flags as u32,
                        weight: s.wep_weight().unwrap_or(s.wep_w),
                        pos: self.pos,
                        firepos: s.firepos,
                        // IsPlayer (CRemoteCtrl's and CSealCtrlAi's false), LodAiDriven
                        player: !s.ai.0 && !self.remote,
                        ai: s.ai.0,
                    },
                    targets: on.targets.clone(),
                    meet: on.meet,
                }),
                None => None,
            },
        };
        // (lane pplayer2) the push m_1350 run: in the air the world velocity's x and z are the push's
        let tail = crate::step::cnp_tail_push(&ci, &st.dy, st.mats, col, vu0)?;
        let f44 = tail.f44;
        s.fall.m_1350 = tail.m_1350;
        // (lane n50) func_0054A3D0's tail: SetWeaponState(2), the controller's WEP_TIMER Restart (its period) and RunOut
        // (0 unless the period is CAiTimer::infinite), the hit let go
        if let Some((cut, let_go)) = tail.push_1120 {
            if cut {
                s.set_weapon_state(2, false)?;
                if let Some(w) = s.kit.wep.as_mut() {
                    if w.timer[1] != 0.0 {
                        return Err("func_0054A3D0's weapon timer Restart: a random period (rand()) not written");
                    }
                    w.timer[2] = if w.timer[0] > 1.0e9 { w.timer[0] } else { 0.0 };
                }
            }
            if let_go {
                self.m1120 = None;
            }
        }
        // (lane n6) the online CollidePlayers' m_altitude_characters: the down probe with the characters is the
        // offline split's (`Mid::chars`)
        self.online_moved += tail.collided as usize;
        let mut online_alt = None;
        if let (Some(a), Some(on)) = (tail.alt_chars, &self.online) {
            self.alt_chars = a;
            online_alt = Some(a);
            // (the offline split's `collide_apply`) a down probe no SEAL's box can meet does without their bodies: each
            // target's node place, its box's longest corner (the constructor's fixed CDIBBox) plus the step farther off
            let step = (f44[0] * f44[0] + f44[2] * f44[2]).sqrt();
            let far = on.targets.iter().filter_map(|t| t.seal.as_ref()).all(|o| {
                let (dx, dz) = (o.pos[0] - self.pos[0], o.pos[2] - self.pos[2]);
                let reach = SEAL_BOX_REACH + step;
                !(dx * dx + dz * dz <= reach * reach)
            });
            if a && !far {
                return Err("an online CollidePlayers' m_altitude_characters with a SEAL's box near the down probe (its posed body): not written");
            }
        }
        // (lane pplayer5) func_00549F30 / func_00549C30's Set258(false)
        if tail.clear_258 && !self.ctl_no_258_clear {
            self.m258 = false;
        }
        if let Some([x, z]) = tail.next_velw_xz {
            next_velw[0] = x;
            next_velw[2] = z;
            out.next_velw = next_velw;
        }
        out.f44 = f44;
        out.b = Some(self.snap());
        self.cnp_last = Some((f44, f50, next_quat, next_velw, vel_r, wlin));
        Ok(Half::Mid(Box::new(Mid { out, f44, feed, g, f50, next_quat, next_velw, vel_r, ibits, top, wlin, alt_chars: online_alt.unwrap_or(false), chars_far: true, chars: None, chars_stand: vec![], dead: false, repel_bit0: None })))
    }

    /// (lane ai13) The tick from CollidePlayers on: PrePostTick and after, on the motion `m_f44` as the
    /// collide left it.
    fn tick_b(&mut self, st: &Statics, col: &mut Collide, vu0: &mut Vu0, inp: &Input, mid: Mid) -> R<Frame> {
        let Mid { mut out, f44, feed, g, f50, next_quat, next_velw, vel_r, ibits, top, wlin, alt_chars, chars_far, chars, chars_stand, dead, repel_bit0 } = mid;
        let cx = st.cx;
        let dt = inp.dt;
        // (lane snd7) PostCheckDIDown's m_onMaterial (this frame's Tick: the held ground as the last PostTick left it), and
        // m_posW as HandleSealStep reads it (the step moves the node; PostTick's UpdatePosW moves m_posW)
        self.steps.pos_w = self.pos;
        // (lane n40) m_posW and m_quat as the Tick's callbacks read them (func_005A0040's drop: PrePostTick's step and
        // PostTick's UpdatePosW move them later)
        let (tick_pos, tick_quat) = (self.pos, self.quat.0);
        if self.alt.flags != 0 {
            self.steps.on_material = st.mats.of_poly((self.alt.flags >> 10) & 0xFF);
        }
        out.foot = (if inp.ai_stopped { [0.0; 2] } else { [out.thr[0], out.thr[1]] }, self.vel_w, (self.alt.flags != 0).then(|| st.mats.ex(((self.alt.flags >> 10) & 0xFF) as usize).stealth_factor));
        // PostPreTick's first writes: m_254 = -1, m_258's bit 0 set (the Tick's clears undone before
        // the kit's Tick and the next PreTick read it)
        self.m258 = true;
        let s = &mut self.body;
        let ps = &mut self.ps;
        // PostPreTick: the delayed probes off the posed parts
        let notdone = ibits & ib::F587FE0 != 0 && !top.is_done(cx.motion, s.m_2e0)?;
        let cws = self.ws.as_ref();
        let pin = crate::ppt::In {
            ib: ibits,
            notdone,
            top_state: top.state as i32,
            top_flags: top.flags as u16,
            state: s.stack.state,
            bit_21c_2: s.bit_21c_2,
            carry: false,
            f44,
            vel_r_y: vel_r[1],
            vel_m: if self.ctl_ppt & 2 != 0 { [-s.vel_m[0], s.vel_m[1], s.vel_m[2]] } else { s.vel_m },
            dt: s.m_2e0,
            gravity: st.dy.gravity,
            step_height: st.dy.step_height,
            quat: self.quat.0,
            node_pos: self.pos,
            // (lane pplayer7) m_curr_firept as the last UpdateAimParams left it (PrePostTick's, run every
            // tick with the weapons' points): computed from a mission start, the aim run or not
            firept: if self.gate_computed && (self.aim_on || st.points.is_some()) { self.aim.firept } else { cws.is_some_and(|w| w.firept) },
            firepos: s.firepos,
            wep_linear: wlin.unwrap_or(cws.map_or(0.0, |w| w.wep_linear_weight)),
            m_1340: s.fall.m_1340,
            fwd_scale: st.fwd_scale,
            blend_17: s.is_current(cx, 17),
            blend_25: s.is_current(cx, 25),
            m_260: if self.ctl_ppt & 1 != 0 { [0.0, 0.0, 0.0, 1.0] } else { crate::body::turn_260(vel_r, dt).0 },
            nopush: !self.remote,
        };
        // (lane aifirst) PostPreTick's check for a SEAL other than the player pushing (`IsPlayer() && PushOn()`: the
        // player's rays as before): standing still (IsTiny(m_f44)) with no top anim to finish and m_wep_seq.Weight() 0
        // asks none (m_ef4 -1) -- the AIs' first tick at a cell's centre against a wall (cb-shoot-3's Loft1, pushed 0.8
        // off its place where the record asks no probe of any AI at frame 0).
        // (lane aiframe1) An AI asks none at all: AiProbes is data_0044D4D0 bit 0 AND CSealCtrlAi::m_268 bit 0, and
        // data_0044D4D0 is OVL1's bss (0x44D4D0, past OVL1's data at 0x408480) with no writer in the game -- 0. Every AI
        // `[ai] N` line of every record (cb-*, sn*, corpseC: 200,000+) has m_ef4 -1, moving or not. Only the blend
        // 0x3DEAD8 turns the check back on. (Taken as on before: an AI stepping on its turn, anim 16, was pushed off its
        // place at frame 1 -- cb-shoot-3's Road2, Road4, Informant)
        let still = f44.iter().all(|v| v.abs() < 0.0005);
        let ai_off = s.ai.0 && ibits & ib::EAD8 == 0;
        // (lane n4) a remote SEAL (not the player: `!nopush`) asks none either when still, its top done and its weapon down
        let rays = if ai_off || ((s.ai.0 || self.remote) && still && !notdone && crate::pose::quad_w(pin.wep_linear) == 0.0) {
            vec![]
        } else {
            crate::ppt::rays(&ps.parts, vu0, &pin)?
        };
        out.rays = rays.clone();
        (out.ppt_strafe, out.ppt_roll) = crate::ppt::crosswise(&pin);
        let mut sets: Vec<Set> = rays
            .iter()
            .map(|(tail, tip)| Set {
                word0: 0x40002,
                tail: *tail,
                tip: *tip,
                buf: 16,
                mask: u32::MAX,
                ignore: Some(b"player".to_vec()),
                hits: vec![],
            })
            .collect();
        let mine = sets.len();
        let at = inp.probes.1.min(inp.probes.0.len());
        let mut all: Vec<Set> = inp.probes.0[..at].to_vec();
        all.append(&mut sets);
        all.extend_from_slice(&inp.probes.0[at..]);
        let ign: Vec<*const gamez::node::Node> = all.iter().map(|_| std::ptr::null()).collect();
        col.batch(vu0, &mut all, &ign);
        let sets: Vec<Set> = all.drain(at..at + mine).collect();
        if dead {
            // (lane pplayer16) PrePostTick: `if (!m_f40) return` -- no step, ground probe queued, tilt, UpdateAimParams
            // nor kit Tick; PostTick: no batch of this body's, func_005B0420 with m_down_di -1 (its last answer's)
            // only SetLanded(false). The node, m_velW and m_last_altitude as they were
            // (PostPreTick's probes were asked: their answers are the step's, which does not run)
            let _ = (sets, f50, next_velw, feed, g, wlin, alt_chars, chars_far, chars, chars_stand);
            out.gunner = self.gunner_last.ok_or("the body dead before any step (the gunner's place unknown)")?;
            out.d = Some(self.snap());
            out.m_alt = self.body.fall.m_alt;
            out.e = self.snap();
            return Ok(out);
        }
        // PrePostTick: func_005483D0's step
        let posw_y = self.pos[1];
        let si = crate::step::StepIn {
            node_pos: self.pos,
            f44,
            m_23c: s.m_23c,
            st: s.stack.state,
            ib: ibits,
            animset_44d410: false,
            m_1340: s.fall.m_1340,
            m_1350: s.fall.m_1350,
            firepos: s.firepos,
            bit_21c_2: s.bit_21c_2,
            quat: self.quat.0,
            next_quat: next_quat.0,
            skip: false,
            probes: sets,
            is_player: !self.remote,
        };
        if let Some(why) = si.refused() {
            return Err(why);
        }
        let so = crate::step::step(&si, &st.dy, st.mats, col, vu0);
        let mut gxz = so.gunner_xz.ok_or("the step not taken onto the node")?;
        // (lane ai8) ComputeNextPosition's tail (seal.cpp): with m_do_aimap_collide and the SEAL on the map, the AI map's
        // repel from m_mapLoc on m_gunner_pos (its height the node's before func_0059AFD0) -- an AI pushed only while its
        // stamp's bit 0 is clear (func_00558030's raise then: the caller's), the push capped at data_0064FD20
        if let Some(r) = inp.ai_repel
            && !repel_bit0.unwrap_or(r.bit0)
            && let Some((mut d, l, cell)) = r.cell.push([gxz[0], self.pos[1], gxz[1]], r.range)
        {
            if !r.known {
                return Err("the AI map's repel pushes: the AI's alert stamp (m_stamp bit 0) not carried");
            }
            if !(l <= r.cap) {
                let k = r.cap / l;
                d = [d[0] * k, d[1] * k, d[2] * k];
            }
            gxz = [gxz[0] + d[0], gxz[1] + d[2]];
            out.repelled = Some(cell);
        }
        // m_landed cleared, then func_0059AFD0 (lane pplayer3: every path but the skeleton's fix)
        let mut landed = false;
        let gy = if ibits & ib::EF08 != 0 {
            if s.fall.bit9 {
                landed = true;
            }
            s.fall.m_alt
        } else if s.fall.bit9 {
            s.fall.m_alt
        } else if ibits & ib::F57B510 != 0 {
            let top = s.stack.top().ok_or("an empty stack")?.clone();
            if (s.is_current(cx, 36) && !(top.tfrac <= 0.2)) || (s.is_current(cx, 44) && top.flags & 32 != 0) {
                s.fall.used_vel_y = false;
                s.fall.m_alt
            } else {
                // 1.1487f * 10.0f folded: 0x4137CAC0, one ulp under 11.487f
                let k = f32::from_bits(0x4137CAC0);
                let follows = top.flags & 0x20 == 0 || s.is_current(cx, 46);
                let ri = ps.parts.id("skel_root").ok_or("no root")?;
                let root = ps.parts.part_mut(ri).ok_or("no root")?;
                let mut y = s.vel_m[1] * s.m_2e0;
                if !s.fall.used_vel_y {
                    if (s.is_current(cx, 46) && top.flags & 32 != 0) || follows {
                        y += posw_y;
                    } else {
                        y = root.pos[1] + (y + posw_y) - k;
                    }
                } else {
                    y += posw_y;
                }
                if follows {
                    if !(root.pos[1] <= k) {
                        root.pos[1] = k;
                    }
                } else {
                    root.pos[1] = k;
                }
                s.fall.used_vel_y = true;
                y
            }
        } else {
            s.fall.used_vel_y = false;
            if s.fall.fix_skel_y {
                return Err("func_0059AFD0's skeleton fix (m_fix_skel_y): not written");
            }
            if !s.airborne {
                landed = true;
            }
            s.fall.m_alt
        };
        let gunner = [gxz[0], gy, gxz[1]];
        out.gunner = gunner;
        self.gunner_last = Some(gunner);
        self.pos = gunner;
        self.quat = Quat(so.next_quat);
        self.node_quat = None;
        ps.quat = Some(self.quat);
        self.node_m = None;
        self.vel_w = next_velw;
        s.fall.m_1340 = so.m_1340;
        s.fall.m_1350 = so.m_1350;
        if !top.anims[0].script.is_some_and(|r| cx.common(r).is_ok_and(|c| c.tune.use_vel_y)) && top.flags & 0x40 == 0 {
            s.vel_m[1] = f50;
            self.vel_w[1] = f50;
        }
        // func_005B0840: the ground probe queued -- from the gunner's place (at the lowest m_posW's
        // height before the step), lifted by the root's place turned by the node
        let mut tail = gunner;
        if posw_y > gunner[1] {
            tail[1] = posw_y;
        }
        let root = crate::pose::named(&ps.parts, "skel_root").and_then(|i| ps.parts.parts[i].as_ref()).ok_or("no root")?;
        let rootpos = root.node_t.unwrap_or(root.pos);
        // TransformVectors through the node's new matrix (m_next_quat.ToMatrix): r0*x + r1*y + r2*z
        let mut nm = gamez::chars::IDENTITY;
        gamez::chars::quat_to_matrix(&self.quat.0, &mut nm);
        let d: P = std::array::from_fn(|i| nm[i] * rootpos[0] + nm[4 + i] * rootpos[1] + nm[8 + i] * rootpos[2]);
        if s.stack.state == 3 {
            tail[1] += d[1];
        } else {
            tail = add(tail, d);
        }
        if self.alt.region == u32::MAX && self.alt.flags != 0 {
            // a seed's ground with its region unknown: its polygon found again under its point
            let mut q = Set { word0: 2, tail: self.alt.pos, tip: self.alt.pos, buf: 256, mask: u32::MAX, ignore: None, hits: vec![] };
            col.altitude(vu0, &mut q, std::ptr::null());
            if let Some(h) = q.hits.iter().find(|h| h.pos.map(f32::to_bits) == self.alt.pos.map(f32::to_bits) && h.flags == self.alt.flags) {
                self.alt.region = region(h);
            }
        }
        let mask = set_mask(self.alt.region);
        out.down = Some((tail, mask));
        // (lane n36) func_005A2680's kit drop, crossed in this tick's anims: func_005A0040 before UpdateAimParams (the
        // weapon's node handed to its pickup -- GetNodePos answers false from here: ckl1's joiner, the aim frozen at 1212).
        // (lane n40) In the Tick's SealAnim, so before PrePostTick's OrientParts and func_00548090's tilt: the parts as the
        // Tick posed them (DropItem's PartInSpace)
        if ps.parts.kit_drops.0 > 0
            && let Some(k) = self.kit_drop.as_mut()
        {
            ps.parts.kit_drops.0 = 0;
            // (lane n40) the place as the Tick found it, not this tick's step's (ckl1's joiner: the drop's ammunition box
            // at the record's 1212 start, 533.648 1244.848, where the step's place gave 1212's end)
            let (pos, quat) = (tick_pos, tick_quat);
            let mut before = ps.parts.kit_drops.1.take().map(|b| *b);
            let parts = &mut ps.parts;
            let mut place = |n: &'static str| match before.as_mut() {
                // (lane n40) placed from the parts as the callback found them; the part's node let go on the body's own too
                Some(b) => {
                    let r = crate::pickup::part_place(b, vu0, n, pos, quat);
                    if let Some(i) = crate::pose::named(parts, n)
                        && let Some(p) = parts.parts[i].as_mut()
                        && r.as_ref().is_ok_and(|x| x.is_some())
                    {
                        p.node_t = None;
                        p.node_r = None;
                    }
                    r
                }
                None => crate::pickup::part_place(parts, vu0, n, pos, quat),
            };
            let d = crate::pickup::Dying {
                id: k.id,
                team: k.team,
                remote: false,
                online: k.online,
                spectator: k.spectator,
                ghost: k.ghost,
                respawns: k.respawns,
                pos,
                quat,
                place: &mut place,
            };
            let r = crate::pickup::death_drop(&mut k.pickups, &mut s.kit, d);
            k.done.push(r);
        }
        // OrientParts, func_00548090's tilt
        let up = ps.parts.root_up().ok_or("the root's node")?;
        if !(s.stack.interp1 > 0.0) {
            ps.parts.save();
        }
        ps.parts.orient();
        let c = cx.common(top.anims[0].script.ok_or("the tilt: the top anim without a script")?)?;
        let t = crate::pose::Tilt {
            airborne: s.airborne,
            top_state: top.state as i32,
            tfrac: top.tfrac,
            marks: c.tune.normalize,
            ef08: s.is_current(cx, cx.t("EF08")),
            blend_19_25: s.is_current(cx, 19) || s.is_current(cx, 25),
            prone: s.stack.state == 2,
            norm: self.alt.norm,
            quat: self.quat.0,
        };
        crate::pose::tilt(&mut ps.parts, vu0, &t, up)?;
        // UpdateAimParams (after func_00548090): the kit's item's aim and fire points through the
        // posed gear part and the node's new rotation -- m_curr_firepos for the next frame
        if let Some(pt) = &st.points {
            let fc = s.item as u8;
            let n = [pt.lookup(fc, 0), pt.lookup(fc, 1)];
            self.aim.keep_prev();
            self.aim.update_aim_params(vu0, &ps.parts, fc, self.quat.0, pt.node(n[0], 0), pt.node(n[1], 1))?;
            s.firepos = self.aim.firepos;
            // (lane pplayer7) from a mission start the wall step's points are UpdateAimParams' own
            // (m_curr_aimpt / m_curr_firept / m_curr_aimpos), the aim run or not
            if self.gate_computed
                && let Some(w) = self.ws.as_mut()
            {
                w.aimpt = self.aim.aimpt;
                w.firept = self.aim.firept;
                w.aimpos = self.aim.aimpos;
            }
        }
        // lane pplayer2: the kit's Tick (PrePostTick's, after UpdateAimParams): the fire delay run
        // down and the reload at its end, the trigger answered
        // (lane pplayer5) func_005DEE90: m_aim_dir . m_aim_goal (AimWeapon's direction, UpdateAimDir's
        // goal) -- the aim's when it runs
        let aim_dot = self.aim_on.then(|| {
            let (d, g) = (self.aim.dir, self.aim.goal);
            d[0] * g[0] + d[1] * g[1] + d[2] * g[2]
        });
        out.may_fire[1] = Some(self.m258);
        out.aim_dot = aim_dot;
        out.aim_valid = self.aim_on.then_some(self.aim.point_valid);
        if s.kit.on {
            // (lane hud4) TickReticule's reads, as CZKit::Tick starts
            out.ret_in = Some(RetIn {
                vel_m: s.vel_m,
                vel_r,
                m_60: self.ctrl.m_60,
                airborne: s.airborne,
                m_1350: s.fall.m_1350,
                stance: s.get_stance(cx, true)?,
            });
            let shots0 = s.kit.shots;
            let ws_w = self.ws.as_ref().map_or(s.wep_w, |w| w.wep_weight);
            let inp_k = crate::kit::FireInputs {
                node: Some(crate::throw::node_matrix(&self.quat.0, self.pos)),
                aim_goal: st.points.as_ref().map(|_| self.aim.goal),
                wep_w: s.wep_weight().unwrap_or(ws_w),
                firept: self.aim.firept,
                aim_valid: feed.aim_valid.unwrap_or(self.aim.point_valid),
                aim_dot: feed.aim_dot.or(aim_dot),
                may_fire: feed.tick_may_fire.unwrap_or(self.m258),
                infinite: feed.infinite,
                eb8: g.eb8,
                // KitIsAi: the body's own AI (a player's aim running is not an AI's -- with `aim_on` here the player
                // fired past HandleFireWeapon's aim test: cb-shoot-3's 1504 pull, the aim 0.55 off its goal, shot Road2)
                ai: s.ai.0 && !self.remote,
                player: !s.ai.0 && !self.remote,
            };
            let mut clear = |_: &Body, _: P, _: P| -> R<bool> { Err("the throw's segment (func_005499E0) not run here") };
            s.kit_tick(cx, dt, &inp_k, &mut clear)?;
            // (lane hud4) a pull's Fire calls, each ending in Recoil at the pull's burst count
            if s.kit.shots != shots0 {
                let n = s.kit.shot.unwrap_or(0);
                out.recoils.extend(std::iter::repeat_n(s.kit.burst_count, n.max(0) as usize));
                // (lane n50) the pull's PerturbAimVector draws, here (`ai_aim`)
                let rounds = (s.kit.shots - shots0) as u32 * n.max(1) as u32;
                if self.stream.is_none()
                    && let Some(a) = self.ai_aim.as_mut()
                {
                    let d = a.draws(rounds);
                    if self.aim_later {
                        self.aim_due.push(d);
                    } else {
                        self.fire_marks.push((self.rand, d));
                        for _ in 0..d {
                            self.rand.rand();
                        }
                    }
                }
            }
        }
        out.d = Some(self.snap());
        // (lane snd7) HandleSealStep (after the kit's Tick and TickStun): an observation for the sound
        self.seal_step(st, vu0, inp)?;
        // (lane n50) HandleBloodDrip, PrePostTick's last call (or the caller's, after the other bodies' Ticks)
        if !self.blood_later {
            self.blood_drip(dt)?;
        } else {
            self.blood_due = Some(dt);
        }
        let s = &mut self.body;
        // PostTick: the batch, func_005B0420
        // (lane ai13) m_altitude_characters (CollidePlayers met a prone or dead SEAL upright) puts the characters
        // in the down probe (SetAltitudeCharacters, func_005B0840: the word's bit 17: 0x70001); (lane ai14) the
        // other SEALs' posed bodies put in the collide world for the batch (`Mid::chars`), only a probe no SEAL
        // stands near doing without them
        let with_chars = alt_chars && !chars_far;
        let word0 = if alt_chars { 0x70001 } else { 0x50001 };
        if with_chars {
            match chars {
                Some(n) => col.set_chars(n),
                None => return Err("the down probe with m_altitude_characters over a SEAL's body box (a body near not posed for the collision)"),
            }
        }
        let at = inp.down.1.min(inp.down.0.len());
        let mut down: Vec<Set> = inp.down.0.clone();
        down.insert(at, Set { word0, tail, tip: tail, buf: 32, mask, ignore: Some(b"player".to_vec()), hits: vec![] });
        let ign: Vec<*const gamez::node::Node> = down.iter().map(|_| std::ptr::null()).collect();
        col.batch(vu0, &mut down, &ign);
        // (lane n50) SealProcessAltitude passes over a hit on a SEAL's part unless that SEAL is down or dead (none for a
        // player): which body each hit met, while the bodies are still in the collide world. Control
        // N50_ALT_ANY_SEAL=1 (every body a ground, as before).
        let mut skip: Vec<bool> = vec![];
        if with_chars && !std::env::var("N50_ALT_ANY_SEAL").is_ok_and(|v| v == "1") {
            let player = !s.ai.0 && !self.remote;
            skip = down[at]
                .hits
                .iter()
                .map(|h| {
                    let mut owner = None;
                    for (k, c) in col.chars.iter().enumerate() {
                        let mut found = false;
                        c.node.walk(&mut |n| found |= std::ptr::eq(n, h.node_ptr));
                        if found {
                            owner = Some(k);
                            break;
                        }
                    }
                    owner.is_some_and(|k| player || !chars_stand.get(k).copied().unwrap_or(false))
                })
                .collect();
        }
        if with_chars {
            col.set_chars(vec![]);
        }
        let down = vec![down.swap_remove(at)];
        if with_chars {
            let mut asked = down[0].clone();
            asked.hits.clear();
            out.down_chars = Some((asked, down[0].hits.iter().map(|h| (h.pos.map(f32::to_bits), h.node.clone())).collect()));
        }
        if std::env::var("PLAY_DOWN").is_ok_and(|v| v.parse() == Ok(self.frames)) {
            for h in &down[0].hits {
                // SAFETY: the world's node
                let nf = if h.node_ptr.is_null() { 0 } else { unsafe { (*h.node_ptr).flags() } };
                eprintln!("down hit {:?} flags {:x} node {} node flags {nf:x} region {:x}", h.pos, h.flags, String::from_utf8_lossy(&h.node), region(h));
            }
        }
        let mut landed = landed;
        // SealProcessAltitude's water: m_inwater and m_waterdepth cleared, then each liquid hit's
        // HandleWater -- the depth the water over the node's box bottom (PostCreateSeal's box: y 0
        // to 20 over m_posW), in the water (GetSpeedState answers a state for every stance 0-2, so
        // the gait is never -1) while its surface is over the bottom
        let wasin = s.inwater;
        s.inwater = false;
        s.waterdepth = 0.0;
        for h in &down[0].hits {
            if st.mats.ex(st.mats.of_poly(h.material())).liquid {
                if !(0..=2).contains(&s.stack.state) {
                    return Err("HandleWater off the stances 0-2 (GetSpeedState's gait -1)");
                }
                let (top, bottom) = (20.0 + self.pos[1], 0.0 + self.pos[1]);
                let water = h.pos[1];
                s.waterdepth = water - bottom;
                s.inwater = (water > bottom && water < top) || (water > top && water < 10.0 + top) || water > top;
                // (lane ai7) GetSpeedState (seal_body.cpp): |m_velM|^2 under 0.25 still, under 400 slow, else fast
                let v = s.vel_m[0] * s.vel_m[0] + s.vel_m[1] * s.vel_m[1] + s.vel_m[2] * s.vel_m[2];
                let gait = if v < 0.25 { 0 } else if v < 400.0 { 1 } else { 2 };
                let band = if water > bottom && water < top {
                    0
                } else if water > top && water < 10.0 + top {
                    1
                } else if water > top {
                    2
                } else {
                    3
                };
                self.water.push(Water::Hit { pos: h.pos, gait, band, splash: band == 0 && s.airborne && !wasin, alive: s.alive });
            }
        }
        if wasin && !s.inwater {
            self.water.push(Water::Left);
        }
        if let Some(hit) = crate::step::process_altitude_skip(&down[0].hits, &skip, &tail, 1.0, gunner[1], st.mats)? {
            // func_0059AD30 (lane pplayer3: whole -- the 0x3DEF08 anim's air, the airborne branch and
            // the landing with bit 9)
            let h = st.dy.ground_touch;
            let y = hit.pos[1];
            let mut probe = false;
            if s.is_current(cx, cx.t("EF08")) && !(s.fall.m_alt < y + h) {
                s.airborne = true;
                landed = false;
                s.fall.bit9 = true;
                s.fall.bit10 = false;
            }
            // (lane n6) both arms' probe (func_0054A8B0) only for a SEAL this console plays: `!seal->IsRemote()` -- a
            // remote SEAL's m_1100 is never set by it (ref-combat's joiner at 11550: the ravine's lip found by the
            // probe pushed our remote 4.6 off it in ComputeNextPosition, the game's moved by its velocity alone)
            if !s.airborne {
                if !(s.fall.m_alt < y + h) {
                    s.airborne = true;
                    landed = false;
                    probe = ibits & ib::F57B510 == 0 && !self.remote;
                } else if ibits & ib::F57B510 == 0 && !self.remote {
                    let dd = if s.stack.state == 2 { 3.0 } else { 5.0 };
                    probe = !(s.fall.m_alt <= y + dd);
                }
            }
            if probe {
                // func_0054A8B0: from 2.5 under m_posW along m_f44 flat (5 long when all but none),
                // 1.5 of it back; a hit kept in m_1100 (func_005B0C10), a miss leaves it
                let mut from = self.pos;
                from[1] -= 2.5;
                let mut dir = f44;
                dir[1] = 0.0;
                if dir[0] * dir[0] + dir[2] * dir[2] < 0.099999994 {
                    dir = scale(normalize(dir), 5.0);
                }
                from = add(from, dir);
                let to = add(from, scale(dir, -1.5));
                let mut ray = Set { word0: 0, tail: from, tip: to, buf: 256, mask: u32::MAX, ignore: None, hits: vec![] };
                col.intersect(vu0, &mut ray, std::ptr::null());
                if let Some(h) = ray.nearest() {
                    self.h1100 = Some((h.pos, h.norm));
                }
            }
            if s.fall.bit9 && !s.fall.bit10 && s.fall.m_alt < y && s.fall.m_1360 <= 0.0 {
                s.fall.m_alt = y;
                s.fall.bit9 = false;
                s.fall.bit10 = true;
                landed = true;
                // func_005B0C10(seal, 0): m_1100 let go
                self.h1100 = None;
            }
            if landed {
                landed = false;
                let y = hit.pos[1] + st.mats.ex(st.mats.of_poly(hit.material())).foot_step_offset;
                self.pos[1] = y;
                s.fall.m_alt = y;
                if s.stack.state != 2 {
                    self.h1100 = None;
                }
            }
            self.alt = Ground { pos: hit.pos, norm: hit.norm, flags: hit.flags, region: region(&hit) };
            // (lane n36) func_005B0420's `seal->m_420 = data_004365C0`
            if let Some(c) = self.clock {
                self.m420 = c;
            }
        } else if st.back_on_ground {
            // no ground, the switch on: (an AI's alert) bits 9 off and 10 on, the slide stopped,
            // the node back on the last ground, m_1100 let go
            s.fall.bit9 = false;
            s.fall.bit10 = true;
            s.fall.m_1340 = 0.0;
            if std::env::var_os("AB13_GROUND").is_some() {
                eprintln!("[ab13] no ground at {:?} (tail {tail:?}, hits {}): back to {:?}", self.pos, down[0].hits.len(), self.alt.pos);
            }
            self.pos = self.alt.pos;
            self.h1100 = None;
        } else {
            // no ground: m_last_altitude kept where the SEAL stands, lowered by its material
            let y = self.alt.pos[1];
            self.alt.pos = [self.pos[0], y, self.pos[2]];
            self.pos = self.alt.pos;
            if self.alt.flags != 0 {
                let o = st.mats.ex(st.mats.of_poly((self.alt.flags >> 10) & 0xFF)).foot_step_offset;
                self.alt.pos = [self.alt.pos[0] - o, self.alt.pos[1] - o, self.alt.pos[2] - o];
            }
        }
        let _ = landed;
        out.m_alt = s.fall.m_alt;
        out.e = self.snap();
        Ok(out)
    }
}

/// [`Statics::item_box_w`] from the kit's items (`items`: ids, the first of fire class 1 the rifle,
/// of class 2 the pistol), each id's model name (zweapon.rdr's `ModelName`) and the world's models:
/// the model's node box's x span (`m_max.x - m_min.x`).
pub fn item_boxes(assets: &gamez::world::Assets, items: &[i32], model: &dyn Fn(u8) -> Option<Vec<u8>>) -> [Option<f32>; 3] {
    let mut w = [None; 3];
    for fc in [1u8, 2] {
        let Some(id) = items.iter().find(|&&i| i >= 0 && gamez::chars::fire_class(i as u8) == fc) else { continue };
        let Some(name) = model(*id as u8) else { continue };
        let Some((l, m)) = assets.find_model(&name) else { continue };
        let b = assets.libs[l].models[m].node.bbox();
        w[fc as usize] = Some(b[3] - b[0]);
    }
    w
}

/// Everything a run of the player needs that it reads off the disc and the overlays once: the
/// motion archives (the body's parts added as the seed's record names them), the anim sets, the
/// controller's layout, dynamics.rdr's values, the materials, the kit's weapon models' boxes and
/// points, and the OVL1/OVL2 numbers -- [`Setup::ctx`] and [`Setup::statics`] lend them.
pub struct Setup {
    pub motion: gamez::motion::Motion,
    pub sets: gamez::animset::AnimSets,
    pub set: usize,
    pub csl: i32,
    pub types: std::collections::HashMap<String, i32>,
    pub slack: (f32, f32),
    pub ease: [f32; 4],
    pub water: [f32; 2],
    pub dy: crate::step::Dyn,
    pub fall: FallDyn,
    pub mats: Materials,
    pub layout: crate::ctrl::Layout,
    pub aim: crate::ctrl::AimLimits,
    pub turn_rate: f32,
    pub along: f32,
    pub fwd_scale: f32,
    pub item_box_w: [Option<f32>; 3],
    pub back_on_ground: bool,
    pub aim_lim: crate::aim::Limits,
    /// (lane ai4) [`Statics::blink`]
    pub blink: (f32, f32),
    pub points: crate::aim::Points,
    /// Lane pplayer2: the kit's weapons (the caller's: zweapon.rdr through `ui::equip`; empty, the
    /// kit held) and the layout's swap, fire and reload buttons (the record's `K` line).
    pub kit_weapons: Vec<crate::kit::KitWeapon>,
    pub kit_buttons: Option<[u8; 4]>,
    /// (lane pplayer8) [`Statics::zoom_prefs`], [`Statics::night`].
    pub zoom_prefs: crate::zoom::Prefs,
    pub night: bool,
    /// (lane aibody2) ApplyLookAnim's tables (OVL2's, through VU0: `pose::LookTables::from_overlay`).
    pub look_tables: Option<crate::pose::LookTables>,
    /// (lane vujit2) [`Setup::move_blends`]' last answer, by the set and `csl` it was made for (the motion and the
    /// sets are not changed after [`Setup::new`]).
    moves_memo: std::cell::Cell<Option<(usize, i32, gamez::animset::MoveBlends)>>,
}

impl Setup {
    /// `db` the mission's map (its motion archive and materials), `rec` the seed's record (its
    /// part names, anim type ids and layout), `items` the kit's item ids and `model` each id's
    /// model name (zweapon.rdr's ModelName).
    #[allow(clippy::too_many_arguments)]
    pub fn load(
        files: &mut gamez::files::Files,
        ovl: &overlay::Overlays,
        world: &gamez::world::World,
        assets: &gamez::world::Assets,
        db: &str,
        rec: &record::Record,
        items: &[i32],
        model: &dyn Fn(u8) -> Option<Vec<u8>>,
    ) -> Result<Setup, String> {
        let mut motion = gamez::motion::Motion::load(files, db).ok_or("the motion archives")?;
        let mut ids = gamez::chars::BodyIds::default();
        let mut named: Vec<(i32, Vec<u8>)> = vec![];
        for (id, _, name) in &rec.parts {
            // (lane aibody3) a part with no node has no name: an unarmed SEAL's rifle and pistol slots (its kit took no
            // item, so FirstFrame hung no model there) -- the ids' reserved top slots, named below
            if name.is_empty() {
                continue;
            }
            if ids.part(name.as_bytes()) != *id {
                return Err(format!("the part {name}'s id"));
            }
            named.push((*id, name.as_bytes().to_vec()));
        }
        for n in [&b"rifle"[..], b"pistol", b"launcher", b"weapon"] {
            let id = ids.part(n);
            if n != b"launcher" && !named.iter().any(|(i, _)| *i == id) {
                named.push((id, n.to_vec()));
            }
        }
        motion.add_body_named(&named, &mut ids);
        let builtin = gamez::animset::builtin_names(&|a, n| ovl.zsealetc.at(a, n).map(|b| b.to_vec())).ok_or("the anim type names")?;
        let mut sets = gamez::animset::AnimSets::load(files, &builtin, &motion).ok_or("animset.rdr")?;
        // lane pplayer2: the item variants' statics (InitializeAnimNames: the kit's reload and swap
        // anims) -- the record's T line's where it prints them
        let vars = crate::kit::item_variants(&mut sets, &ovl.zsealetc).map_err(|e| e.to_string())?;
        let mut types = rec.types.clone();
        for (k, v) in vars {
            types.entry(k).or_insert(v);
        }
        let set = sets.find(b"Seal anim set").ok_or("the SEALs' anim set")?;
        let csl = *types.get("CrouchStrafeLeft").ok_or("the anim types (the record's T line, InitializeAnimNames')")?;
        let (ease, water) = crate::machine::dynamics(files).ok_or("dynamics.rdr")?;
        let rd = |a: u32| f32::from_le_bytes(ovl.ftscore.at(a, 4).expect("OVL1").try_into().unwrap());
        let dy = crate::step::dynamics(files).ok_or("dynamics.rdr")?;
        let r = gamez::chars::read_rdr(files, b"dynamics.rdr").ok_or("dynamics.rdr")?;
        let real = |t: &[u8], d: f32| {
            let mut v = [d];
            gamez::rdr::find_real(&r, t, &mut v);
            v[0]
        };
        let mut jf = [0f32];
        if !gamez::rdr::find_real(&r, b"jump_factor", &mut jf) {
            return Err("jump_factor".into());
        }
        let g = dy.gravity;
        // m_landSpeed: FALLING_DAMAGE_* (1.3, 2.6, 8 m) in world units (1 m = 10) as g sqrt(2d/g)
        let ls = [real(b"FALLING_DAMAGE_LIGHT", 1.3), real(b"FALLING_DAMAGE_HEAVY", 2.6), real(b"FALLING_DAMAGE_DEATH", 8.0)]
            .map(|d| g * (2.0 * (d * 10.0) / g).sqrt());
        let aim_lim = crate::aim::Limits::read(&r);
        // (lane ai4) CharacterDynamics::Load's max_blink_rate / max_blink_angle (DEG2RAD times the degrees), else the
        // constructor's (fts_ovl2statics.cpp)
        let blink = {
            let deg = |t: &[u8], d: f32| {
                let mut v = [0f32];
                if gamez::rdr::find_real(&r, t, &mut v) { 0.017453292f32 * v[0] } else { d }
            };
            (deg(b"max_blink_rate", 5.2359877), deg(b"max_blink_angle", -0.59341192))
        };
        let fall = FallDyn {
            max_slope_cos: dy.max_slope_cos,
            jump_factor: jf[0],
            gravity: g,
            ground_touch: dy.ground_touch,
            land_speed: ls,
            land_hard_fall_rate: real(b"land_hard_fall_rate", f32::NAN),
        };
        let mats = Materials::load(files, db, world.default_material.as_deref()).ok_or("the materials")?;
        let layouts = crate::ctrl::layouts(files).ok_or("controller.rdr")?;
        let k = rec.layout.as_ref().ok_or("no K line (the layout)")?;
        let layout = layouts.iter().find(|l| k.len() >= 19 && l.bytes() == k[..19]).ok_or("the record's layout")?.clone();
        let aim = crate::ctrl::aim_limits(files).ok_or("dynamics.rdr's aim pitch")?;
        let turn_rate = crate::body::turn_max_rate(files).ok_or("turn_maxrate")?;
        let fwd_scale = f32::from_le_bytes(ovl.zsealetc.at(0x64FCE8, 4).ok_or("OVL2")?.try_into().unwrap());
        Ok(Setup {
            motion,
            sets,
            set,
            csl,
            types,
            slack: (rd(0x3F3428), rd(0x3F3420)),
            ease,
            water,
            dy,
            fall,
            mats,
            layout,
            aim,
            turn_rate,
            along: rd(0x3F3430),
            fwd_scale,
            item_box_w: item_boxes(assets, items, model),
            back_on_ground: ovl.ftscore.at(0x3DF1C8, 1).ok_or("OVL1")?[0] != 0,
            points: crate::aim::Points::read(assets, items, model),
            kit_weapons: vec![],
            kit_buttons: rec.layout.as_deref().and_then(crate::kit::Kit::buttons_of),
            aim_lim,
            blink,
            zoom_prefs: {
                let dir = if db.starts_with("mp") { "run/mp" } else { "run/sp" };
                files
                    .open(&format!("{dir}/{db}/readerm.zar"))
                    .and_then(|f| gamez::zar::Zar::open(&f, 0, 1))
                    .and_then(|z| z.root.find(b"mission.rdr").and_then(|k| z.fetch(k)).and_then(gamez::rdr::create))
                    .map(|m| crate::zoom::Prefs::read(&m))
                    .unwrap_or_default()
            },
            night: world.night_mission,
            look_tables: crate::body::Vu0::new(&ovl.ftscore).and_then(|mut v| crate::pose::LookTables::from_overlay(&ovl.zsealetc, &mut v)),
            moves_memo: Default::default(),
        })
    }

    /// (lane pplayer7) [`Setup::load`] with no record: the part names and ids the made SEAL's
    /// (`parts`: `aipose::created_parts`, the run's BodyIds), the anim types InitializeAnimNames'
    /// (`kit::item_variants`: every name the records' `T` lines print, `tests/play_record.rs` holds
    /// them equal), the layout controller.rdr's `Default` (a new game's: the options' config valve 1
    /// or none -- SelectConfig("Default")).
    #[allow(clippy::too_many_arguments)]
    pub fn load_created(
        files: &mut gamez::files::Files,
        ovl: &overlay::Overlays,
        world: &gamez::world::World,
        assets: &gamez::world::Assets,
        db: &str,
        parts: &crate::pose::Parts,
        items: &[i32],
        model: &dyn Fn(u8) -> Option<Vec<u8>>,
    ) -> Result<Setup, String> {
        let layouts = crate::ctrl::layouts(files).ok_or("controller.rdr")?;
        let l = layouts.iter().find(|l| l.name.eq_ignore_ascii_case(b"Default")).ok_or("controller.rdr has no Default config")?;
        let rec = record::Record {
            parts: parts.parts.iter().flatten().map(|p| (p.id, if p.parent == -2 { -1 } else { p.parent }, p.name.clone())).collect(),
            layout: Some(l.bytes()),
            ..Default::default()
        };
        Setup::load(files, ovl, world, assets, db, &rec, items, model)
    }

    /// `sets.move_blends(set, &motion, csl)`, made once per set and `csl` (a walk of the whole motion archive: ~5% of
    /// `--play`'s main thread when made for every body's context every frame).
    pub fn move_blends(&self) -> gamez::animset::MoveBlends {
        if let Some((set, csl, mb)) = self.moves_memo.get()
            && (set, csl) == (self.set, self.csl)
        {
            return mb;
        }
        let mb = self.sets.move_blends(self.set, &self.motion, self.csl);
        self.moves_memo.set(Some((self.set, self.csl, mb)));
        mb
    }

    pub fn ctx(&self) -> Ctx<'_> {
        Ctx {
            motion: &self.motion,
            sets: &self.sets,
            set: std::cell::Cell::new(self.set),
            moves: std::cell::Cell::new(self.move_blends()),
            types: self.types.clone(),
            slack: self.slack.0,
            slack_t: self.slack.1,
            ease: self.ease,
            water: self.water,
            step_height: self.dy.step_height,
            picks: Default::default(),
            draws: Default::default(),
        }
    }

    pub fn statics<'a>(&'a self, cx: &'a Ctx<'a>) -> Statics<'a> {
        Statics {
            cx,
            layout: self.layout.clone(),
            aim: self.aim,
            dy: self.dy,
            fall: self.fall,
            mats: &self.mats,
            turn_rate: self.turn_rate,
            along: Some(self.along),
            fwd_scale: self.fwd_scale,
            item_box_w: self.item_box_w,
            back_on_ground: self.back_on_ground,
            points: Some(self.points),
            kit_weapons: &self.kit_weapons,
            kit_buttons: self.kit_buttons,
            aim_lim: Some(self.aim_lim),
            zoom_prefs: self.zoom_prefs,
            night: self.night,
            look_tables: self.look_tables.as_ref(),
            prone: crate::aipose::prone_script(&self.sets, &self.motion),
            blink: self.blink,
        }
    }
}
