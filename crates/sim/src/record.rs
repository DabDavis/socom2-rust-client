//! The port's per-frame record of the mission's tick (socom-port `modules/port_trace_sim.cpp`,
//! `PLAT_SIM_TRACE=1`, `tools/sim_record.sh`): one [`Frame`] per `CCoreState::Tick`. Every float is
//! printed `%a` (exact). The lines, in a frame's order:
//!
//! ```text
//! [sim] K <hex>                      (first frame only: the controller layout's bytes 0xc-0x1f)
//! [sim] P <stick> <CStickType's fields>   (first frame only: the sticks as the front end left them)
//! [sim] F <frame> <field> <dT> <frameNumber> m <m_18> <m_fc>
//! [sim] a|b|c|d|e pos .. velW .. velM .. quat .. st .. top .. thr .. sthr .. aim .. alt .. gate ..
//!                  cut .. stance .. mv .. an .. an ..   (lane S2's groups, when the record has them)
//! [sim] N <count> <id>:<type>:<index> ...      (the entity list, when it changes)
//! [sim] H <frame> <hash> <entities>
//! [sim] I <pad> <lx> <ly> <rx> <ry> raw <b0> <b1> <b2> <b3>   (the pad as this frame read it)
//! ```
//!
//! The phase lines are the player SEAL after each of its entity ticks: a PreTick (the controller's
//! PreTick inside it), b Tick, c PostPreTick, d PrePostTick, e PostTick.

thread_local! {
    static NAN_OK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A C `%a` float ("0x1.d5322ap+9", "-0x0p+0"), exact.
pub fn hexf(s: &str) -> Option<f32> {
    // (lane S30: `seal_pose_record` takes a NaN printed by name -- an AI's throttles -- as one; every other
    // reader still refuses it)
    if (s == "nan" || s == "-nan") && NAN_OK.with(|c| c.get()) {
        return Some(if s == "nan" { f32::NAN } else { -f32::NAN });
    }
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s),
    };
    let s = s.strip_prefix("0x")?;
    let (mant, exp) = s.split_once('p')?;
    let exp: i32 = exp.parse().ok()?;
    let (int, frac) = mant.split_once('.').unwrap_or((mant, ""));
    let mut m: u64 = u64::from_str_radix(int, 16).ok()?;
    for c in frac.chars() {
        m = m * 16 + c.to_digit(16)? as u64;
    }
    let v = m as f64 * 2f64.powi(exp - 4 * frac.len() as i32);
    let v = v as f32;
    Some(if neg { -v } else { v })
}

/// The pad as a frame's `CInput::Tick` read it (`CPad`): each button's KEY_STATE, the sticks as the
/// game reads them (`m_220`: left x, y, right x, y) and their raw bytes (`m_lastStickRaw`).
#[derive(Clone, Debug, PartialEq)]
pub struct PadRead {
    pub state: Vec<u8>,
    pub sticks: [f32; 4],
    pub raw: [u8; 4],
    /// `ms`: the player's controller's menu state after the frame (-1 without a player).
    pub menustate: Option<i32>,
}

/// What ThrottlesPreTick and TickAimPitch read besides the pad (the controller's menu state and
/// input switch, the body's `m_eb8`, the kit's zoom, binoculars and scope, the body's `m_zoomval`,
/// the look's latch `data_0066B3D8`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gate {
    pub menustate: i32,
    pub input_enabled: bool,
    pub eb8: bool,
    pub zoom: f32,
    pub binocs: bool,
    pub scope: bool,
    pub zoomval: f32,
    pub look_latch: i32,
}

/// The top blend (`CZBodyAnimBlend`): its anim type, state, fraction, flags and the stack's size.
#[derive(Clone, Debug, PartialEq)]
pub struct Top {
    pub anim_type: i32,
    pub state: i32,
    pub tfrac: f32,
    pub flags: u32,
    pub blends: i32,
}

/// What PreTick's throttle cuts read (lane S2's `cut` group): `m_1368`, `m_f7c`, the stunned and
/// airborne bits, a carried body, the top blend being AnimType 0x3DEAE0 / BuddyCarryPickup /
/// BuddyCarriedPickup / 46 / 0x3DEF08, the port's `CanTurn()` and the ladder index (0xFFFF none).
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    pub m_1368: f32,
    pub m_f7c: f32,
    pub stunned: bool,
    pub airborne: bool,
    pub carry: bool,
    pub blend_eae0: bool,
    pub buddy_carry_pickup: bool,
    pub buddy_carried_pickup: bool,
    pub blend_46: bool,
    pub blend_ef08: bool,
    pub can_turn: bool,
    pub ladder: u32,
}

/// The stance (`stance` group): `m_desiredState`, `m_desiredStance`, the stance button's pressure
/// (`CPad::m_held[6]`) and seal_control.cpp's statics (the press's peak `data_0066B410`, the
/// press-ended latch `data_0066B408`, the armed latch `data_00650658`).
#[derive(Clone, Debug, PartialEq)]
pub struct Stance {
    pub desired_state: i32,
    pub desired_stance: i32,
    pub held: f32,
    pub peak: f32,
    pub ended: bool,
    pub armed: bool,
    /// `water` group: `m_inwater`, `m_waterdepth`
    pub inwater: bool,
    pub waterdepth: f32,
}

/// The move (`mv` group): `m_velR`, `m_f44`, `m_next_velw`, `m_f50`, `m_1350`, `m_133c`,
/// `m_next_quat`, `m_2e0` (the frame's dT as PreTick kept it).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Move {
    pub vel_r: [f32; 3],
    pub f44: [f32; 3],
    pub next_velw: [f32; 3],
    pub f50: f32,
    pub m_1350: [f32; 3],
    pub m_133c: f32,
    pub next_quat: [f32; 4],
    pub m_2e0: f32,
}

/// Tick_0's quadrant hold and Tick's ComputeNextPosition skip (`quad` group): `m_1060_bit11`,
/// `m_f68`, `m_f6c`, `m_f60`, `m_f64`, `m_quadrant`.
#[derive(Clone, Debug, PartialEq)]
pub struct Quad {
    pub skip_move: bool,
    pub f68: f32,
    pub f6c: f32,
    pub f60: f32,
    pub f64: f32,
    pub quadrant: i32,
}

/// One of the top blend's anims (`an` group, ACTIVE_ANIM): its script's id and frame count and time
/// `m_10`, the weight, the offset `m_dfrac`, the script weight, the frame and its fraction, the
/// playback rate, the script's turn bit (`m_4a_7`, motion.rdr's NoTurn cleared) and the anim's id.
#[derive(Clone, Debug, PartialEq)]
pub struct Anim {
    pub script: u32,
    pub frames: u32,
    pub time: f32,
    pub wt: f32,
    pub dfrac: f32,
    pub script_wt: f32,
    pub frame: i32,
    pub ffrac: f32,
    pub playback: f32,
    pub turn: bool,
    pub id: i32,
}

/// Lane S3's `pp` group: what PrePostTick and its step read.
#[derive(Clone, Debug, PartialEq)]
pub struct Pp {
    /// `m_f40`: PrePostTick's gate.
    pub f40: bool,
    /// `m_animset == data_0044D410`.
    pub animset_44d410: bool,
    pub curblend: i32,
    pub alt: f32,
    pub m_1340: f32,
    pub ef4: i32,
    pub ef8: i32,
    /// The held hits' nodes set: m_1100, m_1120, m_1140, m_1090.
    pub held: [bool; 4],
    pub gunner_pos: [f32; 3],
    pub bit9: bool,
    pub fix_skel_y: bool,
}

/// Lane S3's `pq` group: the step's other inputs.
#[derive(Clone, Debug, PartialEq)]
pub struct Pq {
    pub firepos: [f32; 3],
    pub bit_21c_2: bool,
    pub m_1100_pos: [f32; 3],
    pub m_1100_norm: [f32; 3],
    pub m_1344: [f32; 3],
    /// The altitude's polygon flag word (0 for none).
    pub alt_flags: u32,
    pub landed: bool,
    pub airborne: bool,
}

/// Lane S8's `fl` group: `m_133c`, `m_135c`, `m_1360`, `m_1364`, `m_1350`, `m_fac`, bits 9, 10 and
/// 8 (landed), `m_jumped`, `m_used_vel_y`, `m_alt`.
#[derive(Clone, Debug, PartialEq)]
pub struct Fl {
    pub m_133c: f32,
    pub m_135c: f32,
    pub m_1360: f32,
    pub m_1364: f32,
    pub m_1350: [f32; 3],
    pub m_fac: f32,
    pub bit9: bool,
    pub bit10: bool,
    pub landed: bool,
    pub jumped: bool,
    pub used_vel_y: bool,
    pub alt: f32,
}

