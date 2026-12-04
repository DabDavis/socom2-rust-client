//! The game's third-person camera (lane pworld): `CAppCamera::Tick` in tether mode, written from the
//! decomp's `Apps/FTS/camera.cpp` -- the peek eased (`peekCur`), APTeatherCam (GetThirdPersonCamPos with
//! its ClipChord when the look pitches down past vec.y 0.625, GetTetherCamPoints, the aim put the
//! tether's length out along the view, ClipCameraChord's chord and its four feelers against the world,
//! the short tether eased), LookAt, UpdateCameraRegions (the camera's ground under its last place), the
//! `camera_effects` node's matrix on top (`sceVu0MulMatrix(tmp, camMatrix, effects)`).
//!
//! The API lane pplayer calls: a [`Camera`] state and [`Camera::tick`] with the followed SEAL's state
//! ([`Followed`]) and the world ([`CamWorld`]: `CollideWorld` wraps `crate::collide`) -> the camera's
//! matrix (rows the axes, row 3 the eye: `zdb::CCamera::SetMatrix`'s cTw).
//!
//! Not written (refused with an error, never guessed): the death camera (`m_cam_death_state`, the
//! TopBlend's or the SEAL's state 8 on the player), the online paths (`theNetwork.m_9`), modes other than
//! the tether (first person, mode 1, the look-at and mode 6) and their transitions, the shake
//! (`m_wiggle_echo`). `m_entity == m_bc` (the camera on the SEAL it follows) is assumed: the tether's
//! hit test then never asks FindChild.
//!
//! The polygon's kind GetNearestIntersectCamPoint skips near the aim (`((CDIKind *)is->m_poly)->Kind()
//! == 1`, camera.h's stand-in: two bits of the piece's byte at 0xA): on the PS2 MW puts tag_DI_HEAD at
//! the CDI's start, so the bits are the flag word's m_cameratype (bits 18-19); on the host the CDI's
//! vtable pointer comes first and the byte is the region word's third (bits 18-19 of `_0`) -- the port's
//! reading. [`KindRule`] picks one.

type P = [f32; 3];
pub type M44 = [f32; 16];

use crate::body::{Quat, Vu0};

/// A hit as the camera reads it (`IntersectStruct`): the point, the polygon's region word (`_0`) and
/// flag word (tag_DI_HEAD's 8), whether the node is a SEAL's (`CZSealBody::GetSeal`).
#[derive(Clone, Debug, PartialEq)]
pub struct CamHit {
    pub pos: P,
    pub region: u32,
    pub flags: u32,
    pub seal: bool,
}

/// What the camera asks of the world. The followed SEAL's node (and the one it carries) is switched off
/// round every question (camera.cpp's SetActive(false) bracket): the implementor leaves them out.
pub trait CamWorld {
    /// `CWorld::GetIntersects(from, to, noChars)` with `SetCameraCollideFlagRequired(camera_flag)`: every
    /// hit, in the set's order (buffer 256, type 2).
    fn intersects(&mut self, from: P, to: P, chars: bool, camera_flag: bool) -> Vec<CamHit>;
    /// `CWorld::GetIntersectBatch` of the four feelers (type 2, buffer 16, the mask, characters
    /// `chars`) from one tail: each set's hits in order.
    fn feelers(&mut self, tail: P, tips: [P; 4], mask: u32, chars: bool, camera_flag: bool) -> [Vec<CamHit>; 4];
    /// `CWorld::GetAltitude(p, 0, true)`'s set (no characters): every hit under the point's column.
    fn altitude(&mut self, p: P) -> Vec<CamHit>;
}

/// Which bits GetNearestIntersectCamPoint's kind reads (see the module's header).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KindRule {
    /// The host's (the port's records): the region word's bits 18-19.
    Port,
    /// MW's layout (the PS2's): the flag word's m_cameratype.
    Ps2,
}

/// The followed SEAL as the camera reads it after every entity tick (appCamera_tick runs at 12.0).
#[derive(Clone, Debug, PartialEq)]
pub struct Followed {
    /// The SEAL's node matrix (`m_entity->GetMatrix()`: rows the axes, row 3 the place).
    pub node: M44,
    /// `m_posW`.
    pub pos_w: P,
    /// `PartInSpace(m_root, 0)`: the skeleton root's place in the SEAL's space.
    pub root: P,
    /// The controller's `m_aimPitch` (TickAimPitch's RotateHead: `m_fwdlook` its X rotation).
    pub aim_pitch: f32,
    /// (lane n36) `m_fwdlook`'s pitch when it is not `aim_pitch`'s (`sim::ctrl::Ctrl::head`: a remade body level until
    /// its first TickAimPitch); `None` as `aim_pitch`.
    pub head_pitch: Option<f32>,
    /// `m_state` (2 prone, 8 dead) and the top blend's state.
    pub state: i32,
    pub top_state: i32,
    /// `m_desiredPeek` (-1 left, 0 up, 1 right, 2 none).
    pub desired_peek: i32,
    pub is_player: bool,
    pub alive: bool,
    pub inwater: bool,
    /// The player's func_0054F6E0(true, true, true) (mounted) or CanClimbLadder.
    pub mounted_or_ladder: bool,
    /// (lane pplayer8, first person) `m_1344` (the ground's normal the prone first-person point scales
    /// by), `m_aim_point` (the world point the transitions take the aim's pitch from) and
    /// GetFirstPersonCamPos's `func_005A78D0 || func_005A77E0(1, 1, 1)` (the point not pulled back: the
    /// anims 42/33/44 and OVL1's three on top, hanging, the top blend's state 33, the anims 36/35) --
    /// `None` refuses first person.
    pub m_1344: P,
    pub aim_point: P,
    pub fp_no_pullback: Option<bool>,
}

/// (lane pplayer8) CameraZoom's statics (thezoom.cpp: SOCOM 1's) and the world camera's
/// `m_screenAspect[0]` SetZoom writes (`zoom * zVid.aspect[0]`).
#[derive(Clone, Debug, PartialEq)]
pub struct CamZoom {
    pub current: f32,
    pub goal: f32,
    pub increment: f32,
    pub iszoom: bool,
    pub goal_hit: bool,
    pub oldview: u8,
    /// `m_zooming` of the zoomed SEAL (set on a player's zoom, cleared at the goal).
    pub zooming: bool,
    /// `zVid.aspect[0]` and the camera's `m_screenAspect[0]`.
    pub vid_aspect: f32,
    pub aspect: f32,
}

impl CamZoom {
    /// CameraZoom::Reset (CHUD's constructor and HUD reset): no step, not zooming, at 1, the old view
    /// first person; SetZoom(1).
    pub fn reset(vid_aspect: f32) -> CamZoom {
        CamZoom { current: 1.0, goal: 1.0, increment: 0.0, iszoom: false, goal_hit: false, oldview: VIEW_FIRST, zooming: false, vid_aspect, aspect: vid_aspect }
    }
}

/// CAMVIEW: the third person and first person views (the side and peek views are skipped by the
/// two-button cycle; not modelled).
pub const VIEW_THIRD: u8 = 0;
pub const VIEW_FIRST: u8 = 2;
/// PLAYER_CAM_STATE: the tether and first person.
pub const MODE_TETHER: u8 = 2;
pub const MODE_FP: u8 = 3;

