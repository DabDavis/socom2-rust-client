//! `--play`: the player SEAL driven by a live pad (`sim::play`, lane pplayer) -- the keyboard or the
//! gamepad into CPad's bytes and KEY_STATEs, the player's frame at the game's 60 Hz from its own
//! state, the SEAL's node and parts posed in the world, a follow camera behind it.
//!
//! The run is seeded from a port record's first ticked frame (`--seed DIR`, default
//! `~/.cache/socom-sim/s8-walk-1`: M51's insertion as the port's mission leaves it): its part names,
//! its anim type ids, the layout, the player's state there. From then on nothing is read from it.
//!
//! The keys (the layout the record names: SOCOM II's default): W/S forward and back (the left
//! stick's y), A/D turn (its x), Q/E strafe (the right stick's x), C crouch (the stance button
//! pressed lightly), Z prone (pressed hard), Space fire, R reload; a gamepad's sticks and buttons as
//! the PS2's.

use client::camera::Fly;
use sim::play::{Input, Player, Setup};

/// CPad's button indices (zin_pad.cpp's order: the KEY_STATE array the controller reads).
mod btn {
    pub const START: usize = 0;
    pub const SELECT: usize = 1;
    pub const TRIANGLE: usize = 6;
    pub const CIRCLE: usize = 7;
    pub const SQUARE: usize = 8;
    pub const CROSS: usize = 9;
    pub const R1: usize = 10;
    pub const R2: usize = 11;
    pub const L1: usize = 12;
    pub const L2: usize = 13;
}

/// (lane pplayer10) The options as the image holds them (`sim::play::IMAGE_OPTIONS`' pitch factor;
/// `_AutoAim` on, the game's default -- every record's Ac line's `aa 1`; help and rumble the image's
/// defaults, read by nothing here).
const IMAGE_OPTS: sim::pause::Options = sim::pause::Options { pitch_factor: sim::play::IMAGE_OPTIONS.0, auto_aim: true, help: true, rumble: true };

/// (lane pplayer19) `--pad-rec`'s frame being played (the debug prints' key).
/// (lane n23) `--vlan`: the player's SealState object after each tick, to the live harness's thread (its play feed).
pub static VLAN_FEED: std::sync::OnceLock<std::sync::Mutex<std::sync::mpsc::Sender<(usize, Vec<u8>)>>> = std::sync::OnceLock::new();

/// (lane n29) `--vlan`: the play's mp_winner as each frame starts, by tick index (the harness's `GameSrc`).
/// (lane n33) The live harness's Hits (`vlan_join::HitSrc`): each frame's reported Hits (8 bytes each) by its last
/// tick's index, sent after the frame's rounds land (every frame, none or some); `usize::MAX` the end.
pub static VLAN_HITS: std::sync::OnceLock<std::sync::Mutex<std::sync::mpsc::Sender<(usize, Vec<Vec<u8>>)>>> = std::sync::OnceLock::new();
pub static VLAN_GAME: std::sync::OnceLock<std::sync::Mutex<std::sync::mpsc::Sender<(usize, crate::vlan_join::GameState)>>> = std::sync::OnceLock::new();

/// (lane n35) `--vlan`: after each frame, the play's pause between rounds numbered by its last tick (`vlan_join::PauseSrc`:
/// Some only after the frame its round ended)
pub static VLAN_PAUSE: std::sync::OnceLock<std::sync::Mutex<std::sync::mpsc::Sender<(usize, Option<crate::vlan_join::Pause>)>>> = std::sync::OnceLock::new();

pub static PADREC_FRAME: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX);

/// (lane n36) The local SEAL's CSealStats counters UpdateLocalSeal sends and its `m_netlife`, online: HandleKiller's
/// Death on this console's player (deaths), its Kill when the player is the killer (kills, the score up 2; a team-mate's
/// kill the score down 2), OnDeath's NETLIFE_DOWN (and its `m_1060_bit12`: `pending`) and PostMortemPreTick's
/// NETLIFE_DEAD at the first PreTick that finds the body dead (m_state stateDead). ReCreate puts it back (`Default`: net life 1, the counters 0).
#[derive(Clone, Copy, Debug)]
pub struct NetLife {
    pub deaths: u16,
    pub kills: u16,
    pub score: i16,
    pub life: u8,
    pub pending: bool,
    /// (lane n36) The game's stats (`m_stats2`: deaths, kills, score): ReCreate keeps them, CMPExitState::Init adds the
    /// round's in.
    pub game: (u16, u16, i16),
}

impl Default for NetLife {
    fn default() -> Self {
        NetLife { deaths: 0, kills: 0, score: 0, life: 1, pending: false, game: (0, 0, 0) }
    }
}

impl NetLife {
    fn put(&self, l: &mut lan::local::Local) {
        (l.deaths, l.kills, l.score, l.net_life) = (self.deaths, self.kills, self.score, self.life);
        (l.game_deaths, l.game_kills, l.game_score) = self.game;
    }
}

/// (lane n49) The aim's assist's inputs ([`Play::assist_in`]).
pub struct AssistIn {
    pub targets: Vec<sim::shoot::AssistTarget>,
    pub team: u32,
    /// the camera's mtxWorldToScreen (`pkt::camera::Camera::w2screen`) and fog near and far
    pub screen: Result<([f32; 16], f32, f32), &'static str>,
}