/// `ib` bits: IsCurrentBlend 1, 8, 9, 19, 26, 27, 28, 36, 46, ProneRStrafe, ProneLStrafe, ClimbOver,
/// 0x3DEF08, 0x3DEAD8, 0x3DEC58 (bits 0-14); func_0057B510, 0x587FE0, 0x587F10, 0x587F50, 0x588030
/// (bits 15-19).
pub mod ib {
    pub const B1: u32 = 1 << 0;
    pub const B8: u32 = 1 << 1;
    pub const B9: u32 = 1 << 2;
    pub const B19: u32 = 1 << 3;
    pub const B26: u32 = 1 << 4;
    pub const B27: u32 = 1 << 5;
    pub const B28: u32 = 1 << 6;
    pub const B36: u32 = 1 << 7;
    pub const B46: u32 = 1 << 8;
    pub const PRONE_R_STRAFE: u32 = 1 << 9;
    pub const PRONE_L_STRAFE: u32 = 1 << 10;
    pub const CLIMB_OVER: u32 = 1 << 11;
    pub const EF08: u32 = 1 << 12;
    pub const EAD8: u32 = 1 << 13;
    pub const EC58: u32 = 1 << 14;
    pub const F57B510: u32 = 1 << 15;
    pub const F587FE0: u32 = 1 << 16;
    pub const F587F10: u32 = 1 << 17;
    pub const F587F50: u32 = 1 << 18;
    pub const F588030: u32 = 1 << 19;
}

/// Lane S3's `ws` group: the player's wall step and the foot pin's gate.
#[derive(Clone, Debug, PartialEq)]
pub struct Ws {
    pub aimpt: bool,
    pub firept: bool,
    pub interp1: f32,
    pub aimpos: [f32; 3],
    pub wep_weight: f32,
    pub wep_linear_weight: f32,
    pub animate_footsteps: bool,
    pub is_turning: bool,
    pub weapon_id: i32,
}

/// The player SEAL after one of its entity ticks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Phase {
    pub pos: [f32; 3],
    pub vel_w: [f32; 3],
    pub vel_m: [f32; 3],
    pub quat: [f32; 4],
    /// `CBody::m_state` (SEAL_STATE: 0 stand, 1 crouch, 2 prone, ...).
    pub st: i32,
    pub top: Option<Top>,
    /// The controller's `m_throttle[0..4]` (fwd, side, turn, pitch step).
    pub thr: Option<[f32; 4]>,
    /// The body's throttles after PreTick's cuts (`m_23c` turn, `m_240` fwd, `m_244` side).
    pub sthr: [f32; 3],
    /// The controller's aim pitch and yaw and `m_138` (the pitch stick's reading).
    pub aim: Option<[f32; 3]>,
    pub alt_pos: [f32; 3],
    pub alt_poly: bool,
    pub alt_norm: [f32; 3],
    pub gate: Option<Gate>,
    /// (lane pplayer9) port 4c6a00b's `zs`: m_zoomstate, m_zoomstate_prev, m_zoomstate_echo,
    /// m_zoom_range, m_iszooming, the controller's m_update_zoom (-1 none).
    pub zs: Option<ZoomTrace>,
    /// (lane pplayer9) port 4c6a00b's `cz` (the player's lines): the app camera's mode, last mode, view,
    /// saved view, CameraZoom's current, goal, increment, iszoom, goal hit, old view, the zoomed SEAL's
    /// m_zooming (-1 none), the camera's m_screenAspect[0], m_45, m_46, m_easeT, peekCur.
    pub cz: Option<CamTrace>,
    pub cut: Option<Cut>,
    pub stance: Option<Stance>,
    pub mv: Option<Move>,
    pub quad: Option<Quad>,
    /// `tick` group: `m_doPostTick` (the controller's PreTick asked for the body's tick)
    pub do_post_tick: Option<bool>,
    pub anims: Vec<Anim>,
    pub pp: Option<Pp>,
    pub pq: Option<Pq>,
    /// Lane S8's `fl` group: the jump's and the fall's state.
    pub fl: Option<Fl>,
    pub ib: Option<u32>,
    pub ws: Option<Ws>,
    /// `sw`: the controllers' switch (seal_control.cpp's data_003DF1B0, CSealCtrl::SetEnabled).
    pub switch: Option<bool>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ZoomTrace {
    pub state: i32,
    pub prev: i32,
    pub echo: i32,
    pub range: f32,
    pub iszooming: i32,
    pub update_zoom: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CamTrace {
    pub mode: i32,
    pub last_mode: i32,
    pub view: i32,
    pub save_view: i32,
    pub cur: f32,
    pub goal: f32,
    pub inc: f32,
    pub iszoom: i32,
    pub goal_hit: i32,
    pub old_view: i32,
    pub zooming: i32,
    pub aspect: f32,
    pub m_45: i32,
    pub m_46: i32,
    pub ease_t: f32,
    pub peek_cur: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    pub n: usize,
    /// (lane pplayer12) The harness's lift at this frame's start (`[sim] L <frame> <H> <y>`: the port's
    /// PLAT_SIM_LIFT, NOT the game -- CZSealBody::TeleportTo(pos + H up, NULL)).
    pub lift: Option<f32>,
    /// (lane pplayer12) The plain `rand()` draws HandleLanding made this frame (`[rand] <ra> <value>` outside a
    /// PickVariant bracket, the caller within the `Y HandleLanding` address's function).
    pub landing_rand: Vec<i32>,
    /// (lane pplayer12) The player's health at the frame's end when it changed (`[sim] Hp`).
    pub hp: Option<Hp>,
    pub field: u32,
    pub dt: f32,
    pub frame_number: u32,
    pub m18: i32,
    pub mfc: i32,
    /// a b c d e
    pub phases: [Option<Phase>; 5],
    /// (lane pplayer9) `[sim] O`: hackPitchFactor and CSealCtrl::m_bobbing1stperson_enabled at the
    /// frame's start.
    pub options: Option<(f32, bool)>,
    pub hash: Option<(u32, usize)>,
    pub pad: Option<PadRead>,
    /// The frame's `[di]` lines (PLAT_DI_TRACE: the grid's queries), each with the count of phase
    /// lines seen before it this frame.
    pub di: Vec<(usize, String)>,
    /// Lane S4's `k<phase>` lines: the blend machine after each phase.
    pub machine: [Option<crate::machine::Body>; 5],
    /// Lane S6's `P<tag>` lines (PLAT_POSE_TRACE): the player's parts after func_00577EA0 (`q`),
    /// Tick_0 (`r`), Tick (`b`) and PrePostTick (`d`).
    pub pose: Vec<(char, PoseLine)>,
    /// Lane S8's `V` lines (the port's CAnimTypeRec::PickVariant bracketed under the player's
    /// entity ticks): every call, in order, with the `[rand]` draw made inside it (PLAT_RAND_TRACE).
    pub variants: Vec<Variant>,
    /// Lane S14's `W<phase>` lines (socom-port lane S14): the player's kit after PreTick (`a`) and
    /// PrePostTick (`d`, the kit's Tick).
    pub kit: [Option<KitLine>; 5],
    /// Lane S18's `A<p|u|w|q>` lines (socom-port lane S18): SetAimPointW, UpdateAimDir, AimWeapon
    /// and UpdateAimParams on the player, in their order, nested calls first.
    pub aim: Vec<AimLine>,
    /// Lane S20's `A<c|C|a|b>` lines (socom-port lane S20): the camera's CheckDIShoot -- its entry,
    /// the aim's assist, the blocked-reticle probe, its return -- in their order.
    pub shoot: Vec<ShootLine>,
    /// Lane S22's `Ws` line (socom-port lane S22): the weapon selector after CHUD::Tick's
    /// HudTick, when it was open before or after.
    pub sel: Option<SelLine>,
    /// Lane S23's `Wt<phase>` lines (socom-port lane S23): the throw after PreTick (`a`) and
    /// PrePostTick (`d`).
    pub throw: [Option<ThrowLine>; 5],
    /// Lane S23's `Wf` lines: every round the player's kit fired (CZKit::Fire), in order.
    pub fires: Vec<FireLine>,
}

/// Lane S23's `[sim] Wt<phase>` line: CSealCtrl's throw (`m_throwing`, `m_justthrew`,
/// `m_trigger_power`, `m_pressure`, `m_124`), the fire button's raw pressure (func_002C6350) and the
/// kit's `m_firetime` and `m_last_selected`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ThrowLine {
    pub throwing: bool,
    pub just_threw: bool,
    pub power: f32,
    pub pressure: f32,
    pub m_124: i32,
    pub raw: f32,
    pub fire_time: f32,
    pub last_selected: i32,
}