/// The camera's state across frames.
#[derive(Clone, Debug, PartialEq)]
pub struct Camera {
    /// (lane ai30) `m_cam_death_state != 0` as the tick last left it: the clip chords then meet characters
    /// (ClipChord's and ClipCameraChord's `flag`).
    pub death_on: bool,
    /// (lane n36) `data_00416218`: how far the death camera's watch of the killer has eased (GetTetherCamPoints adds dT
    /// while watching, held to 1; ResetDeathCam's 0).
    pub watch_t: f32,
    /// (lane n36) The death camera as state 3's look left it (DeltaRot turned in the tick): the caller takes it back.
    pub watched: Option<crate::deathcam::DeathCam>,
    /// (lane n36) `theNetwork.m_9` (the caller's): APTeatherCam's dead player's aim lowered (-5 y, +5 z) offline only.
    pub online: bool,
    /// `zdb::CCamera`'s matrix (the last SetMatrix).
    pub matrix: M44,
    /// `m_wPos` (LookAt's eye).
    pub w_pos: P,
    /// camera.cpp's `peekCur`.
    pub peek_cur: f32,
    /// `save_short_tether_length` (10000 at ResetDeathCam), `short_tether_rate`, `m_short_tether_timer`.
    pub save_short: f32,
    pub short_rate: f32,
    pub short_timer: f32,
    /// `camera_tether_intersects_something`.
    pub tether_hits: bool,
    /// The ease (`m_45`, `m_46`, `m_easeT`, `m_easeAim`, `m_easePos`).
    pub ease_on: bool,
    pub ease_46: bool,
    pub ease_t: f32,
    pub ease_aim: P,
    pub ease_pos: P,
    /// `m_CameraCanSeeRegions` (GetCameraCanSeeRegion ors in 1) and the ground's material, inside bit and
    /// flag 27 (UpdateCameraRegions).
    pub see_regions: u32,
    pub above_material: Option<u32>,
    pub inside: bool,
    pub above_flag27: bool,
    /// theCharacterDynamics' `cam_peek_decay_rate`.
    pub peek_decay: f32,
    pub kind_rule: KindRule,
    /// What APTeatherCam's uninitialised `CamOffset.z` holds when GetThirdPersonCamPos's ClipChord copies the
    /// offset into its chord BEFORE writing the z (`chord[0] = *CamOffset`): the caller's stack. On the
    /// port's host it was 1.875 on every one of s35-cam-2's 445 ClipChord frames (measured from the `I`
    /// lines' tails; not the last tick's z); the decomp's Z_PORT fix clears the local (0, the default).
    pub offset_z_garbage: f32,
    /// (lane pplayer8) `m_camera_mode`, `m_camera_last_mode`, `m_ctrl_view`, `m_save_view` (all as
    /// CameraZoom::Reset leaves them: the tether, the third view) and the zoom.
    pub mode: u8,
    pub last_mode: u8,
    pub ctrl_view: u8,
    pub save_view: u8,
    pub zoom: CamZoom,
    /// ResetView's SetMatrix this tick with no `presets` given: the matrix the prone first-person
    /// point reads is unknown until a camera matrix is set again.
    pub preset_matrix_unknown: bool,
    /// (lane pplayer9) The views' presets ResetView takes up (`theCharacterDynamics.m_cam_params`,
    /// camera.cpp's data_0044C408 = +0x1B8, the vector's items: `(m_tie, m_aim)` by `CAMVIEW`), read by
    /// [`Camera::view_presets`]; `None` keeps ResetView's matrix unknown (`preset_matrix_unknown`).
    pub presets: Option<[(P, P); 5]>,
    /// (lane pplayer10) SeeFarther's factors ([`SeeFactors`]: night vision's, the binoculars', the
    /// weapon zoom's); `None` leaves a zoom into those states' sight unknown.
    pub see_factors: Option<SeeFactors>,
    /// (lane pplayer10) What SeeFarther last added to the world camera's mid and far planes and its fog
    /// far (thezoom.cpp: `cam->SetMidClip(BaseMidClip + factor)`, the bases kept): 0 as CameraZoom::Reset
    /// leaves it (the bases forgotten, the planes the world's); `None` unknown (a factor not given).
    pub see_farther: Option<f32>,
    /// (lane pplayer10) What SeeFarther last noted (data_00408CD8/CE0: noted only while no lens hold),
    /// the factor ReleaseLensFx puts back; the lens effects' hold (data_00408CF0: the pause menu's 2, a
    /// mission film's 1); the pause menu's kept zoom (`s_pauseCamZoom`, 1 none).
    pub see_note: Option<f32>,
    pub lens_hold: u8,
    pub pause_zoom: f32,
    /// (lane pworld8) a mission film's kept zoom (hud_missioncams.cpp's `cur_camzoom`, 1 none).
    pub film_zoom: f32,
    /// (lane pworld9) HandleNewZoom's lens block's inputs, one per live zoom tick: whether the zoom state's echo
    /// changed it (bZoomUp || bZoomDown) and the state -- the lens effects' anims are the walk's (client::mzfree::LensFx),
    /// which takes them after its walk (the game's CameraZoom::Tick follows the scheduler).
    pub lens_zoom: Vec<(bool, i8)>,
    /// (lane pworld9) the pause menu's HoldLensFx(2) (true) / ReleaseLensFx(2) (false), in order: their lens anims are
    /// the walk's.
    pub lens_pause: Vec<bool>,
}

/// (lane pplayer10) The factors SeeFarther pushes the world camera's sight out by: night vision's
/// (`data_003DC368`, OVL1's static), the binoculars' and the weapons' zooms (`theMission`'s
/// `m_seefarther_binocs` / `m_seefarther_weapzoom`: the constructor's 200 / 300, mission.rdr's
/// SEEFARTHER_BINOCS / SEEFARTHER_WEAPZOOM over them -- CMission::Read).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeeFactors {
    pub nvg: f32,
    pub binocs: f32,
    pub weapzoom: f32,
}

impl SeeFactors {
    /// From the mission's rdr (`None`: no mission.rdr -- the constructor's) and the image's static.
    pub fn read(mission: Option<&gamez::rdr::Value>, nvg: f32) -> SeeFactors {
        let mut f = SeeFactors { nvg, binocs: 200.0, weapzoom: 300.0 };
        if let Some(m) = mission {
            let mut v = [0f32];
            if gamez::rdr::find_real(m, b"SEEFARTHER_BINOCS", &mut v) {
                f.binocs = v[0];
            }
            let mut v = [0f32];
            if gamez::rdr::find_real(m, b"SEEFARTHER_WEAPZOOM", &mut v) {
                f.weapzoom = v[0];
            }
        }
        f
    }

    /// The factors for mission `db`: its mission.rdr (readerm.zar's, as `play::Setup::load` reads the
    /// weapon overrides; none read: the constructor's) and OVL1's night vision factor (`None`: the
    /// image does not hold it).
    pub fn load(files: &mut gamez::files::Files, ovl: &overlay::Overlays, db: &str) -> Option<SeeFactors> {
        let nvg = f32::from_le_bytes(ovl.ftscore.at(0x3DC368, 4)?.try_into().ok()?);
        let dir = if db.starts_with("mp") { "run/mp" } else { "run/sp" };
        let m = files
            .open(&format!("{dir}/{db}/readerm.zar"))
            .and_then(|f| gamez::zar::Zar::open(&f, 0, 1))
            .and_then(|z| z.root.find(b"mission.rdr").and_then(|k| z.fetch(k)).and_then(gamez::rdr::create));
        Some(SeeFactors::read(m.as_ref(), nvg))
    }
}