pub struct Play {
    /// (lane aibody5) zVid.frameNumber at the seed record's start frame: the run's frame parity (EventTick's alternate
    /// return reads `(frameNumber ^ id) & 1`) -- a run parameter as the seed's rand is
    pub frame0: u32,
    /// lane sense4: the player's m_targetSum as the target lists computed it this frame (`tlist.rs`; None: not asked)
    pub target_sum_live: Option<Result<u32, String>>,
    pub target_sum_said: bool,
    /// (lane n26) the characters the camera's CheckDIShoot ray meets besides the world (a LAN round's remote SEAL's body
    /// as its tick left it this frame: `lanremote`)
    pub cast_chars: Vec<gamez::node::Node>,
    /// (lane n33) the remote SEAL among the rounds' targets (`combat::Combat::cast`): its id (the SealState object's),
    /// the local SEAL's id (the shooter's), its place (`m_posW`, GetDamage's), whether it lives -- None: no remote SEAL
    pub cast_remote: Option<(u16, u16, [f32; 3], bool)>,
    /// (lane n33) the player's health as the network's Hits left it (`Combat::player_net`: `m_ffc`, `m_1014`, the last
    /// killer, the death's weapon) for UpdateLocalSeal's fields; None: full, no killer
    pub net_health: Option<([f32; 6], [f32; 6], u32, i32)>,
    /// (lane n36) The player's stats and network life UpdateLocalSeal sends (`lan::local::LIFE`).
    pub net_life: NetLife,
    /// (lane n36) The SealState object the last tick left (`feed_line`'s): CMPExitState::Init's UpdateLocalSeal starts there.
    pub last_obj: Option<Vec<u8>>,
    /// (lane n34) the kit's shots as the last tick left them: the count UpdateLocalSeal sends (it runs at the `b` line,
    /// inside CSealCtrl::Tick, before the kit's fire -- the record's `Wf` comes between `c` and `d`)
    pub shots_at_b: u32,
    /// (lane n34) `m_228`: SaveFireMessage's keep of the last shot's direction y (the combat's fire, after the tick),
    /// sent by the next UpdateLocalSeal as the vertical aim in place of the aim goal's, then cleared
    pub fire_y: f32,
    pub setup: Setup,
    pub player: Player,
    /// The SEAL's world child.
    pub child: usize,
    /// (lane ai9) An AI follower's body: its controller's throttles and asked stance for the next tick
    /// (`sim::play::Input::ai`), no pad, no fire feed, no camera.
    pub ai_drive: Option<([f32; 4], Option<i32>, [f32; 3], [f32; 3])>,
    /// (lane aiframe1) `ai_drive` is the out its controller's PreTick made, the walk's StopThrottles after it (`Input::ai_stopped`)
    pub ai_stopped: bool,
    /// (lane ai8) ComputeNextPosition's AI-map repel for this frame (`follow::repel_in`), and the cell it pushed from
    /// (the caller's func_00558030 on the controller)
    pub ai_repel: Option<sim::play::AiRepel>,
    pub repelled: Option<sim::aimap::Loc>,
    /// (lane aibody) an AI body's LOD flags this frame (UpdateLODFlags': interpolate, lean, recoil) in place of the
    /// player's own first-tick rule
    pub ai_lod: Option<(bool, bool, bool)>,
    prev: [bool; 16],
    acc: f32,
    pub ticks: u64,
    /// (lane aibody14) the last two ticks' func_00550A80 readings (`sim::play::Frame::foot`), by tick number: the AIs'
    /// EventTick in a tick reads the player's event the tick BEFORE left
    pub foot: [Option<(u64, ([f32; 2], [f32; 3], Option<f32>))>; 2],
    pub refused: Option<&'static str>,
    /// (lane pplayer17) a port record's frame dT (`--pad-rec`): each step one tick of this length, not the window's 60 Hz
    /// ticks (the port's frames are not 1/60: its virtual clock's dT)
    pub tick_dt: Option<f32>,
    /// (lane ai13) a tick parked at CollidePlayers ([`Play::step_with`], [`Play::resume`]): its input, pad states,
    /// state at the split and whether it was the frame's last
    pub parked: Option<(Input, Vec<u8>, Box<sim::play::Mid>, bool)>,
    /// (lane pplayer18) park each tick after the player's PreTick ([`Play::step_with`], [`Play::resume_pre`]): the
    /// scheduler's passes between entity_pre_tick (1.0) and entity_tick (4.6) -- the mission's CZAnims at 3.0, the
    /// walk -- run by the caller there (st_core.cpp's AddTask list)
    pub split_pre: bool,
    /// (lane pplayer18) a tick parked after PreTick: its input, pad states, the PreTick's state (Err: the frame ended
    /// there, whole) and whether it was the frame's last
    pub parked_pre: Option<(Input, Vec<u8>, Result<Box<sim::play::PreMid>, sim::play::Frame>, bool)>,
    /// (lane ai14) the down probes asked this frame with the bodies near (`Frame::down_chars`), for the frame's end
    pub down_chars: Vec<(sim::collide::Set, Vec<([u32; 3], Vec<u8>)>)>,
    /// The follow camera's yaw behind the SEAL (eased).
    cam_yaw: Option<f32>,
    /// The game's VU0 programs (CQuat::Apply, the polygon tests).
    pub vu0: sim::body::Vu0,
    /// Lane pworld's game camera (`sim::camera`: CAppCamera's tether on the followed SEAL) and the
    /// VU0 its probes run on; `None` the stand-in follow camera.
    pub cam: Option<(sim::camera::Camera, sim::body::Vu0, sim::body::Vu0)>,
    /// (lane pplayer4) The game camera's matrix after the last tick (CAppCamera::Tick per 60 Hz
    /// tick, after the player's, as the game orders them).
    pub last_cam: Option<[f32; 16]>,
    /// (lane n36) ReCreate's AttachTo ran before the camera_effects node was put back on the new body: Follow's
    /// `FindChild("camera_effects")` found none, so the camera applies no effects matrix (MP2's sway) for this life.
    pub cam_fx_lost: bool,
    /// (lane pplayer4) The reticle cast each tick (CheckDIShoot from the camera); `Some` once it
    /// refused (the cast stops, the play goes on with the aim not fed, as before the cast).
    pub cast_refused: Option<&'static str>,
    /// The casts made (SetAimPointW calls by CheckDIShoot) and the last reticle point.
    pub casts: u64,
    pub reticle: Option<[f32; 3]>,
    /// (lane pplayer19) `--pad-rec`: the record's CheckDIShoot camera this frame (its Ac line: eye, matrix, mid plane,
    /// `_AutoAim`, reticule) and, with `rec_feed` (PADREC_AIM=1), the cast run from it in place of this side's camera
    pub rec_cam: Option<([f32; 3], [f32; 16], f32, bool, i32)>,
    pub rec_feed: bool,
    /// (lane n49) What func_005AB1C0 reads besides the camera this tick hands CheckDIShoot (the caller's, before
    /// `finish`): the player's target list in its order, the player's team, the world camera's world-to-screen matrix as
    /// the LAST RenderWorld's Update left it and its fog; None: the assist answers none (a world with no free walk)
    pub assist_in: Option<AssistIn>,
    /// (lane pplayer19) `--pad-rec`: the record's PickVariant draws for the player's PreTick and Tick this frame (its
    /// `Vb`/`V` brackets), checked pick by pick -- the viewer's stream is not the record's there (the overlay's 4,096
    /// a frame and the particles' draws are not run in a live bench); PADREC_DRAWS=0: the live stream's
    pub rec_draws: Option<[sim::machine::Draws; 2]>,
    /// (lane pplayer19) this tick's cast as run: the eye, matrix and mid plane handed CheckDIShoot and its SetAimPointW points
    pub cast_seen: Option<([f32; 3], [f32; 16], f32, Vec<Option<[f32; 3]>>)>,
    /// (lane pplayer10) The pause menu (`sim::pause`: CZPauseTest -- START opens it, the world stops)
    /// and the options its lines toggle (from the image's: the DEPLOY path stores none).
    pub pause: sim::pause::Pause,
    /// (lane pplayer12) the pause menu's drawn state (`client::hudpause`: the bar, the pulse)
    pub pause_draw: client::hudpause::PauseDraw,
    /// (lane hud4) Each tick's reticle reads since the HUD last took them (`Frame::ret_in`, `recoils`, dT).
    pub hud_ticks: Vec<(Option<sim::play::RetIn>, Vec<i32>, f32)>,
    /// (lane n37) the last tick's GetStance(true) as the kit's Tick read it (`RetIn::stance`): CZKit::Fire's TargetMods
    /// index for the camera's shake
    pub kit_stance: i32,
    /// (lane hud6) each of those ticks' Recoil clamp scales (`client::hudret::knock_lim`: the world camera as the
    /// tick found it, the aim point, the fire position; `None` without a camera or off NTSC)
    pub hud_lims: Vec<Option<(f32, f32)>>,
    /// (lane pworld8) The mission's films (`client::mzfree::Film`, the walk's): `CCamera::m_dynamics_controlled` (the
    /// app camera ticks only while set), `CSealCtrl::SetEnabled`'s switch (the controller's PreTick/Tick/PostTick
    /// return at once while off: `Input::ticks` / `Input::switch`), this tick's cross KEY_RISING (HudTick's skip).
    pub cam_controlled: bool,
    /// (lane pworld10) The message pop-ups (`client::popup`, hud.rdr's): the mission's walk opens one
    /// (HUD_TRIGGER_POPUP, the viewer lends it to the walk), the menu state 3 stops the world (CHUD::PauseGame, as the
    /// pause menu's), CHUD::Tick's hudTickScorePopup closes it on the cross released past ForceOpenTime.
    pub popups: Option<client::popup::Popups>,
    pub ctrl_switch: bool,
    pub cross_rising: bool,
    pub opts: sim::pause::Options,
    /// (lane pworld9) The frame's last tick's camera deferred until after the frame's walk (`finish`): set while the
    /// mission's walk runs with no record; the pad state of that tick.
    pub defer_camera: bool,
    /// (lane ai30) the death camera's look this frame (main.rs's combat step: UpdateDeathCamState, its Follow and the
    /// look's turns), for the camera's GetDeadCamPoints: taken by the camera's tick.
    pub dead_view: Option<DeadView>,
    /// (lane ai31) CHUD::Flash's calls since the HUD's last frame (the death camera's, the end fade's: a, out, faded,
    /// in), CMission's end fade, and whether it ended the mission (EndMission: the exit screen)
    pub hud_flashes: Vec<[f32; 4]>,
    pub end_fade: sim::endfade::EndFade,
    pub end_mission: bool,
    /// (lane loop) CMission's m_state (1 running, 4 aborted), the `mission_abort` valve the pause menu's yes set
    /// (main.rs writes it into the mission's valves), `nofade` (the valve's value 1, main.rs's), CCoreState's fade
    /// (`m_c8`: 1 s while running) and its EndMission (the mission no longer running and the fade out: main.rs ends it)
    pub mission_state: u8,
    pub abort_valve: Option<u16>,
    pub nofade: bool,
    pub core_fade: f32,
    pub core_end: bool,
    /// (lane loop) EndMission with `mission_abort` at 2: CExitState::Init's theGame.Pop(1) -- no exit screen.
    pub exit_popped: bool,
    /// (lane ai31) CExitState::Init's numbers at EndMission (`sim::sealstats::exit_stats` over the live counters):
    /// the UI variables, the career, whether the mission succeeded -- the exit screen's (the window's switch)
    pub exit: Option<(sim::sealstats::ExitOut, sim::sealstats::Career, bool)>,
    pending: Option<Vec<u8>>,
}

/// The seed record read only as far as its seed needs (the front end's frames and the mission's
/// first few hundred: a record runs to GBs).
/// `--play`'s default seed record (lane pplayer2): s20-weapon-4 (its mission start traces the kit,
/// so the swap and the reload run), else s8-walk-1 (no kit line: the kit held).
pub fn default_seed() -> std::path::PathBuf {
    let home = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let k = home.join(".cache/socom-sim/s20-weapon-4");
    if gamez::runlog::exists(k.join("run.log")) { k } else { home.join(".cache/socom-sim/s8-walk-1") }
}

pub fn read_seed(dir: &std::path::Path) -> Result<sim::record::Record, String> {
    use std::io::{BufRead, BufReader};
    let f = gamez::runlog::open(dir.join("run.log")).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut text = String::new();
    let mut r = BufReader::new(f);
    let mut buf = vec![];
    loop {
        buf.clear();
        if r.read_until(b'\n', &mut buf).map_err(|e| e.to_string())? == 0 {
            break;
        }
        let l = String::from_utf8_lossy(&buf);
        if l.starts_with("[sim] F ") && l.split_ascii_whitespace().nth(2).and_then(|n| n.parse::<usize>().ok()).is_some_and(|n| n > 400) {
            break;
        }
        text.push_str(&l);
    }
    Ok(sim::record::parse_with_di(&text))
}

/// What the frame's input holds: the buttons down by CPad index, the sticks' bytes
/// ([turn x, forward y, strafe x, pitch y]: 0 left/up, 255 right/down), the stance button's pressure.
#[derive(Clone, Copy, Debug)]
pub struct Pad {
    pub down: [bool; 16],
    pub raw: [u8; 4],
    pub pressure: f32,
}