fn throw_line(t: &[&str]) -> Option<ThrowLine> {
    let i = |k: usize| t.get(k)?.parse::<i32>().ok();
    let f = |k: usize| hexf(t.get(k)?);
    Some(ThrowLine {
        throwing: i(0)? != 0,
        just_threw: i(1)? != 0,
        power: f(2)?,
        pressure: f(3)?,
        m_124: i(4)?,
        raw: f(5)?,
        fire_time: f(6)?,
        last_selected: i(7)?,
    })
}

/// Lane S23's `[sim] Wf` line: a round the player's kit fired -- the item's index and EQUIP id, the
/// position, the velocity, the third vector (`None`: the null pointer, a throw's) and whether a
/// projectile was made.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FireLine {
    pub index: i32,
    pub id: i32,
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub v: Option<[f32; 3]>,
    pub made: bool,
    /// The phase lines seen before it this frame.
    pub phase: usize,
}

fn fire_line(t: &[&str]) -> Option<FireLine> {
    let i = |k: usize| t.get(k)?.parse::<i32>().ok();
    let f = |k: usize| hexf(t.get(k)?);
    Some(FireLine {
        index: i(0)?,
        id: i(1)?,
        pos: [f(2)?, f(3)?, f(4)?],
        vel: [f(5)?, f(6)?, f(7)?],
        v: if t.get(8) == Some(&"-") { None } else { Some([f(8)?, f(9)?, f(10)?]) },
        made: i(11)? != 0,
        phase: 0,
    })
}

/// Lane S22's `[sim] Ws` line: CWeaponSel's state after HudTick.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SelLine {
    /// `m_openstate` before and after the call.
    pub before: i32,
    pub after: i32,
    pub dt: f32,
    pub cur: i32,
    pub num: [i32; 4],
    pub x: [f32; 4],
    pub y: [f32; 4],
    /// `m_menugoalx`, `m_menugoaly`.
    pub g: [f32; 2],
    /// `data_0040C100`.
    pub clock: f32,
}

fn sel_line(t: &[&str]) -> Option<SelLine> {
    let i = |k: usize| t.get(k)?.parse::<i32>().ok();
    let f = |k: usize| hexf(t.get(k)?);
    // <b> <a> dt <dt> cur <c> n <4> x <4> y <4> g <2> c <clock>
    Some(SelLine {
        before: i(0)?,
        after: i(1)?,
        dt: f(3)?,
        cur: i(5)?,
        num: [i(7)?, i(8)?, i(9)?, i(10)?],
        x: [f(12)?, f(13)?, f(14)?, f(15)?],
        y: [f(17)?, f(18)?, f(19)?, f(20)?],
        g: [f(22)?, f(23)?],
        clock: f(25)?,
    })
}

/// A hit as a lane S20 line prints it (`IntersectStruct`: the point, the normal, the node's name).
#[derive(Clone, Debug, PartialEq)]
pub struct HitLine {
    pub pos: [f32; 3],
    pub norm: [f32; 3],
    pub node: String,
}

/// Lane S20's lines around the camera's shot check (socom-port `[sim] Ac/Aa/Ab/AC`).
#[derive(Clone, Debug, PartialEq)]
pub enum ShootLine {
    /// CheckDIShoot's entry: the camera's eye and matrix, its `m_mid_plane` and fog, theNetwork+1,
    /// the kit's `m_retblocked`, `_AutoAim`, `GetCurReticule()`.
    Enter {
        from: [f32; 3],
        mat: [f32; 16],
        mid: f32,
        fog: [f32; 2],
        net: bool,
        blocked: bool,
        auto_aim: bool,
        reticule: i32,
    },
    /// func_005AB1C0: the player's targets (the entity's id, the flags) and the answer's id (-1
    /// none) and point.
    Assist { targets: Vec<(i32, u32)>, ret: i32, out: [f32; 3] },
    /// func_005B6240: the probe's ends and its hit.
    Probe { from: [f32; 3], to: [f32; 3], hit: Option<HitLine> },
    /// CheckDIShoot's return: `m_retblocked`, `m_autoaimed`, m_last_reticule, m_last_reticule_action.
    Exit { blocked: bool, autoaimed: bool, last: Option<HitLine>, action: Option<HitLine> },
}

pub fn shoot_line(kind: char, t: &[&str]) -> Option<ShootLine> {
    let f = |i: usize| hexf(t.get(i)?);
    let v3 = |i: usize| Some([f(i)?, f(i + 1)?, f(i + 2)?]);
    let word = |i: usize| t.get(i).copied();
    let hit = |i: usize| -> Option<(Option<HitLine>, usize)> {
        if word(i)? == "-" {
            return Some((None, i + 1));
        }
        Some((Some(HitLine { pos: v3(i)?, norm: v3(i + 3)?, node: word(i + 6)?.to_string() }), i + 7))
    };
    match kind {
        'c' => {
            let mut mat = [0f32; 16];
            for (k, m) in mat.iter_mut().enumerate() {
                *m = f(3 + k)?;
            }
            (word(19)? == "mid" && word(21)? == "fog" && word(24)? == "net").then_some(())?;
            Some(ShootLine::Enter {
                from: v3(0)?,
                mat,
                mid: f(20)?,
                fog: [f(22)?, f(23)?],
                net: word(25)? != "0",
                blocked: word(27)? != "0",
                auto_aim: word(29)? != "0",
                reticule: word(31)?.parse().ok()?,
            })
        }
        'a' => {
            (word(0)? == "n").then_some(())?;
            let n: usize = word(1)?.parse().ok()?;
            let mut targets = vec![];
            let mut i = 2;
            while word(i)? != "r" {
                let (id, fl) = word(i)?.split_once(':')?;
                targets.push((id.parse().ok()?, u32::from_str_radix(fl, 16).ok()?));
                i += 1;
            }
            let _ = n;
            Some(ShootLine::Assist { targets, ret: word(i + 1)?.parse().ok()?, out: v3(i + 2)? })
        }
        'b' => {
            (word(6)? == "r").then_some(())?;
            Some(ShootLine::Probe { from: v3(0)?, to: v3(3)?, hit: hit(7)?.0 })
        }
        'C' => {
            (word(0)? == "blk" && word(2)? == "aut" && word(4)? == "lr").then_some(())?;
            let (last, i) = hit(5)?;
            (word(i)? == "la").then_some(())?;
            Some(ShootLine::Exit { blocked: word(1)? != "0", autoaimed: word(3)? != "0", last, action: hit(i + 1)?.0 })
        }
        _ => None,
    }
}

/// The aim's state and the body's place as an `A` line prints them (before or after the call).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AimState {
    pub aim: crate::aim::Aim,
    pub pos_w: [f32; 3],
    pub quat: [f32; 4],
    pub state: i32,
    pub base_state: i32,
    pub vel_m: [f32; 3],
}

impl AimState {
    pub fn body(&self) -> crate::aim::Body {
        crate::aim::Body {
            pos_w: self.pos_w,
            quat: self.quat,
            state: self.state,
            base_state: self.base_state,
            vel_m: self.vel_m,
            cam_z: None,
            ground: None,
        }
    }
}

/// Lane S18's `[sim] A<kind>` line: `p` SetAimPointW (the point, the normal, keep, the answer), `u`
/// UpdateAimDir (keep, the answer), `w` AimWeapon (m_item, the gear part's id), `q`
/// UpdateAimParams (the aim and fire points' node translations); the state before and after.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AimLine {
    pub kind: char,
    /// The phase lines (`a`..`e`) seen before it this frame.
    pub phase: usize,
    pub pt: Option<[f32; 3]>,
    pub norm: Option<[f32; 3]>,
    pub keep: bool,
    pub ret: bool,
    pub item: i32,
    pub gear: i32,
    pub aim_node: Option<[f32; 3]>,
    pub fire_node: Option<[f32; 3]>,
    pub before: AimState,
    pub after: AimState,
}