/// One tick's working, for the record tests: the chords asked (ClipChord's, then ClipCameraChord's
/// tail and tip) and the point the camera looked at.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trace {
    pub clip_chord: Option<(P, P)>,
    pub chord: Option<(P, P)>,
    pub feelers: Option<(P, [P; 4], u32)>,
    pub region_probe: Option<P>,
    /// (lane pplayer8) a transition's new aim pitch (the controller's `m_130`, the head turned to it:
    /// the caller writes it back into the player).
    pub aim_pitch: Option<f32>,
    pub aim: P,
    pub eye: P,
    /// (lane ai30) GetDeadCamPoints' outputs: the point (turned, in the followed SEAL's space) and the rotation.
    pub dead: Option<(P, M44)>,
}

/// (lane ai30) What GetDeadCamPoints hands back to the tether: run by the caller inside the tick, AFTER
/// GetThirdPersonCamPos (UpdateDeathCamState, its Follow -- the SEAL now followed --, the look's turns).
#[derive(Clone, Debug)]
pub struct DeadLook {
    /// The SEAL followed after UpdateDeathCamState (`m_entity` / `m_bc`): its node carries the point and the look.
    pub followed: Followed,
    /// Whether UpdateDeathCamState called Follow (m_45 cleared: the ease stops).
    pub refollowed: bool,
    /// The euler SetRotate takes: (DeltaAim, DeltaRot, 0). Unread when `watch` is given (state 3's is the tick's).
    pub euler: P,
    /// (lane n36) Online state 3, the killer watched: the death camera (its DeltaRot turned from the tick's point), the
    /// killer's m_posW, `pitch_low` as [`crate::deathcam::DeathCam::look`]'s. The followed SEAL is the killed one.
    pub watch: Option<Watch>,
}

/// (lane n36) GetDeadCamPoints' state 3 inputs.
#[derive(Clone, Debug)]
pub struct Watch {
    pub dc: crate::deathcam::DeathCam,
    pub killer_pos: P,
    pub pitch_low: bool,
}

/// `CMatrix::SetRotate(e)` (zmath_matrix.cpp): the rotation part, row by row, the rest the unit's (the tick's
/// local `rot`: TransformVectors reads the 3x3 alone).
pub fn set_rotate(e: P) -> M44 {
    let (sx, cx) = (e[0].sin(), e[0].cos());
    let (sy, cy) = (e[1].sin(), e[1].cos());
    let (sz, cz) = (e[2].sin(), e[2].cos());
    [
        cz * cy + sz * (sy * sx),
        sz * cx,
        -cz * sy + cy * sz * sx,
        0.0,
        -(cy * sz) + cz * (sy * sx),
        cz * cx,
        sz * sy + sx * (cz * cy),
        0.0,
        cx * sy,
        -sx,
        cx * cy,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ]
}

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: P, s: f32) -> P {
    [a[0] * s, a[1] * s, a[2] * s]
}
/// `CPnt3D::Normalize`: the length back, unchanged when zero.
fn normalize(a: &mut P) -> f32 {
    let len = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    if len != 0.0 {
        let inv = 1.0f32 / len;
        a[0] *= inv;
        a[1] *= inv;
        a[2] *= inv;
    }
    len
}
fn dot(a: P, b: P) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
/// `CMatrix::Transform(p)` (`_TransformPointXYZ`).
pub fn transform(m: &M44, v: P) -> P {
    crate::throw::transform(m, v)
}
/// `TransformVectors(m, p)`.
fn rotate(m: &M44, v: P) -> P {
    crate::throw::rotate(m, v)
}
/// The port's libvu0 `apply`: `out[i] = m[0][i] x + m[1][i] y + m[2][i] z + m[3][i] w`, accumulated in order.
fn apply4(m: &M44, v: [f32; 4]) -> [f32; 4] {
    std::array::from_fn(|i| {
        let mut acc = m[i] * v[0];
        acc += m[4 + i] * v[1];
        acc += m[8 + i] * v[2];
        acc + m[12 + i] * v[3]
    })
}
/// `sceVu0MulMatrix(m0, m1, m2)` (the port's): each of m2's rows through m1.
pub fn mul_matrix(m1: &M44, m2: &M44) -> M44 {
    let mut o = [0f32; 16];
    for i in 0..4 {
        let r = apply4(m1, [m2[4 * i], m2[4 * i + 1], m2[4 * i + 2], m2[4 * i + 3]]);
        o[4 * i..4 * i + 4].copy_from_slice(&r);
    }
    o
}
/// Vu0MatrixInverseWithUniformScale: a rotation scaled uniformly and a translation, inverted (the
/// transpose over the scale squared, the translation carried back).
fn inverse_uniform(m: &M44) -> M44 {
    let s2 = m[0] * m[0] + m[1] * m[1] + m[2] * m[2];
    let mut r = UNIT;
    for i in 0..3 {
        for j in 0..3 {
            r[i * 4 + j] = m[j * 4 + i] / s2;
        }
    }
    for j in 0..3 {
        r[12 + j] = -(m[12] * r[j] + m[13] * r[4 + j] + m[14] * r[8 + j]);
    }
    r
}

const UNIT: M44 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
/// `sceVu0RotMatrixY(m0, m1, ry)` (the port's `rot`: m1's rows through the rotation).
fn rot_y(m1: &M44, ry: f32) -> M44 {
    let (c, s) = (ry.cos(), ry.sin());
    let r: M44 = [c, 0.0, -s, 0.0, 0.0, 1.0, 0.0, 0.0, s, 0.0, c, 0.0, 0.0, 0.0, 0.0, 1.0];
    mul_matrix(&r, m1)
}
/// `sceVu0OuterProduct` (the port's).
fn outer(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[1] * b[2] - b[1] * a[2], a[2] * b[0] - b[2] * a[0], a[0] * b[1] - b[0] * a[1], 0.0]
}
fn wrap_pi(mut a: f32) -> f32 {
    while a < -3.1415927 {
        a += 6.2831855;
    }
    while a > 3.1415927 {
        a -= 6.2831855;
    }
    a
}

const CAM_ROT_Z_DOWN: f32 = -8.0;
const CAM_ROT_Z_MOUNTED: f32 = -5.0;
const CAM_ROT_Z_UP: f32 = -3.0;

impl Camera {
    /// The camera after CAppCamera's constructor and ResetDeathCam (`save_short_tether_length` 10000,
    /// the rate 0.03, no ease, every region), its matrix the unit.
    pub fn new(peek_decay: f32, kind_rule: KindRule) -> Camera {
        Camera {
            death_on: false,
            watch_t: 0.0,
            watched: None,
            online: false,
            matrix: UNIT,
            w_pos: [0.0; 3],
            peek_cur: 0.0,
            save_short: 10000.0,
            short_rate: 0.03,
            short_timer: 0.0,
            tether_hits: false,
            ease_on: false,
            ease_46: false,
            ease_t: 0.0,
            ease_aim: [0.0; 3],
            ease_pos: [0.0; 3],
            see_regions: 0xFFFF_FFFF,
            above_material: None,
            inside: false,
            above_flag27: false,
            peek_decay,
            kind_rule,
            offset_z_garbage: 0.0,
            mode: MODE_TETHER,
            last_mode: MODE_TETHER,
            ctrl_view: VIEW_THIRD,
            save_view: VIEW_THIRD,
            zoom: CamZoom::reset(1.0),
            preset_matrix_unknown: false,
            presets: None,
            see_factors: None,
            see_farther: Some(0.0),
            see_note: Some(0.0),
            lens_hold: 0,
            pause_zoom: 1.0,
            film_zoom: 1.0,
            lens_zoom: vec![],
            lens_pause: vec![],
        }
    }

    /// The camera with the views' presets given (`view_presets`).
    pub fn with_presets(mut self, presets: Option<[(P, P); 5]>) -> Camera {
        self.presets = presets;
        self
    }