impl Pad {
    pub fn from_keys(held: &dyn Fn(winit::keyboard::KeyCode) -> bool, gp: &crate::pad::Gamepad) -> Pad {
        use winit::keyboard::KeyCode as K;
        let mut d = [false; 16];
        let axis = |neg: bool, pos: bool| -> u8 {
            match (neg, pos) {
                (true, false) => 0,
                (false, true) => 255,
                _ => 128,
            }
        };
        // (lane pplayer18) F / V the right stick's y (the pitch: controller.rdr's look axis, raw[3] -- the keyboard had none,
        // so a window run's rounds went into the ground): F the stick up (0), V down (255)
        let mut raw = [axis(held(K::KeyA), held(K::KeyD)), axis(held(K::KeyW), held(K::KeyS)), axis(held(K::KeyQ), held(K::KeyE)), axis(held(K::KeyF), held(K::KeyV))];
        let (light, hard) = (held(K::KeyC), held(K::KeyZ));
        d[btn::TRIANGLE] = light || hard;
        d[btn::R1] = held(K::Space);
        d[btn::CIRCLE] = held(K::KeyR);
        d[btn::START] = held(K::F1);
        // (lane loop) the d-pad and the cross as the front end's keys (the arrows, Enter): the pause menu's lines,
        // its yes/no panel, the zoom (UP/DOWN), the pop-ups
        d[4] = held(K::ArrowUp);
        d[5] = held(K::ArrowDown);
        d[3] = held(K::ArrowLeft);
        d[2] = held(K::ArrowRight);
        d[btn::CROSS] = held(K::Enter) || held(K::NumpadEnter);
        // lane pplayer2: the hot swaps (L1 the rifle, L2 the pistol)
        d[btn::L1] = held(K::Digit1);
        d[btn::L2] = held(K::Digit2);
        let g = gp.down();
        let sticks = gp.sticks();
        for (i, v) in sticks.iter().enumerate() {
            if *v != 128 && raw[i] == 128 {
                raw[i] = *v;
            }
        }
        for i in 0..16 {
            d[i] |= g[i];
        }
        let pressure = if hard || gp.pressed_hard() { 1.0 } else { 0.2 };
        let _ = (btn::SELECT, btn::SQUARE, btn::CROSS, btn::R2, btn::L1, btn::L2);
        Pad { down: d, raw, pressure }
    }
}

impl Play {
    pub fn new(
        setup: Setup,
        rec: &sim::record::Record,
        child: usize,
        vu0: sim::body::Vu0,
        cam: Option<(sim::camera::Camera, sim::body::Vu0, sim::body::Vu0)>,
        place: Option<([f32; 3], [f32; 4], Option<f32>)>,
        gear: [Option<([f32; 3], [f32; 4])>; 3],
    ) -> Result<Play, String> {
        let first = rec
            .frames
            .iter()
            .position(|f| f.phases[0].as_ref().is_some_and(|a| a.stance.is_some() && a.do_post_tick == Some(true)) && f.machine[0].is_some())
            .ok_or("the seed record has no ticked frame")?;
        let cx = setup.ctx();
        let st = setup.statics(&cx);
        let player = match place {
            // lane pplayer2: the mission's start at LoadVehicles' place (moved from the record's: a stand-in)
            Some((pos, quat, first_y)) => {
                let s = Player::start(rec, &st, gear, pos, quat, first_y).ok_or("the start frame lacks a group")?;
                if s.moved {
                    eprintln!("[play] the start moved from the template record's place: the height {} the ground's normal, flags and region the record's (a stand-in)", if first_y.is_some() { "the first tick's (sim::world::first_tick_y);" } else { "the template's rise over the cell (no first-tick height);" });
                }
                s.player
            }
            None => Player::seed(rec, first, &st, gear).ok_or("the seed frame lacks a group")?,
        };
        drop(st);
        drop(cx);
        Ok(Play { frame0: rec.frames[first].frame_number, target_sum_live: None, target_sum_said: false, cast_chars: vec![], cast_remote: None, net_health: None, net_life: NetLife::default(), last_obj: None, shots_at_b: 0, fire_y: 0.0, setup, player, child, ai_drive: None, ai_stopped: false, ai_repel: None, repelled: None, ai_lod: None, prev: [false; 16], acc: 0.0, ticks: 0, foot: [None, None], refused: None, tick_dt: None, cam_yaw: None, vu0, cam, last_cam: None, cam_fx_lost: false, cast_refused: None, casts: 0, reticle: None, pause: sim::pause::Pause::new(None), pause_draw: Default::default(), opts: IMAGE_OPTS, cam_controlled: true, popups: None, ctrl_switch: true, cross_rising: false, hud_ticks: vec![], hud_lims: vec![], defer_camera: false, dead_view: None, hud_flashes: vec![], end_fade: Default::default(), end_mission: false, exit: None, pending: None, parked: None, split_pre: false, parked_pre: None, down_chars: vec![], mission_state: 1, abort_valve: None, nofade: false, core_fade: 1.0, core_end: false, exit_popped: false, rec_cam: None, rec_feed: false, assist_in: None, cast_seen: None, rec_draws: None, kit_stance: 0 })
    }

    /// (lane pplayer7) The run from the player's creation (no record): `Player::created`; its first
    /// tick is the run's first ([`Play::step`] calls `first_tick_done` after it).
    pub fn created(setup: Setup, c: sim::play::Created, child: usize, vu0: sim::body::Vu0, cam: Option<(sim::camera::Camera, sim::body::Vu0, sim::body::Vu0)>) -> Result<Play, String> {
        let cx = setup.ctx();
        let st = setup.statics(&cx);
        let player = Player::created(&st, c)?;
        drop(st);
        drop(cx);
        // (lane aibody5) no record: zVid.frameNumber at the first tick is the front end's count in the game -- a run
        // parameter as SOCOM_SEED's rand is: SOCOM_FRAME0 (default 0)
        let frame0 = std::env::var("SOCOM_FRAME0").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
        Ok(Play { frame0, target_sum_live: None, target_sum_said: false, cast_chars: vec![], cast_remote: None, net_health: None, net_life: NetLife::default(), last_obj: None, shots_at_b: 0, fire_y: 0.0, setup, player, child, ai_drive: None, ai_stopped: false, ai_repel: None, repelled: None, ai_lod: None, prev: [false; 16], acc: 0.0, ticks: 0, foot: [None, None], refused: None, tick_dt: None, cam_yaw: None, vu0, cam, last_cam: None, cam_fx_lost: false, cast_refused: None, casts: 0, reticle: None, pause: sim::pause::Pause::new(None), pause_draw: Default::default(), opts: IMAGE_OPTS, cam_controlled: true, popups: None, ctrl_switch: true, cross_rising: false, hud_ticks: vec![], hud_lims: vec![], defer_camera: false, dead_view: None, hud_flashes: vec![], end_fade: Default::default(), end_mission: false, exit: None, pending: None, parked: None, split_pre: false, parked_pre: None, down_chars: vec![], mission_state: 1, abort_valve: None, nofade: false, core_fade: 1.0, core_end: false, exit_popped: false, rec_cam: None, rec_feed: false, assist_in: None, cast_seen: None, rec_draws: None, kit_stance: 0 })
    }