fn aim_state(t: &[&str], i: &mut usize) -> Option<AimState> {
    let mut nx = || {
        let v = t.get(*i).copied();
        *i += 1;
        v
    };
    let mut a = crate::aim::Aim::default();
    let b = |s: &str| s == "1";
    a.point_valid = b(nx()?);
    a.have_norm = b(nx()?);
    a.goal_valid = b(nx()?);
    let mut v = [[0f32; 3]; 8];
    for x in v.iter_mut() {
        *x = [hexf(nx()?)?, hexf(nx()?)?, hexf(nx()?)?];
    }
    [a.dir, a.goal, a.point, a.reticle, a.norm, a.prev_point, a.prev_reticle, a.prev_norm] = v;
    a.prev_have_norm = b(nx()?);
    a.aimpt = b(nx()?);
    a.aimpos = [hexf(nx()?)?, hexf(nx()?)?, hexf(nx()?)?];
    a.firept = b(nx()?);
    a.firepos = [hexf(nx()?)?, hexf(nx()?)?, hexf(nx()?)?];
    let pos_w = [hexf(nx()?)?, hexf(nx()?)?, hexf(nx()?)?];
    let quat = [hexf(nx()?)?, hexf(nx()?)?, hexf(nx()?)?, hexf(nx()?)?];
    let state = nx()?.parse().ok()?;
    let base_state = nx()?.parse().ok()?;
    let vel_m = [hexf(nx()?)?, hexf(nx()?)?, hexf(nx()?)?];
    Some(AimState {
        aim: a,
        pos_w,
        quat,
        state,
        base_state,
        vel_m,
    })
}

pub fn aim_line(kind: char, t: &[&str]) -> Option<AimLine> {
    let mut l = AimLine {
        kind,
        ..Default::default()
    };
    let mut i = 0;
    let v3 = |t: &[&str], i: &mut usize| -> Option<Option<[f32; 3]>> {
        let w = *t.get(*i)?;
        *i += 3;
        if w == "-" {
            Some(None)
        } else {
            Some(Some([hexf(w)?, hexf(t.get(*i - 2)?)?, hexf(t.get(*i - 1)?)?]))
        }
    };
    let word = |t: &[&str], i: &mut usize| -> Option<String> {
        let w = t.get(*i)?.to_string();
        *i += 1;
        Some(w)
    };
    match kind {
        'p' => {
            l.pt = v3(t, &mut i)?;
            l.norm = v3(t, &mut i)?;
            l.keep = word(t, &mut i)? == "1";
            (word(t, &mut i)? == "r").then_some(())?;
            l.ret = word(t, &mut i)? == "1";
        }
        'u' => {
            l.keep = word(t, &mut i)? == "1";
            (word(t, &mut i)? == "r").then_some(())?;
            l.ret = word(t, &mut i)? == "1";
        }
        'w' => {
            l.item = word(t, &mut i)?.parse().ok()?;
            l.gear = word(t, &mut i)?.parse().ok()?;
        }
        'q' => {
            l.aim_node = v3(t, &mut i)?;
            l.fire_node = v3(t, &mut i)?;
        }
        _ => return None,
    }
    (word(t, &mut i)? == "b").then_some(())?;
    l.before = aim_state(t, &mut i)?;
    (word(t, &mut i)? == "a").then_some(())?;
    l.after = aim_state(t, &mut i)?;
    Some(l)
}

/// The kit as a `W<phase>` line prints it: `m_num_items`, `m_selected_item`, `m_fire_delay`,
/// `m_alt_firedelay`, `m_waiting_to_fire`, `m_waiting_to_raise`, `m_requested_item`,
/// `m_burst_count`, `m_81c`, `m_shot`, `m_tracercount`, then each item (EQUIP id or -1, fire mode,
/// current magazine, the ten magazines' rounds).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KitLine {
    pub num_items: i32,
    pub selected: i32,
    pub fire_delay: f32,
    pub alt_fire_delay: bool,
    pub waiting_to_fire: bool,
    pub waiting_to_raise: bool,
    pub requested: bool,
    pub burst_count: i32,
    pub m_81c: f32,
    pub shot: i32,
    pub tracer_count: i32,
    pub items: Vec<KitItem>,
    /// The `tr` group (when the line has it): the controller's `m_trigger` (0 up, 1 down, 2
    /// falling, 3 rising), `m_aim_point_valid`, `m_258`'s bit 0, func_005DEE90 (the aim's direction
    /// against its goal) and `m_infiniteammo` (the last two when printed).
    pub trigger: Option<KitTrigger>,
    /// Lane S16's `ws` group: the weapon-up's state.
    pub wep: Option<KitWep>,
    /// Lane S16's `am` group: the aim.
    pub aim: Option<KitAim>,
}

/// A [`KitLine`]'s `ws` group (socom-port lane S16): `m_weapon_state`, `m_wep_seq` (up, hold, down,
/// current), the wait's times (MW 0xEE4-0xEF0: up, hold, down, their sum), the controller's
/// `m_wep_state` timer (min, range, timer: `None` without a controller), `m_targetSum` and the kit's
/// IsZoomed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KitWep {
    pub state: u32,
    pub seq: [f32; 4],
    pub times: [f32; 4],
    pub timer: Option<[f32; 3]>,
    pub target_sum: u32,
    pub zoomed: bool,
}

/// A [`KitLine`]'s `am` group (socom-port lane S16): `m_have_aim_norm`, the aim goal's flag,
/// `m_aim_dir`, `m_aim_goal`, the aim point (`m_1458`), the reticle's point (`m_1464`), the aim
/// normal (`m_1470`), `m_curr_aimpt` set, `m_curr_aimpos`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KitAim {
    pub have_norm: bool,
    pub goal_valid: bool,
    pub dir: [f32; 3],
    pub goal: [f32; 3],
    pub point: [f32; 3],
    pub reticle: [f32; 3],
    pub norm: [f32; 3],
    pub aimpt: bool,
    pub aimpos: [f32; 3],
}

/// A [`KitLine`]'s `tr` group.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KitTrigger {
    pub trigger: i32,
    pub aim_valid: bool,
    pub may_fire: bool,
    pub aim_dot: Option<f32>,
    pub infinite: Option<bool>,
}

/// One item of a [`KitLine`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KitItem {
    pub id: i32,
    pub fire_mode: i32,
    pub cur_mag: i32,
    pub reloads: [i32; 10],
}

pub fn kit_line(t: &[&str]) -> Option<KitLine> {
    let i = |k: usize| t.get(k)?.parse::<i32>().ok();
    let mut l = KitLine {
        num_items: i(0)?,
        selected: i(1)?,
        fire_delay: hexf(t.get(2)?)?,
        alt_fire_delay: i(3)? != 0,
        waiting_to_fire: i(4)? != 0,
        waiting_to_raise: i(5)? != 0,
        requested: i(6)? != 0,
        burst_count: i(7)?,
        m_81c: hexf(t.get(8)?)?,
        shot: i(9)?,
        tracer_count: i(10)?,
        items: vec![],
        trigger: None,
        wep: None,
        aim: None,
    };
    let mut k = 11;
    while t.get(k) == Some(&"i") {
        let mut it = KitItem {
            id: i(k + 1)?,
            fire_mode: i(k + 2)?,
            cur_mag: i(k + 3)?,
            reloads: [0; 10],
        };
        for j in 0..10 {
            it.reloads[j] = i(k + 4 + j)?;
        }
        l.items.push(it);
        k += 14;
    }
    if t.get(k) == Some(&"tr") {
        l.trigger = Some(KitTrigger {
            trigger: i(k + 1)?,
            aim_valid: i(k + 2)? != 0,
            may_fire: i(k + 3)? != 0,
            aim_dot: t.get(k + 4).and_then(|x| hexf(x)),
            infinite: i(k + 5).map(|v| v != 0),
        });
        k += 6;
    }
    let f = |k: usize| hexf(t.get(k)?);
    let v3 = |k: usize| Some([f(k)?, f(k + 1)?, f(k + 2)?]);
    if t.get(k) == Some(&"ws") {
        let u = |k: usize| t.get(k)?.parse::<u32>().ok();
        l.wep = Some(KitWep {
            state: u(k + 1)?,
            seq: [f(k + 2)?, f(k + 3)?, f(k + 4)?, f(k + 5)?],
            times: [f(k + 6)?, f(k + 7)?, f(k + 8)?, f(k + 9)?],
            timer: (|| Some([f(k + 10)?, f(k + 11)?, f(k + 12)?]))(),
            target_sum: u(k + 13).unwrap_or(0),
            zoomed: i(k + 14).is_some_and(|v| v != 0),
        });
        k += 15;
    }
    if t.get(k) == Some(&"am") {
        l.aim = Some(KitAim {
            have_norm: i(k + 1)? != 0,
            goal_valid: i(k + 2)? != 0,
            dir: v3(k + 3)?,
            goal: v3(k + 6)?,
            point: v3(k + 9)?,
            reticle: v3(k + 12)?,
            norm: v3(k + 15)?,
            aimpt: i(k + 18)? != 0,
            aimpos: v3(k + 19)?,
        });
    }
    Some(l)
}