    /// (lane pplayer9) AttachTo's view and matrix: the third view (both kept), the third preset's tie and
    /// aim carried by the SEAL's matrix, LookAt, SetMatrix. `false` (nothing done) without the presets.
    pub fn attach_to(&mut self, node: &M44) -> bool {
        let Some((tie, aim)) = self.presets.map(|p| p[VIEW_THIRD as usize]) else { return false };
        self.ctrl_view = VIEW_THIRD;
        self.save_view = VIEW_THIRD;
        self.matrix = self.look_at(transform(node, tie), transform(node, aim));
        true
    }

    /// (lane pplayer9) CharacterDynamics::Load's five cameras (seal_dyn.cpp, pushed in this order:
    /// back, side, first, peek left, peek right -- `CAMVIEW`'s): `cam_<v>_side`, `_height`, `_dist`
    /// (each 0 when absent) the offset, `cam_<v>_aim` the aim point ((0, 20, 0) when absent). No scale.
    pub fn view_presets(files: &mut gamez::files::Files) -> Option<[(P, P); 5]> {
        let r = gamez::chars::read_rdr(files, b"dynamics.rdr")?;
        let one = |v: &str| {
            let real = |t: &str| {
                let mut x = [0f32];
                if gamez::rdr::find_real(&r, format!("cam_{v}_{t}").as_bytes(), &mut x) { x[0] } else { 0.0 }
            };
            let off = [real("side"), real("height"), real("dist")];
            let aim = gamez::rdr::find_pnt3d(&r, format!("cam_{v}_aim").as_bytes()).unwrap_or([0.0, 20.0, 0.0]);
            (off, aim)
        };
        Some(["back", "side", "first", "peekl", "peekr"].map(one))
    }

    /// dynamics.rdr's `cam_peek_decay_rate`.
    pub fn peek_decay_rate(files: &mut gamez::files::Files) -> Option<f32> {
        let r = gamez::chars::read_rdr(files, b"dynamics.rdr")?;
        let mut v = [0f32];
        gamez::rdr::find_real(&r, b"cam_peek_decay_rate", &mut v).then_some(v[0])
    }

    fn kind(&self, h: &CamHit) -> u32 {
        match self.kind_rule {
            KindRule::Port => (h.region >> 18) & 3,
            KindRule::Ps2 => (h.flags >> 18) & 3,
        }
    }

    /// GetNearestIntersectCamPoint: the hit nearest the set's tail, skipping a kind-1 piece within
    /// 2.75 of p0; any hit marks the tether.
    fn nearest_cam(&mut self, hits: &[CamHit], p0: P, tail: P) -> Option<CamHit> {
        if hits.is_empty() {
            return None;
        }
        self.tether_hits = true;
        let mut dist = 1.0e9f32;
        let mut best = None;
        for h in hits {
            let mut i = sub(h.pos, p0);
            let len = normalize(&mut i);
            if self.kind(h) == 1 && len <= 2.75 {
                continue;
            }
            let nd = sub(h.pos, tail);
            let d = dot(nd, nd);
            if d <= dist {
                best = Some(h.clone());
                dist = d;
            }
        }
        best
    }