    /// (lane n35) CMPExitState::Tick's `RemoteRespawn(false)` on the player (OVL2 0x598B90, between two rounds): ReCreate
    /// with the stats kept (not modelled: fields 4-9), the place `func_002B8100`'s for the respawn's kind (`c.place` and
    /// `c.quat`, the spawn's matrix `node_m` left on the node as the teleport leaves it -- lane n30), then the controller's
    /// OnMissionStart. The run's state that belongs to the old body goes with it: the network's health, the shots, the
    /// last shot's direction, the death's view, the parked ticks. The camera, the pause menu and the tick count stay.
    pub fn respawn(&mut self, c: sim::play::Created, node_m: Option<[f32; 16]>) -> Result<(), String> {
        let cx = self.setup.ctx();
        let st = self.setup.statics(&cx);
        let mut player = Player::created(&st, c)?;
        drop(st);
        drop(cx);
        // ReCreate leaves the body as the creation's first tick finds it; the LOD flags are UpdateLODFlags' (its
        // first tick already done on this console)
        player.first_tick_done();
        player.node_m = node_m;
        // ReCreate is the destructor then the constructor on the same memory: the quadrant hold's words the constructor
        // never writes (m_f60..m_f6c) stay as the old body left them (lan::seal::Remote::respawn's lane n6 note); the
        // mission's rand stream is the run's
        let old = &self.player.body;
        (player.body.f60, player.body.f64, player.body.f68, player.body.f6c) = (old.f60, old.f64, old.f68, old.f6c);
        // (lane n36) m_420 too: the constructor never writes it (the dead body's last ground take)
        player.m420 = self.player.m420;
        // (lane n36) the controller is kept (PostCreateSeal(seal, ctrl)): its m_wep_state timer as the dead body left it --
        // refreshed to its period while the host was in sight before the death, so the first PreTick that runs the weapon
        // machine (2121 on ckl1's joiner: 2120 is the ground watch's) holds the weapon up (TickWepTimer, TRIGGER_UP)
        if let (Some(w), Some(old)) = (player.body.kit.wep.as_mut(), self.player.body.kit.wep.as_ref()) {
            w.timer = old.timer;
        }
        // its m_aimPitch too; the new body's m_fwdlook the constructor's RotateHead(0): level until a TickAimPitch runs
        player.ctrl.aim_pitch = self.player.ctrl.aim_pitch;
        player.ctrl.head = Some(0.0);
        player.rand = self.player.rand;
        player.stream = self.player.stream.take();
        // (lane n36) the owner's lent pickups (a kit drop armed for the tick) stay with the player
        player.kit_drop = self.player.kit_drop.take();
        self.player = player;
        self.net_health = None;
        // ReCreate's constructor: m_netlife NETLIFE_UP; both stats copied across it (seal_create.cpp's RemoteRespawn) -- the
        // round's reset later by CMPExitState::UnInit ([`Play::mp_uninit`]: ckl1's host sends it at 14886, after the
        // respawn's 14880)
        self.net_life = NetLife { deaths: self.net_life.deaths, kills: self.net_life.kills, score: self.net_life.score, game: self.net_life.game, ..NetLife::default() };
        self.shots_at_b = 0;
        self.fire_y = 0.0;
        self.dead_view = None;
        // (lane n36) ReCreate online, the player not a spectator (func_002C2FD0: the joiner's lobby flag, not one here):
        // appCamera->ResetDeathCam() (the fade-in, func_00552780(seal, 2, 1, 4), not modelled), AttachTo the new body
        if let Some(c) = self.cam.as_mut() {
            c.0.reset_death_cam();
            // AttachTo: the third view, the camera LookAt the third preset's tie and aim carried by the new body's matrix
            // (ckl1's joiner: the first cast after the respawn, 2120's, from that level camera -- the reticle at the eye's
            // height, 1148 163.5 -- before the tether's first tick pitches it)
            let node = self.player.node_matrix();
            if !c.0.attach_to(&node) {
                eprintln!("[play] the respawn: AttachTo without the views' presets (the camera not placed)");
            }
            // Follow's m_camera_effects: the new body's FindChild("camera_effects") -- none yet (ReCreate re-adds the old
            // body's node after AttachTo): no effects matrix on the camera from here (ckl1's joiner: the record's camera
            // after 2120 exactly level, no sway; with it 0.00048 up and 0.00045 aside, the reticle's ray a tick early
            // over the edges at 2125, 2132, 2135)
            self.cam_fx_lost = true;
        }
        self.parked = None;
        self.parked_pre = None;
        self.foot = [None, None];
        Ok(())
    }

    /// (lane n35) The SealState object UpdateLocalSeal writes for the player as [`Play::respawn`] left it (no tick yet:
    /// the place as made, the throttles 0, the matrix's heading).
    pub fn respawn_obj(&self) -> Vec<u8> {
        let p = &self.player;
        let mut l = lan::local::Local { pos: p.pos, quat: p.quat.0, node_z_held: p.node_m.map(|m| [m[8], m[9], m[10]]), ..Default::default() };
        l.desired_state = p.body.desired_state;
        l.desired_stance = p.body.desired_stance;
        l.weapon_state = p.weapon_state().unwrap_or(0) as u8;
        l.aim_goal_y = p.aim.goal[1];
        (l.health, l.health_max, l.last_killer, l.death_kind) = ([1.0; 6], [1.0; 6], 255, -1);
        self.net_life.put(&mut l);
        let k = &p.body.kit;
        let items: Vec<lan::local::KitItem> = (0..k.weapons.len())
            .map(|i| lan::local::KitItem {
                id: k.weapons[i].map_or(-1, |w| w.id as i32),
                fire_mode: k.fire_modes.get(i).copied().unwrap_or(0),
                reloads: k.reloads.get(i).copied().unwrap_or([0; 10]),
            })
            .collect();
        if let Some((item, mode)) = lan::local::kit_current(&items, k.selected) {
            l.cur_item = item;
            l.fire_mode = mode;
        }
        let mut obj = vec![0u8; 0x90];
        l.write(&mut obj);
        obj
    }

    /// The frame's real time `dt` run off in the game's 1/60 s ticks (at most 4 a frame): each tick
    /// the player's frame, then the game camera on it (`effects`: camera_jiggle's camera_effects
    /// node, the mission ZAnim's), then the camera's CheckDIShoot -- the reticle cast from the
    /// camera's eye and matrix (lane pplayer4). The cast's inputs not computed here, said: the far
    /// plane is the world's CAMERA_PARAMS (`sim::play::world_mid_plane`: the mission ZAnim's
    /// CAMERA_PARAMS clip commands not applied) and SeeFarther's factor (lane pplayer10), `_AutoAim` on (the
    /// pause menu's option, the game's default: the assist (`sim::shoot::assist`) over the player's
    /// targets -- a STAND-IN, none seen: the AI's sense not computed), offline.
    /// (lane ai13) The step with CollidePlayers between each tick's halves (`collide`: the SEAL, its tick's
    /// context and state at the split -- the scheduler's body_collide_tick, after every entity's Tick).
    #[allow(clippy::type_complexity)]
    pub fn step_with(
        &mut self,
        pad: &Pad,
        dt: f32,
        world: &gamez::world::World,
        assets: &gamez::world::Assets,
        effects: Option<[f32; 16]>,
        collide: &mut dyn FnMut(&mut Player, &sim::machine::Ctx, &mut sim::play::Mid) -> Result<bool, &'static str>,
    ) {
        if self.refused.is_some() {
            return;
        }
        let tdt = self.tick_dt.unwrap_or(1.0 / 60.0);
        self.acc = if self.tick_dt.is_some() { tdt } else { (self.acc + dt).min(4.0 / 60.0) };
        while self.acc >= tdt {
            self.acc -= tdt;
            let last = self.acc < tdt;
            // (lane loop) CCoreState::Tick: the mission not running (offline, no hold -- the death camera's m_fc bit:
            // the abort's state change only here) fades the screen m_c0 (1 s) and then EndMission; nothing else
            // ticks (no input, no tasks, no HUD)
            if self.mission_state != 1 {
                self.core_fade -= tdt;
                if self.core_fade < 0.0 && !self.core_end {
                    eprintln!("[play] tick {}: the core state's fade out: EndMission (the mission aborted, valve {:?})", self.ticks, self.abort_valve);
                    self.core_end = true;
                }
                continue;
            }
            self.core_fade = 1.0;
            let cx = self.setup.ctx();
            let st = self.setup.statics(&cx);
            let mut col = sim::collide::Collide::new(world, assets);
            col.materials = Some(&self.setup.mats);
            // (lane aibody23) the SEAL's own node, every probe's m_Node
            col.own = Some(self.child);
            let state: Vec<u8> = (0..16)
                .map(|i| match (self.prev[i], pad.down[i]) {
                    (false, true) => 1,
                    (true, true) => 2,
                    (true, false) => 3,
                    (false, false) => 0,
                })
                .collect();
            self.prev = pad.down;
            self.cross_rising = state[btn::CROSS] == 3;
            let mut state = state;
            // (lane pplayer10) CHUD::PauseGame: with the pause menu up the scheduler does not run -- no
            // entity, no camera -- while CInput's pad and CameraZoom::Tick do; then the HUD's pause tick
            if self.paused() {
                drop(col);
                self.player.pad.tick(pad.raw, tdt);
                if let Some(c) = self.cam.as_mut() {
                    c.0.zoom_tick(&mut self.player.zoom, self.player.body.alive, tdt);
                }
                Self::pause_tick(&mut self.pause, &mut self.pause_draw, &mut self.opts, &mut self.player.gate.menustate, self.cam.as_mut().map(|c| &mut c.0), &mut self.refused, self.ticks, &mut state);
                Self::popup_tick(&mut self.popups, &mut self.player.gate.menustate, self.ticks, &mut state, tdt);
                continue;
            }
            // (lane loop) the scheduler's CMission::Tick on the outcome valves: the abort's (the pause menu's yes, set
            // in its HUD tick, read by the next tick's task) -- OnMissionComplete(MISSION_ABORTED) offline: the state
            // 4, and with `nofade` at 1 EndMission at once (else CCoreState's fade). The other valves (complete,
            // failure, timeout: the scripts') are not read here
            if let Some(v) = self.pause.abort.take() {
                self.abort_valve = Some(v);
            }
            if self.mission_state == 1 && self.abort_valve.is_some_and(|v| v != 0) {
                self.mission_state = 4;
                eprintln!("[play] tick {}: CMission::Tick: mission_abort {:?} -- OnMissionComplete(MISSION_ABORTED)", self.ticks, self.abort_valve);
                if self.nofade {
                    self.core_end = true;
                }
            }
            let mut inp = Input::live(pad.raw, state.clone(), if pad.down[btn::TRIANGLE] { pad.pressure } else { 0.0 }, tdt);
            if let Some(d) = self.rec_draws.take() {
                inp.draws = Some(d);
            }
            inp.options = Some((self.opts.pitch_factor, sim::play::IMAGE_OPTIONS.1));
            // (lane pworld8) the controllers' switch (a mission film's SetEnabled(false))
            inp.ticks = self.ctrl_switch;
            inp.switch = self.ctrl_switch;
            // (lane pplayer5) the fire inputs computed by the player (m_258's bit 0, the scope, the
            // aim's validity, func_005DEE90) but m_targetSum: the player's targets seen are the
            // perception's (CSealCtrl::SensorTick: the rays, the visibility -- the AI's, not computed
            // here). STAND-IN, said on the screen: 0 -- the weapon lowers 5 s after the trigger even
            // with an enemy in view (the game keeps it up); the shot itself does not read it
            // (lane pplayer10) lane sense's `sim::tlist::target_sum` counts the list's targets flagged
            // seen (0x200): those flags are the perception's visibility, record-only (refused live), so
            // the count is not computable here yet -- the stand-in stays until they are
            // (lane sense4) computed while no enemy has come within the player's sight range (tlist.rs: no enemy's
            // 0x200 ever set -- 0); after that the STAND-IN 0 again, said once
            let ts = match &self.target_sum_live {
                Some(Ok(n)) => *n,
                Some(Err(e)) => {
                    if !self.target_sum_said {
                        self.target_sum_said = true;
                        eprintln!("[sn4] the player's m_targetSum: {e} -- STAND-IN 0 from here");
                    }
                    0
                }
                None => 0,
            };
            inp.fire = Some(sim::play::FireFeed { target_sum: Some(ts), ..Default::default() });
            if let Some(d) = self.ai_drive.take() {
                // the fire feed's m_targetSum the player's STAND-IN (0: the perception not computed), said
                inp.ai = Some(d);
                inp.ai_stopped = std::mem::take(&mut self.ai_stopped);
                inp.ai_repel = self.ai_repel.take();
                inp.options = None;
            }
            // (lane pplayer7) UpdateLODFlags' flags once the created player has ticked once
            if let Some((i, l, r)) = self.ai_lod.take() {
                self.player.set_lod(i, l, r);
            } else if self.ticks == 1 && !self.player.look.lean {
                self.player.first_tick_done();
            }
            // (lane n36) CZSealBody::PreTick's post-mortem arm (m_state stateDead) runs PostMortemPreTick: its death pending
            // (OnDeath's m_1060_bit12) ended, m_netlife NETLIFE_DEAD -- before this tick's UpdateLocalSeal
            if self.player.body.stack.state == sim::body::STATE_DEAD && self.net_life.pending {
                self.net_life.pending = false;
                self.net_life.life = 3;
                eprintln!("[n36] tick {}: PostMortemPreTick: m_netlife NETLIFE_DEAD", self.ticks);
            }
            let first = if self.split_pre {
                match self.player.tick_first_pre(&st, &mut col, &mut self.vu0, &inp) {
                    Ok(sim::play::PreHalf::Pre(pm)) => {
                        // (lane ai2) PreTick's draws kept now: the Tick half runs on a new Ctx (`resume_pre`), whose
                        // `draws` start empty -- the live stream's PickVariant draws had been dropped with this one
                        if let Some(d) = cx.draws.borrow_mut().take() {
                            match d.live {
                                Some(l) => self.player.rand = l,
                                None => {
                                    for _ in 0..d.taken {
                                        self.player.rand.rand();
                                    }
                                }
                            }
                        }
                        self.parked_pre = Some((inp, state, Ok(pm), last));
                        return;
                    }
                    Ok(sim::play::PreHalf::Done(o)) => {
                        self.parked_pre = Some((inp, state, Err(o), last));
                        return;
                    }
                    Err(e) => Err(e),
                }
            } else {
                self.player.tick_first(&st, &mut col, &mut self.vu0, &inp)
            };
            let r = match first {
                Ok(sim::play::Half::Done(o)) => Ok(o),
                Ok(sim::play::Half::Mid(mut m)) => match collide(&mut self.player, st.cx, &mut m) {
                    Ok(true) => {
                        self.parked = Some((inp, state, m, last));
                        return;
                    }
                    Ok(false) => self.player.tick_second(&st, &mut col, &mut self.vu0, &inp, *m),
                    Err(e) => Err(e),
                },
                Err(e) => Err(e),
            };
            drop(col);
            drop(st);
            drop(cx);
            if !self.tick_end(r, state, last, world, assets, effects) {
                return;
            }
        }
    }