/// One PickVariant call of the player's tick (`[sim] Vb`, its `[rand]` lines, `[sim] V <kind>
/// <result>`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Variant {
    /// The phase lines (a..e) printed before it this frame: 0 in PreTick, 1 in Tick, ...
    pub phase: usize,
    /// The draws made inside it: none for a group of fewer than two anims, one for a weighted one.
    pub rand: Vec<i32>,
    pub kind: i32,
    pub result: i32,
}

impl Frame {
    /// The frame's pose line of a tag.
    pub fn pose(&self, tag: char) -> Option<&PoseLine> {
        self.pose.iter().find(|(t, _)| *t == tag).map(|(_, p)| p)
    }
}

/// A `CLook` as the pose line prints it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub curr_dir: [f32; 3],
    pub goal_dir: [f32; 3],
    pub rate: f32,
    pub delta_t: f32,
    pub frac_t: f32,
    pub done: bool,
}

/// One body part on a pose line: its id, live bit, pose, saved pose and its node's translation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PosePart {
    pub id: i32,
    /// Lane S18: the slot of `m_body_parts` that holds it -- its own id's unless the line says
    /// `<id>@<slot>`, and `None` for the rifle, the pistol or the weapon in no slot (`<id>@-`).
    pub slot: Option<i32>,
    /// Lane S18: the part's parent's id when the line prints it (`^<id>`: the rifle and the pistol).
    pub parent: Option<i32>,
    pub active: bool,
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub saved_pos: [f32; 3],
    pub saved_rot: [f32; 4],
    pub node_t: Option<[f32; 3]>,
}

/// Lane S6's `[sim] P<tag>` line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PoseLine {
    pub animate_me: bool,
    pub blink_eyes: bool,
    pub interpolate: bool,
    pub lean: bool,
    pub recoil_on: bool,
    pub recoil: f32,
    pub interp1: f32,
    pub interp2: f32,
    pub m_10d0: f32,
    /// m_look, m_eyelook, m_blink
    pub looks: [Look; 3],
    pub blink_org: i32,
    pub blink_next: f32,
    pub look_dir: [f32; 3],
    pub aim_goal: [f32; 3],
    pub parts: Vec<PosePart>,
    /// Lane S18: the record traces the parts' slots (its PN line names the pistol).
    pub slots_traced: bool,
    /// Lane S30 (socom-port `PLAT_POSE_TRACE=2`): `m_look`'s `m_quat0` and `m_cross` (LookTick's start and axis).
    pub look_q: Option<([f32; 4], [f32; 3])>,
    /// Lane S30: Tick_0's look and PitchAnim's inputs (the `ax` group).
    pub ax: Option<PoseAx>,
}

/// Lane S30's `ax` group of a pose line: `m_aim_point_valid`, IsAi, GetAP (got, the point), GetFP (got, the
/// point), `m_1464`, `m_wep_seq.Weight()`, the animset 0x44D408, CanHeadLook and CanPitch (`None`: no top blend).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PoseAx {
    pub aim_valid: bool,
    pub is_ai: bool,
    pub ap: Option<[f32; 3]>,
    pub fp: Option<[f32; 3]>,
    pub m_1464: [f32; 3],
    pub wep_weight: f32,
    pub set_408: bool,
    pub can_head_look: Option<bool>,
    pub can_pitch: Option<bool>,
    /// `m_velM`, `m_velR` at the stage (the r line's: Tick_0's lean's) and the kit's current item's id (-1
    /// none) -- records from socom-port lane S30's second trace on.
    pub vel: Option<([f32; 3], [f32; 3], i32)>,
}

fn pose_line(t: &[&str]) -> Option<PoseLine> {
    let mut i = 0;
    let mut nx = || {
        let v = t.get(i).copied();
        i += 1;
        v
    };
    if nx()? != "f" {
        return None;
    }
    let b = |s: &str| s == "1";
    let mut l = PoseLine {
        animate_me: b(nx()?),
        blink_eyes: b(nx()?),
        interpolate: b(nx()?),
        lean: b(nx()?),
        recoil_on: b(nx()?),
        recoil: hexf(nx()?)?,
        interp1: hexf(nx()?)?,
        interp2: hexf(nx()?)?,
        m_10d0: hexf(nx()?)?,
        ..Default::default()
    };
    if nx()? != "lk" {
        return None;
    }
    for k in 0..3 {
        let mut f = || hexf(nx()?);
        let curr_dir = [f()?, f()?, f()?];
        let goal_dir = [f()?, f()?, f()?];
        let (rate, delta_t, frac_t) = (f()?, f()?, f()?);
        l.looks[k] = Look {
            curr_dir,
            goal_dir,
            rate,
            delta_t,
            frac_t,
            done: b(nx()?),
        };
    }
    l.blink_org = nx()?.parse().ok()?;
    l.blink_next = hexf(nx()?)?;
    l.look_dir = [hexf(nx()?)?, hexf(nx()?)?, hexf(nx()?)?];
    l.aim_goal = [hexf(nx()?)?, hexf(nx()?)?, hexf(nx()?)?];
    let mut pending = nx();
    // (lane S30: PLAT_POSE_TRACE=2's look and aim groups)
    if pending == Some("lq") {
        let mut f = || hexf(nx()?);
        l.look_q = Some(([f()?, f()?, f()?, f()?], [f()?, f()?, f()?]));
        pending = nx();
    }
    if pending == Some("ax") {
        let aim_valid = b(nx()?);
        let is_ai = b(nx()?);
        let got = b(nx()?);
        let ap = [hexf(nx()?)?, hexf(nx()?)?, hexf(nx()?)?];
        let gotfp = b(nx()?);
        let fp = [hexf(nx()?)?, hexf(nx()?)?, hexf(nx()?)?];
        let m_1464 = [hexf(nx()?)?, hexf(nx()?)?, hexf(nx()?)?];
        let wep_weight = hexf(nx()?)?;
        let set_408 = b(nx()?);
        let ob = |s: &str| (s != "-").then_some(s == "1");
        let can_head_look = ob(nx()?);
        let can_pitch = ob(nx()?);
        pending = nx();
        let mut vel = None;
        if pending == Some("vm") {
            let mut f = || hexf(nx()?);
            let vm = [f()?, f()?, f()?];
            if nx()? != "vr" {
                return None;
            }
            let mut f = || hexf(nx()?);
            let vr = [f()?, f()?, f()?];
            if nx()? != "wi" {
                return None;
            }
            vel = Some((vm, vr, nx()?.parse().ok()?));
            pending = nx();
        }
        l.ax = Some(PoseAx {
            aim_valid,
            is_ai,
            ap: got.then_some(ap),
            fp: gotfp.then_some(fp),
            m_1464,
            wep_weight,
            set_408,
            can_head_look,
            can_pitch,
            vel,
        });
    }
    while let Some(w) = pending.take().or_else(&mut nx) {
        if w != "p" {
            return None;
        }
        let w0 = nx()?;
        // (lane S18: the rifle's and the pistol's parent after a caret)
        let (w, parent) = match w0.split_once('^') {
            Some((a, p)) => (a, Some(p.parse().ok()?)),
            None => (w0, None),
        };
        let (id, slot) = match w.split_once('@') {
            None => {
                let id: i32 = w.parse().ok()?;
                (id, Some(id))
            }
            Some((i, "-")) => (i.parse().ok()?, None),
            Some((i, s)) => (i.parse().ok()?, Some(s.parse().ok()?)),
        };
        let active = b(nx()?);
        let mut f = || hexf(nx()?);
        let pos = [f()?, f()?, f()?];
        let rot = [f()?, f()?, f()?, f()?];
        let saved_pos = [f()?, f()?, f()?];
        let saved_rot = [f()?, f()?, f()?, f()?];
        let n = nx()?;
        let node_t = if n == "-" {
            nx()?;
            nx()?;
            None
        } else {
            Some([hexf(n)?, hexf(nx()?)?, hexf(nx()?)?])
        };
        l.parts.push(PosePart {
            id,
            slot,
            parent,
            active,
            pos,
            rot,
            saved_pos,
            saved_rot,
            node_t,
        });
    }
    Some(l)
}