    /// `m_fwdlook.Apply(p)`: the X rotation by the aim pitch (RotateHead: the identity for 0).
    fn fwdlook(vu0: &mut Vu0, f: &Followed, p: P) -> Result<P, &'static str> {
        let pitch = f.head_pitch.unwrap_or(f.aim_pitch);
        let q = if pitch != 0.0 {
            let half = 0.5 * pitch;
            Quat([half.sin(), 0.0, 0.0, half.cos()])
        } else {
            Quat([0.0, 0.0, 0.0, 1.0])
        };
        vu0.apply(&q, p).ok_or("CQuat::Apply")
    }

    /// GetThirdPersonCamPos: the point, the offset and the tether's length.
    fn third_person(&mut self, vu0: &mut Vu0, f: &Followed, w: &mut dyn CamWorld, tr: &mut Trace) -> Result<(P, P, f32), &'static str> {
        let mut cp = f.root;
        let h = cp[1];
        let lift = if h == 0.0 {
            10.0
        } else {
            let mut t = 1.0f32;
            if h < 5.6 {
                t = 0.29147339 * (h - 2.1691549);
                if t < 0.0 {
                    t = 0.0;
                } else if t > 1.0 {
                    t = 1.0;
                }
            }
            5.5 + 4.5 * t
        };
        cp[1] += lift;
        if self.peek_cur < 0.0 {
            cp[0] += 2.5 * self.peek_cur;
        } else {
            cp[0] += 2.8 * self.peek_cur;
        }
        cp[2] += 28.0;
        let mut off = [cp[0], cp[1], self.offset_z_garbage];
        cp[1] = 0.0;
        let mut tether = (cp[0] * cp[0] + cp[1] * cp[1] + cp[2] * cp[2]).sqrt();
        cp = Self::fwdlook(vu0, f, cp)?;
        let mut vec = cp;
        normalize(&mut vec);
        if vec[1] < 0.0 {
            off[2] = vec[1] * CAM_ROT_Z_UP;
        } else if f.mounted_or_ladder {
            off[2] = vec[1] * CAM_ROT_Z_MOUNTED;
        } else {
            let mut z = vec[1] * CAM_ROT_Z_DOWN;
            if z < CAM_ROT_Z_MOUNTED {
                let mut c1 = off;
                c1[2] += CAM_ROT_Z_DOWN;
                let a = transform(&f.node, off);
                let b = transform(&f.node, c1);
                tr.clip_chord = Some((a, b));
                // ClipChord: the camera flag cleared, characters met (no death camera)
                let hits = w.intersects(a, b, !self.death_on, false);
                if let Some(hit) = self.nearest_cam(&hits, a, a) {
                    let d = sub(b, hit.pos);
                    z += (d[0] * d[0] + d[2] * d[2]).sqrt();
                }
            }
            off[2] = z;
        }
        let wt = vec[1].abs();
        tether = tether + wt * (14.0 - tether);
        let cp = add(scale(vec, tether), off);
        Ok((cp, off, tether))
    }

    /// ClipCameraChord(dT, p0, p1, pout): the out point.
    fn clip_camera_chord(&mut self, dt: f32, p0: P, p1: P, w: &mut dyn CamWorld, tr: &mut Trace) -> P {
        let mut v = sub(p0, p1);
        let mut len = normalize(&mut v);
        len += 0.75;
        v = scale(v, len);
        let mut p1 = sub(p0, v);
        let camera_flag = self.peek_cur == 0.0;
        self.tether_hits = false;
        tr.chord = Some((p0, p1));
        let hits = w.intersects(p0, p1, !self.death_on, camera_flag);
        let di = self.nearest_cam(&hits, p0, p0);
        if self.short_timer > 0.0 {
            self.short_timer -= dt;
        }
        if len > self.save_short {
            if self.short_timer <= 0.0 || self.save_short < 3.3000002 || self.tether_hits {
                self.save_short += self.short_rate * (len - self.save_short);
            }
        } else {
            self.save_short = len;
        }
        let mut pout;
        if let Some(di) = di {
            let mut i = sub(di.pos, p0);
            let mut d = normalize(&mut i);
            d -= 0.75;
            if d < 0.75 {
                d = 0.75;
            }
            if d < self.save_short {
                self.save_short = d;
            } else {
                d = self.save_short;
            }
            pout = add(scale(i, d), p0);
            self.short_timer = 1.5;
        } else {
            normalize(&mut v);
            v = scale(v, self.save_short);
            p1 = sub(p0, v);
            pout = p1;
        }
        // the feelers
        let mut right = [-v[2], 0.0, v[0]];
        let mut rlen = (right[0] * right[0] + right[2] * right[2]).sqrt();
        if rlen != 0.0 {
            rlen = 1.0 / rlen;
            right[0] *= rlen;
            right[2] *= rlen;
        }
        right = scale(right, 0.75);
        let pr = add(pout, right);
        let pl = sub(pout, right);
        let up4 = outer([right[0], right[1], right[2], 1.0], [v[0], v[1], v[2], 1.0]);
        let up4 = pkt::vu0::normalize(&up4);
        let upv = scale([up4[0], up4[1], up4[2]], 0.75);
        let down = sub(pout, upv);
        let up = add(pout, upv);
        let mask = self.see_regions | 1;
        tr.feelers = Some((pout, [pr, pl, up, down], mask));
        let sets = w.feelers(pout, [pr, pl, up, down], mask, !self.death_on, camera_flag);
        // GetNearestIntersect: nearest each set's tail (the out point the feelers left from)
        let tail = pout;
        let near = |hs: &Vec<CamHit>| -> Option<P> {
            let mut best: Option<(P, f32)> = None;
            for h in hs {
                let d = sub(h.pos, tail);
                let d2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
                if best.is_none_or(|(_, bd)| d2 <= bd) {
                    best = Some((h.pos, d2));
                }
            }
            best.map(|b| b.0)
        };
        let (d0, d1) = (near(&sets[0]), near(&sets[1]));
        match (d0, d1) {
            (Some(a), Some(b)) => {
                pout = add(a, scale(sub(b, a), 0.5));
                self.short_timer = 1.5;
            }
            (Some(a), None) => {
                pout[0] += a[0] - pr[0];
                pout[2] += a[2] - pr[2];
                self.short_timer = 1.5;
            }
            (None, Some(b)) => {
                pout[0] += b[0] - pl[0];
                pout[2] += b[2] - pl[2];
                self.short_timer = 1.5;
            }
            _ => {}
        }
        let (d2, d3) = (near(&sets[2]), near(&sets[3]));
        match (d2, d3) {
            (Some(a), Some(b)) => {
                pout = add(a, scale(sub(b, a), 0.5));
                self.short_timer = 1.5;
            }
            (Some(a), None) => {
                pout = add(pout, sub(a, up));
                self.short_timer = 1.5;
            }
            (None, Some(b)) => {
                pout = add(pout, sub(b, down));
                self.short_timer = 1.5;
            }
            _ => {}
        }
        let mut v = sub(pout, p0);
        if normalize(&mut v) < 0.75 {
            pout = add(p0, scale(v, 0.75));
        }
        pout
    }

    /// LookAt(from, to, cTw): level, up from the cross product, looking down -z; the eye noted.
    pub fn look_at(&mut self, from: P, to: P) -> M44 {
        let mut view = sub(to, from);
        normalize(&mut view);
        let mut v2 = view;
        v2[1] = 0.0;
        normalize(&mut v2);
        let nz = -v2[2];
        let x = v2[0];
        let right = [nz, 0.0, v2[0], 1.0];
        let up = outer(right, [view[0], view[1], view[2], 1.0]);
        let mut m = UNIT;
        m[0] = nz;
        m[1] = 0.0;
        m[2] = x;
        m[4] = up[0];
        m[5] = up[1];
        m[6] = up[2];
        m[8] = -view[0];
        m[9] = -view[1];
        m[10] = -view[2];
        m[12] = from[0];
        m[13] = from[1];
        m[14] = from[2];
        self.w_pos = from;
        m
    }

    /// UpdateCameraRegions: the ground under the camera's place (its matrix's origin), unless a SEAL's;
    /// its region (every region with the player online-dead: not modelled, offline), material, inside
    /// bit and flag 27. Returns the probe's point.
    pub fn update_regions(&mut self, w: &mut dyn CamWorld) -> P {
        let p = [self.matrix[12], self.matrix[13], self.matrix[14]];
        let hits = w.altitude(p);
        // GetHighestAltitude(p, 0): the highest hit no higher than p
        let mut best: Option<&CamHit> = None;
        for h in &hits {
            if h.pos[1] <= p[1] + 0.0 {
                match best {
                    Some(b) if !(h.pos[1] > b.pos[1]) => {}
                    _ => best = Some(h),
                }
            }
        }
        if let Some(h) = best
            && !h.seal
        {
            // SetCameraCanSeeRegions: a zero region (a prop's polygon) changes nothing
            if h.region != 0 {
                self.see_regions = h.region;
            }
            self.above_material = Some((h.flags >> 10) & 0xFF);
            self.inside = h.flags >> 23 & 1 != 0;
            self.above_flag27 = h.flags >> 27 & 1 != 0;
        }
        p
    }

    /// (lane pplayer8) FTSTick's view change (no pad cycle here: SELECT+DOWN's side/peek views not
    /// modelled): the view changed, ResetView, the view kept, first person or the tether set and the
    /// short tether's rate put back to 0.03. ResetView (lane pplayer9): the view's preset's tie and aim
    /// carried by the followed SEAL's matrix `node` (`m_entity->GetMatrix()`), LookAt, SetMatrix -- the
    /// camera's matrix until the tick sets it (prone first person reads its [2][1]); m_camGoalPos,
    /// m_cameraAim, m_goal_t_len and m_cameraTie are read only by APLookAt (not written). Without
    /// `presets` the matrix is marked unknown.
    pub fn fts_tick(&mut self, node: &M44) {
        if self.ctrl_view != self.save_view {
            match self.presets.as_ref().and_then(|p| p.get(self.ctrl_view as usize)).copied() {
                Some((tie, aim)) => {
                    let m = self.look_at(transform(node, tie), transform(node, aim));
                    self.matrix = m;
                    self.preset_matrix_unknown = false;
                }
                None => self.preset_matrix_unknown = true,
            }
            self.save_view = self.ctrl_view;
            self.mode = if self.ctrl_view == VIEW_FIRST { MODE_FP } else { MODE_TETHER };
            self.short_rate = 0.03;
        }
    }

    /// (lane loop) The mode [`Camera::fts_tick`] leaves this frame (the view the zoom's last tick set): whether the
    /// tether -- and so GetTetherCamPoints' death camera -- runs.
    pub fn mode_after_fts(&self) -> u8 {
        if self.ctrl_view != self.save_view {
            if self.ctrl_view == VIEW_FIRST { MODE_FP } else { MODE_TETHER }
        } else {
            self.mode
        }
    }

    /// GetFirstPersonCamPos (the camera on the SEAL it follows): the skeleton root's place, then --
    /// not prone -- lifted 4.4 and pulled 2.5 back unless `fp_no_pullback`; prone, lifted by the
    /// camera matrix's [2][1] and scaled by `m_1344`; moved aside by the peek.
    fn first_person_pos(&self, f: &Followed) -> Result<P, &'static str> {
        let mut cp = f.root;
        if f.state != 2 {
            cp[1] += 4.4;
            cp[2] = if f.fp_no_pullback.ok_or("first person's point: func_005A78D0 / func_005A77E0 not given")? { 0.0 } else { -2.5 };
        } else {
            if self.preset_matrix_unknown {
                return Err("prone first person on ResetView's frame (the view preset's matrix, theCharacterDynamics+0x1B8): not read");
            }
            let mut lift = 6.0 * self.matrix[9];
            if lift < 0.0 {
                lift = 0.0;
            }
            lift += 1.8;
            cp[2] = -7.0;
            let mut sy = f.m_1344[1];
            if sy < 0.5 {
                sy = 0.5;
            }
            lift *= 2.0 / sy;
            cp[2] *= 0.7 * sy;
            cp[1] += lift;
        }
        if self.peek_cur < 0.0 {
            cp[0] += 3.3 * self.peek_cur;
        } else if self.peek_cur > 0.0 {
            cp[0] += 4.35 * self.peek_cur;
        }
        Ok(cp)
    }

    /// APFirstPersonCam: the point and the forward look carried into the SEAL's space, eased, looked
    /// along (UpdateRegions by the caller).
    fn first_person(&mut self, vu0: &mut Vu0, f: &Followed, dt: f32) -> Result<M44, &'static str> {
        let head = self.first_person_pos(f)?;
        let pos = transform(&f.node, head);
        let mut aim = Self::fwdlook(vu0, f, [0.0, 0.0, -1.0])?;
        aim = add(head, aim);
        aim = transform(&f.node, aim);
        let mut pos = pos;
        if self.ease_on {
            if self.ease_46 {
                self.ease_t += dt;
                if !(self.ease_t < 1.0) {
                    self.ease_on = false;
                }
            } else {
                self.ease_t = 6.0 * dt;
            }
            if self.ease_t > 1.0 {
                self.ease_t = 1.0;
            }
            let t = self.ease_t;
            aim = add(self.ease_aim, scale(sub(aim, self.ease_aim), t));
            self.ease_aim = aim;
            pos = add(self.ease_pos, scale(sub(pos, self.ease_pos), t));
            self.ease_pos = pos;
        } else {
            self.ease_aim = aim;
            self.ease_pos = pos;
        }
        Ok(self.look_at(pos, aim))
    }

    /// The pitch from `from` to the aim point carried into the SEAL's space
    /// (Vu0MatrixInverseWithUniformScale of its matrix) and to its forward look's `lz` from `from`,
    /// each wrapped into [0, 2pi]: their difference.
    fn pitch_change(vu0: &mut Vu0, f: &Followed, from: P, lz: P) -> Result<f32, &'static str> {
        let mut a0 = Self::fwdlook(vu0, f, lz)?;
        a0 = add(from, a0);
        let mut p0 = (a0[1] - from[1]).atan2(a0[2] - from[2]);
        let a1 = transform(&inverse_uniform(&f.node), f.aim_point);
        let mut p1 = (a1[1] - from[1]).atan2(a1[2] - from[2]);
        const TAU: f32 = 6.2831855;
        while p0 < 0.0 {
            p0 += TAU;
        }
        while p1 < 0.0 {
            p1 += TAU;
        }
        while p0 > TAU {
            p0 -= TAU;
        }
        while p1 > TAU {
            p1 -= TAU;
        }
        Ok(p0 - p1)
    }

    /// ThirdToFirstPersonTransition: the aim pitch moved by the difference (unclamped).
    fn third_to_first(&mut self, vu0: &mut Vu0, f: &Followed) -> Result<f32, &'static str> {
        let cp = self.first_person_pos(f)?;
        Ok(f.aim_pitch + Self::pitch_change(vu0, f, cp, [0.0, 0.0, -1.0])?)
    }

    /// FirstToThirdPersonTransition: GetThirdPersonCamPos's offset (its ClipChord asked again: the
    /// Z_PORT CamOffset.z 0), the aim pitch moved by the difference, held within 1.57.
    fn first_to_third(&mut self, vu0: &mut Vu0, f: &Followed, w: &mut dyn CamWorld, tr: &mut Trace) -> Result<f32, &'static str> {
        let (_, off, _) = self.third_person(vu0, f, w, tr)?;
        let p = f.aim_pitch + Self::pitch_change(vu0, f, off, [0.0, 0.0, -1000.0])?;
        Ok(p.clamp(-1.57, 1.57))
    }

    /// (lane pplayer10) The pause menu's open (OpenPauseMenu, offline, the player's): the camera's zoom kept
    /// and set to 1 (`s_pauseCamZoom`, when none is kept) and HoldLensFx(2): the hold taken, SeeFarther(false)
    /// (the sight the world's). The zoom is `m_camera->m_zoom`, this side's aspect over the video's: refused
    /// unless the video's aspect is 1 (the two then the same float).
    pub fn pause_hold(&mut self) -> Result<(), &'static str> {
        if self.zoom.vid_aspect != 1.0 {
            return Err("the pause's kept zoom (the camera's m_zoom) with a video aspect not 1");
        }
        if self.pause_zoom == 1.0 {
            self.pause_zoom = self.zoom.aspect;
            self.zoom.aspect = self.zoom.vid_aspect;
        }
        self.lens_hold |= 2;
        self.lens_pause.push(true);
        self.see_farther = Some(0.0);
        Ok(())
    }

    /// (lane pworld8) CZHudMissionCams::PlayCamera's camera: the zoom kept and set to 1 (`cur_camzoom`, when none is
    /// kept), HoldLensFx(1): the hold taken, SeeFarther(false). Refused unless the video's aspect is 1 (as the pause's).
    pub fn film_hold(&mut self) -> Result<(), &'static str> {
        if self.zoom.vid_aspect != 1.0 {
            return Err("the film's kept zoom (the camera's m_zoom) with a video aspect not 1");
        }
        if self.film_zoom == 1.0 {
            self.film_zoom = self.zoom.aspect;
            self.zoom.aspect = self.zoom.vid_aspect;
        }
        self.lens_hold |= 1;
        self.see_farther = Some(0.0);
        Ok(())
    }

    /// (lane pworld8) CleanupCamera's camera: the kept zoom set back, ReleaseLensFx(1) -- with no hold left,
    /// SeeFarther as last noted (its RestoreLensFx and lens anims: the walk's, refused there).
    pub fn film_release(&mut self) -> Result<(), &'static str> {
        if self.film_zoom != 1.0 {
            self.zoom.aspect = self.film_zoom * self.zoom.vid_aspect;
            self.film_zoom = 1.0;
        }
        self.lens_hold ^= 1;
        if self.lens_hold == 0 {
            self.see_farther = self.see_note;
        }
        Ok(())
    }

    /// (lane pplayer10) ClosePauseMenu's camera: the kept zoom set back, ReleaseLensFx(2) -- with no hold
    /// left, SeeFarther as last noted.
    pub fn pause_release(&mut self) -> Result<(), &'static str> {
        if self.pause_zoom != 1.0 {
            self.zoom.aspect = self.pause_zoom * self.zoom.vid_aspect;
            self.pause_zoom = 1.0;
        }
        self.lens_hold ^= 2;
        self.lens_pause.push(false);
        if self.lens_hold == 0 {
            self.see_farther = self.see_note;
        }
        Ok(())
    }

    /// CameraZoom::Tick after the camera's (st_core.cpp: the task scheduler, then the zoom): HandleNewZoom
    /// on the SEAL's zoom state (`z`: its echo read and cleared; the controller's own zoom level,
    /// `m_update_zoom`, is never set for the player here), then the goal's handler or the step toward
    /// the goal and SetZoom. Not modelled, said: the HUD's ZoomIn/ZoomOut, the lens effects, the
    /// reticule's SetCurReticule, SeeFarther (the far clip and fog pushed out by night vision, the
    /// binoculars and the scopes: the renderer's), a turret's scope.
    pub fn zoom_tick(&mut self, z: &mut crate::zoom::Zoom, alive: bool, dt: f32) {
        let (mut up, mut down) = (false, false);
        if z.echo {
            z.echo = false;
            up = z.prev < z.state;
            down = z.state < z.prev;
        }
        let zm = &mut self.zoom;
        // HandleNewZoom (its own return on a dead SEAL: Tick's step and OnGoal still run -- thezoom.cpp)
        'handle: {
            if !alive {
                zm.goal = 1.0;
                zm.goal_hit = true;
                zm.increment = 1e8;
                break 'handle;
            }
            self.lens_zoom.push((up || down, z.state));
            let range = z.range;
            // HandleNewZoom's lens block on a change (also when no lens effect plays nor is held: the
            // lens effects' anims are not modelled, and re-run on the same state it adds the same --
            // SeeFarther(false) puts the kept bases back before the state's SeeFarther(true) takes them):
            // the sight pushed out by the state's factor -- night vision (3), the binoculars (4), a
            // weapon's zoom (5-12) -- else the bases (0). The thermal view's and the other lens effects,
            // the kit's NVG/binoculars switches and reticule: not modelled (the HUD's and the renderer's)
            if up || down {
                let f = self.see_factors;
                self.see_farther = match z.state {
                    3 => f.map(|f| f.nvg),
                    4 => f.map(|f| f.binocs),
                    5..=12 => f.map(|f| f.weapzoom),
                    _ => Some(0.0),
                };
                if self.lens_hold == 0 {
                    self.see_note = self.see_farther;
                }
            }
            if up {
                // HandleZoomIn(range, 0)
                if zm.goal == 1.0 && range == 1.0 {
                    if !zm.iszoom && zm.current == 1.0 {
                        zm.oldview = self.ctrl_view;
                        self.ctrl_view = VIEW_THIRD;
                    }
                } else if range != 0.0 {
                    zm.goal = range;
                    zm.goal_hit = true;
                    zm.increment = 3.0 * range;
                    if !zm.iszoom && zm.current == 1.0 {
                        zm.iszoom = true;
                        zm.oldview = self.ctrl_view;
                        self.ctrl_view = VIEW_FIRST;
                    }
                }
            } else if down && zm.goal != 1.0 {
                let mut rate = 3.0 * zm.goal;
                if zm.increment > rate {
                    rate = zm.increment;
                }
                zm.increment = rate;
                zm.goal = if range == 0.0 { 1.0 } else { range };
                zm.goal_hit = true;
            }
        }
        if zm.goal == zm.current && zm.goal_hit {
            // OnGoal
            if zm.iszoom && zm.goal == 1.0 {
                self.ctrl_view = VIEW_THIRD;
                zm.iszoom = false;
            }
            zm.goal_hit = false;
            // `m_seal->m_zooming = 0`: the SEAL's m_iszooming (the same bit, zseal.h's 0x... bit 5:
            // camera.h's m_zooming) -- CanFire reads it (lane pplayer9: p9-zoom-2 390-399)
            zm.zooming = false;
            z.iszooming = false;
            return;
        }
        let cur = zm.aspect;
        let step = dt * zm.increment;
        zm.current = cur;
        if zm.goal >= cur {
            zm.current += step;
            if zm.current > zm.goal {
                zm.current = zm.goal;
                zm.increment = 0.0;
            }
        } else {
            zm.current -= step;
            if zm.current < zm.goal {
                zm.current = zm.goal;
                zm.increment = 0.0;
            }
        }
        zm.aspect = zm.current * zm.vid_aspect;
    }

    /// (lane pplayer16) ResetDeathCam's words of the camera (EndMission's): the death state off (`death_on`: the
    /// state machine's own words are `deathcam::DeathCam::reset_death_cam`'s) and the short tether's saved length long.
    pub fn reset_death_cam(&mut self) {
        self.death_on = false;
        self.watch_t = 0.0;
        self.save_short = 10000.0;
        // (lane n36) data_00416208 / data_00416210 (DeltaRot, DeltaAim) zeroed: the turned DeltaRot not handed back
        self.watched = None;
    }

    /// `CAppCamera::Tick` in tether mode while the dynamics hold the camera: the peek eased (`t0_dt`:
    /// `*T0_COUNT * zSys.timerScale`, the hardware timer's seconds the game reads), APTeatherCam, the
    /// effects node's local matrix on top, SetMatrix. Returns the matrix (and sets it).
    pub fn tick(&mut self, vu0: &mut Vu0, f: &Followed, w: &mut dyn CamWorld, effects: Option<&M44>, dt: f32, t0_dt: f32, tr: &mut Trace) -> Result<M44, &'static str> {
        self.tick_dead(vu0, f, w, effects, dt, t0_dt, tr, None)
    }

    /// (lane ai30) [`Camera::tick`] with the death camera: `dead` is GetDeadCamPoints' part the caller runs
    /// (UpdateDeathCamState with its Follow, the look's turns) once the player is down (the top blend's or the
    /// SEAL's state 8: SetDeathState(1)) or the death camera is on (`death_on`); `None` refuses then. `f` is the SEAL
    /// the camera follows as the tick starts (the peek, GetThirdPersonCamPos); [`DeadLook::followed`] the one after.
    #[allow(clippy::too_many_arguments)]
    pub fn tick_dead(
        &mut self,
        vu0: &mut Vu0,
        f: &Followed,
        w: &mut dyn CamWorld,
        effects: Option<&M44>,
        dt: f32,
        t0_dt: f32,
        tr: &mut Trace,
        dead: Option<&mut dyn FnMut() -> Result<DeadLook, &'static str>>,
    ) -> Result<M44, &'static str> {
        let dying = self.death_on || ((f.top_state == 8 || f.state == 8) && f.is_player);
        if dying && dead.is_none() {
            return Err("the death camera (the player's state 8): no GetDeadCamPoints given");
        }
        // (lane loop) the death camera is the tether's alone (GetTetherCamPoints: SetDeathState(1), GetDeadCamPoints and
        // its UpdateDeathCamState): a player down in first person -- zoomed, a scope -- keeps APFirstPersonCam, untouched,
        // until CameraZoom's dead arm (goal 1 at 1e8 a second: OnGoal's third-person view) has FTSTick put the tether up
        // (the caller holds the death camera's state machine until then: `mode_after_fts`); the other modes refuse below
        let goal = if f.state == 8 || f.state == 2 {
            0.0
        } else if f.desired_peek == -1 {
            -1.0
        } else if f.desired_peek == 1 {
            1.0
        } else {
            0.0
        };
        self.peek_cur = goal + (self.peek_cur - goal) * (-self.peek_decay * t0_dt).exp();
        // (lane pplayer8) FTSTick's view change happened above (`fts_tick`, before the peek in the game:
        // independent of it); the mode's camera and its transition
        if self.mode == MODE_FP {
            let mut f = f.clone();
            if self.last_mode == MODE_TETHER {
                let p = self.third_to_first(vu0, &f)?;
                f.aim_pitch = p;
                f.head_pitch = None;
                tr.aim_pitch = Some(p);
            }
            let mut m = self.first_person(vu0, &f, dt)?;
            tr.region_probe = Some(self.update_regions(w));
            self.last_mode = self.mode;
            if let Some(e) = effects {
                m = mul_matrix(&m, e);
            }
            self.matrix = m;
            self.preset_matrix_unknown = false;
            return Ok(m);
        }
        if self.mode != MODE_TETHER {
            return Err("a camera mode but the tether and first person (mode 1, the look-at, 5, 6): not written");
        }
        let f_owned;
        let f = if self.last_mode != MODE_TETHER {
            let p = self.first_to_third(vu0, f, w, tr)?;
            tr.aim_pitch = Some(p);
            let mut g = f.clone();
            g.aim_pitch = p;
            f_owned = g;
            &f_owned
        } else {
            f
        };
        self.last_mode = self.mode;
        self.preset_matrix_unknown = false;
        // APTeatherCam
        let (mut pos, off, tether) = self.third_person(vu0, f, w, tr)?;
        // GetTetherCamPoints: the player down starts the death camera (GetDeadCamPoints: its point turned by
        // DeltaAim/DeltaRot, the SEAL now followed carrying it), else the SEAL's state 8 turns the view
        let owned: Followed;
        let mut dead_rot: Option<M44> = None;
        let mut watching: Option<P> = None;
        let f = if dying {
            self.death_on = true;
            let d = (dead.unwrap())()?;
            let euler = match d.watch {
                // (lane n36) GetDeadCamPoints' state 3: the point turned by DeltaRot (the tick's fresh CMatrix, the
                // unit, turned about y in place) and carried into the killed SEAL's space; its direction from the SEAL
                // and the SEAL's from the killer, flat; the aim point the killer's m_posW
                Some(mut w) => {
                    let r0 = rot_y(&UNIT, w.dc.delta_rot);
                    let cam_pos = transform(&d.followed.node, rotate(&r0, pos));
                    let ent = d.followed.pos_w;
                    let shooter = w.killer_pos;
                    let mut cam_dir = [cam_pos[0] - ent[0], 0.0, cam_pos[2] - ent[2]];
                    let mut shooter_dir = [ent[0] - shooter[0], 0.0, ent[2] - shooter[2]];
                    normalize(&mut cam_dir);
                    normalize(&mut shooter_dir);
                    let e = w.dc.look_watch(dt, w.pitch_low, cam_dir, shooter_dir);
                    watching = Some(shooter);
                    self.watched = Some(w.dc);
                    e
                }
                None => d.euler,
            };
            let rot = set_rotate(euler);
            pos = rotate(&rot, pos);
            if watching.is_some() {
                // the point raised toward 20 as the watch eases in, and pushed out when close
                pos[1] += (20.0 - pos[1]) * self.watch_t;
                if (pos[0] * pos[0] + pos[2] * pos[2]).sqrt() < 56.0 {
                    pos[0] += 1.05 * pos[0];
                    pos[2] += 1.05 * pos[2];
                }
            }
            tr.dead = Some((pos, rot));
            if d.refollowed {
                self.ease_on = false;
            }
            dead_rot = Some(rot);
            owned = d.followed;
            &owned
        } else {
            f
        };
        let rot = match dead_rot {
            Some(r) => r,
            None => {
                let mut turn = 0.0f32;
                if f.state == 8 {
                    turn = -2.5132742 * dt;
                }
                turn = wrap_pi(turn);
                let rot = rot_y(&UNIT, turn);
                pos = rotate(&rot, pos);
                rot
            }
        };
        pos = transform(&f.node, pos);
        let mut look = Self::fwdlook(vu0, f, [0.0, 0.0, -1000.0])?;
        look = rotate(&rot, look);
        look = add(look, off);
        look = transform(&f.node, look);
        // GetTetherCamPoints' end: watching, the aim eased from the look onto the killer (EaseBy: look + (killer - look) t)
        // and APTeatherCam's watching arm: the point's chord clipped from the SEAL's m_posW 10 up -- no tether, no ease
        let (pos, aim) = if let Some(k) = watching {
            self.watch_t += dt;
            if self.watch_t > 1.0 {
                self.watch_t = 1.0;
            }
            let aim = add(look, scale(sub(k, look), self.watch_t));
            let mut from = f.pos_w;
            from[1] += 10.0;
            (self.clip_camera_chord(dt, from, pos, w, tr), aim)
        } else {
            let mut aim = look;
            let mut dir = sub(aim, pos);
            normalize(&mut dir);
            aim = add(pos, scale(dir, tether));
            if f.is_player && !self.online && !f.alive && !f.inwater {
                aim[1] -= 5.0;
                aim[2] += 5.0;
            }
            if self.ease_on {
                if self.ease_46 {
                    self.ease_t += dt;
                    if !(self.ease_t < 1.0) {
                        self.ease_on = false;
                    }
                } else {
                    self.ease_t = 6.0 * dt;
                }
                if self.ease_t > 1.0 {
                    self.ease_t = 1.0;
                }
                let t = self.ease_t;
                aim = add(self.ease_aim, scale(sub(aim, self.ease_aim), t));
                self.ease_aim = aim;
                pos = add(self.ease_pos, scale(sub(pos, self.ease_pos), t));
                self.ease_pos = pos;
            } else {
                self.ease_aim = aim;
                self.ease_pos = pos;
            }
            (self.clip_camera_chord(dt, aim, pos, w, tr), aim)
        };
        let mut m = self.look_at(pos, aim);
        tr.region_probe = Some(self.update_regions(w));
        tr.aim = aim;
        tr.eye = pos;
        if let Some(e) = effects {
            m = mul_matrix(&m, e);
        }
        self.matrix = m;
        Ok(m)
    }
}