    /// (lane ai5) The walk stopped this body's controller after its PreTick took the throttles (`Scene::walk_stopped`):
    /// the parked tick's footfalls go without them (`Input::ai_stopped`).
    pub fn stop_parked(&mut self) {
        if let Some(p) = self.parked_pre.as_mut() {
            p.0.ai_stopped = true;
        }
    }

    /// (lane pplayer18) A tick parked after the player's PreTick ([`Play::split_pre`]) finished, once the passes before
    /// entity_tick ran (the walk): the Tick on the controllers' switch as the walk left it (`ctrl_switch`: a film's
    /// SetEnabled), `collide` at CollidePlayers, the tick's end. Whether a tick was parked.
    #[allow(clippy::type_complexity)]
    pub fn resume_pre(
        &mut self,
        world: &gamez::world::World,
        assets: &gamez::world::Assets,
        effects: Option<[f32; 16]>,
        collide: &mut dyn FnMut(&mut Player, &sim::machine::Ctx, &mut sim::play::Mid) -> Result<bool, &'static str>,
    ) -> bool {
        let Some((mut inp, state, pm, last)) = self.parked_pre.take() else { return false };
        inp.switch = self.ctrl_switch;
        let cx = self.setup.ctx();
        let st = self.setup.statics(&cx);
        let mut col = sim::collide::Collide::new(world, assets);
        col.materials = Some(&self.setup.mats);
        col.own = Some(self.child);
        let r = match pm {
            Err(o) => Ok(o),
            Ok(pm) => match self.player.tick_first_rest(&st, &mut col, &mut self.vu0, &inp, *pm) {
                Ok(sim::play::Half::Done(o)) => Ok(o),
                Ok(sim::play::Half::Mid(mut m)) => match collide(&mut self.player, st.cx, &mut m) {
                    Ok(true) => {
                        self.parked = Some((inp, state, m, last));
                        return true;
                    }
                    Ok(false) => self.player.tick_second(&st, &mut col, &mut self.vu0, &inp, *m),
                    Err(e) => Err(e),
                },
                Err(e) => Err(e),
            },
        };
        drop(col);
        drop(st);
        drop(cx);
        self.tick_end(r, state, last, world, assets, effects);
        true
    }

    /// (lane ai13) A tick parked at CollidePlayers by [`Play::step_with`]'s hook (Ok(true)) finished: `collide` run on
    /// it (every SEAL's first half done), then the tick from entity_preposttick on and the tick's end.
    #[allow(clippy::type_complexity)]
    pub fn resume(
        &mut self,
        world: &gamez::world::World,
        assets: &gamez::world::Assets,
        effects: Option<[f32; 16]>,
        collide: &mut dyn FnMut(&mut Player, &sim::machine::Ctx, &mut sim::play::Mid) -> Result<(), &'static str>,
    ) {
        let Some((inp, state, mut m, last)) = self.parked.take() else { return };
        let cx = self.setup.ctx();
        let st = self.setup.statics(&cx);
        let mut col = sim::collide::Collide::new(world, assets);
        col.materials = Some(&self.setup.mats);
        col.own = Some(self.child);
        let r = match collide(&mut self.player, st.cx, &mut m) {
            Ok(()) => self.player.tick_second(&st, &mut col, &mut self.vu0, &inp, *m),
            Err(e) => Err(e),
        };
        drop(col);
        drop(st);
        drop(cx);
        self.tick_end(r, state, last, world, assets, effects);
    }

    /// The tick's end: its account (or its refusal: false, the loop stops), then the camera's part (`tail`).
    fn tick_end(&mut self, r: Result<sim::play::Frame, &'static str>, mut state: Vec<u8>, last: bool, world: &gamez::world::World, assets: &gamez::world::Assets, effects: Option<[f32; 16]>) -> bool {
        match r {
            Ok(o) => {
                // (lane pplayer19) a record's PickVariant draws (`--pad-rec`) not met as the port made them
                if let Some(d) = o.draws_diff.as_ref() {
                    eprintln!("[padrec] tick {}: the player's PickVariant against the record's: {d}", self.ticks);
                }
                // (lane pplayer18) PP18_SNAP=FROM:TO: the tick's a / b snapshots and the top's tfrac (hex), a DEBUG print
                if let Some((f0, f1)) = std::env::var("PP18_SNAP").ok().and_then(|v| {
                    let (a, b) = v.split_once(':')?;
                    Some((a.parse::<u64>().ok()?, b.parse::<u64>().ok()?))
                }) && (f0..=f1).contains(&self.ticks)
                {
                    let hx = |v: &[f32]| v.iter().map(|x| format!("{:08x}", x.to_bits())).collect::<Vec<_>>().join(" ");
                    // (lane n26) each stage's place and quat too, and d / e
                    let sn = |s: &Option<sim::play::Snap>| s.as_ref().map(|s| format!("pos {} quat {} velM {} velW {} sthr {}", hx(&s.pos), hx(&s.quat), hx(&s.vel_m), hx(&s.vel_w), hx(&s.sthr)));
                    let top = self.player.body.stack.top().map(|t| (t.anim_type, t.state, format!("{:08x}", t.tfrac.to_bits())));
                    eprintln!("[pp18] child {} tick {}: aim {} a {:?} b {:?} d {:?} e {:?} f44 {} nvw {} top {:?} dt {:08x}", self.child, self.ticks, hx(&self.player.aim.point), sn(&o.a), sn(&o.b), sn(&o.d), sn(&Some(o.e.clone())), hx(&o.f44), hx(&o.next_velw), top, self.tick_dt.unwrap_or(0.0).to_bits());
                }
                // (lane n21) PADREC_FEED=PATH: this SEAL's SealState as UpdateLocalSeal writes it after the tick (lan::local),
                // one line a tick -- the live harness's play feed (vlan_join VLAN_SEAL=PATH)
                if let Ok(path) = std::env::var("PADREC_FEED") {
                    self.feed_line(Some(&path), &o);
                } else if VLAN_FEED.get().is_some() {
                    self.feed_line(None, &o);
                }
                self.shots_at_b = self.player.body.kit.shots;
                // UpdateLocalSeal's `m_228 = 0` after its read
                self.fire_y = 0.0;
                self.repelled = o.repelled;
                self.ticks += 1;
                self.foot = [self.foot[1], Some((self.ticks, o.foot))];
                if let Some(d) = o.down_chars.clone() {
                    self.down_chars.push(d);
                }
                // (lane hud6) Recoil's clamp: the camera as the tick found it (the camera ticks after the entities)
                let lim = self.cam.as_ref().and_then(|(c, _, _)| {
                    let m = self.player.node_matrix();
                    client::hudret::knock_lim(&c.matrix, c.zoom.aspect, c.zoom.vid_aspect, self.player.aim.point, self.player.aim.firepos, [m[12], m[13], m[14]])
                });
                self.hud_lims.push(lim);
                if let Some(r) = &o.ret_in {
                    self.kit_stance = r.stance;
                }
                self.hud_ticks.push((o.ret_in, o.recoils, self.tick_dt.unwrap_or(1.0 / 60.0)));
            }
            Err(e) => {
                eprintln!("[play] tick {}: refused: {e}", self.ticks);
                self.refused = Some(e);
                return false;
            }
        }
        if last && self.defer_camera {
            self.pending = Some(state);
            return false;
        }
        // (lane n49) a tick's tail before the frame's end (not deferred): the mission's stream not handed here -- an
        // assist that answers a target refuses (its PerturbAim draws)
        self.tail(&mut state, world, assets, effects, &mut || None);
        true
    }