/// The record: the controller layout's bytes (`K`) and the frames.
#[derive(Clone, Debug, Default)]
pub struct Record {
    pub layout: Option<Vec<u8>>,
    /// The sticks' types the front end left (`P` lines), left then right.
    pub stick_types: [Option<crate::pad::StickType>; 2],
    pub frames: Vec<Frame>,
    /// Lane S4's `T` line: the anim types the machine reads as variables, by their names there.
    pub types: std::collections::HashMap<String, i32>,
    /// `data_003F3428`, `data_003F3420`: the throttles' slacks.
    pub slack: Option<(f32, f32)>,
    /// theCharacterDynamics + 0x44..0x50: SmoothXZThrottles' easing rates.
    pub ease: Option<[f32; 4]>,
    /// Lane S6's `PN` line: the player's parts (id, its parent's id or -1, its node's name), and
    /// its character type's name and model when the line has them.
    pub parts: Vec<(i32, i32, String)>,
    pub char_type: Option<(String, String)>,
    /// Lane S8: the record brackets PickVariant (`Vb`/`V` lines) and traces rand (`[rand]`).
    pub variant_lines: bool,
    pub rand_lines: bool,
    /// (lane pplayer12) `[sim] Y HandleLanding <address>`: the port build's HandleLanding.
    pub handle_landing: Option<u32>,
}

fn f3(t: &[&str]) -> Option<[f32; 3]> {
    Some([hexf(t.first()?)?, hexf(t.get(1)?)?, hexf(t.get(2)?)?])
}

fn phase(t: &[&str]) -> Option<Phase> {
    let at = |k: &str| t.iter().position(|x| *x == k).map(|i| &t[i + 1..]);
    let pos = f3(at("pos")?)?;
    let vel_w = f3(at("velW")?)?;
    let vel_m = f3(at("velM")?)?;
    let q = at("quat")?;
    let quat = [hexf(q[0])?, hexf(q[1])?, hexf(q[2])?, hexf(q[3])?];
    let st = at("st")?.first()?.parse().ok()?;
    let tp = at("top")?;
    let top = if tp[0] == "-" {
        None
    } else {
        Some(Top {
            anim_type: tp[0].parse().ok()?,
            state: tp[1].parse().ok()?,
            tfrac: hexf(tp[2])?,
            flags: u32::from_str_radix(tp[3], 16).ok()?,
            blends: tp[4].parse().ok()?,
        })
    };
    let th = at("thr")?;
    let thr = if th[0] == "-" {
        None
    } else {
        Some([hexf(th[0])?, hexf(th[1])?, hexf(th[2])?, hexf(th[3])?])
    };
    let sthr = f3(at("sthr")?)?;
    let a = at("aim")?;
    let aim = if a[0] == "-" { None } else { f3(a) };
    let al = at("alt")?;
    let alt_pos = f3(al)?;
    let alt_poly = al.get(3)? == &"1";
    let alt_norm = f3(&al[4..])?;
    let gate = match at("gate") {
        Some(g) if g.first() != Some(&"-") && g.len() >= 8 => Some(Gate {
            menustate: g[0].parse().ok()?,
            input_enabled: g[1] == "1",
            eb8: g[2] == "1",
            zoom: hexf(g[3])?,
            binocs: g[4] == "1",
            scope: g[5] == "1",
            zoomval: hexf(g[6])?,
            look_latch: g[7].parse().ok()?,
        }),
        _ => None,
    };
    let int = |x: &str| x.parse::<i32>().ok();
    let zs = at("zs").and_then(|z| {
        Some(ZoomTrace { state: int(z.first()?)?, prev: int(z.get(1)?)?, echo: int(z.get(2)?)?, range: hexf(z.get(3)?)?, iszooming: int(z.get(4)?)?, update_zoom: int(z.get(5)?)? })
    });
    let cz = at("cz").and_then(|z| {
        let i = |k: usize| z.get(k).and_then(|x| int(x));
        let f = |k: usize| z.get(k).and_then(|x| hexf(x));
        Some(CamTrace {
            mode: i(0)?,
            last_mode: i(1)?,
            view: i(2)?,
            save_view: i(3)?,
            cur: f(4)?,
            goal: f(5)?,
            inc: f(6)?,
            iszoom: i(7)?,
            goal_hit: i(8)?,
            old_view: i(9)?,
            zooming: i(10)?,
            aspect: f(11)?,
            m_45: i(12)?,
            m_46: i(13)?,
            ease_t: f(14)?,
            peek_cur: f(15)?,
        })
    });
    let b1 = |x: &str| x == "1";
    let cut = at("cut").and_then(|c| {
        Some(Cut {
            m_1368: hexf(c.first()?)?,
            m_f7c: hexf(c.get(1)?)?,
            stunned: b1(c.get(2)?),
            airborne: b1(c.get(3)?),
            carry: b1(c.get(4)?),
            blend_eae0: b1(c.get(5)?),
            buddy_carry_pickup: b1(c.get(6)?),
            buddy_carried_pickup: b1(c.get(7)?),
            blend_46: b1(c.get(8)?),
            blend_ef08: b1(c.get(9)?),
            can_turn: b1(c.get(10)?),
            ladder: c.get(11)?.parse().ok()?,
        })
    });
    let stance = at("stance").and_then(|c| {
        Some(Stance {
            desired_state: c.first()?.parse().ok()?,
            desired_stance: c.get(1)?.parse().ok()?,
            held: hexf(c.get(2)?)?,
            peak: hexf(c.get(3)?)?,
            ended: b1(c.get(4)?),
            armed: b1(c.get(5)?),
            inwater: at("water").and_then(|w| w.first().copied()).is_some_and(b1),
            waterdepth: at("water").and_then(|w| hexf(w.get(1)?)).unwrap_or(0.0),
        })
    });
    let mv = at("mv").and_then(|c| {
        let f = |i: usize| hexf(c.get(i)?);
        Some(Move {
            vel_r: [f(0)?, f(1)?, f(2)?],
            f44: [f(3)?, f(4)?, f(5)?],
            next_velw: [f(6)?, f(7)?, f(8)?],
            f50: f(9)?,
            m_1350: [f(10)?, f(11)?, f(12)?],
            m_133c: f(13)?,
            next_quat: [f(14)?, f(15)?, f(16)?, f(17)?],
            m_2e0: f(18)?,
        })
    });
    let quad = at("quad").and_then(|c| {
        Some(Quad {
            skip_move: b1(c.first()?),
            f68: hexf(c.get(1)?)?,
            f6c: hexf(c.get(2)?)?,
            f60: hexf(c.get(3)?)?,
            f64: hexf(c.get(4)?)?,
            quadrant: c.get(5)?.parse().ok()?,
        })
    });
    let anims = t
        .iter()
        .enumerate()
        .filter(|(_, x)| **x == "an")
        .filter_map(|(i, _)| {
            let c = &t[i + 1..];
            Some(Anim {
                script: c.first()?.parse().ok()?,
                frames: c.get(1)?.parse().ok()?,
                time: hexf(c.get(2)?)?,
                wt: hexf(c.get(3)?)?,
                dfrac: hexf(c.get(4)?)?,
                script_wt: hexf(c.get(5)?)?,
                frame: c.get(6)?.parse().ok()?,
                ffrac: hexf(c.get(7)?)?,
                playback: hexf(c.get(8)?)?,
                turn: b1(c.get(9)?),
                id: c.get(10)?.parse().ok()?,
            })
        })
        .collect();
    let b1 = |x: &str| x == "1";
    let pp = at("pp").and_then(|c| {
        let f = |i: usize| hexf(c.get(i)?);
        let held = c.get(7)?.as_bytes();
        Some(Pp {
            f40: b1(c.first()?),
            animset_44d410: b1(c.get(1)?),
            curblend: c.get(2)?.parse().ok()?,
            alt: f(3)?,
            m_1340: f(4)?,
            ef4: c.get(5)?.parse().ok()?,
            ef8: c.get(6)?.parse().ok()?,
            held: [
                held.first()? == &b'1',
                held.get(1)? == &b'1',
                held.get(2)? == &b'1',
                held.get(3)? == &b'1',
            ],
            gunner_pos: [f(8)?, f(9)?, f(10)?],
            bit9: b1(c.get(11)?),
            fix_skel_y: b1(c.get(12)?),
        })
    });
    let pq = at("pq").and_then(|c| {
        let f = |i: usize| hexf(c.get(i)?);
        Some(Pq {
            firepos: [f(0)?, f(1)?, f(2)?],
            bit_21c_2: b1(c.get(3)?),
            m_1100_pos: [f(4)?, f(5)?, f(6)?],
            m_1100_norm: [f(7)?, f(8)?, f(9)?],
            m_1344: [f(10)?, f(11)?, f(12)?],
            alt_flags: u32::from_str_radix(c.get(13)?, 16).ok()?,
            landed: b1(c.get(14)?),
            airborne: b1(c.get(15)?),
        })
    });
    let fl = at("fl").and_then(|c| {
        let f = |i: usize| hexf(c.get(i)?);
        Some(Fl {
            m_133c: f(0)?,
            m_135c: f(1)?,
            m_1360: f(2)?,
            m_1364: f(3)?,
            m_1350: [f(4)?, f(5)?, f(6)?],
            m_fac: f(7)?,
            bit9: b1(c.get(8)?),
            bit10: b1(c.get(9)?),
            landed: b1(c.get(10)?),
            jumped: b1(c.get(11)?),
            used_vel_y: b1(c.get(12)?),
            alt: f(13)?,
        })
    });
    let ib = at("ib").and_then(|c| u32::from_str_radix(c.first()?, 16).ok());
    let switch = at("sw").and_then(|c| c.first().map(|x| b1(x)));
    let ws = at("ws").and_then(|c| {
        let f = |i: usize| hexf(c.get(i)?);
        Some(Ws {
            aimpt: b1(c.first()?),
            firept: b1(c.get(1)?),
            interp1: f(2)?,
            aimpos: [f(3)?, f(4)?, f(5)?],
            wep_weight: f(6)?,
            wep_linear_weight: f(7)?,
            animate_footsteps: b1(c.get(8)?),
            is_turning: b1(c.get(9)?),
            weapon_id: c.get(10)?.parse().ok()?,
        })
    });
    Some(Phase {
        ws,
        switch,
        pp,
        pq,
        fl,
        ib,
        pos,
        vel_w,
        vel_m,
        quat,
        st,
        top,
        thr,
        sthr,
        aim,
        alt_pos,
        alt_poly,
        alt_norm,
        gate,
        zs,
        cz,
        cut,
        stance,
        mv,
        quad,
        do_post_tick: at("tick").and_then(|c| c.first().map(|x| b1(x))),
        anims,
    })
}