/// The world's collision as the camera asks it: `crate::collide` over a loaded world, its characters
/// (`Collide::set_chars`) without the followed SEAL's node (the caller leaves it out).
pub struct CollideWorld<'a, 'w> {
    pub col: &'a mut crate::collide::Collide<'w>,
    pub vu0: &'a mut Vu0,
}

impl CollideWorld<'_, '_> {
    fn hit(&self, h: &crate::collide::Hit) -> CamHit {
        let region = if h.node_ptr.is_null() {
            0
        } else {
            // SAFETY: a hit's node is one of the world's or the characters' nodes `col` holds
            let n = unsafe { &*h.node_ptr };
            n.dis.get(h.index).map_or(0, |d| u32::from_le_bytes(d.head[0..4].try_into().unwrap()))
        };
        let seal = self.col.chars.iter().any(|c| {
            let mut found = false;
            c.node.walk(&mut |x| found |= std::ptr::eq(x, h.node_ptr));
            found
        });
        CamHit { pos: h.pos, region, flags: h.flags, seal }
    }
}

impl CamWorld for CollideWorld<'_, '_> {
    fn intersects(&mut self, from: P, to: P, chars: bool, camera_flag: bool) -> Vec<CamHit> {
        let mut s = crate::collide::Set {
            word0: if chars { 0x50000 } else { 0x40000 },
            tail: from,
            tip: to,
            buf: 256,
            mask: 0xFFFF_FFFF,
            ignore: None,
            hits: vec![],
        };
        self.col.camera_flag = camera_flag;
        self.col.intersect(self.vu0, &mut s, std::ptr::null());
        self.col.camera_flag = false;
        s.hits.iter().map(|h| self.hit(h)).collect()
    }
    fn feelers(&mut self, tail: P, tips: [P; 4], mask: u32, chars: bool, camera_flag: bool) -> [Vec<CamHit>; 4] {
        let mut sets: Vec<crate::collide::Set> = tips
            .iter()
            .map(|t| crate::collide::Set {
                word0: if chars { 0x50002 } else { 0x40002 },
                tail,
                tip: *t,
                buf: 16,
                mask,
                ignore: None,
                hits: vec![],
            })
            .collect();
        self.col.camera_flag = camera_flag;
        self.col.batch(self.vu0, &mut sets, &[std::ptr::null(); 4]);
        self.col.camera_flag = false;
        std::array::from_fn(|k| sets[k].hits.iter().map(|h| self.hit(h)).collect())
    }
    fn altitude(&mut self, p: P) -> Vec<CamHit> {
        let mut s = crate::collide::Set {
            word0: 0x40000,
            tail: [p[0], 0.0, p[2]],
            tip: [0.0; 3],
            buf: 256,
            mask: 0xFFFF_FFFF,
            ignore: None,
            hits: vec![],
        };
        self.col.altitude(self.vu0, &mut s, std::ptr::null());
        s.hits.iter().map(|h| self.hit(h)).collect()
    }
}