    /// (lane n21) The SealState object this tick leaves (lan::local's computed fields): the place and quat after PreTick
    /// (the `a` snapshot: m_posW as UpdateLocalSeal reads it), the throttles, the desired state and stance, the weapon
    /// state, the aim goal's y (or the last shot's direction y, `fire_y`: lane n34), the kit's current item and fire mode,
    /// its shots as UpdateLocalSeal found them (wrapping past 200), the health (full unless the network's Hits took it:
    /// lane n33). Not written: the stats' shorts (fields 4-9), the network life, the unit, the weapons.
    fn feed_line(&mut self, path: Option<&str>, o: &sim::play::Frame) {
        use std::io::Write;
        let p = &self.player;
        let mut l = lan::local::Local::default();
        if let Some(a) = o.a.as_ref() {
            l.pos = a.pos;
            l.quat = a.quat;
            l.node_z_held = a.node_z;
        } else {
            l.pos = p.pos;
            l.quat = p.quat.0;
        }
        l.throttle = o.thr;
        l.desired_state = o.desired_state;
        l.desired_stance = p.body.desired_stance;
        l.weapon_state = p.weapon_state().unwrap_or(0) as u8;
        l.aim_goal_y = p.aim.goal[1];
        l.m_228 = self.fire_y;
        // (lane n34) the shots before this tick's fire (UpdateLocalSeal's place, the `b` line): the count after the tick
        // sent one update early (ckl1's 13080: field 32 with the position, the Hit's reliable sequence taken by it)
        l.fire_count = (self.shots_at_b % 201) as u8;
        (l.health, l.health_max, l.last_killer, l.death_kind) = self.net_health.unwrap_or(([1.0; 6], [1.0; 6], 255, -1));
        self.net_life.put(&mut l);
        let k = &p.body.kit;
        let items: Vec<lan::local::KitItem> = (0..k.weapons.len())
            .map(|i| lan::local::KitItem {
                id: k.weapons[i].map_or(-1, |w| w.id as i32),
                fire_mode: k.fire_modes.get(i).copied().unwrap_or(0),
                reloads: k.reloads.get(i).copied().unwrap_or([0; 10]),
            })
            .collect();
        if let Some((item, mode)) = lan::local::kit_current(&items, k.selected) {
            l.cur_item = item;
            l.fire_mode = mode;
        }
        let mut obj = vec![0u8; 0x90];
        l.write(&mut obj);
        let hex: String = obj.iter().map(|b| format!("{b:02x}")).collect();
        if let Some(path) = path
            && let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path)
        {
            let _ = writeln!(f, "{} {hex}", self.ticks);
        }
        // (lane n23) the live harness in this process (`--vlan`): the object streamed by tick
        if let Some(tx) = VLAN_FEED.get() {
            let _ = tx.lock().unwrap().send((self.ticks as usize, obj.clone()));
        }
        self.last_obj = Some(obj);
    }

    /// (lane n36) CMPExitState::UnInit (the state popped: the round's play resumes): the round's stats reset
    /// (CSealStats::Reset); the game's stay.
    pub fn mp_uninit(&mut self) {
        let n = &mut self.net_life;
        (n.deaths, n.kills, n.score) = (0, 0, 0);
    }

    /// (lane n36) CMPExitState::Init on the player (the stats screen opened, the round over): the round's winners credited
    /// by `winner` (the game's m_128, mp_winner: 0 the side of TEAM_TERRORISTS, 8 TEAM_SEALS, the sides not swapped --
    /// ui::lan refuses a swap), func_00545B10 (+5 and the rounds-won counter) when `team` is that side's, func_00545B90
    /// (+1) when the player is alive (`m_fb0 != 6` taken: unproven what 6 is); StatCounts holds online for the local player.
    /// Then GetRoundResult's m_32/m_34 (not sent: not kept), the round's stats added into the game's, and func_002BD640's
    /// UpdateLocalSeal: the object the last tick left with the stats rewritten (no tick between). None before a tick.
    pub fn mp_exit(&mut self, winner: i32, team: u32) -> Option<Vec<u8>> {
        const TEAM_TERRORISTS: u32 = 0x4000_0001;
        const TEAM_SEALS: u32 = 0x8000_0100;
        let won = (winner == 0 && team == TEAM_TERRORISTS) || (winner == 8 && team == TEAM_SEALS);
        let n = &mut self.net_life;
        if won {
            n.score += 5;
        }
        if self.player.body.stack.state != sim::body::STATE_DEAD && n.life == 1 {
            n.score += 1;
        }
        n.game = (n.game.0.wrapping_add(n.deaths), n.game.1.wrapping_add(n.kills), n.game.2.wrapping_add(n.score));
        let mut obj = self.last_obj.clone()?;
        let mut l = lan::local::Local::default();
        self.net_life.put(&mut l);
        l.write_life(&mut obj);
        Some(obj)
    }

    /// (lane pworld9) The deferred camera tick of the frame's last 60 Hz tick (`defer_camera`), after the frame's walk:
    /// CAppCamera::Tick on the walk's switch, the zoom, the pause menu's tick, the reticle's cast.
    pub fn finish(&mut self, world: &gamez::world::World, assets: &gamez::world::Assets, effects: Option<[f32; 16]>, draw: &mut dyn FnMut() -> Option<i32>) {
        if let Some(mut state) = self.pending.take() {
            self.tail(&mut state, world, assets, effects, draw);
        }
    }

    /// One 60 Hz tick's part after the entities: the camera, the pause menu, the reticle's cast.
    fn tail(&mut self, state: &mut Vec<u8>, world: &gamez::world::World, assets: &gamez::world::Assets, effects: Option<[f32; 16]>, draw: &mut dyn FnMut() -> Option<i32>) {
        let cx = self.setup.ctx();
        let st = self.setup.statics(&cx);
        let mut col = sim::collide::Collide::new(world, assets);
        col.materials = Some(&self.setup.mats);
        {
            // the game camera after every entity's tick (CAppCamera::Tick), then its CheckDIShoot
            // (lane pworld8) only while the dynamics hold the camera (func_00299C00: a mission film's otc_init releases
            // it) -- (lane pworld9) the frame's last tick's camera after the frame's walk (`defer_camera`: `finish`), as
            // the game's scheduler runs the anims before the camera; the earlier ticks' before it
            // (lane n36) a respawned player's camera has no m_camera_effects (`cam_fx_lost`)
            let effects = effects.filter(|_| !self.cam_fx_lost);
            let m = if self.cam_controlled { Self::camera_tick(&mut self.cam, &mut self.player, &mut self.dead_view, st.cx, &st.aim, world, assets, effects.as_ref(), self.tick_dt.unwrap_or(1.0 / 60.0)) } else { None };
            // (lane pplayer10) CHUD::Tick's pause menu after the scheduler and the zoom
            Self::pause_tick(&mut self.pause, &mut self.pause_draw, &mut self.opts, &mut self.player.gate.menustate, self.cam.as_mut().map(|c| &mut c.0), &mut self.refused, self.ticks, state);
            Self::popup_tick(&mut self.popups, &mut self.player.gate.menustate, self.ticks, state, self.tick_dt.unwrap_or(1.0 / 60.0));
            let Some(m) = m else { return };
            self.last_cam = Some(m);
            if self.cast_refused.is_some() || !self.player.aim_on {
                return;
            }
            let Some(lim) = st.aim_lim else { return };
            let cast = (|| -> Result<sim::shoot::Out, &'static str> {
                // (lane pplayer10) the plane SeeFarther left: the world's and the zoom's factor (CameraZoom's
                // last tick: the scope's, the binoculars', night vision's -- p9-zoom-2's Ac lines' 850 / 1150)
                let see = self.cam.as_ref().and_then(|c| c.0.see_farther).ok_or("SeeFarther's factor for this zoom state not known")?;
                let mid = see + sim::play::world_mid_plane(world).ok_or("the world's camera key shorter than its read")?;
                let from = self.cam.as_ref().map(|c| c.0.w_pos).ok_or("no game camera")?;
                // (lane pplayer5) _AutoAim on, the game's default (every record's Ac line: `aa 1`)
                let mut sc = sim::play::ShootCam { from, mat: m, mid_plane: mid, net: false, auto_aim: self.opts.auto_aim, reticule: 0, assist: None };
                if let (true, Some((f, mat, mid, aa, ret))) = (self.rec_feed, self.rec_cam) {
                    (sc.from, sc.mat, sc.mid_plane, sc.auto_aim, sc.reticule) = (f, mat, mid, aa, ret);
                }
                // (lane n49) the assist (func_005AB1C0, `sim::shoot::assist`) over the player's targets held (0x200) -- the
                // player's SensorTick's flags, live since lane aibody7 --, GetScreenPos through the last render's matrix,
                // GetZ through the one the camera just set (CAppCamera's SetMatrix before CheckDIShoot), the fog's; the
                // target's point through PerturbAim (its two draws on the mission's stream). cb-shoot-5 1528: SEAL 7 held,
                // the stream two draws short and the round's hit two frames late without it
                let scope = self.player.zoom.scope();
                let max_range = self.player.body.kit.cur().map(|w| w.max_range);
                let ai = self.assist_in.as_ref();
                let cam_mat = sc.mat;
                let mut answer = |from_hit: Option<[f32; 3]>| -> Result<Option<[f32; 3]>, &'static str> {
                    let Some(a) = ai else { return Ok(None) };
                    let (w2screen, fog_near, fog_far) = a.screen?;
                    let cam = sim::shoot::AssistCam { w2screen, mat: cam_mat, fog_near, fog_far };
                    let Some((_, pt)) = sim::shoot::assist(&cam, &a.targets, a.team, scope, from_hit, max_range)? else { return Ok(None) };
                    let acc = sim::accuracy::Accuracy::default();
                    sim::shoot::perturb_aim(pt, acc, &mut || draw().ok_or("PerturbAim's draws: the mission's stream not here")).map(Some)
                };
                // (lane n50) the SEALs' bodies as the world holds them, met as characters (a SEAL's world child is no
                // longer walked as a raw atom where `enter_world` linked it: `sim::collide`'s walk) -- every one but the
                // player's own, which IntersectsPast and func_005B6240 switch off for their rays (SetActive(false)).
                // cb-shoot-3 1588: the record's ray meets SEAL 6's corpse (rthigh, rcalf, rfoot, rtoe) before land112;
                // ours, with the body only at its spawn cells, met the ground and the 1589 round flew past the corpse
                let mut keys: Vec<usize> = world.clones.keys().copied().filter(|&k| k != self.child).collect();
                keys.sort_unstable();
                let mut chars: Vec<gamez::node::Node> = keys.iter().filter_map(|&k| world.tree.children.get(k).cloned()).collect();
                chars.extend(self.cast_chars.iter().cloned());
                col.set_chars(chars);
                col.own = Some(self.child);
                let o = self.player.check_di_shoot_with(&st, &mut col, &mut self.vu0, &lim, &sc, &mut answer)?;
                self.cast_seen = Some((sc.from, sc.mat, sc.mid_plane, o.calls.iter().map(|c| c.pt).collect()));
                Ok(o)
            })();
            match cast {
                Ok(o) => {
                    self.casts += o.calls.len() as u64;
                    self.reticle = o.calls.last().and_then(|c| c.pt);
                }
                Err(e) => {
                    eprintln!("[play] tick {}: the reticle's cast refused: {e}", self.ticks);
                    self.cast_refused = Some(e);
                }
            }
        }
    }

    /// (lane pworld10) CHUD::PauseGame: the pause menu or a message pop-up up (both set the menu state 3).
    pub fn paused(&self) -> bool {
        // (lane loop) and CCoreState's fade (the mission no longer running): no tasks at all
        self.pause.open || self.popups.as_ref().is_some_and(|p| p.open.is_some()) || self.mission_state != 1
    }

    /// (lane pworld10) hudTickScorePopup's pop-up part (CHUD::Tick's last call, after the pause menu's).
    fn popup_tick(popups: &mut Option<client::popup::Popups>, menu: &mut i32, ticks: u64, state: &mut [u8], dt: f32) {
        if let Some(p) = popups.as_mut()
            && p.hud_tick(state, menu, dt)
        {
            eprintln!("[play] tick {ticks}: the pop-up closed (menu state {menu})");
        }
    }

    /// (lane pplayer10) The pause menu's HUD tick on the frame's pad state (the controller's input on:
    /// no mission film or other switch this side runs turns it off); a line it cannot do refuses the play.
    #[allow(clippy::too_many_arguments)]
    fn pause_tick(pause: &mut sim::pause::Pause, draw: &mut client::hudpause::PauseDraw, opts: &mut sim::pause::Options, menu: &mut i32, cam: Option<&mut sim::camera::Camera>, refused: &mut Option<&'static str>, ticks: u64, state: &mut [u8]) {
        let before = (pause.open, pause.sel, *opts);
        // (lane pplayer12) the drawn part: OpenPauseMenu's bar at the first line, then HudTick's slide and pulse (the
        // slide on the line selected before the input)
        let (was_open, sel_before, panel_before) = (pause.open, pause.sel.max(0) as usize, pause.panel);
        if let Err(e) = pause.hud_tick(state, true, menu, cam, opts, 1.0 / 60.0) {
            eprintln!("[play] tick {ticks}: the pause menu refused: {e}");
            *refused = Some(e);
        }
        // (lane pplayer13) every HudTick: the question's panel, the close's fade, the blink
        if pause.open && !was_open {
            if draw.line_y.iter().all(Option::is_none) {
                draw.init(&client::hudpause::SELECTABLE);
            }
            draw.open(sel_before, 1.0 / 60.0);
        } else {
            draw.tick(&client::hudpause::TickIn {
                open_before: was_open,
                open: pause.open,
                sel_before,
                sel: pause.sel.max(0) as usize,
                panel_before,
                panel: pause.panel,
                yes: pause.yes,
                question: pause.question,
                chosen: pause.chosen,
                dt: 1.0 / 60.0,
            });
        }
        if before != (pause.open, pause.sel, *opts) {
            eprintln!("[play] tick {ticks}: the pause menu {} line {} options {:?} (menu state {menu})", if pause.open { "open" } else { "closed" }, pause.sel, opts);
        }
    }

    /// (lane pworld8) func_00592CA0 on the player's pad (CleanupCamera): CPad::Flush(false) -- every button KEY_UP and
    /// `m_held` cleared, the sticks' `m_210`/`m_220` cleared and CPad::Tick(1/30) on the pad as it reads now (`raw`)
    /// -- then the buttons 9, 8, 6, 7 set KEY_UP (already). `m_click` (-3 each) has no consumer here.
    /// (lane pplayer18) CSealCtrl::StopRumbler on the player's pad (PlayCamera, hud_missioncams.cpp): CPad::Tick(0) on
    /// the pad as it reads now, then CInput::Flush -- every button KEY_UP (the next tick's states from up: a release
    /// across it is not seen). CPad::Flush's stick fields are not modelled here (the controllers are off while the
    /// film plays; its CleanupCamera's flush follows).
    pub fn stop_rumbler(&mut self, raw: [u8; 4]) {
        self.player.pad.tick(raw, 0.0);
        self.prev = [false; 16];
        // (the frame's CHUD::Tick after it reads the flushed pad: no cross rising)
        self.cross_rising = false;
    }

    pub fn pad_flush(&mut self, raw: [u8; 4]) {
        self.prev = [false; 16];
        self.player.pad.tick(raw, 1.0 / 30.0);
    }

    /// (lane pplayer5) The play's line for the window: the kit's shots and rounds, the stand-ins.
    pub fn status(&self) -> String {
        let kit = &self.player.body.kit;
        let i = kit.selected.max(0) as usize;
        let rounds = kit.reloads.get(i).and_then(|r| r.get(kit.cur_mag.get(i).copied().unwrap_or(0).max(0) as usize)).copied();
        format!(
            " -- play: {} shots, {} rounds; STAND-IN: the player's targets none seen (m_targetSum 0, the assist none: the AI's sense not computed){}",
            kit.shots,
            rounds.map_or("?".into(), |r| r.to_string()),
            self.refused.map_or(String::new(), |r| format!("; REFUSED: {r}"))
        )
    }

    /// The SEAL in the world as the player's state stands: its node's matrix, each part's node
    /// turned and placed as OrientParts left it (by the part's name).
    pub fn pose(&self, seal: &mut gamez::chars::Seal) {
        pose_player(&self.player, seal)
    }

    /// The game's camera on the player (`sim::camera::Camera::tick`, as lane pworld's
    /// `Scene::camera_tick`): the followed SEAL from the player's state -- its node, `m_posW`, the
    /// skeleton root's place (PartInSpace of the root: its own pose, it has no parent), the
    /// controller's aim pitch, the states; no peek. `None` when not set up or refused.
    /// (lane pplayer8) The game camera's mode and zoom (`None` when not run).
    pub fn cam_mode(&self) -> Option<(u8, f32)> {
        self.cam.as_ref().map(|c| (c.0.mode, c.0.zoom.current))
    }

    /// (lane loop) Whether this frame's camera tick runs the tether (GetTetherCamPoints: the death camera's
    /// SetDeathState and UpdateDeathCamState are its): not while first person stays up (no camera: yes).
    /// (lane loop) CZSealBody::OnDeath for the local player, its parts this side keeps: CEntity::OnDeath's m_isAlive
    /// cleared; m_iszooming cleared, SetCurZoomState(0) (which sets it again: the player), appCamera->SetZoom(1). Not
    /// modelled (said): the kit's lens effects / NVG / binoculars, SeeFarther(false), the heartbeats, the
    /// rumble, the weapon timer, the headset, the unit's DEATH message and the cry (CSealCtrl::OnDeath), RefreshTeamValves.
    pub fn on_death(&mut self) {
        self.player.body.alive = false;
        self.player.zoom.iszooming = false;
        self.player.zoom.set_none(true);
        if let Some(c) = self.cam.as_mut() {
            c.0.zoom.aspect = c.0.zoom.vid_aspect;
        }
    }

    pub fn cam_dbg(&self) -> String {
        self.cam.as_ref().map_or("no camera".into(), |c| format!("mode {} last {} view {} save {} zoom {:?} alive {}", c.0.mode, c.0.last_mode, c.0.ctrl_view, c.0.save_view, c.0.zoom, self.player.body.alive))
    }

    pub fn death_cam_runs(&self) -> bool {
        self.cam.as_ref().is_none_or(|c| c.0.mode_after_fts() == sim::camera::MODE_TETHER)
    }

    pub fn game_camera(&self) -> Option<[f32; 16]> {
        self.last_cam
    }

    #[allow(clippy::type_complexity, clippy::too_many_arguments)]
    fn camera_tick(
        slot: &mut Option<(sim::camera::Camera, sim::body::Vu0, sim::body::Vu0)>,
        pl: &mut Player,
        dead: &mut Option<DeadView>,
        cx: &sim::machine::Ctx,
        aim: &sim::ctrl::AimLimits,
        world: &gamez::world::World,
        assets: &gamez::world::Assets,
        effects: Option<&[f32; 16]>,
        dt: f32,
    ) -> Option<[f32; 16]> {
        let (cam, a, b) = slot.as_mut()?;
        let root = sim::pose::named(&pl.ps.parts, "skel_root").and_then(|i| pl.ps.parts.parts[i].as_ref()).map(|p| p.pos)?;
        // (lane pplayer10) func_0054F6E0 || CanClimbLadder: M51 has a ladder (ladderupdown's two
        // polygons, tests/ladder_disc.rs) -- refused once the player's probes meet it
        let mounted_or_ladder = match pl.mounted_or_ladder(cx) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("[play] the camera: {e}");
                *slot = None;
                return None;
            }
        };
        let f = sim::camera::Followed {
            node: pl.node_matrix(),
            pos_w: pl.pos,
            root,
            aim_pitch: pl.ctrl.aim_pitch,
            head_pitch: pl.ctrl.head,
            state: pl.body.stack.state,
            top_state: pl.body.stack.top().map_or(0, |t| t.state as i32),
            // (lane pplayer9) m_desiredPeek is m_desiredStance's byte (0x375): the peek the stance
            // button's side asks (-1 left, 1 right, 2 none) -- was a stand-in 2
            desired_peek: pl.body.desired_stance,
            is_player: true,
            alive: pl.body.alive,
            inwater: pl.body.inwater,
            mounted_or_ladder,
            m_1344: pl.m_1344,
            aim_point: pl.aim.point,
            fp_no_pullback: pl.fp_no_pullback(cx),
        };
        // (lane pplayer8) FTSTick's view change (the zoom's last tick set the view), the camera, then
        // CameraZoom::Tick on the player's zoom state; a transition's aim pitch written back (the
        // controller's m_130, RotateHead)
        if let Some(k) = std::env::var("PP19_FL").ok().and_then(|v| v.parse::<u64>().ok())
            && PADREC_FRAME.load(std::sync::atomic::Ordering::Relaxed) == k
        {
            eprintln!("[pp19] fl {f:?} cam {:?}", (cam.mode, cam.matrix));
        }
        cam.fts_tick(&f.node);
        let mut col = sim::collide::Collide::new(world, assets);
        let mut w = sim::camera::CollideWorld { col: &mut col, vu0: b };
        let mut tr = sim::camera::Trace::default();
        // (lane ai30) the death camera: GetDeadCamPoints' part main.rs's combat step ran this frame (the SEAL now
        // followed: another's node, or the player's own)
        let f_player = f.clone();
        let pl_turn = &mut *pl;
        let mut step = || -> Result<sim::camera::DeadLook, &'static str> {
            let d = dead.take().ok_or("the death camera: no UpdateDeathCamState this frame (the combat step's)")?;
            // (lane pplayer16) the head turned (the player's: the camera's m_killed) before the look reads m_fwdlook
            for &r in &d.head_turns {
                pl_turn.dead_head_turn(aim, dt, r)?;
            }
            let followed = d.other.unwrap_or_else(|| {
                let mut f = f_player.clone();
                f.aim_pitch = pl_turn.ctrl.aim_pitch;
                f.head_pitch = pl_turn.ctrl.head;
                f
            });
            Ok(sim::camera::DeadLook { followed, refollowed: d.refollowed, euler: d.euler, watch: d.watch })
        };
        match cam.tick_dead(a, &f, &mut w, effects, dt, dt, &mut tr, Some(&mut step)) {
            Ok(m) => {
                if let Some(p) = tr.aim_pitch {
                    pl.ctrl.aim_pitch = p;
                    // (lane n36) the transitions' `ftsGetPlayer()->RotateHead(aimPitch)`
                    pl.ctrl.head = Some(p);
                }
                cam.zoom_tick(&mut pl.zoom, pl.body.alive, dt);
                Some(m)
            }
            Err(e) => {
                eprintln!("[play] the camera: {e}");
                *slot = None;
                None
            }
        }
    }

    /// A camera 70 behind the SEAL and 30 over it, looking at its chest; its yaw eased after the SEAL's.
    pub fn camera(&mut self) -> Fly {
        let m = self.player.node_matrix();
        // the SEAL faces down its node's -z (its forward velM is -z: ComputeNextPosition)
        let yaw = (-m[8]).atan2(-m[10]).to_degrees();
        let y = match self.cam_yaw {
            None => yaw,
            Some(c) => {
                let mut d = yaw - c;
                while d > 180.0 {
                    d -= 360.0;
                }
                while d < -180.0 {
                    d += 360.0;
                }
                c + d * 0.15
            }
        };
        self.cam_yaw = Some(y);
        let p = self.player.pos;
        let (s, c) = y.to_radians().sin_cos();
        let eye = [p[0] - 70.0 * s, p[1] + 30.0, p[2] - 70.0 * c];
        let pitch = -(15.0f32 / 70.0).atan().to_degrees();
        Fly { eye, yaw: y, pitch }
    }
}