/// (lane pplayer12) `[sim] Hp <m_health> <m_ffc 0..5> <m_isAlive> <m_lastkiller_id> <m_fc0> max <m_1014 0..5>`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hp {
    pub health: f32,
    pub ffc: [f32; 6],
    pub alive: bool,
    pub killer: u32,
    pub kind: i32,
    pub max: [f32; 6],
}

/// The `[sim]` lines of a run.log, frame by frame (lines before the first `F` other than `K` are
/// ignored; a frame cut short by the run's end is kept as far as it got).
pub fn parse(log: &str) -> Record {
    let mut r = Record::default();
    // an open `Vb` bracket's draws; the phase lines seen this frame
    let mut vb: Option<Vec<i32>> = None;
    let mut seen = 0;
    for line in log.lines() {
        if let Some(rest) = line.strip_prefix("[rand] ") {
            r.rand_lines = true;
            // a draw: `<ra> <value>` (PLAT_RAND_TRACE=1) or `<ra0> <ra1> <ra2> w<who> <value>` (=2, its `state` lines
            // between: lane n27 -- read as the second word they gave every Vb draw none, and the player refused)
            if rest.starts_with("seed ") || rest.starts_with("state ") {
                continue;
            }
            let (ra, v) = (rest.split(' ').next().unwrap_or(""), rest.rsplit(' ').next().unwrap_or(""));
            if let Some(d) = vb.as_mut()
                && let Ok(v) = v.parse()
            {
                d.push(v);
            } else if let (Some(at), Some(f)) = (r.handle_landing, r.frames.last_mut())
                && let (Ok(ra), Ok(v)) = (u32::from_str_radix(ra, 16), v.parse::<i32>())
                && ra.wrapping_sub(at) < 0x400
            {
                // (HandleLanding is 0x313 bytes in the port's -O0 build; the next function is LandingsOpen, no draw)
                f.landing_rand.push(v);
            }
            continue;
        }
        let Some(rest) = line.strip_prefix("[sim] ") else { continue };
        let t: Vec<&str> = rest.split_whitespace().collect();
        let Some((&kind, t)) = t.split_first() else { continue };
        match kind {
            "K" => {
                let h = t.first().copied().unwrap_or("");
                r.layout = (0..h.len() / 2)
                    .map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).ok())
                    .collect();
            }
            "P" => {
                let g = |i: usize| t.get(i).copied().unwrap_or("");
                let b = |i: usize| g(i) == "1";
                let st = (|| {
                    Some(crate::pad::StickType {
                        min_stick_velocity: hexf(g(1))?,
                        absolute_dead_zone: hexf(g(2))?,
                        velocity_dead_zone: hexf(g(3))?,
                        value_for_constant: hexf(g(4))?,
                        value_for_n: hexf(g(5))?,
                        velocity_separate: b(6),
                        min_zero_velocity_time: hexf(g(8))?,
                        normalize: b(9),
                        dilate: b(10),
                        slew_on: b(11),
                        slew_k: hexf(g(12))?,
                        curve: [b(13), b(14)],
                    })
                })();
                if let (Ok(i @ 0..=1), Some(st)) = (g(0).parse::<usize>(), st) {
                    r.stick_types[i] = Some(st);
                }
            }
            "Ac" | "AC" | "Aa" | "Ab" => {
                if let (Some(f), Some(l)) = (r.frames.last_mut(), shoot_line(kind.as_bytes()[1] as char, t)) {
                    f.shoot.push(l);
                }
            }
            "Ws" => {
                if let Some(f) = r.frames.last_mut() {
                    f.sel = sel_line(t);
                }
            }
            "Wta" | "Wtb" | "Wtc" | "Wtd" | "Wte" => {
                let i = (kind.as_bytes()[2] - b'a') as usize;
                if let Some(f) = r.frames.last_mut() {
                    f.throw[i] = throw_line(t);
                }
            }
            "Wf" => {
                if let (Some(f), Some(mut l)) = (r.frames.last_mut(), fire_line(t)) {
                    l.phase = seen;
                    f.fires.push(l);
                }
            }
            "Ap" | "Au" | "Aw" | "Aq" => {
                if let (Some(f), Some(mut l)) = (r.frames.last_mut(), aim_line(kind.as_bytes()[1] as char, t)) {
                    l.phase = seen;
                    f.aim.push(l);
                }
            }
            "O" => {
                if let (Some(f), Some(h), Some(b)) = (r.frames.last_mut(), t.first().and_then(|x| hexf(x)), t.get(1)) {
                    f.options = Some((h, *b == "1"));
                }
            }
            "Y" if t.first() == Some(&"HandleLanding") => {
                r.handle_landing = t.get(1).and_then(|x| u32::from_str_radix(x, 16).ok());
            }
            "Hp" => {
                let h = |i: usize| t.get(i).and_then(|x| hexf(x)).unwrap_or(f32::NAN);
                if let Some(f) = r.frames.last_mut() {
                    f.hp = Some(Hp {
                        health: h(0),
                        ffc: std::array::from_fn(|i| h(1 + i)),
                        alive: t.get(7) == Some(&"1"),
                        killer: t.get(8).and_then(|x| x.parse().ok()).unwrap_or(0),
                        kind: t.get(9).and_then(|x| x.parse().ok()).unwrap_or(0),
                        max: std::array::from_fn(|i| h(11 + i)),
                    });
                }
            }
            "L" => {
                // at the start of the frame named (before its F line's tick: the F line precedes it)
                if let (Some(f), Some(h)) = (r.frames.last_mut(), t.get(1).and_then(|x| x.parse::<f32>().ok())) {
                    f.lift = Some(h);
                }
            }
            "F" => {
                let mut f = Frame::default();
                f.n = t.first().and_then(|x| x.parse().ok()).unwrap_or(r.frames.len());
                f.field = t.get(1).and_then(|x| x.parse().ok()).unwrap_or(0);
                f.dt = t.get(2).and_then(|x| hexf(x)).unwrap_or(f32::NAN);
                f.frame_number = t.get(3).and_then(|x| x.parse().ok()).unwrap_or(0);
                if t.get(4) == Some(&"m") {
                    f.m18 = t.get(5).and_then(|x| x.parse().ok()).unwrap_or(-1);
                    f.mfc = t.get(6).and_then(|x| x.parse().ok()).unwrap_or(-1);
                }
                r.frames.push(f);
                seen = 0;
            }
            "Vb" => {
                r.variant_lines = true;
                vb = Some(vec![]);
            }
            "V" => {
                let g = |i: usize| t.get(i).and_then(|x| x.parse().ok());
                if let (Some(f), Some(rand), Some(kind), Some(result)) = (r.frames.last_mut(), vb.take(), g(0), g(1)) {
                    f.variants.push(Variant {
                        phase: seen,
                        rand,
                        kind,
                        result,
                    });
                }
            }
            "a" | "b" | "c" | "d" | "e" => {
                seen += 1;
                let i = (kind.as_bytes()[0] - b'a') as usize;
                if let Some(f) = r.frames.last_mut() {
                    f.phases[i] = phase(t);
                }
            }
            "Wa" | "Wb" | "Wc" | "Wd" | "We" => {
                let i = (kind.as_bytes()[1] - b'a') as usize;
                if let Some(f) = r.frames.last_mut() {
                    f.kit[i] = kit_line(t);
                }
            }
            "ka" | "kb" | "kc" | "kd" | "ke" => {
                let i = (kind.as_bytes()[1] - b'a') as usize;
                if let Some(f) = r.frames.last_mut() {
                    f.machine[i] = crate::machine::Body::parse(t);
                }
            }
            "PN" => {
                let mut t = t;
                if t.first() == Some(&"type") && t.len() >= 4 {
                    r.char_type = Some((t[1].to_string(), t[3].to_string()));
                    t = &t[4..];
                }
                r.parts = t
                    .iter()
                    .filter_map(|x| {
                        let mut it = x.splitn(3, ':');
                        Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?.to_string()))
                    })
                    .collect();
            }
            k if k.len() == 2 && k.starts_with('P') => {
                if let (Some(f), Some(l)) = (r.frames.last_mut(), pose_line(t)) {
                    f.pose.push((k.as_bytes()[1] as char, l));
                }
            }
            "T" => {
                for x in t {
                    if let Some((k, v)) = x.split_once('=')
                        && let Ok(v) = v.parse()
                    {
                        r.types.insert(k.to_string(), v);
                    }
                }
                if let Some(i) = t.iter().position(|x| *x == "slack") {
                    let g = |k: usize| t.get(i + k).and_then(|x| hexf(x));
                    r.slack = g(1).zip(g(2));
                    r.ease = (|| Some([g(4)?, g(5)?, g(6)?, g(7)?]))();
                }
            }
            "H" => {
                if let Some(f) = r.frames.last_mut() {
                    let h = t.get(1).and_then(|x| u32::from_str_radix(x, 16).ok());
                    let n = t.get(2).and_then(|x| x.parse().ok());
                    f.hash = h.zip(n);
                }
            }
            "I" => {
                if let Some(f) = r.frames.last_mut() {
                    let state = t
                        .first()
                        .map(|s| s.bytes().map(|c| (c as char).to_digit(16).unwrap_or(0) as u8).collect());
                    let sticks = (|| Some([hexf(t.get(1)?)?, hexf(t.get(2)?)?, hexf(t.get(3)?)?, hexf(t.get(4)?)?]))();
                    let raw = (|| {
                        let i = t.iter().position(|x| *x == "raw")?;
                        let b = |k: usize| t.get(i + 1 + k)?.parse::<u8>().ok();
                        Some([b(0)?, b(1)?, b(2)?, b(3)?])
                    })();
                    let menustate = t.iter().position(|x| *x == "ms").and_then(|i| t.get(i + 1)?.parse().ok());
                    if let (Some(state), Some(sticks), Some(raw)) = (state, sticks, raw) {
                        f.pad = Some(PadRead {
                            state,
                            sticks,
                            raw,
                            menustate,
                        });
                    }
                }
            }
            _ => {}
        }
    }
    // lane S18: a record whose PN line names the pistol traces the slots (`<id>@<slot>`); before
    // it a part's slot is not known (the rifle sat in the weapon's slot unmarked)
    let traced = r.parts.iter().any(|p| p.2 == "pistol");
    for f in &mut r.frames {
        for (_, l) in &mut f.pose {
            l.slots_traced = traced;
        }
    }
    r
}

/// Lane S30: another SEAL's lines as a [`Record`] of its own (socom-port `PLAT_POSE_TRACE=2`: `[ai] <id> <phase>`,
/// `[ai] <id> k<phase>`, `[ai] <id> PN`, `[ai] <id> P<tag>`), with the run's frame, layout and anim-type lines -- so
/// the player's readers (the pose, the machine's stack) take it unchanged.
pub fn seal_pose_record(log: &str, id: u32) -> Record {
    let pre = format!("[ai] {id} ");
    let mut s = String::with_capacity(log.len() / 8);
    for line in log.lines() {
        if line.starts_with("[sim] F ") || line.starts_with("[sim] T ") || line.starts_with("[sim] K ") {
            s.push_str(line);
            s.push('\n');
        } else if let Some(rest) = line.strip_prefix(&pre) {
            let b = rest.as_bytes();
            let phase = |c: Option<&u8>| matches!(c, Some(b'a'..=b'e'));
            let keep = (phase(b.first()) && b.get(1) == Some(&b' '))
                || (b.first() == Some(&b'k') && phase(b.get(1)) && b.get(2) == Some(&b' '))
                || rest.starts_with("PN ")
                || (b.first() == Some(&b'P') && matches!(b.get(1), Some(b'q' | b'r' | b'b' | b'd')) && b.get(2) == Some(&b' '));
            if keep {
                s.push_str("[sim] ");
                s.push_str(rest);
                s.push('\n');
            }
        }
    }
    NAN_OK.with(|c| c.set(true));
    let r = parse(&s);
    NAN_OK.with(|c| c.set(false));
    r
}

/// Lane S33: every SEAL's kit as CZKit::PostSetupItems leaves it (socom-port's `[sim] Wk <id> <gear> <kit>`:
/// its two callers, CreateSeal and CZSealBody::OnMissionStart, each print one; the last is kept): the
/// SEAL's id -> (the Satchel aux node's m_active after the call, -1 none; the kit).
pub fn kit_starts(log: &str) -> std::collections::BTreeMap<u32, (i32, KitLine)> {
    let mut m = std::collections::BTreeMap::new();
    for line in log.lines() {
        if let Some(r) = line.strip_prefix("[sim] Wk ") {
            let t: Vec<&str> = r.split(' ').collect();
            if let (Some(Ok(id)), Some(Ok(gear)), Some(k)) =
                (t.first().map(|x| x.parse::<u32>()), t.get(1).map(|x| x.parse::<i32>()), t.get(2..).and_then(kit_line))
            {
                m.insert(id, (gear, k));
            }
        }
    }
    m
}

/// [`parse`] with the `[di]` lines kept on their frames.
pub fn parse_with_di(log: &str) -> Record {
    let mut r = parse(log);
    let mut fi: Option<usize> = None;
    let mut seen = 0;
    for line in log.lines() {
        if let Some(rest) = line.strip_prefix("[sim] ") {
            match rest.split(' ').next() {
                Some("F") => {
                    fi = Some(fi.map_or(0, |i| i + 1));
                    seen = 0;
                }
                Some("a" | "b" | "c" | "d" | "e") => seen += 1,
                _ => {}
            }
        } else if line.starts_with("[di] ")
            && let Some(f) = fi.and_then(|i| r.frames.get_mut(i))
        {
            f.di.push((seen, line.to_string()));
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_floats() {
        assert_eq!(hexf("0x0p+0"), Some(0.0));
        assert_eq!(hexf("-0x0p+0").map(|v| v.to_bits()), Some(0x8000_0000));
        assert_eq!(hexf("0x1p+0"), Some(1.0));
        assert_eq!(hexf("0x1.111112p-6"), Some(f32::from_bits(0x3c88_8889)));
        assert_eq!(hexf("-0x1.241e7ap+7"), Some(-146.05952));
    }
}