/// (lane ai30) GetDeadCamPoints' part for the camera's tick: the SEAL followed when not the player (`None`: the
/// player's own), whether UpdateDeathCamState's Follow ran, SetRotate's euler (DeltaAim, DeltaRot, 0).
#[derive(Clone, Debug)]
pub struct DeadView {
    pub other: Option<sim::camera::Followed>,
    pub refollowed: bool,
    pub euler: [f32; 3],
    /// (lane pplayer16) UpdateDeathCamState's head turns of the killed player (func_00594600: TickAimPitch(dT, rate)),
    /// made inside the camera's tick -- after GetThirdPersonCamPos read the head, before the look reads it.
    pub head_turns: Vec<f32>,
    /// (lane n36) Online state 3: GetDeadCamPoints' watch of the killer, turned in the camera's tick.
    pub watch: Option<sim::camera::Watch>,
}

/// The SEAL in the world as a player's state stands: its node's matrix, each part's node turned and placed as
/// OrientParts left it (by the part's name). (lane n27) the LAN round's remote SEAL's body too.
pub fn pose_player(player: &sim::play::Player, seal: &mut gamez::chars::Seal) {
    let parts = &player.ps.parts;
    for gp in seal.parts.iter_mut().flatten() {
        let (Some(name), Some(path)) = (gp.name.clone(), gp.node.clone()) else { continue };
        let Some(sp) = sim::pose::named(parts, &String::from_utf8_lossy(&name)).and_then(|i| parts.parts[i].as_ref()) else { continue };
        let pos = sp.node_t.unwrap_or(sp.pos);
        let rot = sp.node_r.unwrap_or(sp.rot);
        gp.pos = pos;
        gp.rot = rot;
        gp.known = true;
        let mut n = &mut seal.node;
        for &k in &path {
            n = &mut n.children[k];
        }
        let mut m = n.matrix();
        gamez::chars::quat_to_matrix(&rot, &mut m);
        m[12..15].copy_from_slice(&pos);
        n.set_matrix(&m);
        n.unknown = false;
    }
    seal.node.set_matrix(&player.node_matrix());
}
