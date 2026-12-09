//! Lane pworld3 (from lane pworld2's crash-time WIP, its computed parts only): the mission's ZAnim with no record --
//! `client::mzanim`'s walk run from its own state each frame.
//!
//! What this side computes runs as it does on a record: the core commands, IRIS_EFFECT, PARTICLE_SOURCE, WIND,
//! INREGION over the SEALs' places, LIGHT, the mission cameras, camera_jiggle's effects node. **Every command a record
//! fed is REFUSED** -- the AI's task commands (`CSealCtrlAi::RegisterCommands`' set, ids `0x201..`, [`AI_CMDS`]) until
//! `sim::ai` runs them, and the others a record answered (the HUD's, the UI's, the lens effects ...): the anim
//! holds at the refused command (exec's refusal: its pc does not advance), the walk goes on with the other anims, and
//! the refusal is counted by command ([`Free::refused`]). No command is answered by a stand-in.
//!
//! The game's activations at the mission's start are made from the game's own rule: `CSealCtrlAi::OnMissionStart`
//! (OVL2 0x573BD0): SetupAnimations binds `<name>_start` and `<name>_ambient` (OVL2 0x562AD0), task 1 (the start)
//! is activated unless a Navy SEAL (`m_navyseal`: the team mask's bit 1, CSealCtrlAi's constructor), task 3 (the
//! ambient) always, each with the SEAL's select and node.
//!
//! The walk's draws come from the one stream (`rand()`), continued from the mission's start; the AI's own draws
//! are not made (it does not run), so the interleaving is the walk's alone -- said, not the game's.

use crate::mzanim::{Census, MHost, Place, REnt};
use std::collections::BTreeMap;
use ui::exec::{Arg, Zanim};

/// `CSealCtrlAi::RegisterCommands`' names in its order: the ai set's ids from 0x201 (AddCmd: the set in the high
/// byte, the place in the low). rec24a's `[fe] C` names agree for every id it ran (lane pworld2's check).
pub const AI_CMDS: [&str; 34] = [
    "COMM", "CREATE", "DEBUG", "DRAIN", "EVENT", "FIREMODE", "FIREWEAPON", "GOTO", "GROUP", "HOLD", "INSTATE", "INVIEW", "LOOKAT", "MACRO", "MAP",
    "MOVE", "PAINT", "PARAM", "PURSUE", "ANIMATE", "INRANGE", "INREGION", "SELECT", "SETMODE", "SETANIMSET", "SIGNAL", "SOUND", "STANCE", "STATE",
    "STOPALL", "TEAM", "TURRET", "VALVE", "WAIT",
];

/// Lane pworld5: the core set's ids past the core's own table (`ui::zanim::cmd_name`) -- the systems' AddCmd calls in
/// the game's start-up order (seal_create.cpp's RESET_BODY_PARTS 0x3b, BODY_FALL_ON_MATERIAL_SOUND; zcam_main.cpp's
/// six from DYNAMICS_RELEASE_CAMERA 0x40; camera.cpp's CAMERA_3RD_PERSON, CAMERA_SHAKE; fts_player.cpp's three from
/// PLAYER_INDOORS 0x48; node_world.cpp's WIND 0x4b; fts_mission.cpp's HUD set from HUD_ON 0x4c). A name is listed only
/// where the decomp's order puts it AND, where rec24a ran the id, its `[fe] C` lines name it so (10 of them:
/// `tests/mzfree_ids.rs`); 0x3e/0x3f and the HUD set past 0x53 are not placed (unlisted: their commands refused).
pub const REGISTERED: [(u16, &str); 22] = [
    (0x3b, "RESET_BODY_PARTS"),
    (0x3c, "BODY_FALL_ON_MATERIAL_SOUND"),
    (0x40, "DYNAMICS_RELEASE_CAMERA"),
    (0x41, "DYNAMICS_ACQUIRE_CAMERA"),
    (0x42, "CAMERA_INDOORS"),
    (0x43, "SET_CAMERA_REGION_TEST"),
    (0x44, "GET_CAMERA_REGION_TEST"),
    (0x45, "CAMERA_PARAMS"),
    (0x46, "CAMERA_3RD_PERSON"),
    (0x47, "CAMERA_SHAKE"),
    (0x48, "PLAYER_INDOORS"),
    (0x49, "PLAYER_CONTROLS"),
    (0x4a, "IS_PLAYER_NODE"),
    (0x4b, "WIND"),
    (0x4c, "HUD_ON"),
    (0x4d, "HUD_OFF"),
    (0x4e, "HUD_LETTERBOX_ON"),
    (0x4f, "HUD_LETTERBOX_OFF"),
    (0x50, "HUD_TRIGGER_MISSION_CAM"),
    (0x51, "HUD_START_DEFUSE_TIMER"),
    (0x52, "HUD_STOP_DEFUSE_TIMER"),
    (0x53, "HUD_TRIGGER_POPUP"),
];

/// An AI command's name by id (`None`: not the ai set's).
pub fn ai_cmd(ty: u16) -> Option<&'static str> {
    (ty >> 8 == 2 && ty & 0xFF != 0).then(|| AI_CMDS.get((ty & 0xFF) as usize - 1).copied()).flatten()
}

/// (lane n49) The walk's per-AI hook (`Free::ai_tick`'s `seat`): `Turn(i)` at AI i's turn (the AI before's body half
/// ends), `Sense(i)` at its CSealCtrlAi::PreTick's SensorPreTick -- after the target look, as seal_ai.cpp runs them --,
/// `End` after the last AI's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seat {
    Turn(usize),
    Sense(usize),
    End,
}

/// A SEAL as the walk's census sees it (it stands where the mission's start put it: nothing moves it yet).
#[derive(Clone, Debug, Default)]
pub struct FreeSeal {
    pub name: Vec<u8>,
    pub team: u32,
    pub player: bool,
    pub pos: [f32; 3],
    /// its world child, when made
    pub child: Option<usize>,
    /// lane aistate: m_aiParams (`sim::aware::params`: the entry's over the type's; `None`: not read -- the AI's Tick
    /// refuses)
    pub ai_params: Option<gamez::chars::AiParams>,
    /// lane combat: `m_isAlive` (made alive; `kill_seal` the death's world side)
    pub alive: bool,
    /// lane aibody7: m_nosnooze (its vehicles.rdr entry's `nosnooze`; `None`: not read)
    pub nosnooze: Option<bool>,
    /// (lane n50) m_nofade (CSealCtrlAi 0x264 bit 5, `m_aibit5`): its vehicles.rdr entry's `nofade`, which the mission's
    /// SEAL set-up copies before InitAiBrain (which sets it for a Navy SEAL); `None`: not read
    pub nofade: Option<bool>,
}

/// Lane aibody7: what the snoozer's pass reads that the walk does not hold -- the player's (CSealCtrl's) view cone as
/// its last PreTick set it and its list in order: each target's census place, m_posW and the player's m_visibility of it
/// as the last SensorTick left it; theMission's m_ai_active_limit / m_ai_unsnoozable_limit (mission.rdr's ai_params
/// active_limit / nosnooze_limit over 9 / 5).
#[derive(Clone, Debug)]
pub struct SnoozeIn {
    pub cone: sim::sense::Cone,
    /// the player's list's SEALs in order: (census, the player's m_visibility of it)
    pub targets: Vec<(usize, f32)>,
    /// every census SEAL's m_posW (the frame's PreTickAll places)
    pub places: Vec<[f32; 3]>,
    pub limits: (i32, i32),
}

/// Lane pworld6: `UIPlayMPEG` (zanim_menu.cpp, OVL1 0x27AB30), the mission's UI command 0x101 (objectives' insertion and
/// in-game films): with a living player (`ftsGetPlayer()`'s `m_isAlive`, the byte 0xE1's bit 4) its function-local
/// `alt` toggles -- the first call pushes the cinematic state with the film (CCinematicState::SetMovie) and answers
/// false, the next answers true. The film's playing is the cinematic state's: on the port it ends at once
/// (sceMpegIsEnd 1), so the next walk is the next call -- the real console plays the film first (not modelled, said).
/// `alt` is a static the front end's films toggle too: a mission starts with it false (each front-end film's pair
/// of calls leaves it so -- the records' first mission call waits).
#[derive(Clone, Debug, Default)]
pub struct Mpeg {
    pub alt: bool,
    /// the player's `m_isAlive` (`None`: no player -- ftsGetPlayer null, the toggle runs)
    pub player_alive: Option<bool>,
    /// the films pushed (the anim's argument name), in order
    pub films: Vec<String>,
    /// calls answered (false, true)
    pub calls: (usize, usize),
}

impl Mpeg {
    /// One call with the film's name `film`: its answer.
    pub fn play(&mut self, film: Option<&[u8]>) -> bool {
        if self.player_alive == Some(false) {
            self.calls.1 += 1;
            return true;
        }
        let was = self.alt;
        self.alt = !was;
        if !was {
            self.films.push(film.map(|f| String::from_utf8_lossy(f).into_owned()).unwrap_or_default());
            self.calls.0 += 1;
        } else {
            self.calls.1 += 1;
        }
        was
    }
}

/// Lane pworld9: CameraZoom's lens effects (thezoom.cpp) as the free walk drives them: the lens anims (`data_00408CA0`,
/// LoadLensFx's names; the blindplayer anims `data_00408C88`), the effect before and now (`data_003DC350` /
/// `data_003DC358`, the image's 8 and 8), the playing anim (`data_00408CC8`), what its Activate gave (`data_00408CD0`),
/// the missing count (`data_00408CE8`), the hold (`data_00408CF0`) and LensFxOn (`data_003DC360`, the image's 1).
/// LoadLensFx at the first free walk (CMission::Start, after the sets' Start); HandleNewZoom's SetLensFx after each walk
/// (the zoom ticks the caller hands over: `zoom`); HoldLensFx(1) at PlayCamera; ReleaseLensFx(1) at CleanupCamera
/// (`release`); the pause menu's HoldLensFx(2) / ReleaseLensFx(2) (`pause`). Refused (`refused`: the lens anims' state
/// unknown from there, and TRUE_COLOR_SCALE / SCALE_COLOR with it): a weapon's zoom state (5-12: HasThermal, the night,
/// the scope's starlight -- the kit's). Running is the anim's own state (CZAnim::Running's particle half: the lens anims start
/// no source on the disc's M51 -- not checked per anim).
#[derive(Clone, Debug, PartialEq)]
pub struct LensFx {
    pub on: bool,
    pub anims: [Option<usize>; 9],
    pub blind: [Option<usize>; 3],
    pub prev: u8,
    pub cur: u8,
    pub playing: Option<usize>,
    pub activated: Option<usize>,
    pub missing: u32,
    pub hold: u8,
    pub loaded: bool,
    /// HandleNewZoom's inputs since the last walk (changed, zoom state), in order
    pub zoom: Vec<(bool, i8)>,
    /// CleanupCamera's ReleaseLensFx(1) due before the next walk
    pub release: bool,
    /// the pause menu's HoldLensFx(2) (true) / ReleaseLensFx(2) (false) since the last walk, in order (the caller's)
    pub pause: Vec<bool>,
    /// SetLensFx calls made (effect, whether an anim was activated)
    pub sets: Vec<(u8, bool)>,
    /// Lane pworld10: what a weapon's zoom state picks its lens by (the caller's; `None`: those states refused)
    pub weapon: Option<WeaponLens>,
    pub refused: Option<String>,
    /// (lane n38) a network game (`theNetwork.m_bNetwork`, the caller's): CMission::OnMissionStart then ends with
    /// CHUD::ReInit_Init, whose CameraZoom::Reset runs after LoadLensFx (`reset`)
    pub net: bool,
    /// (lane n38) the player's OnDeath since the last walk (its local arm: SetLensFx(1), ResetLensColors)
    pub died: bool,
}

impl Default for LensFx {
    fn default() -> Self {
        LensFx {
            on: true,
            anims: [None; 9],
            blind: [None; 3],
            prev: 8,
            cur: 8,
            playing: None,
            activated: None,
            missing: 0,
            hold: 0,
            loaded: false,
            zoom: vec![],
            release: false,
            pause: vec![],
            sets: vec![],
            weapon: None,
            refused: None,
            net: false,
            died: false,
        }
    }
}

/// Lane pworld10: HandleNewZoom's inputs for a weapon's zoom state (thezoom.cpp): `CZSealBody::HasThermal(0)` (the kit
/// holds item 195, the goggles), the world's `m_night_mission`, and whether the mission read a `weapon_overrides`
/// primary or secondary (theMission+0x194 / +0x19C: CMission::Read; M51 has none).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeaponLens {
    pub thermal: bool,
    pub night: bool,
    pub scoped: bool,
}

impl WeaponLens {
    /// From the kit's items (`weapons`, by item index: `None` an empty slot) -- `None` where the kit is not modelled.
    pub fn from_kit(kit: &sim::kit::Kit, night: bool, scoped: bool) -> Option<WeaponLens> {
        if !kit.on || kit.weapons.len() != kit.items.len() {
            return None;
        }
        Some(WeaponLens { thermal: kit.weapons.iter().flatten().any(|w| w.id == 195), night, scoped })
    }
}

/// LoadLensFx's names, by LENS_FX (init, none, thermal, nvg, starlight scope, scope, binocs, first, third person).
pub const LENS_FX_ANIMS: [&str; 9] = [
    "init_lens_fx",
    "to_no_lens_fx",
    "to_thermal_lens_fx",
    "to_nvg_lens_fx",
    "to_starlight_scope_lens_fx",
    "to_scope_lens_fx",
    "to_binocs_lens_fx",
    "to_first_person_lens_fx",
    "to_third_person_lens_fx",
];

impl LensFx {
    /// `CameraZoom::LoadLensFx`: the effects third person, ClearLensFx, the anims named, SetLensFx(third person).
    /// (The lens colours it notes, data_00408D00.., are read by nothing modelled.)
    pub fn load(&mut self, z: &mut Zanim, host: &mut dyn ui::exec::Host) {
        self.prev = 8;
        self.cur = 8;
        // ClearLensFx
        self.anims = [None; 9];
        self.blind = [None; 3];
        if let Some(a) = self.playing.take() {
            z.stop(host, a);
        }
        self.activated = None;
        for (k, n) in [b"blindplayer01", b"blindplayer02", b"blindplayer03"].iter().enumerate() {
            self.blind[k] = z.get_anim(&n[..]);
        }
        if self.on {
            for (k, n) in LENS_FX_ANIMS.iter().enumerate() {
                self.anims[k] = z.get_anim(n.as_bytes());
            }
        }
        self.set(8, z, host);
        self.loaded = true;
    }

    /// `LensFxAnim(fx)`: the effect's anim, or no lens's.
    fn anim_of(&self, fx: u8) -> Option<usize> {
        self.anims.get(fx as usize).copied().flatten().or(self.anims[1])
    }

    /// `CameraZoom::SetLensFx(fx)` (and SetLensFxEnum): unless held, the effect before noted, the playing anim
    /// stopped, the effect's anim (or no lens's) activated.
    pub fn set(&mut self, fx: u8, z: &mut Zanim, host: &mut dyn ui::exec::Host) {
        if self.hold != 0 {
            return;
        }
        self.prev = self.cur;
        self.cur = fx;
        if let Some(a) = self.playing {
            z.stop(host, a);
            self.activated = None;
        }
        self.playing = self.anim_of(fx);
        match self.playing {
            Some(a) => {
                self.activated = z.activate(host, a, None);
                self.missing = 0;
            }
            None => self.missing += 1,
        }
        if self.prev == 9 {
            self.prev = self.cur;
        }
        self.sets.push((fx, self.activated.is_some()));
    }

    /// HandleNewZoom's lens block for one zoom tick (`changed` bZoomUp || bZoomDown, `state` the SEAL's zoom state):
    /// on a change, the effect not yet set, or no anim activated and no hold -- the state's effect. `Err` for the
    /// states whose effect is the kit's (a weapon's zoom).
    pub fn zoom_tick(&mut self, changed: bool, state: i8, z: &mut Zanim, host: &mut dyn ui::exec::Host) -> Result<(), String> {
        if !(changed || self.cur == 0 || self.activated.is_none() && self.hold == 0) {
            return Ok(());
        }
        let fx = match state {
            0 => 8,
            1 => 7,
            2 => 2,
            3 => 3,
            // binoculars: SetLensFx only with LensFxOn
            4 if self.on => 6,
            4 => return Ok(()),
            // lane pworld10: ZOOMSTATE_WEAPONDEF1-8 -- HasThermal(0) the thermal's; else the night mission or a scoped
            // mission's starlight the starlight scope's (Apply_LensEffects only without LensFxOn); else the scope's
            5..=12 => {
                let w = self.weapon.ok_or_else(|| format!("HandleNewZoom: a weapon's zoom state {state}: the kit's thermal, the night, the overrides not given"))?;
                if w.thermal {
                    2
                } else if w.night || w.scoped {
                    if w.scoped && !w.night {
                        return Err("HandleNewZoom: a mission's weapon_overrides (the starlight by the item's class, CZWeapon::IsPrimary/IsSecondary) not written".into());
                    }
                    if !self.on {
                        return Err("HandleNewZoom: the starlight scope's Apply_LensEffects without LensFxOn (the kit's) not written".into());
                    }
                    4
                } else {
                    5
                }
            }
            // default: with LensFxOn no lens's effect (else the kit's Apply_LensEffects(false) alone)
            _ if self.on => 1,
            _ => return Ok(()),
        };
        self.set(fx, z, host);
        Ok(())
    }

    /// `CameraZoom::HoldLensFx(hold)`'s lens anims: the hold taken -- the playing anim stopped, the effect then 9 --,
    /// on 1 the first person's anim started unless running, the blindplayer anims paused (chains). The colours, the
    /// tints and thePipe's two words are the caller's.
    pub fn hold_fx(&mut self, hold: u8, z: &mut Zanim, host: &mut dyn ui::exec::Host) {
        self.hold |= hold;
        if self.hold != 0 {
            self.activated = None;
            if let Some(a) = self.playing.take() {
                z.stop(host, a);
                self.prev = self.cur;
                self.cur = 9;
            }
        }
        if hold == 1
            && let Some(fp) = self.anims[7]
            && !z.anim_running(fp)
        {
            z.activate(host, fp, None);
        }
        for b in self.blind.iter().flatten() {
            z.pause_chain(*b, true);
        }
    }

    /// (lane n38) `CameraZoom::Reset`'s lens part (thezoom.cpp; CHUD::ReInit_Init, which a network game's
    /// CMission::OnMissionStart calls after LoadLensFx): the effects before and now the third person's, SetLensFx(third
    /// person), then the activation forgotten, the missing count and the hold cleared -- so the next HandleNewZoom finds
    /// no activation and sets the third person's effect again (ckl1: `to_third_person_lens_fx` runs at frames 0 and 1).
    /// SeeFarther's notes (`data_00408CD8`/`CE0`) are the camera's.
    pub fn reset(&mut self, z: &mut Zanim, host: &mut dyn ui::exec::Host) {
        self.prev = 8;
        self.cur = 8;
        self.set(8, z, host);
        self.activated = None;
        self.missing = 0;
        self.hold = 0;
    }

    /// (lane n38) The player's OnDeath (seal.cpp, its local arm): `CameraZoom::SetLensFx(1)` (no lens's effect), then
    /// ResetLensColors' blindplayer anims stopped with their siblings (`func_00270960`). The colours, the tints and
    /// thePipe's two words are the caller's.
    pub fn death(&mut self, z: &mut Zanim, host: &mut dyn ui::exec::Host) {
        self.set(1, z, host);
        for b in self.blind {
            if let Some(b) = b {
                z.stop_sibling(host, b);
            }
        }
    }

    /// `CameraZoom::ReleaseLensFx(hold)`'s lens anims: the hold xor-ed; with none left RestoreLensFx (SetLensFx of the
    /// effect before), the blindplayer anims resumed (chains), the first person's anim stopped if running. The
    /// colours and SeeFarther are the caller's. Whether no hold is left.
    pub fn release_fx(&mut self, hold: u8, z: &mut Zanim, host: &mut dyn ui::exec::Host) -> bool {
        self.hold ^= hold;
        if self.hold != 0 {
            return false;
        }
        let prev = self.prev;
        self.set(prev, z, host);
        for b in self.blind.iter().flatten() {
            z.resume_chain(*b, true);
        }
        if let Some(fp) = self.anims[7]
            && z.anim_running(fp)
        {
            z.stop(host, fp);
        }
        true
    }
}

/// (lane n48) TickInFirefight's hold (OVL1 data_003DE618, read from r0001's image)
const MUSIC_HOLD: f32 = 10.0;

/// The walk's state with no record.
#[derive(Clone, Debug, Default)]
pub struct Free {
    pub seals: Vec<FreeSeal>,
    /// Lane pworld9: CameraZoom's lens effects' anims.
    pub lensfx: LensFx,
    /// (lane n39) The round over before this walk (OnMissionComplete's `_OnMissionComplete`, in CMission::Tick ahead of
    /// the scripts): the caller's.
    pub round_over: bool,
    /// (lane n39) The next round started between this walk and the last (CMPExitState::Tick's OnMissionStart, then its
    /// UnInit at the pop): the caller's.
    pub round_restart: bool,
    /// (lane n40) the jukebox's Stop (false) and Start (true) since its last tick, in order (`jukebox_free_tick`)
    pub jb_round: Vec<bool>,
    /// (lane n48) CMission::TickInFirefight's danger this frame (func_002A4A10(player, 2, 350): the AIs as the last frame
    /// left them -- CMission::Tick runs ahead of the AIs'), given by the caller; None: not given (the intensity kept);
    /// Err: not computable (said, the intensity kept)
    pub firefight: Option<Result<f32, String>>,
    /// (lane n48) CMission::m_music_hold: the raised intensity's hold, run down by TickInFirefight
    pub music_hold: f32,
    /// refusals by kind (the anim holds there)
    pub refused: BTreeMap<String, usize>,
    /// the game's activations queued for the next walk: the anim and its arguments
    pub pending: Vec<(String, Option<Vec<Arg>>)>,
    /// (lane ai7) each SEAL's (by the census's index) ripple anims: `m_inwateranim`, `m_belowwateranim` (the copies)
    pub water: BTreeMap<usize, [Option<usize>; 2]>,
    /// the walks run, and the anims that started running at each (the mission's events)
    pub walks: u32,
    pub events: Vec<(u32, String)>,
    /// lane ai4: the AI's task commands (`sim::aitask`) -- each SEAL's controller (None: the player's) and the
    /// constants they read (None until `set_ai`: the commands stay refused)
    pub ctls: Vec<Option<sim::aitask::Ctl>>,
    /// Lane ai11: each SEAL's m_health where something changed it (by its place in `seals`): the viewer's combat writes
    /// `sim::damage::Health::health` after each hit; absent, the constructor's 1.0 (the body refuses any damaging
    /// landing, so offline nothing else writes it)
    pub health: BTreeMap<usize, f32>,
    pub ai_consts: Option<sim::aitask::Consts>,
    /// lane aistate: the AIs whose alertness took a record-only input (the first reason): their band refuses
    pub aware_lost: BTreeMap<usize, String>,
    /// Lane pworld5: the player body's `m_inside` as its tick left it (PLAYER_INDOORS' answer), the caller's each frame
    /// (`None`: the player not ticked -- the command refused).
    pub player_inside: Option<bool>,
    /// (lane n37) CAMERA_3RD_PERSON's answer (CAppCamera::CmdTick3rdPersonTest: `m_camera_mode != cam_mode_FP`), the
    /// caller's each frame (`None`: no app camera -- the command refused). shell_smoke_med's smoke only out of first person.
    pub third_person: Option<bool>,
    /// (lane n37) the hit anims' nodes made (`#hit<n % 64>`)
    pub hits_made: usize,
    /// Lane ai8: the follow (CAiSFollow::Tick up to its steps) of the AIs following the player
    pub follow: FollowFree,
    /// lane aistate2: ai::snooze_time (data_0066AFF0: InitAi's -2.0) and aiEnabled as the caller gives it each frame (the
    /// film's SetAiEnabled: `Film::ai_enabled`)
    pub snooze_time: f32,
    /// (lane ai7) this frame's pass already run (`snooze_pre`), ahead of the AIs' PreTicks
    pub snooze_ran: bool,
    /// lane aibody7: the snoozer's inputs this frame (`None`: not given -- the pass refuses its candidates)
    pub snooze_in: Option<Result<SnoozeIn, String>>,
    /// lane aibody7: the passes run, decided, and the SetSnoozing calls made (id = census, on)
    pub snooze_passes: [usize; 2],
    pub snooze_calls: Vec<(usize, bool)>,
    pub ai_enabled: bool,
    /// lane ai27: each AI's TargetView as this frame's ai_tick was handed it (the walk's ai::STATE reads the own target
    /// after the AIs' frames: the rush's SetTarget)
    pub views: Vec<Result<TargetView, String>>,
    /// Lane pworld12: the turrets and vehicles the load made (`sim::hookups::load`); `None`: not given -- the team
    /// valves stay unknown
    pub hookups: Option<Vec<Hookup>>,
    /// (lane n29) a LAN round's remote SEAL as RefreshTeamValves counts it (a live entity of m_list past the census):
    /// its team mask (its owner's persona's) while it stands; None once CZSealBody::Destroy took its team (or none)
    pub lan_remote: Option<u32>,
    /// (lane n35) a LAN round's client (not the session master): CMission::RefreshTeamValves returns at once there
    /// (fts_player.cpp: `m_bNetwork && !m_bSessionMaster`) -- its team valves are the host's game object's
    /// (RemoteGameUpdateCallback: aiteam_00 / aiteam_08 from the flags' counts), `player_valve_alive` untouched
    pub lan_client: bool,
    /// (lane n50) the squad's cry a member's death queued (`Mission::kill`), said by CSealUnit's tick at the next frame's
    /// start (`ai_tick`): the walk's SEALs and the sound.
    pub squad_cry: Option<(Vec<usize>, usize)>,
    /// (lane ai28) ScanTick's constants (with the look's: `scan.look`) -- `None`: the AIs' looks not carried -- and
    /// data_00650DD0, the scan's side every centred sweep flips (one for all SEALs; OVL2 data's word at the load)
    pub scan: Option<sim::scan::Consts>,
    pub scan_side: f32,
    /// (lane ai28) the looks' counts: PreTick's target look (pos, clear), the glances, ScanTick (ran, the body's
    /// SetLookDir, SetGoalDir(1), the timer's ClearLook, sweeps)
    pub look_counts: LookCounts,
    /// (lane n48) `ai_slice1`, the glance's round robin (`sim::glance::Slice`): made at the first frame as InitAi's
    /// Reset and the `ai_posttick` passes before frame 0 leave it ([`PRE_POSTTICKS`]); `Err` once a turn it depends
    /// on is not known (a refused awake AI in the window)
    pub slice1: Option<Result<sim::glance::Slice, String>>,
    /// (lane ai28) func_0060A5B0 asked this frame (the own target's m_last_pos from its entity: the caller's target lists)
    pub last_pos_updates: Vec<usize>,
    /// (lane aibody12) the reloads' pops (CAiSReload done), for the report
    pub reloads_done: u32,
    /// (lane aibody14) CSealCtrlAi::Tick's SHOTAT pushes made / refused (CanPushAiState false: the alert at m_724)
    pub shotat_pushes: u32,
    pub shotat_refused: u32,
    /// (lane n50) the SHOTAT pushes whose OnSignal(0) draws -- Random(0.05, 0.2)'s wait, then PlayAiSound(13)'s
    /// Chance(0.15) -- are still to be taken: CSealCtrlAi::Tick runs after every AI's PreTick (their looks, let-gos and
    /// gate chances), so they are drawn at the AI's Tick half (the viewer's `follow`), not in this pass (corpseC 1508:
    /// ours took AI 7's PreTick look draw for the wait, 0.061 s against the record's 0.127; the reaction 3 frames early).
    /// Only when no order anim is asked (the alert at GENERAL or above): that arm still draws here
    pub shotat_late: Vec<usize>,
    /// (lane aibody15) the order anims asked of the bodies (func_00571010 past its band test)
    pub order_anims: u32,
    /// (lane aibody15) the shot-at state's data, its pops, and what its Ticks asked of the bodies (the viewer's)
    pub shotat_k: Option<sim::shotat::Consts>,
    pub shotat_done: u32,
    pub shotat_fx: Vec<(usize, ShotFx)>,
}

/// (lane ai28) What the AIs' carried looks did.
#[derive(Clone, Debug, Default)]
pub struct LookCounts {
    pub target_pos: usize,
    pub target_clear: usize,
    pub glances: usize,
    pub scans: usize,
    pub scan_look_dirs: usize,
    pub scan_goal_dirs: usize,
    pub scan_clears: usize,
    pub draws: usize,
    /// (lane n48) func_00558640's looks on ai_slice1 (a direction rose)
    pub slice_looks: usize,
}

/// Lane pworld12: a turret or vehicle the mission's load made (CTurret::LoadTurrets / CVehicle::LoadVehicles), as
/// RefreshTeamValves counts it: its node's name, its team mask (the definition's, joined to 27 / 26), alive.
#[derive(Clone, Debug)]
pub struct Hookup {
    pub name: Vec<u8>,
    pub team: u32,
    pub turret: bool,
    pub alive: bool,
}

/// Lane ai8: what the follow reads of its master, the player (`Free::player_moved`), and each follower's state.
/// Lane ai22: what the target state reads of its AI's own target and kit, the viewer's (its target lists).
#[derive(Clone, Copy, Debug)]
pub struct TargetView {
    /// func_0060A850
    pub valid: bool,
    /// TargetHeld
    pub held: bool,
    /// GetTimeSinceLastSighting
    pub since: f32,
    /// the target's entity's m_posW
    pub pos: Option<[f32; 3]>,
    /// StayPut past the top (the target): a sniper rifle, or not a Navy SEAL in a region of kind 6
    pub stay_put: bool,
    /// m_718: `None` once func_00572240 may have written it (a round hit the AI: its take is not carried)
    pub m718: Option<f32>,
    /// lane ai24: the item in hand fires fully automatic (m_maxfiremode >= 3: SetSprayTimer acts); None: no item
    pub full_auto: Option<bool>,
    /// lane ai25: the own target's m_last_pos (CAiTarget at 0x58); None: no target held
    pub last_pos: Option<[f32; 3]>,
    /// lane ai27: the own target's entity as a SEAL (its index here); None: no entity
    pub seal: Option<usize>,
}

struct TargetHost<'a> {
    timer: f32,
    v: TargetView,
    maps: Option<&'a sim::aimap::AiMaps>,
    /// lane ai23: the plan's push -- the tunings, the SEAL's m_mapLocValid and m_posW; the plan pushed (the caller's
    /// to put on the target's own stack); func_005629B0 on the controller's path
    plan_c: Option<&'a sim::aipath::Consts>,
    here: Option<sim::aimap::Loc>,
    seal_pos: Option<[f32; 3]>,
    pushed: Option<sim::splan::Plan>,
    route_free: Option<bool>,
}

impl sim::starget::Host for TargetHost<'_> {
    fn stack_timer(&self) -> f32 {
        self.timer
    }
    fn target_valid(&self) -> bool {
        self.v.valid
    }
    fn target_held(&self) -> bool {
        self.v.held
    }
    fn since_sighting(&self) -> f32 {
        self.v.since
    }
    fn target_pos(&self) -> Option<[f32; 3]> {
        self.v.pos
    }
    fn stay_put(&mut self) -> Result<bool, String> {
        Ok(self.v.stay_put)
    }
    fn on_maps(&mut self, pos: [f32; 3]) -> Result<bool, String> {
        Ok(self.maps.ok_or("the AI maps")?.location(pos).is_some())
    }
    fn m718(&self) -> Result<f32, String> {
        self.v.m718.ok_or_else(|| "m_718: func_00572240's take (a round hit the AI) not carried".into())
    }
    /// lane ai23: func_005F0B30 / func_005F0990 (ai, pos, 5, 2, 2): func_005F0CD0's cell, then the plan pushed on the
    /// target's own stack (empty: CanPush's mask all ones) with the hide planner
    fn push_plan(&mut self, hide: bool, pos: [f32; 3]) -> Result<bool, String> {
        let c = self.plan_c.ok_or("the planners' tunings (OVL2) not read")?;
        let maps = self.maps.ok_or("the AI maps")?;
        let here = self.here.ok_or("func_005F0CD0: the SEAL's m_mapLocValid never found")?;
        let sp = self.seal_pos.ok_or("func_005F0CD0: the SEAL's m_posW (its body not ticked)")?;
        let Some(cell) = sim::splan::cell_for(c, maps, here, sp, pos)? else { return Ok(false) };
        let mut plan = sim::splan::Plan::begin(None)?;
        sim::splan::hide_plan(c, maps, &mut plan, cell, hide, 5, 2, 2);
        self.pushed = Some(plan);
        Ok(true)
    }
    fn drop_alert(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn path_free(&mut self) -> Result<bool, String> {
        self.route_free.ok_or_else(|| "func_005629B0: the controller's path words not made".into())
    }
}

/// AI_STATE_SHOTAT (ai_states.h)
const SHOTAT: i32 = sim::stack::SHOTAT;

/// Lane aibody14: what the shot-at state's push (CAiSShotAt::OnSignal(0)) reads of its AI -- the controller's stance
/// (the follower's words), GetAiAware, the stack's clock, the mission's rand; the order anim is refused by name.
struct ShotHost<'a> {
    stance: i32,
    aware: u8,
    timer: f32,
    rand: &'a mut dyn FnMut() -> i32,
    /// (lane aibody15) func_00571010(ai, func_00609530(0), 2, 11) asked: func_00609530's draw, the band
    order: Option<(Option<i32>, i32)>,
}

impl sim::shotat::Host for ShotHost<'_> {
    fn rand(&mut self, _: sim::shotat::Draw) -> i32 {
        (self.rand)()
    }
    fn stack_timer(&self) -> f32 {
        self.timer
    }
    fn stance(&self) -> i32 {
        self.stance
    }
    fn aware(&self) -> u8 {
        self.aware
    }
    fn m26c(&self) -> u8 {
        0
    }
    fn fleeing(&self) -> bool {
        false
    }
    fn underfire(&self) -> f32 {
        0.0
    }
    fn underfire_move(&self) -> f32 {
        0.0
    }
    fn has_goal(&self) -> bool {
        false
    }
    fn seal_pos(&self) -> [f32; 3] {
        [0.0; 3]
    }
    /// (lane aibody15) func_00609530(0)'s `rand() % 5` drawn here (list 0 holds five), func_00571010's band test (level 2)
    /// by the caller, func_00571150 on the body by the host
    fn order_anim(&mut self) -> Result<(), String> {
        let d = (self.rand)();
        self.order = Some((Some(d), self.aware as i32));
        Ok(())
    }
    fn play_ai_sound(&mut self, _: i32, _: f32, _: i32) -> Result<(), String> {
        Err("PlayAiSound: not asked by the push".into())
    }
    fn dive_may(&mut self) -> Result<bool, String> {
        Err("func_00584B00: not asked by the push".into())
    }
    fn dive(&mut self) -> Result<(), String> {
        Err("func_0057E540: not asked by the push".into())
    }
    fn set_spray_timer(&mut self, _: f32) -> Result<(), String> {
        Err("SetSprayTimer: not asked by the push".into())
    }
    fn set_ai_aware(&mut self, _: u8, _: Option<[f32; 3]>, _: f32) -> Result<(), String> {
        Err("SetAiAware: not asked by the push".into())
    }
    fn set_look_pos(&mut self, _: u8, _: [f32; 3]) -> Result<bool, String> {
        Err("SetLookPosW: not asked by the push".into())
    }
    fn look_flags_timer(&mut self, _: u32, _: u8, _: f32) -> Result<(), String> {
        Err("ModifyLookFlags: not asked by the push".into())
    }
    fn clear_look(&mut self, _: u8) -> Result<(), String> {
        Err("ClearLook: not asked by the push".into())
    }
    fn speed(&mut self, _: f32) -> Result<(), String> {
        Err("func_00570F90: not asked by the push".into())
    }
    fn change_stance_delayed(&mut self, _: i32, _: i32, _: f32) -> Result<(), String> {
        Err("ChangeStanceDelayed: not asked by the push".into())
    }
    fn set_stance_delayed(&mut self, _: i32, _: f32) -> Result<(), String> {
        Err("SetStanceDelayed: not asked by the push".into())
    }
    fn on_maps(&mut self, _: [f32; 3]) -> Result<bool, String> {
        Err("GetLocation: not asked by the push".into())
    }
    fn push_hide_plan(&mut self, _: [f32; 3]) -> Result<(), String> {
        Err("func_005F0B30: not asked by the push".into())
    }
    fn step_away(&mut self, _: [f32; 3]) -> Result<Option<[f32; 3]>, String> {
        Err("func_00559580: not asked by the push".into())
    }
    fn set_goal_pos(&mut self, _: u8, _: [f32; 3], _: f32) -> Result<bool, String> {
        Err("SetGoalPos: not asked by the push".into())
    }
    fn set_goal_dir(&mut self, _: u8, _: [f32; 3], _: bool) -> Result<(), String> {
        Err("SetGoalDir: not asked by the push".into())
    }
    fn set_ai_mode(&mut self, _: u8) -> Result<(), String> {
        Err("SetAiMode: not asked by the push".into())
    }
    fn set_ai_bit2(&mut self, _: bool) -> Result<(), String> {
        Err("SetAiBit2: not asked by the push".into())
    }
}

/// (lane aibody15) What the shot-at state's Tick does to its body, for the viewer: the sound 72's AI event (func_0055FEE0's
/// AIE_UNKNOWN voice at m_posW), SetSprayTimer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShotFx {
    Voice,
    /// SetAiAware(DIRECTION, pos)'s SetAiEvent(10, 3.0, pos) below SPECIFIC: the AI's own event
    Event10([f32; 3]),
}

/// (lane aibody15) What CAiSShotAt::Tick reads of and does to its AI -- the controller's words (the follower's stance and
/// path words, the goal, the look), the body as its last tick left it, the maps and the planners' tunings.
struct ShotTickHost<'a> {
    fo: &'a mut sim::followai::Follower,
    k: &'a mut sim::aitask::Ctl,
    c: &'a sim::aitask::Consts,
    sk: sim::shotat::Consts,
    body: Option<sim::followai::Body>,
    maps: Option<&'a sim::aimap::AiMaps>,
    plan_c: Option<&'a (sim::aipath::Consts, sim::hide::Consts)>,
    navy: bool,
    top: Option<bool>,
    delay: Option<f32>,
    rand: &'a mut dyn FnMut() -> i32,
    lk: Option<&'a sim::goal::LookConsts>,
    counts: &'a mut LookCounts,
    pushed: Option<sim::splan::Plan>,
    fx: Vec<ShotFx>,
    full_auto: Option<bool>,
    /// (lane n48) the AI's census place (PlayAt's queue)
    census: usize,
    /// the SEAL's team mask after the load (SetAiBit2's test)
    team: u32,
}

impl ShotTickHost<'_> {
    fn look(&mut self, look: i32, op: sim::goal::LookOp) -> Result<bool, String> {
        let lk = self.lk.ok_or("the look's constants not read")?;
        let mut n = 0usize;
        let rand = &mut *self.rand;
        let mut rd = || {
            n += 1;
            rand()
        };
        let r = self.k.look_call(lk, look, &op, &mut rd);
        self.counts.draws += n;
        r
    }
}

impl sim::shotat::Host for ShotTickHost<'_> {
    fn rand(&mut self, _: sim::shotat::Draw) -> i32 {
        (self.rand)()
    }
    fn stack_timer(&self) -> f32 {
        self.k.stack_timer
    }
    fn stance(&self) -> i32 {
        self.fo.stance
    }
    fn aware(&self) -> u8 {
        self.k.aware.band()
    }
    /// m_26c: 4 has no writer offline (the constructor's 0, a Navy SEAL's 1-3 by name): read only against 4
    fn m26c(&self) -> u8 {
        0
    }
    fn fleeing(&self) -> bool {
        self.k.fleeing
    }
    fn underfire(&self) -> f32 {
        self.k.underfire.value
    }
    fn underfire_move(&self) -> f32 {
        self.sk.moves
    }
    fn has_goal(&self) -> bool {
        self.k.goal.dir_valid || self.k.goal.pos_valid
    }
    fn seal_pos(&self) -> [f32; 3] {
        self.body.as_ref().map_or([0.0; 3], |b| b.pos)
    }
    fn order_anim(&mut self) -> Result<(), String> {
        Err("func_00571010: not asked by the Tick".into())
    }
    /// CSealCtrlAi::PlayAiSound(72, 0.25, AIE_UNKNOWN) (seal_ai.cpp 0x56...): the gap data_0066AE80[72] is InitAi's memset 0
    /// (no writer), Chance(0.25)'s draw; played by a living SEAL, PlayAt queues the sound (not modelled) and, not a Navy
    /// SEAL, func_0055FEE0 makes the AIE_VOICE event at m_posW (the viewer's, as EnemyCallout's)
    fn play_ai_sound(&mut self, sound: i32, chance: f32, event: i32) -> Result<(), String> {
        if sound != 72 || event != 0 {
            return Err(format!("PlayAiSound({sound}, {chance}, {event}): not the reaction's"));
        }
        let ok = if chance < 1.0 { 4.656_613e-10f32 * (self.rand)() as f32 <= chance } else { true };
        if ok {
            // (lane n48) PlayAt: the voice queued, from no point for a Navy SEAL
            let at = if self.navy { None } else { Some(self.body.as_ref().ok_or("PlayAiSound(72): the SEAL's m_posW (its body not ticked)")?.pos) };
            crate::vocal::play_at(self.census, 72, at);
        }
        if ok && !self.navy {
            self.fx.push(ShotFx::Voice);
        }
        Ok(())
    }
    /// func_00584B00: its speed test (m_velM at 30 or more: the body's velocity's length) alone is computed; a SEAL
    /// moving that fast needs the rest (the blend, the water, func_00589900)
    fn dive_may(&mut self) -> Result<bool, String> {
        let v = self.body.as_ref().ok_or("func_00584B00: the SEAL's body not ticked")?.vel;
        let s = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
        if s < 899.0 {
            Ok(false)
        } else {
            Err("func_00584B00: moving at 30 or more (its blend, water and func_00589900 tests not written live)".into())
        }
    }
    fn dive(&mut self) -> Result<(), String> {
        Err("func_0057E540 (the AI's dive) not written live".into())
    }
    /// SetSprayTimer: nothing in mode 2, with nothing in hand or an item that cannot fire fully automatic; the body's and
    /// the attack words' part the viewer's (as the pursuit's)
    fn set_spray_timer(&mut self, t: f32) -> Result<(), String> {
        if self.k.mode == 2 || !self.full_auto.ok_or("SetSprayTimer: the item in hand's full-auto not known")? {
            return Ok(());
        }
        self.k.effects.push(sim::aitask::Effect::Spray(t));
        Ok(())
    }
    /// SetAiAware(aware, point, time) on the controller's alertness (the point is the alert's place: not read after)
    fn set_ai_aware(&mut self, aware: u8, point: Option<[f32; 3]>, time: f32) -> Result<(), String> {
        // (seal_ai.cpp 0x561110) a point at DIRECTION below SPECIFIC: SetAiEvent(10, 3.0, point) first
        if let Some(p) = point
            && aware == sim::aware::DIRECTION
            && self.k.aware.band() < sim::aware::SPECIFIC
        {
            self.fx.push(ShotFx::Event10(p));
        }
        let who = sim::aware::Who { asleep15: false, alive: true };
        self.k.aware.set_band(who, aware, time, self.navy, self.delay).map_err(|e| e.to_string())
    }
    fn set_look_pos(&mut self, mode: u8, pos: [f32; 3]) -> Result<bool, String> {
        let at = self.body.as_ref().map(|b| b.pos).ok_or("SetLookPosW: the SEAL's place (no body)")?;
        self.look(mode as i32, sim::goal::LookOp::Pos { pos, at })
    }
    /// ModifyLookFlags(1, 6) -- set 1, clear 6 (the trait's `mode` is the clear mask) -- and SetLookTimer
    fn look_flags_timer(&mut self, set: u32, clear: u8, t: f32) -> Result<(), String> {
        self.look(-1, sim::goal::LookOp::Modify { set, clear: clear as u32 })?;
        self.look(-1, sim::goal::LookOp::Timer(t))?;
        Ok(())
    }
    fn clear_look(&mut self, mode: u8) -> Result<(), String> {
        self.look(mode as i32, sim::goal::LookOp::Clear).map(|_| ())
    }
    fn speed(&mut self, t: f32) -> Result<(), String> {
        if !self.k.speed_factor(self.c, t) {
            return Err("func_00570F90: the speed's constants not read".into());
        }
        self.fo.speed = self.k.speed;
        Ok(())
    }
    /// CSealCtrlAi::ChangeStanceDelayed (OVL2 0x563050) on the controller's words
    fn change_stance_delayed(&mut self, from: i32, to: i32, delay: f32) -> Result<(), String> {
        if self.fo.stance == from || self.fo.asked == from {
            let d = if delay == -1.0 { 0.25 + (1.2f32 - 0.25) * (4.656_613e-10f32 * (self.rand)() as f32) } else { delay };
            self.fo.asked = to;
            self.fo.m280 = d;
        }
        Ok(())
    }
    /// CSealCtrlAi::SetStanceDelayed (OVL2) on the controller's words
    fn set_stance_delayed(&mut self, stance: i32, delay: f32) -> Result<(), String> {
        if stance != self.fo.asked {
            let d = if delay == -1.0 { 0.25 + (1.2f32 - 0.25) * (4.656_613e-10f32 * (self.rand)() as f32) } else { delay };
            self.fo.asked = stance;
            self.fo.m280 = d;
        }
        Ok(())
    }
    fn on_maps(&mut self, pos: [f32; 3]) -> Result<bool, String> {
        Ok(self.maps.ok_or("the AI maps")?.location(pos).is_some())
    }
    /// func_005F0B30(ai, pos, 5, 3, 4): func_005F0CD0's cell, then the plan pushed on the state's own (empty) stack with the
    /// hide planner, the covered state's kind 3 and step 4 (as the target's, lane ai23)
    fn push_hide_plan(&mut self, pos: [f32; 3]) -> Result<(), String> {
        let (c, _) = self.plan_c.ok_or("the planners' tunings (OVL2) not read")?;
        let maps = self.maps.ok_or("the AI maps")?;
        let here = self.fo.here.ok_or("func_005F0CD0: the SEAL's m_mapLocValid never found")?;
        let sp = self.body.as_ref().map(|b| b.pos).ok_or("func_005F0CD0: the SEAL's m_posW (its body not ticked)")?;
        let Some(cell) = sim::splan::cell_for(c, maps, here, sp, pos)? else { return Ok(()) };
        let mut plan = sim::splan::Plan::begin(None)?;
        sim::splan::hide_plan(c, maps, &mut plan, cell, true, 5, 3, 4);
        self.pushed = Some(plan);
        Ok(())
    }
    /// step 4's search (held by shotat_record on the records' cells): func_00559580 from m_mapLocValid (mask 0x40000, n
    /// 10), up to three traversable cells along its direction, the last one's centre
    fn step_away(&mut self, dir: [f32; 3]) -> Result<Option<[f32; 3]>, String> {
        use sim::aimap::{AiMaps, Map};
        let maps = self.maps.ok_or("the AI maps")?;
        let (_, hc) = self.plan_c.ok_or("the hide's tunings (OVL2) not read")?;
        let mut loc = self.fo.here.ok_or("func_00559580: the SEAL's m_mapLocValid never found")?;
        let Some(map) = maps.map(loc.map) else { return Ok(None) };
        let Some((d, _, _)) = sim::hide::best_dir(maps, loc, Some(dir), 0x40000, 10, hc.order, hc.slack)? else {
            return Ok(None);
        };
        let mut found = false;
        for _ in 0..3 {
            match map.neighbor(loc, d) {
                Some((next, cell)) if Map::traversable(cell) => {
                    found = true;
                    loc = next;
                }
                _ => break,
            }
        }
        Ok(if found { AiMaps::cell_center(maps, loc) } else { None })
    }
    fn set_goal_pos(&mut self, ty: u8, pos: [f32; 3], tol: f32) -> Result<bool, String> {
        Ok(sim::goal::set_goal_pos(&mut self.k.goal, ty as i32, Some(pos), tol))
    }
    fn set_goal_dir(&mut self, ty: u8, dir: [f32; 3], flag: bool) -> Result<(), String> {
        sim::goal::set_goal_dir(&mut self.k.goal, ty as i32, Some(dir), flag, [0.0, 0.0]);
        Ok(())
    }
    fn set_ai_mode(&mut self, mode: u8) -> Result<(), String> {
        self.k.set_ai_mode(self.c, mode, self.top);
        Ok(())
    }
    fn set_ai_bit2(&mut self, on: bool) -> Result<(), String> {
        self.fo.bit2 = Some(if std::env::var_os("N50_BIT2_RAW").is_some() { on } else { sim::aitask::ai_bit2(on, self.team) });
        Ok(())
    }
    /// (lane n50) m_718 is m_underfire's m_value (zseal.h: `CAiDecay m_underfire; // 0x718`): the pop zeroes it, its goal
    /// kept. Was a no-op: corpseC's able2 left SHOTAT at 1603 with ~2.05 still under fire and CSealCtrlAi::Tick pushed
    /// SHOTAT again at once (past data_0064FDE8's 1.5), every few frames; the record pushes none until 1633's new take.
    /// Control N50_KEEP_718=1
    fn clear_718(&mut self) {
        if std::env::var_os("N50_KEEP_718").is_none() {
            self.k.underfire.value = 0.0;
        }
    }
}

/// Lane aibody12: what the reload state reads of and does to its AI -- the controller's stance words (the follower's),
/// the own target's view, the hide plan's push (as the target's), the body's side as effects (SetWeaponState(2),
/// CZKit::Reload: the viewer's, before the body's next tick).
struct ReloadHost<'a> {
    fo: &'a mut sim::followai::Follower,
    k: &'a mut sim::aitask::Ctl,
    v: TargetView,
    maps: Option<&'a sim::aimap::AiMaps>,
    plan_c: Option<&'a sim::aipath::Consts>,
    seal_pos: Option<[f32; 3]>,
    pushed: Option<sim::splan::Plan>,
    rand: &'a mut dyn FnMut() -> i32,
    /// (lane n48) the AI's census place and m_navyseal (PlayAt's queue)
    census: usize,
    navy: bool,
}

impl sim::sreload::Host for ReloadHost<'_> {
    fn weapon_down(&mut self) -> Result<(), String> {
        self.k.effects.push(sim::aitask::Effect::WeaponState(2));
        Ok(())
    }
    fn stance(&self) -> Result<i32, String> {
        Ok(self.fo.stance)
    }
    fn chance(&mut self, odds: f32) -> bool {
        let r = 4.656_613e-10f32 * (self.rand)() as f32;
        0.0f32 + 1.0f32 * r <= odds
    }
    fn target_valid(&self) -> bool {
        self.v.valid
    }
    fn target_pos(&self) -> Option<[f32; 3]> {
        self.v.pos
    }
    /// func_005F0B30(ai, pos, 5, -1, -1): func_005F0CD0's cell, then the plan pushed on the reload's own (empty) stack
    /// with the hide planner -- as the target's (lane ai23), its covered state's kind and step none
    fn push_hide_plan(&mut self, pos: Option<[f32; 3]>) -> Result<bool, String> {
        let pos = pos.ok_or("func_005F0B30: a null point (the target's entity gone)")?;
        let c = self.plan_c.ok_or("the planners' tunings (OVL2) not read")?;
        let maps = self.maps.ok_or("the AI maps")?;
        let here = self.fo.here.ok_or("func_005F0CD0: the SEAL's m_mapLocValid never found")?;
        let sp = self.seal_pos.ok_or("func_005F0CD0: the SEAL's m_posW (its body not ticked)")?;
        let Some(cell) = sim::splan::cell_for(c, maps, here, sp, pos)? else { return Ok(false) };
        let mut plan = sim::splan::Plan::begin(None)?;
        sim::splan::hide_plan(c, maps, &mut plan, cell, true, 5, -1, -1);
        self.pushed = Some(plan);
        Ok(true)
    }
    /// PlayAiSound(68, 1.0, AIE_NONE): the gap data_0066AE80[68] is InitAi's memset 0 (no writer), the chance 1 draws
    /// nothing, PlayAt queues the sound (`crate::vocal`: from no point for a Navy SEAL), no event
    fn shout(&mut self) -> Result<(), String> {
        let at = if self.navy { None } else { Some(self.seal_pos.ok_or("PlayAiSound(68): the SEAL's m_posW (its body not ticked)")?) };
        crate::vocal::play_at(self.census, 68, at);
        Ok(())
    }
    fn kit_reload(&mut self) -> Result<(), String> {
        self.k.effects.push(sim::aitask::Effect::KitReload);
        Ok(())
    }
    /// CSealCtrlAi::ChangeStanceDelayed (OVL2 0x563050) on the controller's words
    fn change_stance_delayed(&mut self, from: i32, to: i32) -> Result<(), String> {
        if self.fo.stance == from || self.fo.asked == from {
            let r = 4.656_613e-10f32 * (self.rand)() as f32;
            self.fo.m280 = 0.25 + (1.2f32 - 0.25) * r;
            self.fo.asked = to;
        }
        Ok(())
    }
}

/// Lane ai23: what the plan's Tick does to its AI -- the controller's path words (`Follower`) and the controller.
struct PlanHost<'a> {
    fo: &'a mut sim::followai::Follower,
    k: &'a mut sim::aitask::Ctl,
    c: &'a sim::aitask::Consts,
    /// func_0054F6E0 (the SEAL on top of something) for SetAiMode, the body's
    top: bool,
    /// the SEAL's team mask (SetAiBit2's test)
    team: u32,
}

impl sim::splan::Host for PlanHost<'_> {
    fn copy_plan(&mut self, plan: &sim::aipath::Path) -> Result<bool, String> {
        let ok = self.fo.path.copy_plan(plan);
        if ok {
            self.k.set_ai_mode(self.c, 3, Some(self.top));
        }
        Ok(ok)
    }
    fn hold(&mut self, speed: f32, bit2: bool, bit3: bool, range: f32) -> Result<(), String> {
        self.k.set_ai_mode(self.c, 3, Some(self.top));
        if !self.k.speed_factor(self.c, speed) {
            return Err("func_00570F90: the speed's constants not read".into());
        }
        self.fo.speed = self.k.speed;
        self.fo.bit2 = Some(if std::env::var_os("N50_BIT2_RAW").is_some() { bit2 } else { sim::aitask::ai_bit2(bit2, self.team) });
        if bit3 {
            return Err("the plan's hold: m_aibit3 set (the mover keeps it false)".into());
        }
        // func_005621F0: m_pathTolerance
        self.fo.leg.path_tolerance = range;
        Ok(())
    }
    fn route_free(&mut self) -> Result<bool, String> {
        Ok(sim::gotoai::path_free(&self.fo.path))
    }
}

/// Lane ai24: what the pursuit's Tick does to its AI -- the controller, the mover's path and stance words, the maps.
struct PursueHost<'a> {
    k: &'a mut sim::aitask::Ctl,
    c: &'a sim::aitask::Consts,
    v: TargetView,
    maps: &'a sim::aimap::AiMaps,
    plan: &'a sim::aipath::Consts,
    follow: &'a mut FollowFree,
    i: usize,
    top: Option<bool>,
    rand: &'a mut dyn FnMut() -> i32,
    /// (lane ai28) the look's constants (`None`: the look refuses), its counts, and func_0060A5B0 asked
    lk: Option<&'a sim::goal::LookConsts>,
    counts: &'a mut LookCounts,
    last_pos_update: bool,
    /// the SEAL's team mask after the load (SetAiBit2's test)
    team: u32,
}

impl PursueHost<'_> {
    fn fo(&mut self) -> Result<&mut sim::followai::Follower, String> {
        if !self.follow.followers.contains_key(&self.i) {
            let pos = self.follow.bodies.get(&self.i).map(|b| b.pos).ok_or("the pursuit: the SEAL's body not ticked")?;
            self.follow.followers.insert(self.i, sim::gotoai::mover(self.maps.location(pos)));
        }
        Ok(self.follow.followers.get_mut(&self.i).unwrap())
    }
}

impl sim::pursue::Host for PursueHost<'_> {
    fn stack_timer(&self) -> f32 {
        self.k.stack_timer
    }
    fn target_valid(&self) -> bool {
        self.v.valid
    }
    fn held(&self) -> bool {
        self.v.held
    }
    fn underfire(&self) -> Result<f32, String> {
        self.v.m718.ok_or_else(|| "m_underfire: func_00572240's take (a round hit the AI) not carried".into())
    }
    fn target_pos(&self) -> Result<[f32; 3], String> {
        self.v.pos.ok_or_else(|| "the pursuit: the target's entity (none)".into())
    }
    fn search(&mut self, pos: [f32; 3], look: bool) -> Result<(Option<sim::aimap::Loc>, i32), String> {
        let here = self.fo()?.here.ok_or("func_0055F7F0 / F940: the SEAL's m_mapLocValid never found")?;
        Ok(sim::pursue::search(self.maps, here, pos, sim::pursue::SEARCH_RADIUS, look))
    }
    fn set_route(&mut self, cell: sim::aimap::Loc) -> Result<bool, String> {
        let occ = self.follow.occupied.clone();
        let occupied = move |l: sim::aimap::Loc| occ.contains(&l);
        let w = sim::aipath::World { maps: self.maps, occupied: &occupied };
        let plan = self.plan;
        let fo = self.fo()?;
        let ok = sim::gotoai::set_route(plan, &w, fo, &[cell], sim::gotoai::enemy_route_type(false))?;
        if ok {
            self.k.set_ai_mode(self.c, 3, self.top);
        }
        Ok(ok)
    }
    fn set_ai_mode(&mut self, mode: u8) -> Result<(), String> {
        self.k.set_ai_mode(self.c, mode, self.top);
        Ok(())
    }
    fn set_desired_stance(&mut self, stance: i32, _delay: f32) -> Result<(), String> {
        // SetDesiredStance(stance, delay, false): only prone (the peek none) or a held target
        if stance == 2 {
            self.k.effects.push(sim::aitask::Effect::BodyStance { state: None, peek: 2 });
        } else if self.v.held {
            return Err("SetDesiredStance(side, delay) on a held target: the body's stance timer (m_stance_timer) not carried".into());
        }
        Ok(())
    }
    fn stance(&self) -> Result<i32, String> {
        self.follow.followers.get(&self.i).map(|f| f.stance).ok_or_else(|| "the controller's m_stance (no mover words)".into())
    }
    fn set_stance(&mut self, stance: i32) -> Result<(), String> {
        // SetStance: m_stance_asked, m_280 0, DoSetStance (as TaskHost::ai_stance)
        let fo = self.fo()?;
        if stance == 2 && fo.stance != 2 {
            return Err("SetStance(PRONE): DoSetStance's func_00562C80 (the room to lie down) not given here".into());
        }
        let state = (fo.stance != stance && matches!(stance, 0 | 1)).then_some(stance);
        fo.stance = stance;
        fo.asked = -1;
        fo.m280 = 0.0;
        if let Some(st) = state {
            self.k.effects.push(sim::aitask::Effect::BodyState(st));
        }
        Ok(())
    }
    fn speed(&mut self, speed: f32) -> Result<(), String> {
        if !self.k.speed_factor(self.c, speed) {
            return Err("func_00570F90: the speed's constants not read".into());
        }
        let sp = self.k.speed;
        self.fo()?.speed = sp;
        Ok(())
    }
    fn set_bit2(&mut self, b: bool) -> Result<(), String> {
        let b = if std::env::var_os("N50_BIT2_RAW").is_some() { b } else { sim::aitask::ai_bit2(b, self.team) };
        self.fo()?.bit2 = Some(b);
        Ok(())
    }
    fn spray(&mut self, t: f32) -> Result<(), String> {
        // SetSprayTimer: nothing in mode 2, with nothing in hand, or an item that cannot fire fully automatic; else the
        // body's and the attack words' part (the viewer's)
        if self.k.mode == 2 || self.v.full_auto != Some(true) {
            return Ok(());
        }
        self.k.effects.push(sim::aitask::Effect::Spray(t));
        Ok(())
    }
    fn path_free(&mut self) -> Result<bool, String> {
        Ok(sim::gotoai::path_free(&self.fo()?.path))
    }
    /// (lane aibody12) the body's m_desiredStance as its last tick left it (the viewer's follow body)
    fn desired_stance(&self) -> Result<i32, String> {
        self.follow.bodies.get(&self.i).and_then(|b| b.desired_stance).ok_or_else(|| "the SEAL's m_desiredStance (the body's, the viewer's) not handed to the pursuit".into())
    }
    // (lane ai25) steps 5-7's reads that are carried; the look (m_look_*), m_mapLocValid, the path's search limit
    // and status and func_0060A5B0's write are the trait's refusals
    fn last_pos(&self) -> Result<[f32; 3], String> {
        self.v.last_pos.ok_or_else(|| "the own target's m_last_pos: no target held".to_string())
    }
    fn location(&self, pos: [f32; 3]) -> Result<Option<sim::aimap::Loc>, String> {
        Ok(self.maps.location(pos))
    }
    fn rand(&mut self) -> i32 {
        (self.rand)()
    }
    // (lane ai28) the look on the controller's carried words; m_mapLocValid, the path's limit and status; func_0060A5B0
    fn look(&mut self, call: sim::pursue::LookCall) -> Result<bool, String> {
        use sim::goal::LookOp;
        use sim::pursue::LookCall as C;
        let lk = self.lk.ok_or("the look's constants not read")?;
        let (look, op) = match call {
            C::PosW(l, pos) => {
                let at = self.follow.bodies.get(&self.i).map(|b| b.pos).ok_or("SetLookPosW: the SEAL's place (no body)")?;
                (l, LookOp::Pos { pos, at })
            }
            C::DirR(l, dir, exact) => (l, LookOp::DirR { dir, exact }),
            C::Clear(l) => (l, LookOp::Clear),
            C::ScanAngle(a) => (-1, LookOp::ScanAngle(a)),
            C::ScanRate(r) => (-1, LookOp::ScanRate(r)),
            C::Flags(f) => (-1, LookOp::Flags(f)),
            C::Modify(set, clear) => (-1, LookOp::Modify { set, clear }),
            C::Timer(t) => (-1, LookOp::Timer(t)),
        };
        let mut n = 0usize;
        let rand = &mut *self.rand;
        let mut rd = || {
            n += 1;
            rand()
        };
        let r = self.k.look_call(lk, look, &op, &mut rd);
        self.counts.draws += n;
        r
    }
    fn look_mode(&self) -> Result<i32, String> {
        self.k.look.map(|l| l.mode as i32).ok_or_else(|| "the AI's look (CSealCtrl's m_look_*) not carried".to_string())
    }
    fn same_cell(&self, cell: sim::aimap::Loc) -> Result<bool, String> {
        // SameCell (seal_ai.cpp's inline): x and y alike
        let here = self.follow.followers.get(&self.i).and_then(|f| f.here).ok_or("the SEAL's m_mapLocValid never found")?;
        Ok(cell.x == here.x && cell.y == here.y)
    }
    fn set_search_limit(&mut self, v: u32) -> Result<(), String> {
        self.fo()?.path.search_limit = v;
        Ok(())
    }
    fn path_status(&self) -> Result<i8, String> {
        // func_00562960: 0 in path states 1-3 or a held 4 (func_005629B0 false), else m_status
        let fo = self.follow.followers.get(&self.i).ok_or("func_00562960: the SEAL's path words not made")?;
        Ok(if sim::gotoai::path_free(&fo.path) { fo.path.status as i8 } else { 0 })
    }
    fn update_last_pos(&mut self) -> Result<(), String> {
        // func_0060A5B0: m_last_pos = the target entity's m_posW (none: nothing) -- the own target's words are the
        // target lists' (the caller writes them back: `Free::last_pos_updates`)
        if let Some(p) = self.v.pos {
            self.v.last_pos = Some(p);
            self.last_pos_update = true;
        }
        Ok(())
    }
}

/// Lane ai27: what the rush's Tick reads of and does to its AI -- the controller, the mover's path words, the SEALs (the
/// player's place, row 0, stance and m_inside as its tick left them), the plan pushed on its own stack.
struct RushHost<'a> {
    k: &'a mut sim::aitask::Ctl,
    c: &'a sim::aitask::Consts,
    v: TargetView,
    maps: &'a sim::aimap::AiMaps,
    follow: &'a mut FollowFree,
    seals: &'a [FreeSeal],
    i: usize,
    top: Option<bool>,
    rand: &'a mut dyn FnMut() -> i32,
    /// the plan pushed (the caller puts it on the rush's own stack) and whether PURSUE was pushed
    pushed: Option<sim::splan::Plan>,
    pursue: bool,
}

impl RushHost<'_> {
    fn fo(&mut self) -> Result<&mut sim::followai::Follower, String> {
        if !self.follow.followers.contains_key(&self.i) {
            let pos = self.follow.bodies.get(&self.i).map(|b| b.pos).ok_or("the rush: the SEAL's body not ticked")?;
            self.follow.followers.insert(self.i, sim::gotoai::mover(self.maps.location(pos)));
        }
        Ok(self.follow.followers.get_mut(&self.i).unwrap())
    }
    fn world_drop(&mut self) -> Result<(), String> {
        let occ = self.follow.occupied.clone();
        let occupied = move |l: sim::aimap::Loc| occ.contains(&l);
        let w = sim::aipath::World { maps: self.maps, occupied: &occupied };
        let maps = self.maps;
        let _ = maps;
        let fo = self.fo()?;
        sim::gotoai::drop_route(&w, fo)?;
        Ok(())
    }
}

impl sim::rush::Host for RushHost<'_> {
    fn seal(&self, id: u32) -> Result<Option<sim::rush::TargetSeal>, String> {
        let Some(s) = self.seals.get(id as usize) else { return Ok(None) };
        if !s.player {
            // (lane aibody16) an AI SEAL: its driven body's place, row 0, state and m_inside, its m_mapLocValid carried
            let id = id as usize;
            let pos = self.follow.bodies.get(&id).map(|b| b.pos).ok_or("the rush's AI SEAL target: its body not ticked")?;
            let (row0, stance, inside) = *self.follow.ai_more.get(&id).ok_or("the rush's AI SEAL target: its body's row 0 / stance not kept")?;
            let inside = inside.ok_or("the rush's AI SEAL target: its m_inside (not kept until its ground's flag-26 stand)")?;
            let loc = *self.follow.ai_valid.get(&id).ok_or("the rush's AI SEAL target: its m_mapLocValid never found (the creation's invalid cell)")?;
            return Ok(Some(sim::rush::TargetSeal { alive: s.alive, team: s.team, loc, pos, prone: stance == 2, inside, heading: row0 }));
        }
        let (pos, _, _) = self.follow.master.ok_or("the rush: the player's m_posW not yet kept")?;
        let loc = self.follow.valid.ok_or("the rush: the player's m_mapLocValid (the creation's invalid cell)")?;
        let (row0, stance, inside) = self.follow.player_more.ok_or("the rush: the player's row 0 / stance not yet kept")?;
        let inside = inside.ok_or("the rush: the player's m_inside (not kept until its ground's flag-26 stand)")?;
        Ok(Some(sim::rush::TargetSeal { alive: s.alive, team: s.team, loc, pos, prone: stance == 2, inside, heading: row0 }))
    }
    fn own_target(&self) -> Result<Option<u32>, String> {
        Ok(self.v.seal.map(|s| s as u32))
    }
    fn target_gone(&self) -> Result<bool, String> {
        Ok(if self.v.valid { if self.v.held { false } else { self.v.since > sim::starget::SIGHT_LOST } } else { true })
    }
    fn target_held(&self) -> Result<bool, String> {
        Ok(self.v.held)
    }
    fn set_own_target(&mut self, _id: u32) -> Result<(), String> {
        Err("func_005668F0 (the rush's target made the own target: the lists' CAiTarget written) not carried".into())
    }
    fn me(&self) -> Result<(u32, sim::aimap::Loc, [f32; 3]), String> {
        let team = self.seals.get(self.i).map(|s| s.team).ok_or("the rush: the SEAL")?;
        let fo = self.follow.followers.get(&self.i).ok_or("the rush: the controller's path words not made")?;
        let here = fo.here.ok_or("the rush: the SEAL's m_mapLocValid never found")?;
        let pos = self.follow.bodies.get(&self.i).map(|b| b.pos).ok_or("the rush: the SEAL's body not ticked")?;
        Ok((team, here, pos))
    }
    fn stack_timer(&self) -> f32 {
        self.k.stack_timer
    }
    fn shout(&mut self) -> Result<(), String> {
        // PlayAiSound(71, 0.25, AIE_NONE): data_0066AE80[71] is InitAi's memset 0 (no writer), so the rate never stops
        // it; Chance(0.25) draws; PlayAt queues the sound (`crate::vocal`, at m_posW: the rush is an enemy's); no event
        if 4.656_613e-10f32 * (self.rand)() as f32 <= 0.25 {
            let at = self.follow.bodies.get(&self.i).map(|b| b.pos).ok_or("PlayAiSound(71): the SEAL's m_posW (its body not ticked)")?;
            crate::vocal::play_at(self.i, 71, Some(at));
        }
        Ok(())
    }
    fn push_plan(&mut self, goals: &[sim::aimap::Loc]) -> Result<bool, String> {
        // m_stack.Push(ai, AI_STATE_PLAN, 0) on the rush's empty own stack: CAiSPlan's begin (func_00573110's mask: the
        // SEAL's word 0xC8 not carried -- read only by a plan across maps, which the register refuses)
        let mut plan = sim::splan::Plan::begin(None)?;
        plan.m11c = sim::rush::PLAN_LIMIT;
        for &g in goals {
            plan.add_goal(self.maps, g);
        }
        self.pushed = Some(plan);
        Ok(true)
    }
    fn bits(&mut self) -> Result<(), String> {
        let team = self.seals.get(self.i).map(loaded_team).ok_or("SetAiBit2: the SEAL")?;
        let fo = self.fo()?;
        fo.bit3 = true;
        fo.bit2 = Some(sim::aitask::ai_bit2(true, team));
        Ok(())
    }
    fn route_failed(&mut self) -> Result<bool, String> {
        let fo = self.fo()?;
        Ok(sim::gotoai::path_free(&fo.path) && fo.path.status != 0)
    }
    fn path_free(&mut self) -> Result<bool, String> {
        Ok(sim::gotoai::path_free(&self.fo()?.path))
    }
    fn can_travel_line(&self, a: sim::aimap::Loc, b: sim::aimap::Loc) -> Result<bool, String> {
        if a.map != b.map {
            return Err("CAiMaps::CanTravelLine across two maps not written".into());
        }
        let m = self.maps.map(a.map).ok_or("CanTravelLine on no map")?;
        Ok(m.can_travel_line(a, b, self.maps.action_offset))
    }
    fn route_end(&mut self) -> Result<(), String> {
        self.world_drop()
    }
    fn append(&mut self, loc: sim::aimap::Loc) -> Result<(), String> {
        let fo = self.fo()?;
        fo.path.append_loc(loc, Some(loc.map));
        Ok(())
    }
    fn push_pursue(&mut self) -> Result<bool, String> {
        // PushAiState(PURSUE, 2): CanPushAiState -- awake (the frame's), alive, flag 2 passes the mask, not the top's
        // kind; m_14 bit 2 (a held script under) keeps PURSUE out; the rush's own answer the base's true
        let st = self.k.stack.clone().ok_or("the rush's PURSUE push: the stack")?;
        let held = self.k.script.as_ref().is_some_and(|s| s.f.w.hold) && st.kinds.contains(&sim::stack::SCRIPT);
        let pi = sim::stack::PushIn {
            bits: (self.k.asleep as u32) << 8 | (self.k.snoozing as u32) << 9,
            alive: true,
            m14: (held as u32) << 2,
            stun: false,
            script: None,
            own_rec: None,
        };
        if !sim::stack::can_push(sim::stack::PURSUE, 2, &st, &pi, || sim::stack::own_can_push(st.top(), sim::stack::PURSUE, None))? {
            return Ok(false);
        }
        let bits = self.follow.followers.get(&self.i).map(|f| (f.stance, f.bit2));
        let r = self.k.push_pursue(self.c, self.top, false, false).ok_or_else(|| self.k.refused.clone().unwrap_or_default())?;
        if r {
            if let Some(cv) = self.k.rush_covered.as_mut() {
                cv.stance = bits.map(|b| b.0);
                cv.bit2 = bits.and_then(|b| b.1);
            }
            // the pursuit's SetFlags(2, 4), SetActive(true)
            let p = self.k.spursue.as_mut().ok_or("the pursuit's words")?;
            p.m.flags = (p.m.flags | 0x8000_0000) & !4 | 2;
            p.m.active = true;
            self.pursue = true;
        }
        Ok(r)
    }
    fn maps(&self) -> &sim::aimap::AiMaps {
        self.maps
    }
    fn rand(&mut self) -> i32 {
        (self.rand)()
    }
}

/// Lane ai23: the target state's own stack's frame with the plan on it (CAiStateStack::Tick): the planner's task for
/// the plan's path (between this AI's frames: its answer there the next frame, as the records'), the plan's Tick, and
/// on its end the pop (SIGNAL_1: SetDebug(false), OnSignal(1)) with the target's step the plan asked. What the target's
/// stack saw.
fn plan_frame(
    f: &mut FollowFree,
    maps: Option<&sim::aimap::AiMaps>,
    team: u32,
    i: usize,
    k: &mut sim::aitask::Ctl,
    c: &sim::aitask::Consts,
    dt: f32,
) -> Result<sim::starget::Sub, String> {
    let maps = maps.ok_or("the plan's frame: no AI maps")?;
    let kc = f.ai9.clone().ok_or("the plan's frame: the planners' tunings not read")?;
    let body = f.bodies.get(&i).ok_or("the plan's frame: the SEAL's body not ticked")?.clone();
    let top = body.state == 5 || body.top_state == 5 || body.top_anim == 46 || kc.ladder_anims.contains(&body.top_anim);
    let occ = f.occupied.clone();
    let occupied = move |l: sim::aimap::Loc| occ.contains(&l);
    let w = sim::aipath::World { maps, occupied: &occupied };
    let occ_p = f.plan_occupied().to_vec();
    let occ_p = move |l: sim::aimap::Loc| occ_p.contains(&l);
    let wp = sim::aipath::World { maps, occupied: &occ_p };
    let fo = f.followers.get_mut(&i).ok_or("the plan's frame: the controller's path words not made")?;
    if let Some(l) = maps.location(body.pos) {
        fo.here = Some(l);
    }
    let here = fo.here.ok_or("the plan's frame: the SEAL's m_mapLocValid never found")?;
    let mut plan = k.splan.take().ok_or("the plan's frame without a plan")?;
    // (lane aibody15) CAiStateStack::Tick: a state told to end (SetActive(false): the shot-at state's Virtual14) is DONE
    // without its Tick, then popped
    if !plan.active {
        plan.leave(&w)?;
        k.debug = false;
        return Ok(sim::starget::Sub::Finished);
    }
    sim::aipath::tick_planner(&kc.plan, &wp, &mut plan.path).map_err(|e| format!("the plan's planner: {e}"))?;
    let r = {
        let mut h = PlanHost { fo, k, c, top, team };
        plan.tick(&kc.plan, &w, here, &mut h)?
    };
    // (lane aibody15) the covered state's step: the shot-at state's when it covers the plan, else the target's
    if let Some(p) = plan.cover_step {
        if k.stack.as_ref().is_some_and(|s| s.is(sim::stack::SHOTAT)) {
            if let Some(st) = k.sshotat.as_mut() {
                st.update_phase(p);
            }
        } else if let Some(st) = k.starget.as_mut() {
            st.update_phase(p);
        }
    }
    if r != sim::splan::RUNNING {
        plan.leave(&w)?;
        k.debug = false;
        return Ok(sim::starget::Sub::Finished);
    }
    plan.phase_time += dt;
    k.splan = Some(plan);
    Ok(sim::starget::Sub::Running)
}

#[derive(Clone, Debug, Default)]
pub struct FollowFree {
    /// lane ai27: the rush's globals (data_0066B048 / B050 / 00651018 / 0066BBB0)
    pub rush_g: Option<sim::rush::Globals>,
    /// lane ai27: the player's node row 0, GetStance(false) and m_inside (None: not kept yet) as its last tick left them
    pub player_more: Option<([f32; 3], i32, Option<bool>)>,
    /// (lane aibody16) each driven AI body's node row 0, m_state and m_inside as its last tick left them, and its
    /// m_mapLocValid (CZSealBody::UpdateAiMapLoc, seal_env.cpp: the cell it stands in, kept when traversable) carried
    /// over the frames its body is ticked -- a rush's AI SEAL target ([`RushHost`]); a body not ticked is dropped
    pub ai_more: BTreeMap<usize, ([f32; 3], i32, Option<bool>)>,
    pub ai_valid: BTreeMap<usize, sim::aimap::Loc>,
    /// (lane aibody19) the top blend's m_animType each driven body's ai::ANIMATE read this frame (state 4's wait:
    /// `bodies`' -- the frame's start), handed to the body's frame, which refuses when its PreTick changed it
    pub top_reads: BTreeMap<usize, i32>,
    /// (lane aibody19) the driven bodies whose item in hand has its gear part on the model (CZSealBody::AimWeapon reads
    /// m_item_gear[m_item].m_part: an anim's AimWeapon on a body without one is not the game's) -- the only bodies an
    /// ai::ANIMATE is run on; another's top is not computed (the walk refuses)
    pub walk_ok: std::collections::BTreeSet<usize>,
    pub consts: Option<sim::followtick::Consts>,
    /// the player's m_posW, m_velW and node matrix row 2 as its last tick left them
    pub master: Option<([f32; 3], [f32; 3], [f32; 3])>,
    /// the player's m_mapLocValid (None: the creation's invalid cell)
    pub valid: Option<sim::aimap::Loc>,
    pub snake: sim::snake::Snake,
    pub snake_on: bool,
    pub params: sim::followtick::Params,
    /// each follower's state (by its place in `Free::seals`), and the Tick's last answer
    pub states: BTreeMap<usize, sim::followtick::State>,
    pub fronts: BTreeMap<usize, sim::followtick::Front>,
    /// Lane ai9: the follower's whole frame (`sim::followai`) for each follower whose body the caller ticks
    /// (`bodies`, given before `ai_tick`): its controller, and what the frame left for the body (`outs`)
    pub ai9: Option<Ai9Consts>,
    pub followers: BTreeMap<usize, sim::followai::Follower>,
    pub bodies: BTreeMap<usize, sim::followai::Body>,
    pub outs: BTreeMap<usize, sim::followai::Out>,
    /// the player's body state, weapon state and GetMaxZMotion forward speed (the caller's, each frame)
    pub master_body: Option<(i32, i32, Option<f32>)>,
    /// each SEAL's cell this frame (the occupied cells: UpdateAiMapLoc's SetOccupied of every SEAL)
    pub occupied: Vec<sim::aimap::Loc>,
    /// (lane n50) the last frame's `occupied`: the cells as the planner's task found them at that frame's end, before this
    /// frame's UpdateAiMapLoc (None: no frame before -- this frame's). Control N75_PLAN_OCC_NOW=1 (delete at merge): this
    /// frame's cells
    pub occupied_plan: Option<Vec<sim::aimap::Loc>>,
    /// lane ai11: the game clock (theMission's m_timer: the AI frames' dT summed in single precision, added before
    /// the AIs tick -- the records' first `ck` is the first frame's dT)
    pub clock: f32,
    /// lane aigoto2: each AI SEAL an ai::STATE made a master (by census place): its follow parameters, snake path and
    /// m_mapLocValid, and its body's state, weapon state and GetMaxZMotion forward speed (the caller's, as
    /// `master_body` for the player)
    pub ai_masters: BTreeMap<usize, MasterFree>,
    pub ai_body: BTreeMap<usize, (i32, i32, Option<f32>)>,
    /// lane aigoto2: data_0066AFE8 (the world's vehicles: the hookups not turrets), as the GOTO frame reads it
    pub vehicles: Option<usize>,
    /// lane aibody9: each AI body's node matrix (the caller's, with `bodies`): CAiSSuspended::OnSignal(0)'s BuildMTW
    pub mtw: BTreeMap<usize, [f32; 16]>,
}

impl FollowFree {
    /// (lane n50) the occupied cells the planner's task reads: the last frame's (see `occupied_plan`)
    pub fn plan_occupied(&self) -> &[sim::aimap::Loc] {
        match &self.occupied_plan {
            Some(o) if std::env::var_os("N75_PLAN_OCC_NOW").is_none() => o,
            _ => &self.occupied,
        }
    }
}

/// Lane aigoto2: an AI master's words the follow reads -- UpdateFollowParams' (`params`), m_snakePath and its switch
/// m_snake_path (off as made: CSealCtrlAi's creation leaves it off -- every AI master's first F line of the meets
/// shows 0 points though its creation's UpdateAiMapLoc ran), m_mapLocValid.
#[derive(Clone, Debug, Default)]
pub struct MasterFree {
    pub params: sim::followtick::Params,
    pub snake: sim::snake::Snake,
    pub snake_on: bool,
    pub valid: Option<sim::aimap::Loc>,
}

/// Lane aigoto2: what follow_frame takes of an AI master: its census place, its controller's m_speed and whether
/// its top state is a HOLD (None: its stack not computed).
#[derive(Clone, Copy, Debug)]
struct AiMaster {
    idx: usize,
    speed: f32,
    hold: Option<bool>,
}

/// Lane ai9: the tunings `sim::followai` reads (OVL2), read once by the caller.
#[derive(Clone, Debug)]
pub struct Ai9Consts {
    pub steps: sim::followtick::StepConsts,
    pub plan: sim::aipath::Consts,
    pub ai: sim::ai::Consts,
    pub follow: sim::follow::Consts,
    pub ladder_anims: [i32; 3],
    /// lane ai10: the hide's words (func_00559580's order, the counts' slack, step 4's reach and period)
    pub hide: sim::hide::Consts,
    /// lane ai11: func_00556370's tunings and the raises' (the alert record's tick and the line walk's raise)
    pub tick: sim::tick::TickConsts,
    pub alert: sim::alert::Consts,
}

impl Free {
    /// The AI task commands run from here on (lane ai4): every non-player SEAL a controller as CSealCtrlAi's
    /// constructor leaves it (its state stack not computed: INSTATE refuses, SetAiMode refuses the controller).
    /// Lane sense4: InitAiBrain's view for every AI controller (after `set_ai`: the merged params): SetViewFOV /
    /// SetViewRange with the camera's reach from `mid_plane` (LoadWorld's m_mid_plane: `sim::play::world_mid_plane`).
    pub fn set_view(&mut self, vc: &sim::sense::ViewConsts, mid_plane: Option<f32>) {
        let Some(c) = self.ai_consts.clone() else { return };
        let far = sim::sense::view_far(mid_plane);
        for (i, k) in self.ctls.iter_mut().enumerate() {
            let navy = self.seals.get(i).is_some_and(|s| s.team & 2 != 0);
            if let Some(k) = k {
                k.init_view(&c, vc, navy, far);
            }
        }
    }

    /// (lane ai7) The "ai_pre_tick" task (CSealCtrlAi::PreTick(float, void *), st_core.cpp's 0.9: after UnitTick, before
    /// entity_pre_tick): with aiEnabled, snooze_time += dT; past snooze_rate (1.0) offline, the pass. Run by the caller
    /// before any body's PreTick reads its controller's answer (corpseC frame 159: SEAL 9 dozed by the pass is
    /// suspended at its PreTick of the same frame -- its anim not stepped; run inside `ai_tick` it stepped once more).
    pub fn snooze_pre(&mut self, dt: f32, rand: &mut dyn FnMut() -> i32) {
        let Some(c) = self.ai_consts else { return };
        self.snooze_ran = true;
        if self.ai_enabled {
            self.snooze_time += dt;
            if !(self.snooze_time <= 1.0) {
                self.snooze_time = 0.0;
                self.snooze_check(&c, rand);
            }
        }
    }

    pub fn set_ai(&mut self, c: sim::aitask::Consts) {
        // lane aistate2: InitAi's data_0066AFF0 = -2.0 (ai::snooze_time: the first snooze pass ~3 s in)
        self.snooze_time = -2.0;
        // lane ai6: the creation's PopAll (an empty stack, `sim::aitask::Ctl::created_stack`'s words); a Navy SEAL's
        // FOLLOW (CSealUnit::Tick's m_a1 chain: IssueCommand(4) -- the chain's trigger not run here, its push held on
        // every Navy AI SEAL of five m51 records, tests/ai_created) pushed here, before the first walk; anyone else's
        // SCRIPT when the walk's first activation of its `<name>_start` (OnMissionStart's ActivateEx(1, push)) runs
        // ([`Free::started`])
        self.ctls = self
            .seals
            .iter()
            .map(|s| {
                (!s.player).then(|| {
                    // lane ai11: m_look_mode AIL_NORMAL (0) -- CSealCtrl's constructor and InitAiBrain both ClearLook(AIL_ALL);
                    // kept known only while no unmodelled writer can run (`ai_tick`: an awake AI's PreTick, its target look)
                    let mut k = sim::aitask::Ctl {
                        stack: Some(if s.team & 2 != 0 { sim::aitask::Ctl::created_stack(true) } else { Default::default() }),
                        look_mode: Some(0),
                        // (lane aibody21) m_3fc: CSealCtrlAi's constructor never writes it (mode 1 set directly, no
                        // SetAiMode(1)), so func_00567690's first frame reads the heap's word (_new's malloc) -- taken
                        // as 0, as the heap's other unwritten words here: rec25a's frame 1 holds it, every awake idle AI
                        // glancing at its first frame (its ScanTick's SetGoalDir(1) on the glance's map direction)
                        m_3fc: Some(0.0),
                        ..Default::default()
                    };
                    // lane aistate: InitAiBrain's params and courage
                    if let Some(p) = s.ai_params {
                        k.init_params(&c, p);
                    }
                    // (lane ai1) a Navy SEAL's InitAiBrain: SetAiAware((AI_AWARE)2, 0, 0.0f) (seal_ai.cpp, the team-2 arm
                    // after the compass anchor) -- the value GENERAL's top less a thousandth (0.599), the goal GENERAL's
                    // floor (0.4): every record's Navy AI `p` line at frame 0 (aw 0.599 0.4). The alert valve (m_valve[2])
                    // stays the constructor's 0, so frame 0's Tick finds band 2 against it and takes kind 5's weapon
                    // (func_005604D0(this, 5): data_0066AD00[5], the blend-in m_interp1 = 0.5) -- the records' kb lines
                    if s.team & 2 != 0 && !s.player {
                        let who = sim::aware::Who { asleep15: false, alive: true };
                        if let Err(e) = k.aware.set_band(who, sim::aware::GENERAL, 0.0, true, None) {
                            k.refused.get_or_insert(format!("InitAiBrain's SetAiAware(GENERAL): {e}"));
                        }
                    }
                    k
                })
            })
            .collect();
        self.ai_consts = Some(c);
        // lane ai8: the player's snake path on, 75 long, as every record's first F line has it (state 4, its one point
        // the player's cell: the creation's UpdateAiMapLoc added it, so it was on before -- who turned it on is not
        // found; the followers' UpdateFollowParams would turn it on at their first Tick anyway)
        self.follow.snake.set_update(&mut self.follow.snake_on, true, 75);
    }

    /// Lane ai8: the player's m_posW, m_velW and node matrix row 2 after its Tick (the player ticks first: its followers'
    /// Ticks read them this frame).
    /// The first call stands for the creation's UpdateAiMapLoc (the records' `[ai] o 2 ffffffff <cell>` before their
    /// first frame: the player's cell first in its snake).
    pub fn player_place(&mut self, maps: &sim::aimap::AiMaps, pos: [f32; 3], vel: [f32; 3], row2: [f32; 3]) {
        if self.follow.valid.is_none() {
            self.player_moved(maps, pos);
        }
        self.follow.master = Some((pos, vel, row2));
    }

    /// Lane ai8: the player's place after its tick (`CZSealBody::UpdateAiMapLoc`, the PostTick's: the cell kept when it
    /// can be walked and moved -- the snake path's AddSnakePoint(loc, 5, 0): the player's jump is refused, so no fall's
    /// flag 8), after its followers' Ticks; InvalidateFollowParams' per-frame clear (the player's parameters brought up
    /// to date again at the next frame's first follower Tick).
    pub fn player_moved(&mut self, maps: &sim::aimap::AiMaps, pos: [f32; 3]) {
        let f = &mut self.follow;
        f.params.current = false;
        let Some(l) = maps.location(pos) else { return };
        let walk = maps.map(l.map).and_then(|m| m.cell(l)).is_some_and(sim::aimap::Map::traversable);
        if !walk || f.valid.is_some_and(|v| v.x == l.x && v.y == l.y) {
            return;
        }
        f.valid = Some(l);
        if f.snake.add_point(maps, l, 5, 0).is_err() {
            f.snake = Default::default();
            f.snake_on = false;
        }
    }

    /// Lane ai6: an anim of the game's start activations ran: `<name>_start` is OnMissionStart's ActivateEx(1, true) --
    /// it activated, so PushAiState(AI_STATE_SCRIPT, 1) on the SEAL's (empty, the creation's) stack.
    /// Lane ai7: the script's words with it (`Ctl::push_script`: m_58 the anim `a`, SetupAnimations' `<name>_start`).
    pub fn started(&mut self, anim: &str, a: usize) {
        let Some(name) = anim.strip_suffix("_start") else { return };
        let Some(i) = self.seals.iter().position(|s| s.name == name.as_bytes() && s.team & 2 == 0) else { return };
        if let Some(Some(c)) = self.ctls.get_mut(i)
            && c.stack.as_ref().is_some_and(|st| st.kinds.is_empty())
        {
            c.push_script(Some(a));
        }
    }

    /// Lane ai7: the sequence calls the AI's states made ([`sim::aitask::Effect::Seq`]) made on the walk's anims, and
    /// taken off the effects.
    pub fn apply_seq(&mut self, z: &mut Zanim) {
        use sim::aitask::{Effect, SeqOp};
        for c in self.ctls.iter_mut().flatten() {
            c.effects.retain(|e| {
                // lane aistate3: CAiSScript::OnSignal(2)'s func_00270BE0(m_58, 0): the script's anim paused (no chain)
                if let Effect::AnimPause(a) = e {
                    if *a < z.anims.len() {
                        z.pause_chain(*a, false);
                    }
                    return false;
                }
                // lane aigoto2: CAiSScript::OnSignal(3)'s func_002709B0(m_58, 0): the script's anim going on
                if let Effect::AnimResume(a) = e {
                    if *a < z.anims.len() {
                        z.resume_chain(*a, false);
                    }
                    return false;
                }
                let Effect::Seq { anim, op, name } = e else { return true };
                if *anim < z.anims.len() {
                    let n = name.as_bytes();
                    match op {
                        SeqOp::Pause => z.pause_named(*anim, n),
                        SeqOp::Resume => z.resume_named(*anim, n),
                        SeqOp::Stop => z.stop_named(*anim, n),
                        SeqOp::Activate => z.activate_named(*anim, n),
                    }
                }
                false
            });
        }
    }

    /// Lane ai7: each awake AI's state frame as far as computed (CSealCtrlAi::Tick's StateTick: the script on top --
    /// `Ctl::script_tick`; any other state refuses the controller), its sequence calls made at once.
    /// Lane aistate: the alertness ours -- `sense(i)` says whether this frame's SetAiAware callers for the AI `i` are
    /// computed (Ok: none this frame) or still record-only (Err: why -- the sightings' rays, hearing); once one was
    /// record-only the value is not the game's and the script's band refuses with that reason (`aware_lost`). StateTick
    /// (PreTick's) reads GetAiAware and m_5c8 as the last Tick left them; then Tick's part runs (`Ctl::aware_tick`:
    /// the timer, DecayTick at the AI params' rate, Saturate01, m_5c8 += dT). An asleep or dozing AI is not ticked
    /// here, as in the game (its PreTick returns false: no Tick).
    /// Lane ai22: AttackTick's `PushAiState(AI_STATE_TARGET, 0)` on AI `i` once the caller's CanPushAiState allowed it
    /// ([`sim::aitask::Ctl::push_target`], SetAiMode's top test from the body). Whether it was pushed; `Err` refused.
    pub fn target_push(&mut self, i: usize) -> Result<bool, String> {
        let c = self.ai_consts.ok_or("the AI's tunings (OVL2) not read")?;
        let top = on_top_of(&self.follow, i);
        // (lane ai23) func_005F6350(2)'s saves: the controller's m_stance and m_aibit2 as the mover keeps them
        let bits = stance_bits(&self.follow, i);
        let k = self.ctls.get_mut(i).and_then(|k| k.as_mut()).ok_or("the AI's controller")?;
        match k.push_target(&c, top) {
            Some(p) => {
                if p
                    && let Some(sc) = k.script.as_mut()
                    && let Some(cv) = sc.covered.as_mut()
                {
                    cv.stance = bits.map(|b| b.0);
                    cv.bit2 = bits.and_then(|b| b.1);
                }
                // (lane ai27) a rush covered: its saves the same
                if p
                    && let Some(cv) = k.rush_covered.as_mut()
                    && cv.stance.is_none()
                {
                    cv.stance = bits.map(|b| b.0);
                    cv.bit2 = bits.and_then(|b| b.1);
                }
                follow_covered_push(k, &mut self.follow, i, p, bits);
                if let Some(e) = &k.refused {
                    return Err(e.clone());
                }
                Ok(p)
            }
            None => Err(k.refused.clone().unwrap_or_default()),
        }
    }

    /// Lane ai24: AttackTick's `PushAiState(AI_STATE_PURSUE, 0)` on AI `i` once CanPushAiState allowed it
    /// ([`sim::aitask::Ctl::push_pursue`]: an enemy's m_timer -1 and Bit16OnlyT false, a Navy SEAL's 5 and true),
    /// the covered script's saves as [`Free::target_push`]'s.
    pub fn pursue_push(&mut self, i: usize) -> Result<bool, String> {
        let c = self.ai_consts.ok_or("the AI's tunings (OVL2) not read")?;
        let top = on_top_of(&self.follow, i);
        let navy = self.seals.get(i).is_some_and(|s| s.team & 2 != 0);
        // (lane aibody24) a Navy SEAL's Bit16OnlyT: m_aibit16 set, 17 clear -- InitAiBrain's (seal_ai.cpp 10416), as
        // AttackTick's hold-fire takes them (lane aibody16: the player's orders, ai::FIREMODE and the breach that rewrite
        // them are not run record-free; SetTarget clears only 17)
        let bits = stance_bits(&self.follow, i);
        let k = self.ctls.get_mut(i).and_then(|k| k.as_mut()).ok_or("the AI's controller")?;
        match k.push_pursue(&c, top, navy, navy) {
            Some(p) => {
                if p
                    && let Some(sc) = k.script.as_mut()
                    && let Some(cv) = sc.covered.as_mut()
                {
                    cv.stance = bits.map(|b| b.0);
                    cv.bit2 = bits.and_then(|b| b.1);
                }
                // (lane ai27) a rush covered: its saves the same
                if p
                    && let Some(cv) = k.rush_covered.as_mut()
                    && cv.stance.is_none()
                {
                    cv.stance = bits.map(|b| b.0);
                    cv.bit2 = bits.and_then(|b| b.1);
                }
                follow_covered_push(k, &mut self.follow, i, p, bits);
                if let Some(e) = &k.refused {
                    return Err(e.clone());
                }
                Ok(p)
            }
            None => Err(k.refused.clone().unwrap_or_default()),
        }
    }

    /// Lane aibody12: AttackTick's `PushAiState(AI_STATE_RELOAD, 0)` on AI `i` once CanPushAiState allowed it
    /// ([`sim::aitask::Ctl::push_reload`]), the covered state's saves (func_005F6350(2): the controller's m_stance and
    /// m_aibit2 as the mover keeps them) as [`Free::target_push`]'s.
    pub fn reload_push(&mut self, i: usize) -> Result<bool, String> {
        let c = self.ai_consts.ok_or("the AI's tunings (OVL2) not read")?;
        let top = on_top_of(&self.follow, i);
        let bits = stance_bits(&self.follow, i);
        let k = self.ctls.get_mut(i).and_then(|k| k.as_mut()).ok_or("the AI's controller")?;
        match k.push_reload(&c, top) {
            Some(p) => {
                if p {
                    let cv = if let Some(cv) = k.tp_covered.as_mut() {
                        Some(cv)
                    } else if let Some(cv) = k.rush_covered.as_mut().filter(|cv| cv.stance.is_none()) {
                        Some(cv)
                    } else {
                        k.script.as_mut().and_then(|sc| sc.covered.as_mut()).filter(|cv| cv.stance.is_none())
                    };
                    if let Some(cv) = cv {
                        cv.stance = bits.map(|b| b.0);
                        cv.bit2 = bits.and_then(|b| b.1);
                    }
                }
                Ok(p)
            }
            None => Err(k.refused.clone().unwrap_or_default()),
        }
    }

    pub fn ai_tick(
        &mut self,
        z: &mut Zanim,
        maps: Option<&sim::aimap::AiMaps>,
        dt: f32,
        sense: &dyn Fn(usize) -> Result<(), String>,
        target: &dyn Fn(usize) -> Result<TargetView, String>,
        rand: &mut dyn FnMut() -> i32,
        seat: &mut dyn FnMut(Seat, &mut Free),
    ) {
        let Some(c) = self.ai_consts else { return };
        // (lane n50) CSealUnit's tick (the units tick at the frame's start, before the SEALs' PreTicks -- p12-lift-n50
        // 1342's `B 58` lines open the frame): a member's death last frame said by the squad
        if let Some((seals, kind)) = self.squad_cry.take() {
            crate::vocal::play_squad(seals, kind);
        }
        // (lane aiframe1) OnMissionStart's ActivateEx(1, true): the start anim activated AND PushAiState(AI_STATE_SCRIPT, 1)
        // before the first frame -- the anim's commands first run in frame 0's walk, but its script state is on the stack
        // for frame 0's PreTick (cb-shoot-3: every enemy's `Q 1` before `[sim] F 0`, frame 0's `p ... as 1` and `SS`;
        // Road1's mode-1 glance and ScanTick turn it at frame 1). Pushed here for the activations the first walk takes
        // (`pending`); that walk's `started` finds the stack no longer empty
        let starting: Vec<usize> = self.pending.iter().filter(|(n, _)| n.ends_with("_start")).filter_map(|(n, _)| z.get_anim(n.as_bytes())).collect();
        for (n, _) in self.pending.clone() {
            if let Some(a) = z.get_anim(n.as_bytes()).filter(|a| starting.contains(a)) {
                self.started(&n, a);
            }
        }
        // (lane ai27) the views kept for the walk's ai::STATE (the rush's SetTarget)
        self.views = (0..self.ctls.len()).map(|i| target(i)).collect();
        // lane ai11: CMission::Tick's m_timer += dT (a scheduler task ahead of the AIs')
        self.follow.clock += dt;
        // (lane n50) the last frame's "ai_route_planner" task (after every PreTick) has seen the routes queued then
        for fo in self.follow.followers.values_mut() {
            fo.path.fresh = false;
        }
        // PreTick(float, void *)'s clock: with aiEnabled, snooze_time += dT; past snooze_rate (1.0) offline, the pass --
        // (lane ai7) run ahead by the caller (`snooze_pre`: "ai_pre_tick", 0.9, before entity_pre_tick) unless not
        if !std::mem::take(&mut self.snooze_ran) {
            self.snooze_pre(dt, rand);
        }
        apply_routes(&mut self.ctls, &mut self.follow, &self.seals, maps);
        apply_deploys(&mut self.ctls, &mut self.follow, &self.seals, maps);
        self.follow.vehicles = self.hookups.as_ref().map(|h| h.iter().filter(|x| !x.turret).count());
        // lane aigoto2: every AI SEAL an ai::STATE made a master (SetFollowMaster: its m_followers the controllers that
        // name it); its body's UpdateAiMapLoc from the last tick (the cell kept when walkable and moved, AddSnakePoint(loc,
        // 5, 0) while its snake is on: no jump's fall in the free loop)
        let mut counts: BTreeMap<usize, i32> = BTreeMap::new();
        for k in self.ctls.iter().flatten() {
            if let Some(m) = k.follow_master.filter(|&m| self.seals.get(m).is_some_and(|s| !s.player)) {
                *counts.entry(m).or_default() += 1;
            }
        }
        for &m in counts.keys() {
            self.follow.ai_masters.entry(m).or_default();
        }
        if let Some(maps) = maps {
            for (m, mf) in self.follow.ai_masters.iter_mut() {
                let Some(b) = self.follow.bodies.get(m) else { continue };
                let Some(l) = maps.location(b.pos) else { continue };
                let walk = maps.map(l.map).and_then(|x| x.cell(l)).is_some_and(sim::aimap::Map::traversable);
                if !walk || mf.valid.is_some_and(|v| v.x == l.x && v.y == l.y) {
                    continue;
                }
                mf.valid = Some(l);
                if mf.snake_on && mf.snake.add_point(maps, l, 5, 0).is_err() {
                    mf.snake = Default::default();
                    mf.snake_on = false;
                }
            }
        }
        // (lane n48) ai_slice1 as InitAi's Reset and the ai_posttick passes before frame 0 leave it (`Free::slice1`). The entity
        // list is the load's turrets and vehicles, then the census's SEALs (`tlist::Live::seal_id`): a SEAL's m_id and
        // m_index are its census place past the hookups; m_list.size() all of them
        let base = self.hookups.as_ref().map(|h| h.len() as i32);
        let total = base.map_or(0, |b| b + self.seals.len() as i32);
        if self.slice1.is_none() {
            self.slice1 = Some(match base {
                Some(_) => {
                    let mut s = sim::glance::Slice::default();
                    s.reset();
                    for _ in 0..PRE_POSTTICKS {
                        s.next(total, 1);
                    }
                    Ok(s)
                }
                None => Err("ai_slice1: the entities before the SEALs (the load's turrets and vehicles) not given".into()),
            });
        }
        let mut aware_ticks: Vec<(usize, bool, bool)> = vec![];
        'ais: for i in 0..self.ctls.len() {
            let navy = self.seals.get(i).is_some_and(|s| s.team & 2 != 0);
            // lane aigoto2: the AI master this controller follows, as its follow reads it
            let am = self.ctls[i].as_ref().and_then(|k| k.follow_master).filter(|&m| self.seals.get(m).is_some_and(|s| !s.player)).map(|m| {
                let mk = self.ctls.get(m).and_then(|x| x.as_ref());
                (
                    AiMaster {
                        idx: m,
                        speed: mk.map_or(1.0, |x| x.speed),
                        hold: mk.and_then(|x| x.stack.as_ref()).map(|s| s.top() == sim::stack::HOLD),
                    },
                    mk.and_then(|x| x.refused.clone()),
                )
            });
            seat(Seat::Turn(i), self);
            let Some(k) = self.ctls[i].as_mut() else {
                seat(Seat::Sense(i), self);
                continue;
            };
            // (lane n48) the SEAL's m_id and m_index (the entity list: the hookups, then the census's SEALs)
            let id = base.unwrap_or(0) + i as i32;
            let alive = self.seals.get(i).is_none_or(|s| s.alive);
            if k.refused.is_some() {
                // (lane n48) a refused AI's PreTick: asleep or dead it widens the window (known); awake, its glance's
                // turn is not known -- the window lost when it holds the AI
                let dying = dying(&self.follow, i, alive);
                if let Some(Ok(s)) = self.slice1.as_mut() {
                    if k.asleep || k.snoozing || dying == Some(true) {
                        s.widen(id);
                    } else if !alive && dying.is_none() && s.has(id) {
                        self.slice1 = Some(Err(format!("ai_slice1: the turn of {} (dead, its body's m_state not known)", String::from_utf8_lossy(&self.seals[i].name))));
                    } else if !alive {
                        // stateDead: PostMortemPreTick, no Widen
                    } else if s.has(id) {
                        let why = k.refused.clone().unwrap_or_default();
                        self.slice1 = Some(Err(format!("ai_slice1: the turn of {} (refused: {why})", String::from_utf8_lossy(&self.seals[i].name))));
                    }
                }
                // lane aigoto: a refused enemy's frame is not run -- its last out is not this frame's
                if !navy {
                    self.follow.outs.remove(&i);
                }
                seat(Seat::Sense(i), self);
                continue;
            }
            // lane aibody5: an asleep or dozing AI's PreTick hears (EventTick) and returns false, so CZSealBody::PreTick
            // leaves m_doPostTick false and PostTick returns before ctrl->Tick (seal.cpp): its alertness's timer and decay
            // stand still until it wakes -- not ticked here either (was refused when not at rest)
            // lane aibody9: PreTick's first test -- AiStateIs(AI_STATE_SUSPENDED): StateTick (the suspended state's Tick)
            // before the doze's early return
            if k.stack.as_ref().is_some_and(|s| s.is(sim::stack::SUSPENDED)) {
                let held = k.pretick_held(self.ai_enabled);
                k.suspended_tick(dt);
                // (lane aibody25) awake, or the AI switched off: PreTick's early return (`Ctl::pretick_held`)
                if held && k.refused.is_none() {
                    // (lane n48) PreTick's suspended arm: Widen(ai_slice0/1/4, m_id)
                    if let Some(Ok(s)) = self.slice1.as_mut() {
                        s.widen(id);
                    }
                    if !navy {
                        self.follow.outs.remove(&i);
                    }
                    seat(Seat::Sense(i), self);
                    continue;
                }
            }
            // (lane n48) PreTick's dead and asleep arms: Widen(ai_slice1, m_id). (lane n50) The dead arm only while the body
            // is dying: CZSealBody::PreTick sends a body in stateDead to PostMortemPreTick, never ctrl->PreTick
            let dy = dying(&self.follow, i, alive);
            if k.asleep || k.snoozing || dy == Some(true) {
                if let Some(Ok(s)) = self.slice1.as_mut() {
                    s.widen(id);
                }
            } else if !alive && dy.is_none() && self.slice1.as_ref().is_some_and(|s| matches!(s, Ok(s) if s.has(id))) {
                self.slice1 = Some(Err(format!("ai_slice1: the turn of {} (dead, its body's m_state not known)", String::from_utf8_lossy(&self.seals[i].name))));
            }
            // (lane n50) the dead arm returns there too (after func_005659E0, the viewer's `dead_tick` at the seat): no
            // target look, no SensorPreTick, no movement (cb-shoot-5 1531: SEAL 7's AttackTick let-go pair was extra).
            // But it returns TRUE: m_doPostTick stays set and CZSealBody::Tick calls ctrl->Tick on the corpse every frame
            // (seal.cpp 2482, before its stateDead return) -- the Tick part below (cb-shoot-5 1584: Road1's refused
            // under-fire push, `Q 19 .. al 0`, and the band's func_005605A0 kind-1 draw). An asleep AI's returns false.
            let dead = !alive && std::env::var_os("N50_NO_DEAD_TICK").is_none();
            if !dead && (k.asleep || k.snoozing || !alive) {
                seat(Seat::Sense(i), self);
                continue;
            }
            if dead {
                seat(Seat::Sense(i), self);
            }
            'pre: {
            if dead {
                break 'pre;
            }
            let Some(k) = self.ctls[i].as_mut() else { continue 'ais };
            // lane aigoto2: an awake AI's PreTick: InvalidateFollowParams -- the params stale, and with no follower the
            // snake path's update stopped (SetSnakePathUpdate(false, 50): the points emptied)
            if let Some(mf) = self.follow.ai_masters.get_mut(&i) {
                mf.params.current = false;
                if counts.get(&i).copied().unwrap_or(0) <= 0 {
                    mf.snake.set_update(&mut mf.snake_on, false, 50);
                }
            }
            // lane ai11: an awake AI's PreTick writes its look (SetLookPosW(7) on a target held or seen, ClearLook(7), the
            // sensing's and the states' looks) -- the follow's frame keeps its own; any other's look mode is unknown from
            // here (an asleep AI's PreTick returns before them: its EventTick's reactions are the event pool's, not run)
            // (lane ai28) carried: PreTick's look at its own target (CAiTarget::Tick's answer as the view has it): lost
            // unless valid and held or seen within 5 s; else SetLookPosW(7) at the entity's place while held or seen within
            // 2 s, its last known place after; lost, ClearLook(7). Its draws on the game's stream.
            // (lane aibody18) a Navy SEAL's too: its look words carried from InitAiBrain (team 2 as any AI)
            {
                match (k.look.is_some(), self.scan.as_ref(), self.views.get(i)) {
                    (true, Some(sk), Some(Ok(v))) => {
                        let at = self.follow.bodies.get(&i).map(|b| b.pos);
                        let lost = !v.valid || (!v.held && v.since > 5.0);
                        let op = if lost {
                            Ok(sim::goal::LookOp::Clear)
                        } else {
                            let p = if v.held || v.since < 2.0 { v.pos } else { v.last_pos };
                            match (p, at) {
                                (Some(pos), Some(at)) => Ok(sim::goal::LookOp::Pos { pos, at }),
                                (None, _) => Err("PreTick's target look: the target's place not given".to_string()),
                                (_, None) => Err("PreTick's target look: the SEAL's place (no body)".to_string()),
                            }
                        };
                        let before = k.look.map(|l| l.mode);
                        let r = op.and_then(|op| {
                            let mut n = 0usize;
                            let mut rd = || {
                                n += 1;
                                rand()
                            };
                            let r = k.look_call(&sk.look, 7, &op, &mut rd);
                            self.look_counts.draws += n;
                            r.map(|_| op)
                        });
                        match r {
                            Ok(sim::goal::LookOp::Clear) => self.look_counts.target_clear += (before == Some(7)) as usize,
                            Ok(_) => self.look_counts.target_pos += 1,
                            Err(e) => {
                                k.look = None;
                                k.look_mode = None;
                                k.refused.get_or_insert(format!("CSealCtrlAi::PreTick's target look: {e}"));
                                seat(Seat::Sense(i), self);
                                continue 'ais;
                            }
                        }
                    }
                    _ => {
                        k.look = None;
                        k.look_mode = None;
                    }
                }
            }
            // (lane n49) SensorPreTick after PreTick's target look (seal_ai.cpp: SetLookPosW(7) / ClearLook(7), then
            // SensorPreTick: AttackTick, the callout, EventTick, func_00558640's glance, the sightings): cb-shoot-3 1470,
            // Road1's look draw first, AttackTick's 0.25 TARGET/PURSUE chance the draw after it
            seat(Seat::Sense(i), self);
            let Some(k) = self.ctls[i].as_mut() else { continue 'ais };
            {
                // (lane aibody18) SensorPreTick's EventTick look (SetLookPosW(5) at the own event's place), after the target
                // look as PreTick runs them; its SetDefaultLookParams draws on the game's stream here, with the target look's
                if let Some(pos) = k.event_look.take() {
                    let at = self.follow.bodies.get(&i).map(|b| b.pos);
                    let r = match (self.scan.as_ref(), at) {
                        (Some(sk), Some(at)) => {
                            let mut n = 0usize;
                            let mut rd = || {
                                n += 1;
                                rand()
                            };
                            let r = k.look_call(&sk.look, 5, &sim::goal::LookOp::Pos { pos, at }, &mut rd);
                            self.look_counts.draws += n;
                            r.map(|_| ())
                        }
                        (None, _) => Err("the look's constants not read".to_string()),
                        (_, None) => Err("the SEAL's place (no body)".to_string()),
                    };
                    if let Err(e) = r {
                        k.look = None;
                        k.look_mode = None;
                        k.refused.get_or_insert(format!("EventTick's SetLookPosW(5): {e}"));
                    }
                }
            }
            // (lane n48) SensorPreTick's glance, func_00558640, on ai_slice1's turn (`sim::glance`) -- an awake AI's
            // (the free loop's AIs are all of bit 19: the constructor's, cleared only by a group started with cameras
            // on and the surrender state, neither run here)
            if alive && let Err(e) = slice_glance(&mut self.slice1, k, i, id, navy, &self.follow, maps, self.scan.as_ref(), &mut self.look_counts, rand) {
                k.refused.get_or_insert(e);
            }
            if let Err(e) = sense(i)
                && !self.aware_lost.contains_key(&i)
            {
                // (lane aibody12) said once: why this AI's alertness stops being ours
                eprintln!("[ab12] seal {i}: its alertness lost (from now its frame refuses where it reads it): {e}");
                self.aware_lost.insert(i, e);
            }
            let aware = self.aware_lost.get(&i).is_none().then(|| k.aware_band());
            let top = k.stack.as_ref().and_then(|s| s.kinds.first().copied());
            match top {
                Some(sim::stack::SCRIPT) => {
                    let a = k.script.as_ref().and_then(|s| s.anim);
                    let zz: &Zanim = z;
                    let exists = |n: &str| a.is_some_and(|a| zz.seq_exists(a, n.as_bytes()));
                    // CZAnim::Running: the state, or a particle source (none of the walk's free path goes on past its
                    // anim: `sources_live` is false here)
                    // (lane aiframe1) an anim the first walk activates is ActivateEx's: active since OnMissionStart
                    let running = a.map(|a| zz.anim_running(a) || starting.contains(&a));
                    let inp = sim::aitask::ScriptIn { running, aware, exists: &exists, dt };
                    k.script_tick(&c, &inp);
                    // lane aigoto: the mode's frame for an enemy ai::GOTO moved (mode 3), or that walked its path out (1)
                    if k.refused.is_none() && !navy && self.follow.bodies.contains_key(&i) {
                        // (lane aibody21) mode 1 on an AI no ai::GOTO moved too: func_00567690 (the glance) and
                        // CreepTick on the controller's goal -- the Informant's turn to ai::LOOKAT's goal direction (rec25a
                        // 879-917: thr[2] from thg -2), whose step (16, the pistol's 98) is ai::ANIMATE's top -- on the
                        // constructor's path words (`gotoai::mover`, the leg in mode 1)
                        if (k.mode == 1 || k.mode == 2) && !self.follow.followers.contains_key(&i) {
                            let pos = self.follow.bodies.get(&i).map_or(self.seals[i].pos, |b| b.pos);
                            let mut m = sim::gotoai::mover(maps.and_then(|m| m.location(pos)));
                            m.leg.mode = k.mode;
                            self.follow.followers.insert(i, m);
                        }
                        if k.mode == 3 || ((k.mode == 1 || k.mode == 2) && self.follow.followers.contains_key(&i)) {
                            let av = aware.map(|a| a.1);
                            // data_0066AFE8: able2's OnMissionStart counts the world's vehicles (the hookups not turrets)
                            let veh = self.hookups.as_ref().map(|h| h.iter().filter(|x| !x.turret).count());
                            if let Err(e) = goto_frame(&mut self.follow, &self.seals, maps, i, k, &c, av, veh, target(i).map(|v| v.valid), dt, &mut *rand, self.scan.as_ref().map(|s| &s.look), &mut self.look_counts) {
                                k.refused.get_or_insert(e);
                            }
                        } else {
                            self.follow.outs.remove(&i);
                        }
                    }
                    if let (Some(r), None, Some(why)) = (k.refused.as_mut(), aware, self.aware_lost.get(&i))
                        && r.contains("m_5c8")
                    {
                        *r = format!("{r} -- the alertness's input: {why}");
                    }
                }
                // lane aigoto2: a follow an ai::STATE pushed with an AI SEAL its master (Road2 behind Road1): the master's
                // own params, snake path and cell, its body as the caller ticked it
                // (lane n50) a follow behind the player after its death: CZSealBody::OnDeath's SetFollowMaster(0) left it
                // inactive, so CAiStateStack::Tick answers AI_DONE without its Tick (no draw) and pops it -- SIGNAL_1's
                // leaving (`follow_leave`) --, then PreTick's mode-6 dispatch finds no follow: RestoreAiMode (p12-lift-n50
                // 1342: SEALs 3-5 `P - 9 .. n 0`, `f 0 0 0 0`, `g mode 1`). Control N50_NO_DEAD_MASTER=1
                Some(sim::stack::FOLLOW)
                    if am.is_none()
                        && self.seals.iter().any(|s| s.player && !s.alive)
                        && std::env::var_os("N50_NO_DEAD_MASTER").is_none() =>
                {
                    let r = (|| -> Result<(), String> {
                        k.pop_follow_inactive()?;
                        let maps = maps.ok_or("the AI maps")?;
                        if let Some(r) = follow_leave(&mut self.follow, maps, i) {
                            r?;
                        }
                        let top = on_top_of(&self.follow, i);
                        k.restore_ai_mode(&c, top);
                        if let Some(f) = self.follow.followers.get_mut(&i) {
                            f.leg.mode = k.mode;
                        }
                        // the frame from here on: mode 1 over an empty stack -- CreepTick with no goal, StopThrottles(false)
                        // (p12-lift-n50 1343: `Z 0 thr 0 0 0 0 thg 0 0 0`): throttles zero, no stance asked. Left as the
                        // follower's out (the body ticks on it; nothing renews it), or the body is held: no tick, its anim
                        // stopped (1342: anim 18's loop wrapped in the record, not in ours). Control N50_NO_POP_OUT=1
                        if std::env::var_os("N50_NO_POP_OUT").is_none() {
                            self.follow.outs.insert(i, sim::followai::Out::default());
                        }
                        Ok(())
                    })();
                    if let Err(e) = r {
                        k.refused.get_or_insert(format!("the dead master's follow: {e}"));
                    }
                }
                Some(sim::stack::FOLLOW) if am.is_some() => {
                    let (a, mref) = am.unwrap();
                    let name = self.seals.get(a.idx).map_or(String::new(), |s| String::from_utf8_lossy(&s.name).into_owned());
                    if let Some(r) = mref {
                        k.refused.get_or_insert(format!("CAiSFollow::Tick: the master {name} refused ({r})"));
                    } else if !self.follow.bodies.contains_key(&i) || !self.follow.bodies.contains_key(&a.idx) {
                        k.refused.get_or_insert(format!("CAiSFollow::Tick: the follower's or its master {name}'s body not ticked"));
                    } else if let Err(e) = follow_frame(
                        &mut self.follow,
                        &self.seals,
                        maps,
                        i,
                        k.group,
                        k.stack.as_ref().map(|s| s.m10),
                        Some((a, k.follow_cells)),
                        dt,
                        rand,
                        k.look.as_mut().zip(self.scan.as_ref().map(|s| &s.look)),
                        Some(sim::followai::CtlGoal { goal: &mut k.goal, aware: k.aware.decay.value, look9: k.look_mode == Some(9) }),
                        None,
                        None,
                    ) {
                        k.refused.get_or_insert(e);
                    }
                }
                Some(sim::stack::FOLLOW) if self.follow.bodies.contains_key(&i) => {
                    // (lane n47) CanPushAiState(AI_STATE_AVOID, 0) on the stack as the alert tick finds it (asked only by a push)
                    let can = avoid_can_push(k);
                    let cg = Some(sim::followai::CtlGoal { goal: &mut k.goal, aware: k.aware.decay.value, look9: k.look_mode == Some(9) });
                    if let Err(e) = follow_frame(&mut self.follow, &self.seals, maps, i, k.group, k.stack.as_ref().map(|s| s.m10), None, dt, rand, k.look.as_mut().zip(self.scan.as_ref().map(|s| &s.look)), cg, Some(&can), None) {
                        k.refused.get_or_insert(e);
                    } else {
                        // (lane n47) the push took: the stack's, the follow's SIGNAL_2, CAiSAvoid::Begin and its first Tick
                        let top = on_top_of(&self.follow, i);
                        let out = self.follow.outs.get(&i).cloned();
                        if let Err(e) = avoid_push(k, &mut self.follow, &self.seals, maps, i, &c, top, dt, &mut *rand) {
                            k.refused.get_or_insert(format!("PushAiState(AVOID): {e}"));
                        }
                        // (lane n50) the push's and pop's StopThrottles zero the throttles; the body still ticks on them
                        // (sn5-meet6B 2661: SEAL 4's avoid pushed and popped in one frame, the record's `Z 0` then its `b`
                        // line with anim 21's blend done). Removing the out held ours' body a frame: its blends unticked,
                        // the pop a frame late. Control N77_PUSH_HOLDS_BODY=1 (delete at merge)
                        if std::env::var_os("N77_PUSH_HOLDS_BODY").is_none()
                            && k.refused.is_none()
                            && !self.follow.outs.contains_key(&i)
                            && let (Some(mut o), Some(fo)) = (out, self.follow.followers.get(&i))
                        {
                            o.thr = fo.thr;
                            self.follow.outs.insert(i, o);
                        }
                    }
                }
                // (lane n47) the avoidance over a follow (CAiStateStack::Tick: its Tick, running or done -- the pop, the
                // follow back on top and its dispatch; running, mode 1's frame: func_00567690 and CreepTick)
                Some(sim::stack::AVOID) => {
                    let r = (|| -> Result<(), String> {
                        if am.is_some() || !self.follow.bodies.contains_key(&i) {
                            return Err("over a follow behind an AI master, or no body: not carried".into());
                        }
                        let stack_before = k.stack.as_ref().map(|s| s.kinds.clone()).ok_or("the state stack")?;
                        if avoid_tick(k, &mut self.follow, &self.seals, i, dt)? {
                            let top = on_top_of(&self.follow, i);
                            // (lane n50) PreTick's alert tick (func_00556370) runs BEFORE StateTick: it reads the alert record
                            // the avoidance held, and the pop's m_stamp.Reset() comes after it -- so the reset waits for the
                            // follow frame below (its alert tick, handed the stack as it found it). corpseC 1890: bravo2's
                            // record answers `r 1` at the pop frame, PreTick runs mode 4 (CreepTick(dT, false) on the cleared
                            // goal: `k 0 0 0`, StopThrottles) and the body stands; ours reset first and walked the path.
                            // Control N50_POP_RESET_EARLY=1
                            let early = std::env::var_os("N50_POP_RESET_EARLY").is_some();
                            avoid_pop(k, &mut self.follow, i, &c, top, &mut *rand, early)?;
                            if k.stack.as_ref().map(|s| s.top()) != Some(sim::stack::FOLLOW) {
                                return Err("the pop left no follow on top".into());
                            }
                            let cg = Some(sim::followai::CtlGoal { goal: &mut k.goal, aware: k.aware.decay.value, look9: k.look_mode == Some(9) });
                            let r = follow_frame(&mut self.follow, &self.seals, maps, i, k.group, k.stack.as_ref().map(|s| s.m10), None, dt, rand, k.look.as_mut().zip(self.scan.as_ref().map(|s| &s.look)), cg, None, Some((sim::stack::AVOID, &stack_before)));
                            if !early {
                                let clock = self.follow.clock;
                                if let Some(fo) = self.follow.followers.get_mut(&i) {
                                    fo.alert.reset(clock);
                                }
                            }
                            r?;
                        } else {
                            let av = aware.map(|a| a.1);
                            let veh = self.hookups.as_ref().map(|h| h.iter().filter(|x| !x.turret).count());
                            goto_frame(&mut self.follow, &self.seals, maps, i, k, &c, av, veh, target(i).map(|v| v.valid), dt, &mut *rand, self.scan.as_ref().map(|s| &s.look), &mut self.look_counts)?;
                        }
                        Ok(())
                    })();
                    if let Err(e) = r {
                        k.refused.get_or_insert(format!("CAiSAvoid: {e}"));
                    }
                }
                Some(sim::stack::FOLLOW) => {
                    if let Err(e) = follow_tick(&mut self.follow, &self.seals, maps, i, dt) {
                        k.refused.get_or_insert(e);
                    }
                }
                // lane ai22: the target state AttackTick pushed (CAiStateStack::Tick: its own stack empty -- no plan is pushed
                // live -- so its Tick; running, the stack's clock and its step clock by dT; done, the pop)
                Some(sim::stack::TARGET) => {
                    let stack_before = k.stack.as_ref().map(|s| s.kinds.clone());
                    let mut popped = false;
                    let r = (|| -> Result<(), String> {
                        let mut st = k.starget.ok_or("the target state's words (pushed before this side kept them)")?;
                        let v = target(i)?;
                        // lane ai23: its own stack first -- the plan's frame when one is on it
                        let trace = std::env::var("AI23_TRACE").is_ok();
                        let sub = if k.splan.is_some() {
                            k.starget = Some(st);
                            let s = plan_frame(&mut self.follow, maps, self.seals.get(i).map(loaded_team).ok_or("the plan's frame: the SEAL's team (SetAiBit2)")?, i, k, &c, dt)?;
                            st = k.starget.ok_or("the target state's words")?;
                            if trace {
                                let fo = self.follow.followers.get(&i);
                                eprintln!(
                                    "[ai23] seal {i} t {:.3}: plan {:?} (step {:?}), mode {}, the controller's path {:?} state {:?}",
                                    self.follow.clock,
                                    s,
                                    k.splan.as_ref().map(|p| p.phase),
                                    k.mode,
                                    fo.map(|f| f.path.points.iter().map(|q| (q.loc.x, q.loc.y)).collect::<Vec<_>>()),
                                    fo.map(|f| f.path.state)
                                );
                            }
                            s
                        } else {
                            sim::starget::Sub::None
                        };
                        let fo = self.follow.followers.get(&i);
                        let mut h = TargetHost {
                            timer: k.stack_timer,
                            v,
                            maps,
                            plan_c: self.follow.ai9.as_ref().map(|a| &a.plan),
                            here: fo.and_then(|f| f.here),
                            seal_pos: self.follow.bodies.get(&i).map(|b| b.pos),
                            pushed: None,
                            route_free: fo.map(|f| sim::gotoai::path_free(&f.path)),
                        };
                        let pop = st.stack_tick(sub, dt, &mut h)?;
                        if let Some(p) = h.pushed.take() {
                            if trace {
                                eprintln!("[ai23] seal {i} t {:.3}: the target's step 0 pushed CAiSPlan, goal {:?}", self.follow.clock, p.goals);
                            }
                            k.splan = Some(p);
                        }
                        popped = pop;
                        if pop {
                            // SIGNAL_1: its own stack PopAll'd (a plan still on it: Virtual14's end)
                            if let Some(mut p) = k.splan.take() {
                                let maps = maps.ok_or("the AI maps")?;
                                let occ = self.follow.occupied.clone();
                                let occupied = move |l: sim::aimap::Loc| occ.contains(&l);
                                p.leave(&sim::aipath::World { maps, occupied: &occupied })?;
                            }
                            k.starget = None;
                            let top = on_top_of(&self.follow, i);
                            if let Some((stance, bit2)) = k.pop_target(&c, top)? {
                                // func_005F6350(3)'s SetStanceDelayed(stance, -1) and SetAiBit2 on the mover's words
                                let fo = self.follow.followers.get_mut(&i).ok_or("func_005F6350(3): the controller's stance words not made")?;
                                if fo.asked != stance {
                                    let r = 4.656_613e-10f32 * rand() as f32;
                                    fo.m280 = 0.25 + (1.2f32 - 0.25) * r;
                                    fo.asked = stance;
                                }
                                fo.bit2 = Some(bit2);
                            }
                            // (lane n50) the follow uncovered: CAiSFollow::OnSignal(3)'s host part (UpdatePhase(0), the path flag, the
                            // collision) at the pop, as the shot-at state's -- left for a later pass it ran a frame late (cb-shoot-5
                            // 1585: bravo1's follow Tick from step 0, SetRoute's ClearLook(AIL_DEPLOY)). Control N50_NO_POP_SIGNAL=1
                            if std::env::var_os("N50_NO_POP_SIGNAL").is_none() {
                                suspend_effects(k, &mut self.follow, i, rand);
                                if let Some(e) = &k.refused {
                                    return Err(e.clone());
                                }
                            }
                        } else {
                            k.starget = Some(st);
                            k.stack_timer += dt;
                        }
                        Ok(())
                    })();
                    if let Err(e) = r {
                        k.refused.get_or_insert(format!("CAiSTarget: {e}"));
                    }
                    // the mode's frame (OnSignal(0)'s mode 4: CreepTick on the controller's goal; 1 once it is gone) on the
                    // body's path words, as the script's GOTO frames
                    // (lane aibody24) a Navy SEAL's too: PreTick's mode switch is the enemy's, its Navy arm in goto_frame
                    // (func_005FD3E0 on the player)
                    if k.refused.is_none() && self.follow.bodies.contains_key(&i) && k.stack.as_ref().is_some_and(|s| s.is(sim::stack::TARGET)) {
                        let av = aware.map(|a| a.1);
                        let veh = self.hookups.as_ref().map(|h| h.iter().filter(|x| !x.turret).count());
                        if let Err(e) = goto_frame(&mut self.follow, &self.seals, maps, i, k, &c, av, veh, target(i).map(|v| v.valid), dt, &mut *rand, self.scan.as_ref().map(|s| &s.look), &mut self.look_counts) {
                            k.refused.get_or_insert(e);
                        }
                    } else if k.refused.is_none() && navy && !self.follow.bodies.contains_key(&i) {
                        k.refused.get_or_insert("the target state on a Navy SEAL: its mode frame without a body".into());
                    } else if k.refused.is_none()
                        && popped
                        && k.stack.as_ref().map(|s| s.top()) == Some(sim::stack::FOLLOW)
                        && std::env::var_os("N50_NO_TARGET_FOLLOW").is_none()
                    {
                        // (lane n50) the target popped back to a follow (cb-shoot-5 1584: able2's `P - 12`, then `t mode 6`):
                        // StateTick ticked the target, not the follow, and PreTick's dispatch is the follow's mode 6 (its
                        // OnSignal(3)) in the same frame -- the follow frame with the stack the alert tick found, as the
                        // avoidance's pop (lane n47). Control N50_NO_TARGET_FOLLOW=1
                        let r = (|| -> Result<(), String> {
                            if am.is_some() || !self.follow.bodies.contains_key(&i) {
                                return Err("over a follow behind an AI master, or no body: not carried".into());
                            }
                            let before = stack_before.as_ref().ok_or("the state stack")?;
                            let cg = Some(sim::followai::CtlGoal { goal: &mut k.goal, aware: k.aware.decay.value, look9: k.look_mode == Some(9) });
                            follow_frame(&mut self.follow, &self.seals, maps, i, k.group, k.stack.as_ref().map(|s| s.m10), None, dt, rand, k.look.as_mut().zip(self.scan.as_ref().map(|s| &s.look)), cg, None, Some((sim::stack::TARGET, before)))
                        })();
                        if let Err(e) = r {
                            k.refused.get_or_insert(format!("CAiSTarget's pop to the follow: {e}"));
                        }
                    }
                }
                // lane aibody12: the reload AttackTick pushed (CAiStateStack::Tick: its own stack first -- the hide plan's frame
                // when one is on it --, then its Tick once that stack is empty, else Virtual14; done, the pop: its own
                // stack PopAll'd (the plan left), SIGNAL_3 to the state under it)
                Some(sim::stack::RELOAD) => {
                    let popped_now = std::cell::Cell::new(false);
                    let r = (|| -> Result<(), String> {
                        let mut st = k.sreload.ok_or("the reload's words (pushed before this side kept them)")?;
                        let v = target(i)?;
                        let sub = if k.splan.is_some() { plan_frame(&mut self.follow, maps, self.seals.get(i).map(loaded_team).ok_or("the plan's frame: the SEAL's team (SetAiBit2)")?, i, k, &c, dt)? } else { sim::starget::Sub::None };
                        let before = st.phase;
                        let seal_pos = self.follow.bodies.get(&i).map(|b| b.pos);
                        let plan_c = self.follow.ai9.as_ref().map(|a| a.plan.clone());
                        let fo = self.follow.followers.get_mut(&i).ok_or("the reload: the controller's stance words not made")?;
                        let (pop, pushed) = {
                            let mut h = ReloadHost { fo, k: &mut *k, v, maps, plan_c: plan_c.as_ref(), seal_pos, pushed: None, rand: &mut *rand, census: i, navy };
                            let pop = st.stack_tick(sub, dt, &mut h)?;
                            (pop, h.pushed.take())
                        };
                        if std::env::var("AI23_TRACE").is_ok() {
                            eprintln!("[ab12] seal {i} t {:.3}: reload step {before} -> {} (flags {:x}, time {}), sub {sub:?}, plan pushed {}, pop {pop}", self.follow.clock, st.phase, st.flags, st.time, pushed.is_some());
                        }
                        if let Some(p) = pushed {
                            k.splan = Some(p);
                        }
                        if pop {
                            if let Some(mut p) = k.splan.take() {
                                let maps = maps.ok_or("the AI maps")?;
                                let occ = self.follow.occupied.clone();
                                let occupied = move |l: sim::aimap::Loc| occ.contains(&l);
                                p.leave(&sim::aipath::World { maps, occupied: &occupied })?;
                            }
                            k.sreload = None;
                            self.reloads_done += 1;
                            popped_now.set(true);
                            let top = on_top_of(&self.follow, i);
                            if let Some((stance, bit2)) = k.pop_target(&c, top)? {
                                let fo = self.follow.followers.get_mut(&i).ok_or("func_005F6350(3): the controller's stance words not made")?;
                                if fo.asked != stance {
                                    let r = 4.656_613e-10f32 * rand() as f32;
                                    fo.m280 = 0.25 + (1.2f32 - 0.25) * r;
                                    fo.asked = stance;
                                }
                                fo.bit2 = Some(bit2);
                            }
                        } else {
                            k.sreload = Some(st);
                            k.stack_timer += dt;
                        }
                        Ok(())
                    })();
                    if let Err(e) = r {
                        k.refused.get_or_insert(format!("CAiSReload: {e}"));
                    }
                    // the mode's frame (the plan's CopyPlan: 3, the route walked; 1 standing) on the body's path words
                    // (lane n50) -- the pop's frame too: the mode dispatch follows StateTick whatever it left on top
                    // (cb-die-1 1652: SEAL 6's `P - 20`, then mode 1's CreepTick with no goal, StopThrottles). Control
                    // N50_NO_POP_MODE_FRAME=1
                    let pop_frame = popped_now.get() && std::env::var_os("N50_NO_POP_MODE_FRAME").is_none();
                    if k.refused.is_none() && !navy && self.follow.bodies.contains_key(&i) && (pop_frame || k.stack.as_ref().is_some_and(|s| s.is(sim::stack::RELOAD))) {
                        let av = aware.map(|a| a.1);
                        let veh = self.hookups.as_ref().map(|h| h.iter().filter(|x| !x.turret).count());
                        if let Err(e) = goto_frame(&mut self.follow, &self.seals, maps, i, k, &c, av, veh, target(i).map(|v| v.valid), dt, &mut *rand, self.scan.as_ref().map(|s| &s.look), &mut self.look_counts) {
                            k.refused.get_or_insert(e);
                        }
                    } else if k.refused.is_none() && navy {
                        k.refused.get_or_insert("the reload on a Navy SEAL: its mode frame (the follow's) not written".into());
                    }
                }
                // lane ai24: the pursuit AttackTick pushed (CAiStateStack::Tick: its own stack never pushed -- its Tick;
                // running, the stack's clock by dT; done, the pop with SIGNAL_3 to the script under it)
                Some(sim::stack::PURSUE) => {
                    let stack_before = k.stack.as_ref().map(|s| s.kinds.clone());
                    let mut popped = false;
                    let r = (|| -> Result<(), String> {
                        let mut st = k.spursue.ok_or("the pursuit's words (pushed before this side kept them)")?;
                        let v = target(i)?;
                        let maps = maps.ok_or("the pursuit: no AI maps")?;
                        let kc = self.follow.ai9.clone().ok_or("the pursuit: the planners' tunings not read")?;
                        let top = on_top_of(&self.follow, i);
                        let before = st.m.phase;
                        let pop = {
                            let mut h = PursueHost {
                                k: &mut *k,
                                c: &c,
                                v,
                                maps,
                                plan: &kc.plan,
                                follow: &mut self.follow,
                                i,
                                top,
                                rand: &mut *rand,
                                lk: self.scan.as_ref().map(|s| &s.look),
                                counts: &mut self.look_counts,
                                last_pos_update: false,
                                team: self.seals.get(i).map(loaded_team).ok_or("the pursuit: the SEAL's team (SetAiBit2)")?,
                            };
                            let r = st.stack_tick(dt, &mut h);
                            if h.last_pos_update {
                                self.last_pos_updates.push(i);
                                if let Some(Ok(v)) = self.views.get_mut(i) {
                                    v.last_pos = h.v.last_pos;
                                }
                            }
                            r?
                        };
                        if std::env::var("AI23_TRACE").is_ok() {
                            eprintln!(
                                "[ai24] seal {i} t {:.3}: pursuit step {before} -> {} (flags {:x}, m_5c {}), pop {pop}, mode {}, path {:?}",
                                self.follow.clock,
                                st.m.phase,
                                st.m.flags,
                                st.m.m5c,
                                k.mode,
                                self.follow.followers.get(&i).map(|f| f.path.points.iter().map(|q| (q.loc.x, q.loc.y)).collect::<Vec<_>>())
                            );
                        }
                        popped = pop;
                        if pop {
                            k.spursue = None;
                            let top = on_top_of(&self.follow, i);
                            if let Some((stance, bit2)) = k.pop_target(&c, top)? {
                                let fo = self.follow.followers.get_mut(&i).ok_or("func_005F6350(3): the controller's stance words not made")?;
                                if fo.asked != stance {
                                    let r = 4.656_613e-10f32 * rand() as f32;
                                    fo.m280 = 0.25 + (1.2f32 - 0.25) * r;
                                    fo.asked = stance;
                                }
                                fo.bit2 = Some(bit2);
                            }
                            // (lane n50) the follow uncovered: CAiSFollow::OnSignal(3)'s host part (UpdatePhase(0), the path flag, the
                            // collision) at the pop, as the shot-at state's -- left for a later pass it ran a frame late (cb-shoot-5
                            // 1585: bravo1's follow Tick from step 0, SetRoute's ClearLook(AIL_DEPLOY)). Control N50_NO_POP_SIGNAL=1
                            if std::env::var_os("N50_NO_POP_SIGNAL").is_none() {
                                suspend_effects(k, &mut self.follow, i, rand);
                                if let Some(e) = &k.refused {
                                    return Err(e.clone());
                                }
                            }
                        } else {
                            k.spursue = Some(st);
                            k.stack_timer += dt;
                        }
                        Ok(())
                    })();
                    if let Err(e) = r {
                        k.refused.get_or_insert(format!("CAiSPursue: {e}"));
                    }
                    // the mode's frame (3: the route walked; 1: standing) on the body's path words
                    // (lane aibody24) a Navy SEAL's too (PreTick's Navy arm in goto_frame)
                    if k.refused.is_none() && self.follow.bodies.contains_key(&i) && k.stack.as_ref().is_some_and(|s| s.is(sim::stack::PURSUE)) {
                        let av = aware.map(|a| a.1);
                        let veh = self.hookups.as_ref().map(|h| h.iter().filter(|x| !x.turret).count());
                        if let Err(e) = goto_frame(&mut self.follow, &self.seals, maps, i, k, &c, av, veh, target(i).map(|v| v.valid), dt, &mut *rand, self.scan.as_ref().map(|s| &s.look), &mut self.look_counts) {
                            k.refused.get_or_insert(e);
                        }
                    }
                    // (lane n50) popped back to a follow (cb-shoot-5 1584: able2's and bravo1's `P - 12`, then `t mode 6`): the
                    // follow's mode-6 dispatch in the same frame, as the target's pop
                    if k.refused.is_none()
                        && popped
                        && k.stack.as_ref().map(|s| s.top()) == Some(sim::stack::FOLLOW)
                        && std::env::var_os("N50_NO_TARGET_FOLLOW").is_none()
                    {
                        let r = (|| -> Result<(), String> {
                            if am.is_some() || !self.follow.bodies.contains_key(&i) {
                                return Err("over a follow behind an AI master, or no body: not carried".into());
                            }
                            let before = stack_before.as_ref().ok_or("the state stack")?;
                            let cg = Some(sim::followai::CtlGoal { goal: &mut k.goal, aware: k.aware.decay.value, look9: k.look_mode == Some(9) });
                            follow_frame(&mut self.follow, &self.seals, maps, i, k.group, k.stack.as_ref().map(|s| s.m10), None, dt, rand, k.look.as_mut().zip(self.scan.as_ref().map(|s| &s.look)), cg, None, Some((sim::stack::PURSUE, before)))
                        })();
                        if let Err(e) = r {
                            k.refused.get_or_insert(format!("CAiSPursue's pop to the follow: {e}"));
                        }
                    }
                    // (lane n50) popped back to the script (cb-die-1 1543: Road1's `P *` at step 5, then `t mode 3 1`): the
                    // throttles' ramp (func_0056C550) in the same frame, on the goals as they stand -- ours ran none that frame
                    // and the body turned on the last frame's throttle (the record's body: -0.335 -> -0.2009). The whole mode
                    // frame (goto_frame) there walked the pursuit's old route at 1544: not that.
                    // Control N50_NO_POP_MODE=1
                    if k.refused.is_none()
                        && popped
                        && !navy
                        && k.stack.as_ref().map(|s| s.top()) == Some(sim::stack::SCRIPT)
                        && self.follow.bodies.contains_key(&i)
                        && (k.mode == 3 || ((k.mode == 1 || k.mode == 2) && self.follow.followers.contains_key(&i)))
                        && std::env::var_os("N50_NO_POP_MODE").is_none()
                    {
                        if let (Some(a9), Some(fo)) = (self.follow.ai9.as_ref(), self.follow.followers.get_mut(&i)) {
                            let a = sim::ai::ApproachIn { mode: k.mode, state: sim::stack::SCRIPT, look_mode: k.look_mode.map_or(0, i32::from), thr: fo.thr, goal: fo.thg, thr3: fo.thr[3] };
                            fo.thr = sim::ai::approach(&a9.ai, &a, dt);
                            // the body's throttles this frame (the last mode frame's hand-over, else none)
                            if let Some(o) = self.follow.outs.get_mut(&i) {
                                o.thr = fo.thr;
                            }
                        }
                    }
                }
                // lane ai27: the rush an ai::STATE pushed (CAiStateStack::Tick: its own stack first -- the plan's frame when
                // one is on it --, then its Tick with the stack empty, the base's Virtual14 (running) while a plan runs;
                // done, the pop: its own stack PopAll'd, OnSignal(1) -- the count, func_005628F0 --, SIGNAL_3 under it)
                Some(sim::stack::RUSH) => {
                    let r = (|| -> Result<(), String> {
                        let mut st = k.srush.ok_or("the rush's words (pushed before this side kept them)")?;
                        let v = target(i)?;
                        let maps = maps.ok_or("the rush: no AI maps")?;
                        let mut g = self.follow.rush_g.ok_or("the rush's globals (OVL2) not read")?;
                        let trace = std::env::var("AI23_TRACE").is_ok();
                        let sub = if k.splan.is_some() { plan_frame(&mut self.follow, Some(maps), self.seals.get(i).map(loaded_team).ok_or("the plan's frame: the SEAL's team (SetAiBit2)")?, i, k, &c, dt)? } else { sim::starget::Sub::None };
                        let before = st.phase;
                        let top = on_top_of(&self.follow, i);
                        let (res, pushed, pursue) = if !st.active {
                            (sim::rush::AI_DONE, None, false)
                        } else if sub == sim::starget::Sub::Running {
                            (sim::rush::AI_RUNNING, None, false)
                        } else {
                            let mut h = RushHost { k: &mut *k, c: &c, v, maps, follow: &mut self.follow, seals: &self.seals, i, top, rand: &mut *rand, pushed: None, pursue: false };
                            let res = st.tick(&mut g, &mut h)?;
                            (res, h.pushed.take(), h.pursue)
                        };
                        self.follow.rush_g = Some(g);
                        if trace {
                            eprintln!(
                                "[ai27] seal {i} t {:.3}: rush step {before} -> {} (flags {:x}, active {}), sub {sub:?}, res {res}, plan pushed {}, pursue {pursue}, count {}, mode {}, path {:?}",
                                self.follow.clock,
                                st.phase,
                                st.flags,
                                st.active,
                                pushed.is_some(),
                                g.count,
                                k.mode,
                                self.follow.followers.get(&i).map(|f| f.path.points.iter().map(|q| (q.loc.x, q.loc.y)).collect::<Vec<_>>())
                            );
                        }
                        if let Some(p) = pushed {
                            k.splan = Some(p);
                        }
                        if res != sim::rush::AI_RUNNING {
                            // SIGNAL_1: its own stack PopAll'd (a plan still on it left), OnSignal(1)
                            if let Some(mut p) = k.splan.take() {
                                let occ = self.follow.occupied.clone();
                                let occupied = move |l: sim::aimap::Loc| occ.contains(&l);
                                p.leave(&sim::aipath::World { maps, occupied: &occupied })?;
                            }
                            if st.on_leave()
                                && let Some(g) = self.follow.rush_g.as_mut()
                            {
                                g.count -= 1;
                            }
                            {
                                let occ = self.follow.occupied.clone();
                                let occupied = move |l: sim::aimap::Loc| occ.contains(&l);
                                let w = sim::aipath::World { maps, occupied: &occupied };
                                if let Some(fo) = self.follow.followers.get_mut(&i) {
                                    sim::gotoai::drop_route(&w, fo)?;
                                }
                            }
                            k.srush = None;
                            let top = on_top_of(&self.follow, i);
                            if let Some((stance, bit2)) = k.pop_target(&c, top)? {
                                let fo = self.follow.followers.get_mut(&i).ok_or("func_005F6350(3): the controller's stance words not made")?;
                                if fo.asked != stance {
                                    let r = 4.656_613e-10f32 * rand() as f32;
                                    fo.m280 = 0.25 + (1.2f32 - 0.25) * r;
                                    fo.asked = stance;
                                }
                                fo.bit2 = Some(bit2);
                            }
                        } else {
                            st.phase_time += dt;
                            // a PURSUE pushed over it: the rush's words kept under it
                            k.srush = Some(st);
                            k.stack_timer += dt;
                        }
                        Ok(())
                    })();
                    if let Err(e) = r {
                        k.refused.get_or_insert(format!("CAiSRush: {e}"));
                    }
                    if k.refused.is_none() && !navy && self.follow.bodies.contains_key(&i) && k.stack.as_ref().is_some_and(|s| s.is(sim::stack::RUSH)) {
                        let av = aware.map(|a| a.1);
                        let veh = self.hookups.as_ref().map(|h| h.iter().filter(|x| !x.turret).count());
                        if let Err(e) = goto_frame(&mut self.follow, &self.seals, maps, i, k, &c, av, veh, target(i).map(|v| v.valid), dt, &mut *rand, self.scan.as_ref().map(|s| &s.look), &mut self.look_counts) {
                            k.refused.get_or_insert(e);
                        }
                    }
                }
                // (lane aibody14) the shot-at state pushed: its Tick reads m_aibit7 first (fleeing: straight to step 5), which
                // CSealCtrlAi::Tick's courage/threat test (seal_ai.cpp 7660, before the push) sets -- not computed here
                // (lane aibody15) the shot-at state's frame (CAiStateStack::Tick: its own stack -- the hide plan step 2 pushed
                // -- first, its Tick or Virtual14, the pop with signal 1) on the controller's words, the mode's frame after
                Some(SHOTAT) => {
                    let stack_before = k.stack.as_ref().map(|s| s.kinds.clone());
                    let mut popped = false;
                    let r = (|| -> Result<(), String> {
                        let st0 = k.sshotat.ok_or("the shot-at state's words (pushed before this side kept them)")?;
                        let sub = if k.splan.is_some() { plan_frame(&mut self.follow, maps, self.seals.get(i).map(loaded_team).ok_or("the plan's frame: the SEAL's team (SetAiBit2)")?, i, k, &c, dt)? } else { sim::starget::Sub::None };
                        // (lane n50) the words read AFTER the plan's frame: its end steps the shot-at state (PlanSucceeded /
                        // PlanFailed, the plan's m_124 / m_128 on m_114) on k.sshotat -- a copy taken before lost it, and
                        // SEAL 5's sn5-meet6B SHOTAT ran step 4 at 1743 where the record's plan had made it 3 at 1640
                        let mut st = if std::env::var_os("N71_STALE_SHOTAT").is_some() { st0 } else { k.sshotat.ok_or("the shot-at state's words")? };
                        let sub = match sub {
                            sim::starget::Sub::None => sim::shotat::Sub::None,
                            sim::starget::Sub::Running => sim::shotat::Sub::Running,
                            sim::starget::Sub::Finished => sim::shotat::Sub::Finished,
                        };
                        let body = self.follow.bodies.get(&i).cloned();
                        let plan_c = self.follow.ai9.as_ref().map(|a| (a.plan.clone(), a.hide.clone()));
                        let sk = self.shotat_k.ok_or("the shot-at state's data (data_0064FDE8, data_0064FF60) not read")?;
                        let top = on_top_of(&self.follow, i);
                        let delay = c.aware_delay();
                        let full_auto = target(i).ok().and_then(|v| v.full_auto);
                        let fo = self.follow.followers.get_mut(&i).ok_or("the shot-at state: the controller's stance words not made")?;
                        let before = st.phase;
                        let (pop, pushed, ended, fx) = {
                            let mut h = ShotTickHost {
                                fo,
                                k: &mut *k,
                                c: &c,
                                sk,
                                body,
                                maps,
                                plan_c: plan_c.as_ref(),
                                navy,
                                top,
                                delay,
                                rand: &mut *rand,
                                lk: self.scan.as_ref().map(|s| &s.look),
                                counts: &mut self.look_counts,
                                pushed: None,
                                fx: vec![],
                                full_auto,
                                census: i,
                                team: self.seals.get(i).map(loaded_team).ok_or("the shot-at state: the SEAL's team (SetAiBit2)")?,
                            };
                            // the stamp byte (m_stamp.m_8, the controller's 0x32C): the alert record's level, carried on the
                            // follower's words (lane ai11's CAlertLevel)
                            let stamp8 = h.fo.alert.level;
                            let (pop, ended) = st.stack_tick(sub, stamp8, dt, &mut h)?;
                            (pop, h.pushed.take(), ended, std::mem::take(&mut h.fx))
                        };
                        // Virtual14 told the hide plan to end (SetActive(false) on the sub-state): its next frame pops it
                        if ended && let Some(p) = k.splan.as_mut() {
                            p.active = false;
                        }
                        if std::env::var("AB15_TRACE").is_ok() {
                            eprintln!("[ab15] seal {i} t {:.3}: shot-at step {before} -> {} (time {}), sub {sub:?}, plan pushed {}, pop {pop}, fx {fx:?}", self.follow.clock, st.phase, st.time, pushed.is_some());
                        }
                        self.shotat_fx.extend(fx.into_iter().map(|x| (i, x)));
                        if let Some(p) = pushed {
                            k.splan = Some(p);
                        }
                        if pop {
                            if let Some(mut p) = k.splan.take() {
                                let maps = maps.ok_or("the AI maps")?;
                                let occ = self.follow.occupied.clone();
                                let occupied = move |l: sim::aimap::Loc| occ.contains(&l);
                                p.leave(&sim::aipath::World { maps, occupied: &occupied })?;
                            }
                            k.sshotat = None;
                            popped = true;
                            self.shotat_done += 1;
                            let top = on_top_of(&self.follow, i);
                            if let Some((stance, bit2)) = k.pop_target(&c, top)? {
                                let fo = self.follow.followers.get_mut(&i).ok_or("func_005F6350(3): the controller's stance words not made")?;
                                if fo.asked != stance {
                                    let r = 4.656_613e-10f32 * rand() as f32;
                                    fo.m280 = 0.25 + (1.2f32 - 0.25) * r;
                                    fo.asked = stance;
                                }
                                fo.bit2 = Some(bit2);
                            }
                            // (lane aibody16) the follow uncovered: CAiSFollow::OnSignal(3)'s host part (after func_005F6350(3))
                            suspend_effects(k, &mut self.follow, i, rand);
                            if let Some(e) = &k.refused {
                                return Err(e.clone());
                            }
                        } else {
                            k.sshotat = Some(st);
                            k.stack_timer += dt;
                        }
                        Ok(())
                    })();
                    if let Err(e) = r {
                        k.refused.get_or_insert(format!("CAiSShotAt: {e}"));
                    }
                    // (lane aibody21) a Navy SEAL's too: CSealCtrlAi::PreTick's mode 4 is CreepTick(dT, walk) for any AI (the
                    // Navy test there is PURSUE's and TARGET's alone), on the follow's words (its leg's 0x264 bits)
                    if k.refused.is_none() && self.follow.bodies.contains_key(&i) && k.stack.as_ref().is_some_and(|s| s.is(SHOTAT)) {
                        let av = aware.map(|a| a.1);
                        let veh = self.hookups.as_ref().map(|h| h.iter().filter(|x| !x.turret).count());
                        if let Err(e) = goto_frame(&mut self.follow, &self.seals, maps, i, k, &c, av, veh, target(i).map(|v| v.valid), dt, &mut *rand, self.scan.as_ref().map(|s| &s.look), &mut self.look_counts) {
                            k.refused.get_or_insert(e);
                        }
                    } else if k.refused.is_none()
                        && popped
                        && k.stack.as_ref().map(|s| s.top()) == Some(sim::stack::FOLLOW)
                        && std::env::var_os("N50_NO_SHOTAT_FOLLOW").is_none()
                    {
                        // (lane n50) the shot-at state popped back to a follow (corpseC 1603: able2's `P - 19 .. n 1 s 9`, then
                        // `t mode 6` and `g` with the follow's throttles, its body moving on): PreTick's dispatch is the
                        // follow's mode 6 in the same frame -- as the target's pop (cb-shoot-5 1584). Without it the follower
                        // had no out that frame and its body held still. Control N50_NO_SHOTAT_FOLLOW=1
                        let r = (|| -> Result<(), String> {
                            if am.is_some() || !self.follow.bodies.contains_key(&i) {
                                return Err("over a follow behind an AI master, or no body: not carried".into());
                            }
                            let before = stack_before.as_ref().ok_or("the state stack")?;
                            let cg = Some(sim::followai::CtlGoal { goal: &mut k.goal, aware: k.aware.decay.value, look9: k.look_mode == Some(9) });
                            follow_frame(&mut self.follow, &self.seals, maps, i, k.group, k.stack.as_ref().map(|s| s.m10), None, dt, rand, k.look.as_mut().zip(self.scan.as_ref().map(|s| &s.look)), cg, None, Some((SHOTAT, before)))
                        })();
                        if let Err(e) = r {
                            k.refused.get_or_insert(format!("CAiSShotAt's pop to the follow: {e}"));
                        }
                    }
                }
                Some(t) => {
                    k.refused.get_or_insert(format!("CSealCtrlAi::Tick: state {t}'s Tick not written record-free"));
                }
                // StateTick over an empty stack returns at once (the script is pushed by the walk's `<name>_start`)
                // (lane n50) ... but PreTick's mode dispatch still runs (seal_ai.cpp ~7480: func_00556370, StateTick, then the
                // switch on m_3f4): a follower popped off a dead master is mode 1 over an empty stack -- func_00567690 (the
                // glance's countdown, CreepTick on the controller's goal: ScanTick's SetGoalDir(1) turns it, p12-lift-hf 1343
                // `G 1 1 ..`, anim 21 at 1344) and func_0056A760. Its mover is the follow's (kept in `followers` by the pop).
                // Control N50_NO_EMPTY_MOVE=1
                None if k.stack.is_some() => {
                    if (k.mode == 1 || k.mode == 2)
                        && self.follow.bodies.contains_key(&i)
                        && self.follow.followers.contains_key(&i)
                        && std::env::var_os("N50_NO_EMPTY_MOVE").is_none()
                    {
                        let av = aware.map(|a| a.1);
                        let veh = self.hookups.as_ref().map(|h| h.iter().filter(|x| !x.turret).count());
                        if let Err(e) = goto_frame(&mut self.follow, &self.seals, maps, i, k, &c, av, veh, target(i).map(|v| v.valid), dt, &mut *rand, self.scan.as_ref().map(|s| &s.look), &mut self.look_counts) {
                            k.refused.get_or_insert(e);
                        }
                    }
                }
                None => {
                    k.refused.get_or_insert("CSealCtrlAi::Tick: the state stack not computed".into());
                }
            }
            }
            // (lane n50) the Tick part below is a dead AI's too ('pre's break): the controller found again past the seat
            let Some(k) = self.ctls[i].as_mut() else { continue };
            // (lane aibody14) CSealCtrlAi::Tick's under-fire push (seal_ai.cpp 7697, after func_00561B90): m_underfire past
            // data_0064FDE8 and SHOTAT not on top -- PushAiState(SHOTAT, 0) (CanPushAiState(19, 0); its SIGNAL_0 is
            // CAiSShotAt::OnSignal(0): the stance noted, Random(0.05, 0.2), under the general alert the order anim), then
            // m_5c = m_724 and CSealCtrl::PlayAiSound(13, 0.15, AIE_NONE) (Chance(0.15)'s draw; the sound not modelled, no
            // event for AIE_NONE); refused, SetAiAware(DIRECTION, &m_724, -1) and the words cleared. The m_cone_vec /
            // m_cone_dot it also writes are the view cone's, made again by the next UpdateViewCone (`view_cone_ai`).
            // (lane aibody15) Tick's flee test (seal_ai.cpp 7647: before DoReaction and the push) -- TargetHeld from the own
            // target's view, read only with the courage data_0064FE40
            if k.refused.is_none() {
                let held = target(i).ok().map(|v| v.valid && v.held);
                let team = self.seals.get(i).map_or(0, loaded_team);
                if let Err(e) = k.flee_test(&c, navy, team, held) {
                    k.refused.get_or_insert(e);
                }
            }
            if k.refused.is_none() {
                let r = (|| -> Result<(), String> {
                    let (_, push_at, _) = c.under.ok_or("CSealCtrlAi::Tick: the under-fire data (data_0064FDD8..) not read")?;
                    let st = match k.stack.clone() {
                        Some(st) if !(k.underfire.value <= push_at) && st.top() != SHOTAT => st,
                        _ => return Ok(()),
                    };
                    let held = k.script.as_ref().is_some_and(|s| s.f.w.hold) && st.kinds.contains(&sim::stack::SCRIPT);
                    let pi = sim::stack::PushIn { bits: (k.asleep as u32) << 8 | (k.snoozing as u32) << 9, alive, m14: (held as u32) << 2, stun: false, script: None, own_rec: None };
                    let script = k.script.as_ref().map(|s| (s.f.w.hold, s.f.w.mode, s.f.w.m60, k.aware.band() as i32));
                    let ok = sim::stack::can_push(SHOTAT, 0, &st, &pi, || sim::stack::own_can_push(st.top(), SHOTAT, script))?;
                    let pushed = if ok {
                        let top = on_top_of(&self.follow, i);
                        k.stack_push(&c, SHOTAT, top).ok_or_else(|| k.refused.clone().unwrap_or_default())?
                    } else {
                        false
                    };
                    if pushed {
                        // (lane aibody15) the covered state's saves (func_005F6350(2): m_stance and m_aibit2 as the mover keeps
                        // them), as reload_push's
                        let bits = stance_bits(&self.follow, i);
                        let cv = if let Some(cv) = k.tp_covered.as_mut().filter(|cv| cv.stance.is_none()) {
                            Some(cv)
                        } else if let Some(cv) = k.rush_covered.as_mut().filter(|cv| cv.stance.is_none()) {
                            Some(cv)
                        } else if let Some(cv) = k.follow_covered.as_mut().filter(|cv| cv.stance.is_none()) {
                            Some(cv)
                        } else {
                            k.script.as_mut().and_then(|sc| sc.covered.as_mut()).filter(|cv| cv.stance.is_none())
                        };
                        if let Some(cv) = cv {
                            cv.stance = bits.map(|b| b.0);
                            cv.bit2 = bits.and_then(|b| b.1);
                        }
                        // (lane aibody16) a follow covered: CAiSFollow::OnSignal(2)'s host part at once (the path flag, the
                        // collision, bit 2)
                        suspend_effects(k, &mut self.follow, i, rand);
                        if let Some(e) = &k.refused {
                            return Err(e.clone());
                        }
                        let fo = self.follow.followers.get(&i).ok_or("CAiSShotAt::OnSignal(0): the controller's stance words not made")?;
                        if k.aware.band() >= sim::aware::GENERAL && std::env::var("N50_NO_LATE_SHOTAT").map_or(true, |v| v != "1") {
                            // (lane n50) `shotat_late`: the push's words now, its two draws at the AI's Tick half
                            k.sshotat = Some(sim::shotat::ShotAt { active: true, p5c: k.m724, stance: fo.stance, ..Default::default() });
                            k.stack_timer = 0.0;
                            self.shotat_late.push(i);
                            self.shotat_pushes += 1;
                            return Ok(());
                        }
                        let mut h = ShotHost { stance: fo.stance, aware: k.aware.band(), timer: 0.0, rand: &mut *rand, order: None };
                        let s = sim::shotat::ShotAt::begin(k.m724, &mut h)?;
                        k.sshotat = Some(s);
                        k.stack_timer = 0.0;
                        // (lane n48) CSealCtrl's PlayAiSound: played, PlayAt queues the voice at m_posW (the base's: no Navy arm)
                        if sim::shotat::rfloat_chance(0.15, &mut h) {
                            let at = self.follow.bodies.get(&i).map(|b| b.pos).ok_or("PlayAiSound(13): the SEAL's m_posW (its body not ticked)")?;
                            crate::vocal::play_at(i, 13, Some(at));
                        }
                        // (lane aibody15) func_00571010's band test (the priority 2's level): past it, func_00571150 on
                        // the body (the host's, before the body's next tick: it writes the word)
                        if let Some((draw, band)) = h.order
                            && band <= 2
                        {
                            k.effects.push(sim::aitask::Effect::OrderAnim { draw, kind: 0, pri: 2, band, state: 11 });
                            self.order_anims += 1;
                        }
                        self.shotat_pushes += 1;
                    } else {
                        let delay = c.aware_delay();
                        k.aware.set_band(sim::aware::Who { asleep15: false, alive }, sim::aware::DIRECTION, -1.0, navy, delay).map_err(|e| e.to_string())?;
                        k.underfire.value = 0.0;
                        k.underfire.goal = 0.0;
                        k.m730 = None;
                        self.shotat_refused += 1;
                    }
                    Ok(())
                })();
                if let Err(e) = r {
                    k.refused.get_or_insert(format!("PushAiState(SHOTAT): {e}"));
                }
            }
            // Tick's alertness part (awake, so bit 15's guard is off; (lane n50) a dead AI's too: SetAiAware's own arm).
            // (lane n50) Run after EVERY AI's PreTick (`aware_ticks` below): CZSealBody::Tick calls ctrl->Tick in the
            // entity Tick pass, so a later AI's SensorPreTick reads this one's m_aware before its DecayTick -- corpseC
            // 1668: SEAL 5's AcquireAiAware from SEAL 3 takes 0.95 x 0.94905 (SEAL 3's value before its decay), not the
            // decayed 0.946. Control N50_AWARE_EARLY=1
            if std::env::var_os("N50_AWARE_EARLY").is_some() {
                if k.refused.is_none()
                    && let Err(e) = k.aware_tick(&c, sim::aware::Who { asleep15: false, alive }, navy, dt)
                {
                    k.refused.get_or_insert(e);
                }
            } else {
                aware_ticks.push((i, alive, navy));
            }
            // lane aibody6: a band's weapon kind taken there (func_0057D710 inside Tick); (lane ai4) its GetScript draws
            // are the body's Tick's, after its ScanTick (CZSealBody::Tick calls ctrl->Tick at its head): left to the host
            k.defer_takes();
        }
        // (lane n50) each AI's CSealCtrlAi::Tick alertness part, in the entity Tick pass's order, after every PreTick
        for (i, alive, navy) in aware_ticks {
            if let Some(Some(k)) = self.ctls.get_mut(i)
                && k.refused.is_none()
                && let Err(e) = k.aware_tick(&c, sim::aware::Who { asleep15: false, alive }, navy, dt)
            {
                k.refused.get_or_insert(e);
            }
            // the band's weapon take it asked, left to the body's Tick as in the loop
            if let Some(Some(k)) = self.ctls.get_mut(i) {
                k.defer_takes();
            }
        }
        // (lane n48) ai_posttick (task 10.7, after the entities' ticks): Next(m_list.size(), 1)
        if let Some(Ok(s)) = self.slice1.as_mut() {
            s.next(total, 1);
        }
        seat(Seat::End, self);
        self.apply_seq(z);
    }

    /// Lane aistate2: the snoozer's pass (CSealCtrlAi::PreTick(float, void *), seal_sensors.cpp: the "ai_pre_tick" task,
    /// before the AIs' Ticks, once snooze_time passes snooze_rate offline; `sim::snooze::pass`, held by lane sense's
    /// snooze_record) as far as it is decided without what is not computed here. The pass reads the player's target list,
    /// its visibility of each AI and its view cone (lane sense3's sightings: not on master), and theMission's
    /// m_ai_active_limit / m_ai_unsnoozable_limit (not read here) -- but only for a candidate: an awake AI (bits 8 and 9
    /// clear) outside both bands (XZ within 400 and -100..300 in height of the player and of squad 3's leader) or a
    /// dozing one beyond 200 of both. With none the pass answers nothing (`awake` and `snoozing` empty: no
    /// SetSnoozing), whatever those inputs. So at each pass (snooze_time from InitAi's -2 past snooze_rate 1.0: the
    /// first ~3 s in, then each second) every controller that could be a candidate is refused with the reason, and the others go on; the target list is taken as every AI
    /// SEAL (a superset: an AI not on it is no candidate). The leader is squad 3's first SEAL (InitalizeSealUnit's
    /// bit 3, the entity order: `sim::aitask::sp_unit_of`). A pass whose answer is computed lands with lane sense3.
    fn snooze_check(&mut self, c: &sim::aitask::Consts, rand: &mut dyn FnMut() -> i32) {
        let Some((player, _, _)) = self.follow.master else { return };
        // (lane aibody7) the pass computed with the player's view (`snooze_in`): every SetSnoozing it makes applied
        let r: Result<Vec<(usize, bool)>, String> = (|| {
            let si = self.snooze_in.clone().ok_or("the player's view (its cone and sightings) not given")??;
            let me = self.seals.iter().position(|x| x.player).ok_or("no player")?;
            let place = |i: usize| si.places.get(i).copied().ok_or_else(|| format!("census {i}'s place"));
            // InitalizeSealUnit's squad 3: its first SEAL (the entity order) is the leader
            let leader = match self.seals.iter().position(|x| sim::aitask::sp_unit_of(x.team) == 3) {
                Some(l) => Some(if l == me { player } else { place(l)? }),
                None => None,
            };
            let mut targets = vec![];
            let mut unknown: Vec<usize> = vec![];
            for &(i, vis) in &si.targets {
                let sl = self.seals.get(i).ok_or("a target not in the census")?;
                let k = self.ctls.get(i).and_then(|k| k.as_ref());
                let ai = !sl.player;
                let t = match (ai, k) {
                    (false, _) => sim::snooze::SnTgt { id: i as u32, ty: 2, ai: false, alive: sl.alive, ..Default::default() },
                    (true, None) => return Err(format!("{}: an AI SEAL with no controller here", String::from_utf8_lossy(&sl.name))),
                    (true, Some(k)) => {
                        // a refused controller's words are not the game's: its mode and group (whether it may doze) are
                        // tried both ways below; its bits (asleep, dozing) are SetSleeping's and SetSnoozing's, its place
                        // the body's
                        if k.refused.is_some() && !k.asleep && !k.snoozing {
                            unknown.push(targets.len());
                        }
                        let awake = !k.asleep && !k.snoozing;
                        sim::snooze::SnTgt {
                            id: i as u32,
                            ty: 2,
                            ai: true,
                            alive: sl.alive,
                            sleeping: k.asleep,
                            snoozing: k.snoozing,
                            nosnooze: match sl.nosnooze {
                                Some(b) => b,
                                None if awake => return Err(format!("{}: m_nosnooze not read", String::from_utf8_lossy(&sl.name))),
                                None => false,
                            },
                            mode: k.mode,
                            group: match k.group {
                                Some(g) => g,
                                None if awake => return Err(format!("{}: InGroup not known", String::from_utf8_lossy(&sl.name))),
                                None => false,
                            },
                            visibility: vis,
                            pos: place(i)?,
                        }
                    }
                };
                targets.push(t);
            }
            // the player's visibility enters only as `> 0` for an awake AI in its cone: as the player's SensorTick left it
            if unknown.len() > 6 {
                return Err(format!("{} awake AIs' controllers refused (whether each may doze not known)", unknown.len()));
            }
            let run = |v: Option<f32>, bits: u32| {
                let mut t = targets.clone();
                if let Some(v) = v {
                    for x in t.iter_mut() {
                        x.visibility = v;
                    }
                }
                for (b, &u) in unknown.iter().enumerate() {
                    // mode 7 (unsnoozable) or not
                    t[u].mode = if bits >> b & 1 != 0 { 7 } else { 0 };
                    t[u].group = false;
                }
                let mut pass = sim::snooze::Pass { frame: 0, limit: si.limits.0, unsnoozable_limit: si.limits.1, player, leader, cone: si.cone, targets: t, contains: vec![] };
                sim::snooze::pass(&mut pass)
            };
            let calls = run(None, 0);
            // (lane aibody8) the player's take is held (visual_sens 2): its visibilities are taken as computed
            for bits in 0..1u32 << unknown.len() {
                if run(None, bits) != calls {
                    return Err("whether a refused awake AI may doze (its mode, its group) decides the pass".into());
                }
            }
            Ok(calls.into_iter().map(|(id, on)| (id as usize, on)).collect())
        })();
        self.snooze_passes[0] += 1;
        match r {
            Ok(calls) => {
                self.snooze_passes[1] += 1;
                for (i, on) in calls {
                    self.snooze_calls.push((i, on));
                    let alive = self.seals.get(i).map(|x| x.alive);
                    let nosnooze = self.seals.get(i).and_then(|x| x.nosnooze).unwrap_or(false);
                    let Some(k) = self.ctls.get_mut(i).and_then(|k| k.as_mut()) else { continue };
                    // CSealCtrlAi::SetSnoozing (seal_ai.cpp 0x56CFE0): refused when already so, asleep or m_nosnooze
                    if k.snoozing == on || k.asleep || nosnooze {
                        continue;
                    }
                    let _ = alive;
                    // (lane aibody9) SetSnoozing (seal_ai.cpp 0x56D6A0): on, PushAiState(AI_STATE_SUSPENDED, 1) and the
                    // state's SetFlags(3, 0) and m_active (`Ctl::push_suspended`); off, PopAiState(AI_STATE_SUSPENDED)
                    // (`Ctl::pop_suspended`). The entity's player checks and altitude bits (m_check_player_collision,
                    // m_get_new_altitude) are rewritten by every awake PreTick (0 there) and read by no free-loop code;
                    // ai::snooze_count is read by nothing here. The host's parts after, in order (`suspend_effects`).
                    let top = on_top_of(&self.follow, i);
                    if on {
                        let bits = stance_bits(&self.follow, i);
                        let mtw = self.follow.mtw.get(&i).copied();
                        let _ = k.push_suspended(c, top, bits, mtw);
                    } else {
                        let _ = k.pop_suspended(c, top);
                    }
                    k.snoozing = on;
                    suspend_effects(k, &mut self.follow, i, rand);
                }
            }
            Err(e) => self.snooze_refuse(player, &format!("CSealCtrlAi::PreTick's snooze pass not computed: {e}")),
        }
    }

    /// (lane pplayer18) CSealCtrlAi::SetAiEnabled(on, false) (seal_ai.cpp 0x574830; the films' PlayCamera and
    /// CleanupCamera): every AI-driven SEAL's throttles let go (StopThrottles(false)); off, PushAiState(AI_STATE_SUSPENDED,
    /// 1), the state's SetFlags(0x10 | 1, 0) -- no alarm -- and m_active, StateTick(0.0333); on, PopAiState(18) and
    /// OrientParts (the body's parts: the host's). CAiGroup::EndCameras: no group camera here. Each body's host parts after
    /// (`suspend_effects`), as SetSnoozing's.
    pub fn set_ai_enabled(&mut self, on: bool, rand: &mut dyn FnMut() -> i32) {
        let Some(c) = self.ai_consts else { return };
        for i in 0..self.ctls.len() {
            let top = on_top_of(&self.follow, i);
            let bits = stance_bits(&self.follow, i);
            let mtw = self.follow.mtw.get(&i).copied();
            let Some(k) = self.ctls.get_mut(i).and_then(|k| k.as_mut()) else { continue };
            if on {
                let _ = k.pop_suspended(&c, top);
            } else if k.push_suspended(&c, top, bits, mtw).is_some() {
                if let Some(x) = k.suspended.as_mut() {
                    x.flags = 0x10 | 1;
                    x.active = true;
                }
                k.suspended_tick(0.0333);
            }
            suspend_effects(k, &mut self.follow, i, rand);
        }
    }

    /// Lane aistate2's refusal: every controller that could be the pass's candidate (an awake AI outside the player's and
    /// the leader's bands, a dozing one beyond 200 of both) refused with `why`; the others go on (no candidate, no call).
    fn snooze_refuse(&mut self, player: [f32; 3], why: &str) {
        // (the player's place is its tick's; an AI stands where it was made: none moves yet)
        let leader = self.seals.iter().find(|s| sim::aitask::sp_unit_of(s.team) == 3).map(|s| if s.player { player } else { s.pos });
        let band = |c: [f32; 3], p: [f32; 3]| {
            let (dx, dy, dz) = (p[0] - c[0], p[1] - c[1], p[2] - c[2]);
            !(dy < sim::snooze::MIN_DY) && !(dy > sim::snooze::MAX_DY) && dx * dx + dz * dz < sim::snooze::SLEEP_RADIUS_SQ
        };
        let near = |c: [f32; 3], p: [f32; 3]| {
            let (dx, dz) = (p[0] - c[0], p[2] - c[2]);
            dx * dx + dz * dz <= sim::snooze::WAKEUP_RADIUS_SQ
        };
        for i in 0..self.ctls.len() {
            let Some(pos) = self.seals.get(i).map(|s| s.pos) else { continue };
            let Some(k) = self.ctls[i].as_mut() else { continue };
            if k.refused.is_some() {
                continue;
            }
            let candidate = if !k.asleep && !k.snoozing {
                !(band(player, pos) || leader.is_some_and(|l| band(l, pos)))
            } else if k.snoozing {
                !(near(player, pos) || leader.is_some_and(|l| near(l, pos)))
            } else {
                false
            };
            if candidate {
                k.refused.get_or_insert(format!("{why} (a candidate: outside the player's and the leader's bands)"));
            }
        }
    }

    /// Lane ai4: a SEAL's AI awake as the task commands left it (SETMODE's / COMM's / PARAM's SetSleeping: 0x264's
    /// bit 8 clear) -- the viewer's `AiFrame::awake`. `None`: no AI (the player's), not set up, or the controller
    /// refused (its words not the game's from then on).
    pub fn ai_awake(&self, name: &[u8]) -> Option<bool> {
        let i = self.seals.iter().position(|s| s.name == name)?;
        let c = self.ctls.get(i)?.as_ref()?;
        c.refused.is_none().then_some(!c.asleep)
    }

    /// Lane ai5: why a SEAL's AI controller is not followed (the first thing asked of it this side does not compute).
    pub fn ai_refused(&self, name: &[u8]) -> Option<String> {
        let i = self.seals.iter().position(|s| s.name == name)?;
        self.ctls.get(i)?.as_ref()?.refused.clone()
    }
}

/// Lane ai8: CAiSFollow::Tick for the follower `i` (`seals[i]`), its master the player, up to the steps
/// (`sim::followtick::front`). The follower stands where it was made (no AI moves it yet): its place is its census
/// place, its m_mapLocValid that place's cell. Its slot in the staggered column (SetFormation(1, n): CSealUnit's
/// walk over its SEALs) is its place among the Navy AI SEALs -- the records' 3, 4, 5 took slots 0, 1, 2. The start
/// (m_76) creeps with no goal: StopThrottles -- the body stands; its GetDuckStance / SetStanceDelayed are not
/// written (the stance asked kept). Past the start the steps (HideCheck, StanceCheck, the route's A* planner)
/// refuse.
fn follow_tick(f: &mut FollowFree, seals: &[FreeSeal], maps: Option<&sim::aimap::AiMaps>, i: usize, dt: f32) -> Result<(), String> {
    let maps = maps.ok_or("the follow: no AI maps")?;
    let c = match &f.consts {
        Some(c) => c.clone(),
        None => return Err("the follow's tunings (OVL2) not read".into()),
    };
    let (mpos, mvel, row2) = f.master.ok_or("the follow: the player's place not given (Free::player_moved)")?;
    if !f.states.contains_key(&i) {
        let slot = seals.iter().take(i).filter(|s| !s.player && s.team & 2 != 0).count();
        let off = sim::followtick::formation_cells(1, slot).ok_or("SetFormation past the 8 slots")?;
        // OnSignal(SIGNAL_0): m_68 = data_00650C28 (15.0)
        f.states.insert(i, sim::followtick::State::pushed(off, 15.0));
    }
    // the master's UpdateFollowParams (twice in the Tick: the second returns at once), the snake turned on
    if f.params.update(mvel, row2, dt) {
        f.snake.set_update(&mut f.snake_on, true, 75);
    }
    let me = &seals[i];
    let sloc = maps.location(me.pos).map(|l| l.word()).ok_or("the follower off the AI maps")?;
    let inp = sim::followtick::In {
        mpos,
        mvel,
        fdir: f.params.formation_dir,
        mloc: f.valid.map(|l| l.word()).ok_or("the player's cell not known")?,
        spos: me.pos,
        sloc,
        // m_aware_counter: no enemy holds a teammate aware until the perception says so (sense2's): every follower
        // of the records' meets held with it 0
        free_navy_seal: me.team & 2 != 0,
        team: me.team,
        point_mode: false,
    };
    let st = f.states.get_mut(&i).unwrap();
    let r = sim::followtick::front(&c, maps, st, &mut f.snake, &inp).map_err(|e| format!("CAiSFollow::Tick: {e}"))?;
    f.fronts.insert(i, r.clone());
    match r {
        sim::followtick::Front::Start => Ok(()),
        sim::followtick::Front::PointMode => Err("CAiSFollow::Tick: the point-out's look not written".into()),
        sim::followtick::Front::Goal { close, .. } => Err(format!(
            "CAiSFollow::Tick: the steps past the goal (HideCheck, StanceCheck, {}) not written",
            if close { "step 4's hide" } else { "SetRoute's A* planner" }
        )),
    }
}

/// Lane ai10: the follower's squad as CSealUnit::GetMyLookDir reads it -- CreateSinglePlayerUnits' squads by the
/// team (`sim::aitask::sp_unit_of`), each SEAL joined in the entity list's order (InitalizeSealUnit: the first
/// joined its front), m_follow_source the player (alpha's FT_COMMAND 6 passed to its sub-units 2 and 3; held by
/// tests/follow_hide.rs: 23/23 looks), m_a4 clear (no command sets the squad's look in the free mission). Other
/// squads: none (SetHideLook refuses).
fn unit_look(seals: &[FreeSeal], i: usize) -> Option<sim::hide::UnitLook> {
    let n = sim::aitask::sp_unit_of(seals[i].team);
    if n != 2 && n != 3 {
        return None;
    }
    let members: Vec<usize> = (0..seals.len()).filter(|&j| sim::aitask::sp_unit_of(seals[j].team) == n).collect();
    Some(sim::hide::UnitLook { set: None, source_player: true, unit_num: n, front: members.first() == Some(&i), size: members.len() })
}

/// Lane ai9: the follower `i`'s whole frame (`sim::followai::frame`) on its body as the caller ticked it: the
/// planner, PreTick's dispatch and PathFollowTick, the ramp, the follow's Tick and its steps, PostTick's stance.
/// Its slot as `follow_tick`'s. The game's draws (StanceCheck, SetStanceDelayed) from the walk's stream: the
/// order of the AI's draws against the walk's and the particles' within a frame is not measured.
#[allow(clippy::too_many_arguments)]
fn follow_frame(
    f: &mut FollowFree,
    seals: &[FreeSeal],
    maps: Option<&sim::aimap::AiMaps>,
    i: usize,
    group: Option<bool>,
    stack_m10: Option<u32>,
    ai_master: Option<(AiMaster, Option<[i32; 2]>)>,
    dt: f32,
    rand: &mut dyn FnMut() -> i32,
    look: Option<(&mut sim::goal::Look, &sim::goal::LookConsts)>,
    ctl_goal: Option<sim::followai::CtlGoal<'_>>,
    can_push_avoid: Option<&dyn Fn() -> Result<bool, &'static str>>,
    covered: Option<(i32, &[i32])>,
) -> Result<(), String> {
    let maps = maps.ok_or("the follow: no AI maps")?;
    let fc = f.consts.clone().ok_or("the follow's tunings (OVL2) not read")?;
    let k = f.ai9.clone().ok_or("the follower's tunings (lane ai9's) not read")?;
    let (mpos, mvel, row2) = match ai_master {
        None => f.master.ok_or("the follow: the player's place not given (Free::player_moved)")?,
        Some((a, _)) => f.bodies.get(&a.idx).map(|b| (b.pos, b.vel, b.row2)).ok_or("the follow: the AI master's body not ticked")?,
    };
    let (mstate, mweapon, max_fwd) = match ai_master {
        None => f.master_body.ok_or("the follow: the player's body state not given")?,
        Some((a, _)) => *f.ai_body.get(&a.idx).ok_or("the follow: the AI master's body state not given")?,
    };
    if !f.followers.contains_key(&i) {
        let off = match ai_master {
            // CTState's SetOffset(cells) over SIGNAL_0's SetFormation(1, 0)
            Some((_, Some(cells))) => cells,
            Some((_, None)) => return Err("the follow behind an AI master: CTState's offset not kept".into()),
            None => {
                let slot = seals.iter().take(i).filter(|s| !s.player && s.team & 2 != 0).count();
                sim::followtick::formation_cells(1, slot).ok_or("SetFormation past the 8 slots")?
            }
        };
        let mut fo = sim::followai::Follower::new(off);
        fo.navy = seals[i].team & 2 != 0;
        fo.unit = unit_look(seals, i);
        f.followers.insert(i, fo);
    }
    // lane aigoto2: IsNavySeal by the team, whoever made the words (GOTO's mover, STATE's stance read)
    if let Some(fo) = f.followers.get_mut(&i) {
        fo.navy = seals[i].team & 2 != 0;
    }
    let (params, snake, snake_on, valid) = match ai_master {
        None => (&mut f.params, &mut f.snake, &mut f.snake_on, f.valid),
        Some((a, _)) => {
            let mf = f.ai_masters.get_mut(&a.idx).ok_or("the AI master's words not made")?;
            (&mut mf.params, &mut mf.snake, &mut mf.snake_on, mf.valid)
        }
    };
    if params.update(mvel, row2, dt) {
        snake.set_update(snake_on, true, 75);
    }
    let m = sim::followai::Master {
        pos: mpos,
        vel: mvel,
        row2,
        fdir: params.formation_dir,
        loc: valid.ok_or("the master's cell (m_mapLocValid) not known")?,
        state: mstate,
        weapon_state: mweapon,
        max_fwd,
        player: ai_master.is_none(),
        // the player's CSealCtrl::m_speed: the constructor's 1.0 (only func_00570F90, an AI's, writes it)
        ctl_speed: Some(ai_master.map_or(1.0, |(a, _)| a.speed)),
        hold: ai_master.and_then(|(a, _)| a.hold),
    };
    let c = sim::followai::Consts { front: &fc, steps: &k.steps, plan: &k.plan, ai: &k.ai, follow: &k.follow, ladder_anims: k.ladder_anims, hide: &k.hide };
    let occ = f.occupied.clone();
    let occupied = move |l: sim::aimap::Loc| occ.contains(&l);
    let occ_p = f.plan_occupied().to_vec();
    let plan_occupied = move |l: sim::aimap::Loc| occ_p.contains(&l);
    let body = f.bodies.get(&i).ok_or("no body")?;
    // lane ai11: the SEALs as the alert reads them -- an id their census place + 1 (the game's are pointers: any
    // nonzero name), m_mapLocValid (the player's `valid`, a follower's last cell), m_velW
    let mut known: Vec<(u32, [f32; 3], [f32; 3], Option<sim::aimap::Loc>, Option<i32>)> = Vec::new();
    for (j, s) in seals.iter().enumerate() {
        if s.player {
            // the player's own place (the master's only when it is the player)
            let (ppos, pvel) = f.master.map_or((mpos, mvel), |p| (p.0, p.1));
            if ai_master.is_some() && f.master.is_none() {
                continue;
            }
            known.push((j as u32 + 1, ppos, pvel, f.valid, None));
        } else if let (Some(b), Some(fo)) = (f.bodies.get(&j), f.followers.get(&j)) {
            // (lane ai8) m_mapLocValid as UpdateAiMapLoc left it at entity_pre_tick (every SEAL's, before any PreTick:
            // `ai_valid`), not as the SEAL's own frame last wrote it -- a later follower's cell was the last frame's
            // (corpseC SEAL 3 at 1017: bravo1 on its met cell, func_00569AA0 none)
            known.push((j as u32 + 1, b.pos, b.vel, f.ai_valid.get(&j).copied().or(fo.here), Some(fo.stance)));
        }
    }
    let me = i as u32 + 1;
    let (my_vel, my_stance) = (body.vel, f.followers.get(&i).map_or(0, |x| x.stance));
    let team = seals[i].team;
    let others: Vec<Option<sim::aimap::Loc>> = seals
        .iter()
        .enumerate()
        .filter(|(j, s)| !s.player && *j != i && !f.followers.contains_key(j))
        .map(|(_, s)| maps.location(s.pos))
        .collect();
    let at_cell = |l: sim::aimap::Loc| -> Result<Option<(u32, u32, bool)>, &'static str> {
        // func_00569AA0: the first living (awake, when AI-driven) SEAL of the target list on the cell (SameCell: x, y)
        let same = |c: Option<sim::aimap::Loc>| c.is_some_and(|c| c.x == l.x && c.y == l.y);
        if others.iter().any(|&c| same(c)) {
            return Err("func_00569AA0: a SEAL not followed on the met cell (its awake state, stance and place in the target list not computed)");
        }
        let hits: Vec<_> = known.iter().filter(|k| k.0 != me && same(k.3)).collect();
        let Some(h) = hits.first() else { return Ok(None) };
        if hits.len() > 1 {
            return Err("func_00569AA0: two SEALs on the met cell (the target list's order not computed)");
        }
        Ok(Some((h.0, h.3.map_or(u32::MAX, |c| c.word()), sim::followai::should_avoid(my_vel, my_stance, team, h.2, h.4)?)))
    };
    // lane ai12: the player's controller is the player's (IsPlayer), a follower's an AI's; its m_throttle[0] the
    // follower's as its own frame last left it (the player's is not read: func_00557190 reads it of an AI only)
    let thrs: Vec<(usize, f32)> = f.followers.iter().map(|(j, x)| (*j, x.thr[0])).collect();
    let thr0 = |j: usize| thrs.iter().find(|t| t.0 == j).map_or(0.0, |t| t.1);
    let who = |id: u32| {
        known.iter().find(|k| k.0 == id).map(|k| {
            let j = k.0 as usize - 1;
            let player = seals[j].player;
            sim::followai::WhoIs { pos: k.1, vel: k.2, loc: k.3.map_or(u32::MAX, |c| c.word()), player, ai: !player, thr0: thr0(j) }
        })
    };
    // the target: STAND-IN, said -- CAiTarget as the creation left it (no entity: func_0060A850 false); the
    // perception that sets it (SensorTick's sightings, EventTick) is not run record-free for the followers
    let al = sim::followai::AlertIn {
        clock: f.clock,
        group,
        me,
        at_cell: &at_cell,
        who: &who,
        tick: &k.tick,
        k: &k.alert,
        stack_m10,
        target_seen: Some(false),
        vehicles: f.vehicles,
        can_push_avoid,
    };
    let fo = f.followers.get_mut(&i).unwrap();
    let snake = match ai_master {
        None => &mut f.snake,
        Some((a, _)) => &mut f.ai_masters.get_mut(&a.idx).ok_or("the AI master's words not made")?.snake,
    };
    let r = sim::followai::frame(&c, maps, fo, snake, body, &m, seals[i].team, &occupied, &plan_occupied, &al, rand, dt, look, ctl_goal, covered);
    match r {
        Ok(o) => {
            f.outs.insert(i, o);
            Ok(())
        }
        Err(e) => {
            f.outs.remove(&i);
            Err(e)
        }
    }
}

/// Lane aibody11: the route's effects in order -- func_005558D0's save (`Effect::RouteSave`), the script's SIGNAL_3 give
/// back (`Effect::RouteGiveBack`: func_005558A0 for a live SEAL, else func_00555820(ai, 0)) and func_00555820
/// (`Effect::RouteClear`) -- on each controller's m_route and path (`sim::gotoai`); a controller the free loop never moved
/// has the constructor's path and route (idle, none): each is then a no-op. A failure refuses the controller.
fn apply_routes(ctls: &mut [Option<sim::aitask::Ctl>], f: &mut FollowFree, seals: &[FreeSeal], maps: Option<&sim::aimap::AiMaps>) {
    use sim::aitask::Effect;
    let occ = f.occupied.clone();
    let occupied = move |l: sim::aimap::Loc| occ.contains(&l);
    for (i, c) in ctls.iter_mut().enumerate() {
        let Some(c) = c.as_mut() else { continue };
        if !c.effects.iter().any(|e| matches!(e, Effect::RouteSave | Effect::RouteGiveBack | Effect::RouteClear(_))) {
            continue;
        }
        let mut err: Option<String> = None;
        let alive = seals.get(i).map(|s| s.alive);
        c.effects.retain(|e| {
            let kind = match e {
                Effect::RouteSave => 0,
                Effect::RouteGiveBack => 1,
                Effect::RouteClear(k) => 2 + *k as u8,
                _ => return true,
            };
            if err.is_some() {
                return false;
            }
            let Some(fo) = f.followers.get_mut(&i) else { return false };
            let Some(maps) = maps else {
                err = Some("m_route: no AI maps".into());
                return false;
            };
            let w = sim::aipath::World { maps, occupied: &occupied };
            let r = match (kind, alive) {
                (0, _) => sim::gotoai::route_save(&w, fo).map(|_| ()),
                (1, Some(true)) => {
                    let r = sim::gotoai::route_give_back(&w, fo).map(|_| ());
                    if std::env::var_os("AG_TRACE").is_some() {
                        eprintln!("[ab11] {i} route given back: state {}, path state {} points {}", fo.route.state, fo.path.state, fo.path.points.len());
                    }
                    r
                }
                (1, Some(false)) | (2, _) => sim::gotoai::route_clear(&w, fo, false),
                (1, None) => Err("the script's SIGNAL_3: whether the SEAL lives not known".into()),
                _ => sim::gotoai::route_clear(&w, fo, true),
            };
            if let Err(e) = r {
                err = Some(e);
            }
            false
        });
        if let Some(e) = err {
            c.refused.get_or_insert(e);
        }
    }
}

/// Lane aigoto: SetAiMode(3)'s func_0056C080(invalid) on each controller's path (`Effect::Deploy`), taken off the
/// effects; a failure refuses the controller.
fn apply_deploys(ctls: &mut [Option<sim::aitask::Ctl>], f: &mut FollowFree, seals: &[FreeSeal], maps: Option<&sim::aimap::AiMaps>) {
    for (i, c) in ctls.iter_mut().enumerate() {
        let Some(c) = c.as_mut() else { continue };
        let n = c.effects.iter().filter(|e| matches!(e, sim::aitask::Effect::Deploy)).count();
        if n == 0 {
            continue;
        }
        c.effects.retain(|e| !matches!(e, sim::aitask::Effect::Deploy));
        let Some(maps) = maps else {
            c.refused.get_or_insert("SetAiMode(3)'s func_0056C080: no AI maps".into());
            continue;
        };
        if !f.followers.contains_key(&i) {
            let pos = f.bodies.get(&i).map_or(seals[i].pos, |b| b.pos);
            f.followers.insert(i, sim::gotoai::mover(maps.location(pos)));
        }
        let fo = f.followers.get_mut(&i).unwrap();
        for _ in 0..n {
            if let Err(e) = sim::gotoai::deploy(maps, fo, None) {
                c.refused.get_or_insert(e);
                break;
            }
        }
    }
}

/// Lane aigoto: an enemy's PreTick mode frame with no record -- mode 3 (`sim::gotoai::mode3`: ai::GOTO's route walked)
/// or mode 1 after one (`sim::gotoai::mode1`) -- its out for the body the viewer ticks (`FollowFree::outs`). `aware`:
/// m_aware's value (None: the alertness lost to a record-only input). STAND-INs, said: the look mode not AIL_DEPLOY
/// (SensorPreTick's func_00558640 glance is not computed), the target none (CAiTarget as made: the sightings that set
/// it are lane sense's), m_restrained false (the constructor's; nothing restrains a SEAL in the free loop).
#[allow(clippy::too_many_arguments)]
fn goto_frame(
    f: &mut FollowFree,
    seals: &[FreeSeal],
    maps: Option<&sim::aimap::AiMaps>,
    i: usize,
    k: &mut sim::aitask::Ctl,
    c: &sim::aitask::Consts,
    aware: Option<f32>,
    vehicles: Option<usize>,
    target_valid: Result<bool, String>,
    dt: f32,
    rand: &mut dyn FnMut() -> i32,
    lk: Option<&sim::goal::LookConsts>,
    counts: &mut LookCounts,
) -> Result<(), String> {
    let maps = maps.ok_or("the AI's frame: no AI maps")?;
    let fc = f.consts.clone().ok_or("the follow's tunings (OVL2) not read")?;
    let kc = f.ai9.clone().ok_or("the AI frame's tunings (lane ai9's) not read")?;
    let aware = aware.ok_or("the AI's frame: m_aware lost to a record-only input")?;
    let group = k.group;
    let stack: Vec<i32> = k.stack.as_ref().ok_or("the AI's frame: the state stack not computed")?.kinds.clone();
    let stack_m10 = k.stack.as_ref().map(|s| s.m10);
    // (lane n50) an empty stack's top is 0 (AI_STATE_NONE: the record's `L` line prints `top 0 n 0` for a follower popped off
    // its dead master, p12-lift-hf 1343) -- AiStateIs answers false for every kind; PreTick's mode dispatch runs all the same
    let top = stack.first().copied().unwrap_or(0);
    let cc = sim::followai::Consts { front: &fc, steps: &kc.steps, plan: &kc.plan, ai: &kc.ai, follow: &kc.follow, ladder_anims: kc.ladder_anims, hide: &kc.hide };
    let occ = f.occupied.clone();
    let occupied = move |l: sim::aimap::Loc| occ.contains(&l);
    let occ_pl = f.plan_occupied().to_vec();
    let plan_occupied = move |l: sim::aimap::Loc| occ_pl.contains(&l);
    let body = f.bodies.get(&i).ok_or("no body")?.clone();
    let mpos_vel = f.master;
    let mut known: Vec<(u32, [f32; 3], [f32; 3], Option<sim::aimap::Loc>, Option<i32>)> = Vec::new();
    for (j, s) in seals.iter().enumerate() {
        if s.player {
            if let Some((p, v, _)) = mpos_vel {
                known.push((j as u32 + 1, p, v, f.valid, None));
            }
        } else if let (Some(b), Some(fo)) = (f.bodies.get(&j), f.followers.get(&j)) {
            // (lane ai8) m_mapLocValid as UpdateAiMapLoc left it at entity_pre_tick (every SEAL's, before any PreTick:
            // `ai_valid`), not as the SEAL's own frame last wrote it -- a later follower's cell was the last frame's
            // (corpseC SEAL 3 at 1017: bravo1 on its met cell, func_00569AA0 none)
            known.push((j as u32 + 1, b.pos, b.vel, f.ai_valid.get(&j).copied().or(fo.here), Some(fo.stance)));
        }
    }
    let me = i as u32 + 1;
    let my_stance = f.followers.get(&i).map_or(0, |x| x.stance);
    let team = seals[i].team;
    let others: Vec<Option<sim::aimap::Loc>> = seals
        .iter()
        .enumerate()
        .filter(|(j, s)| !s.player && *j != i && !f.followers.contains_key(j))
        .map(|(_, s)| maps.location(s.pos))
        .collect();
    let at_cell = |l: sim::aimap::Loc| -> Result<Option<(u32, u32, bool)>, &'static str> {
        let same = |c: Option<sim::aimap::Loc>| c.is_some_and(|c| c.x == l.x && c.y == l.y);
        if others.iter().any(|&c| same(c)) {
            return Err("func_00569AA0: a SEAL with no controller frame here on the met cell (its awake state, stance and place in the target list not computed)");
        }
        let hits: Vec<_> = known.iter().filter(|k| k.0 != me && same(k.3)).collect();
        let Some(h) = hits.first() else { return Ok(None) };
        if hits.len() > 1 {
            return Err("func_00569AA0: two SEALs on the met cell (the target list's order not computed)");
        }
        Ok(Some((h.0, h.3.map_or(u32::MAX, |c| c.word()), sim::followai::should_avoid(body.vel, my_stance, team, h.2, h.4)?)))
    };
    let thrs: Vec<(usize, f32)> = f.followers.iter().map(|(j, x)| (*j, x.thr[0])).collect();
    let thr0 = |j: usize| thrs.iter().find(|t| t.0 == j).map_or(0.0, |t| t.1);
    let who = |id: u32| {
        known.iter().find(|k| k.0 == id).map(|k| {
            let j = k.0 as usize - 1;
            let player = seals[j].player;
            sim::followai::WhoIs { pos: k.1, vel: k.2, loc: k.3.map_or(u32::MAX, |c| c.word()), player, ai: !player, thr0: thr0(j) }
        })
    };
    let al = sim::followai::AlertIn { clock: f.clock, group, me, at_cell: &at_cell, who: &who, tick: &kc.tick, k: &kc.alert, stack_m10, target_seen: Some(false), vehicles: f.vehicles, can_push_avoid: None };
    let rc = std::cell::RefCell::new(rand);
    let draw = || (rc.borrow_mut())();
    let occ_w = f.occupied.clone();
    let occ_f = move |l: sim::aimap::Loc| occ_w.contains(&l);
    // (lane aibody24) PreTick's Navy arm: under PURSUE or TARGET, func_005FD3E0(the player) false holds the follow and
    // the walk
    // (lane n50) "ai_route_planner" ran at the last frame's end, ahead of everything this PreTick reads -- the Navy arm's
    // func_005FD460 walks the planned points (sn5-meet6B 1733: SEAL 4's `M ... pr 1 pt <the first point>`, the route
    // walked). A route queued this frame waits ([`sim::aipath::tick_planner_task`]). Control N69_PLAN_IN_MODE3=1 (delete
    // at merge): planned at mode 3's entry, after the arm
    if k.mode == 3 && std::env::var_os("N69_PLAN_IN_MODE3").is_none() {
        let occ_p = f.plan_occupied().to_vec();
        let occ_p = move |l: sim::aimap::Loc| occ_p.contains(&l);
        let w = sim::aipath::World { maps, occupied: &occ_p };
        if let Some(fo) = f.followers.get_mut(&i) {
            sim::aipath::tick_planner_task(&kc.plan, &w, &mut fo.path).map_err(|e| format!("the planner: {e}"))?;
        }
    }
    let still = if seals[i].team & 2 != 0 && (top == sim::stack::PURSUE || top == sim::stack::TARGET) {
        let fo = f.followers.get(&i).ok_or("the Navy arm: no path words")?;
        !player_sees_point(f, seals, maps, &body, k, fo)?
    } else {
        false
    };
    // (lane n50) func_0056C550's walk goals scaled by data_006500E0 at look mode 9 outside the follow (SHOTAT's look:
    // cb-die-1's able2 from 1618) -- ours handed gotoai `false` always. Control N50_NO_LOOK9=1
    let inp = sim::gotoai::In { top, stack: &stack, aware: k.aware.decay.value, look9: k.look_mode == Some(9) && std::env::var_os("N50_NO_LOOK9").is_none(), restrained: false, goal: Some(k.goal), vehicles, rand: Some(&draw), occupied: Some(&occ_f), still };
    let _ = aware;
    // (lane n50) PathFollowTick's turn test reads m_stateStack.m_14 (`ss`): func_005F7470's word -- bit 1 while every
    // state on the stack can attack (`sim::aifire::may_attack`, the pursuit's m_flags as AttackTick reads them), bit 2 a
    // held script. It was 0 here (gotoai's making): a scripted AI shooting while it walks a GOTO (goal type 4, its
    // direction valid) took the leg's turn instead of the goal's -- corpseC's Road2 (SEAL 7) at 1570 turned on the spot
    // (thg 0 0 -2) where the record strafes along the leg facing the player (thg -1 1 0.27, ss 6). A may-attack the
    // stack cannot answer (an ACTION's m_84, an EVENT's flags) refuses only where the walk reads it. Control
    // N50_GOTO_SS0=1: the old 0
    let ss = if std::env::var_os("N50_GOTO_SS0").is_some() {
        Ok(0)
    } else {
        let pf = k.spursue.map(|p| p.m.flags);
        let states: Vec<(i32, Option<u32>)> = stack.iter().map(|&s| (s, if s == sim::stack::PURSUE { pf } else { None })).collect();
        let held = k.script.as_ref().is_some_and(|s| s.f.w.hold) && stack.contains(&sim::stack::SCRIPT);
        sim::aifire::may_attack(&states).map(|may| (may as u32) << 1 | (held as u32) << 2)
    };
    let fo = f.followers.get_mut(&i).ok_or("the AI's frame: no path words (no ai::GOTO made them)")?;
    fo.speed = k.speed;
    fo.leg.ss = match ss {
        Ok(w) => w,
        Err(e) if k.mode == 3 && k.goal.kind == 4 && (k.goal.dir_valid || k.goal.pos_valid) => {
            return Err(format!("PathFollowTick's turn test: m_stateStack.m_14's may-attack bit: {e}"));
        }
        Err(_) => 0,
    };
    let r = match k.mode {
        3 => sim::gotoai::mode3(&cc, maps, fo, &body, &occupied, &plan_occupied, &al, &inp, Some(&mut k.goal), dt).and_then(|(o, a)| {
            // (lane n50) the walk's end: func_0056C080 with no points left -- ClearLook(AIL_DEPLOY) on the controller's
            // look, which drops a look of mode 9 with SetDefaultLookParams' draws (its Rfloat and the timer's Period),
            // before SetAiMode(1). sn5-meet6B 1742: SEAL 5's `l X 9` around `l O 0 1`, the record's 1913442298 and
            // 378591145 between its `t` and `g mode 1 3`. Was: `look9_cleared` set and never read. Control
            // N70_NO_WALK_END_CLEAR=1 (delete at merge)
            if a.look9_cleared
                && std::env::var_os("N70_NO_WALK_END_CLEAR").is_none()
                && let Some(l) = k.look.as_mut()
                && l.mode == 9
            {
                let lkc = lk.ok_or("the walk's end's ClearLook(AIL_DEPLOY): the look's constants not read")?;
                let mut n = 0usize;
                let mut rd = || {
                    n += 1;
                    (rc.borrow_mut())()
                };
                let mut d = sim::goal::LiveDraws { rand: &mut rd, used: 0 };
                sim::goal::look_call(l, lkc, 9, &sim::goal::LookOp::Clear, &mut d)
                    .map_err(|_| "the walk's end's func_0056C080: ClearLook(AIL_DEPLOY) refused".to_string())?;
                counts.draws += n;
                k.look_mode = Some(l.mode as u8);
            }
            if a.mode1 {
                // SetAiMode(1): the top test on the body as it stands
                let ladder = body.state == 5 || body.top_state == 5 || body.top_anim == 46 || kc.ladder_anims.contains(&body.top_anim);
                k.set_ai_mode(c, 1, Some(ladder));
            }
            Ok(o)
        }),
        1 => {
            let mut g = k.m_3fc.ok_or("func_00567690: m_3fc not known (no SetAiMode(1) made it)")?;
            // (lane ai28) the glance on the carried look: LookAllowed(AIL_NORMAL), func_00559580's best of five
            // directions by sight out to 20 cells from m_mapLocValid (no map: direction 0), SetLookDirW(AIL_NORMAL,
            // it) and ModifyLookFlags(1, 2) on its answer
            let look = &mut k.look;
            let look_mode = &mut k.look_mode;
            let hc = &cc.hide;
            let mut glance = |here: Option<sim::aimap::Loc>| -> Result<(), String> {
                let lk = lk.ok_or("func_00567690's glance: the look's constants not read")?;
                let l = look.as_mut().ok_or("func_00567690's glance: the AI's look (CSealCtrl's m_look_*) not carried")?;
                counts.glances += 1;
                if 0 >= l.mode as i32 {
                    let here = here.ok_or("func_00567690's glance: m_mapLocValid never found")?;
                    let dir = sim::hide::best_dir(maps, here, None, 0x40000, 20, hc.order, hc.slack)?.map_or(0, |b| b.0);
                    if std::env::var_os("AB21_GLANCE").is_some() {
                        eprintln!("[ab21] seal {i}: the glance, map direction {dir}");
                    }
                    let mut n = 0usize;
                    let mut rd = || {
                        n += 1;
                        (rc.borrow_mut())()
                    };
                    let mut d = sim::goal::LiveDraws { rand: &mut rd, used: 0 };
                    if sim::goal::look_call(l, lk, 0, &sim::goal::LookOp::DirMap { dir }, &mut d)? {
                        sim::goal::look_call(l, lk, 0, &sim::goal::LookOp::Modify { set: 1, clear: 2 }, &mut d)?;
                    }
                    counts.draws += n;
                    *look_mode = Some(l.mode as u8);
                }
                Ok(())
            };
            // (lane ai6) func_00567690's hold: func_0060A850(m_67c), the AI's own target as its sensing left it this turn
            let valid = target_valid.map_err(|e| format!("func_00567690: the own target (func_0060A850): {e}"))?;
            let r = sim::gotoai::mode1(&cc, maps, fo, &mut g, valid, &body, &al, &inp, dt, &mut glance, Some(&mut k.goal));
            k.m_3fc = Some(g);
            r
        }
        // (lane ai1) mode 2, the hold (ai::HOLD's SetAiMode(2)): CreepTick on a kind-1 controller goal, the ramp
        2 => sim::gotoai::mode2(&cc, maps, fo, &mut k.goal, &body, &al, &inp, dt),
        // lane ai22: mode 4 under the target state (CreepTick on the controller's goal)
        // (lane aibody15) and under the shot-at state (its step 0's SetAiMode(4))
        4 if top == sim::stack::TARGET || top == sim::stack::SHOTAT => {
            let ladder = body.state == 5 || body.top_state == 5 || body.top_anim == 46 || kc.ladder_anims.contains(&body.top_anim);
            // (n50 WIP 38) SetAiMode(1) between CSealCtrl::CreepTick and the ramp (the goal handed back for its time)
            let mut goal = k.goal;
            let mut asked = false;
            let r = {
                let k2 = &mut *k;
                let mut new_mode = |g: &mut sim::goal::Goal| {
                    k2.goal = *g;
                    k2.set_ai_mode(c, 1, Some(ladder));
                    *g = k2.goal;
                    asked = true;
                    Some(k2.mode)
                };
                sim::gotoai::mode4(&cc, maps, fo, &mut goal, &body, &al, &inp, dt, &mut new_mode)
            };
            k.goal = goal;
            r.map(|(o, m1)| {
                if m1 && !asked {
                    k.set_ai_mode(c, 1, Some(ladder));
                }
                o
            })
        }
        m => Err(format!("the AI's mode-{m} frame not written record-free")),
    };
    match r {
        Ok(o) => {
            f.outs.insert(i, o);
            Ok(())
        }
        Err(e) => {
            f.outs.remove(&i);
            Err(e)
        }
    }
}

/// (lane aibody24) func_005FD3E0(ai, ftsGetPlayer()) (seal_aifollow.cpp, OVL2 0x5FD3E0): no player, true; else
/// func_005FD150(ai, player, true, |m_posW - player's m_posW|) -- `sim::tick::sight` on what it reads (held by
/// tick_record's M lines, callers 1 and 2): the AI's SEAL in state 4 (func_00569530), the player's cell inside
/// (func_005561C0 on its m_mapLocValid: 40 deep, else 100), its weapon state 2 halving it, its node's -row 2, and the
/// point FollowMode(ai) sends the AI to (func_005FD460: mode 3 the planned path's last cell's centre, 4 and 5 the
/// controller's m_goal_pos while valid, any other none).
fn player_sees_point(
    f: &FollowFree,
    seals: &[FreeSeal],
    maps: &sim::aimap::AiMaps,
    body: &sim::followai::Body,
    k: &sim::aitask::Ctl,
    fo: &sim::followai::Follower,
) -> Result<bool, String> {
    if !seals.iter().any(|s| s.player) {
        return Ok(true);
    }
    let (epos, _, row2) = f.master.ok_or("func_005FD3E0: the player's place not given")?;
    let (_, ws, _) = f.master_body.ok_or("func_005FD3E0: the player's body state not given")?;
    let loc = f.valid.ok_or("func_005FD3E0: the player's m_mapLocValid not known (the creation's invalid cell)")?;
    let inside = match maps.map(loc.map) {
        None => false,
        Some(mp) => mp.cell(loc).ok_or("func_005FD3E0: the player's cell off its map's runs (func_005561C0 reads past them)")? & 0x0100_0000 != 0,
    };
    let d = [body.pos[0] - epos[0], body.pos[1] - epos[1], body.pos[2] - epos[2]];
    let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let fm = k.mode as i32;
    let point = match fm {
        6 => return Err("func_005FD3E0: FollowMode 6 under PURSUE/TARGET (the follow state's m_7c/m_7d) not carried".into()),
        3 if !fo.path.points.is_empty() && fo.path.state == sim::aipath::COMPLETE => maps.cell_center(fo.path.points[fo.path.points.len() - 1].loc),
        4 | 5 if k.goal.pos_valid => Some(k.goal.pos),
        4 | 5 if fo.goal.is_some() => return Err("func_005FD3E0: m_goal_pos -- the controller's goal invalid, the walk's point held (one m_goal in the game)".into()),
        _ => None,
    };
    let m = sim::tick::SightLine {
        e: 1,
        b: true,
        dist,
        caller: 2,
        st4: Some(body.state == 4),
        cell_inside: inside,
        weapon_state: ws,
        dir: [-row2[0], -row2[1], -row2[2]],
        follow_mode: fm,
        has_point: point.is_some(),
        point: point.unwrap_or([0.0; 3]),
        spos: body.pos,
        epos,
        ..Default::default()
    };
    Ok(sim::tick::sight(&sim::tick::SightConsts::default(), &m))
}

/// `sim::aitask::Host` over the walk with no record: the SEALs are the census's (an entity's id its place), the
/// running anim's SEAL arguments its `Arg::Int(1, i)` (the activation's select), the stream the walk's.
struct TaskHost<'a> {
    /// lane ai11: the mission's AI maps (ai::PAINT writes them), and whether a follower's plan is mid-search (the
    /// planner's queue front ai::ResetPathPlan would restart)
    maps: Option<&'a mut sim::aimap::AiMaps>,
    planning: bool,
    health: &'a BTreeMap<usize, f32>,
    seals: &'a [FreeSeal],
    ctls: &'a mut Vec<Option<sim::aitask::Ctl>>,
    z: &'a Zanim,
    a: usize,
    rand: &'a mut crate::particles::Rand,
    /// lane aigoto: the AI controllers' paths and bodies (ai::GOTO's route on an enemy's own path)
    follow: &'a mut FollowFree,
    /// lane ai27: the AIs' own targets as the frame's AI ticks were handed them
    views: &'a [Result<TargetView, String>],
    /// (lane snd6) CTSound::Tick's plays (the SEAL, the name, sitrep, flat), for the mission's sound
    sounds: Vec<(Option<usize>, Vec<u8>, bool, bool)>,
}

/// Lane aigoto: TASK_CELL (seal_tasks.cpp's TaskCell): the map the top 6 bits, x the next 13, y the low 13.
fn task_cell(w: u32) -> sim::aimap::Loc {
    sim::aimap::Loc { map: w >> 26, x: w >> 13 & 0x1fff, y: w & 0x1fff }
}

impl TaskHost<'_> {
    /// The controller's path words (`sim::gotoai::mover`), made at the SEAL's cell the first time: its body's place
    /// (the viewer's), else where it was made.
    fn mover(&mut self, s: usize) -> Result<&mut sim::followai::Follower, String> {
        if !self.follow.followers.contains_key(&s) {
            let maps = self.maps.as_deref().ok_or("ai::GOTO: no AI maps")?;
            let pos = self.follow.bodies.get(&s).map_or(self.seals[s].pos, |b| b.pos);
            let mut m = sim::gotoai::mover(maps.location(pos));
            // lane aigoto2: m_navyseal by the team (the mover's words are the follow's too)
            m.navy = self.seals[s].team & 2 != 0;
            self.follow.followers.insert(s, m);
        }
        Ok(self.follow.followers.get_mut(&s).unwrap())
    }
}

impl sim::aitask::Host for TaskHost<'_> {
    fn sound_play(&mut self, s: Option<usize>, name: &[u8], sitrep: bool, flat: bool, unknown_max: Option<u8>) {
        // (lane snd6) GetAiAware not known to the task: the controller's own band (read, not changed)
        if let (Some(k), Some(max)) = (s, unknown_max) {
            match self.ctls.get(k).and_then(|c| c.as_ref()) {
                Some(c) if c.aware.band() <= max => {}
                _ => return,
            }
        }
        self.sounds.push((s, name.to_vec(), sitrep, flat));
    }
    fn own_target_seal(&mut self, s: usize) -> Option<Result<Option<usize>, String>> {
        Some(match self.views.get(s) {
            Some(Ok(v)) => Ok(if v.valid { v.seal } else { None }),
            Some(Err(e)) => Err(format!("the own target: {e}")),
            None => Err("the own target: no view handed for this AI this frame".into()),
        })
    }
    fn player_seal(&self) -> Option<usize> {
        self.seals.iter().position(|x| x.player)
    }
    /// Lane aigoto2: m_stance and m_aibit2 on the controller's words (the creation's when no frame made them yet:
    /// `sim::gotoai::mover`)
    fn stance_bits(&mut self, s: usize) -> Option<(i32, Option<bool>)> {
        let f = self.mover(s).ok()?;
        Some((f.stance, f.bit2))
    }
    /// Lane aigoto2: CAiSFollow::OnSignal(1) on the follower's words: AbortPathPlan, the path's m_20 bit 0 and m_1c
    /// bit 3 cleared and its template dropped, SetDoAiMapCollide(true); a prone SEAL's SetStance(1) refused. The
    /// follow's own words are deleted with the state (a later push makes them anew).
    fn follow_end(&mut self, s: usize) -> Option<Result<(), String>> {
        let maps = self.maps.as_deref()?;
        follow_leave(self.follow, maps, s)
    }
    /// Lane ai8: the follow pushed by ai::STATE behind a SEAL: OnSignal(SIGNAL_0) and CTState's SetOffset(cells) on the
    /// controller's words when made; a controller without them gets them at its first follow frame (`Follower::new`
    /// with the cells)
    fn follow_begin(&mut self, s: usize, cells: [i32; 2]) -> Result<(), String> {
        if !self.follow.followers.contains_key(&s) {
            return Ok(());
        }
        let maps = self.maps.as_deref().ok_or("CAiSFollow::OnSignal(0): no AI maps")?;
        let occ = self.follow.occupied.clone();
        let occupied = move |l: sim::aimap::Loc| occ.contains(&l);
        let w = sim::aipath::World { maps, occupied: &occupied };
        let f = self.follow.followers.get_mut(&s).unwrap();
        // SetAiMode(6) (the controller's own mode is the stack's: the leg's copy here), func_005628F0, SetFlags(1, 0),
        // SetDoAiMapCollide(false); the state's words with SetFormation(1, 0)'s slot replaced by SetOffset(cells)
        f.leg.mode = 6;
        sim::gotoai::drop_route(&w, f).map_err(|e| format!("CAiSFollow::OnSignal(0): func_005628F0: {e}"))?;
        f.path.set_flags20(1, 0);
        f.collide = false;
        f.st = sim::followtick::State::pushed(cells, 15.0);
        Ok(())
    }
    /// Lane aigoto2: func_005F6350(3) -- SetStanceDelayed(stance, -1) (CSealCtrlAi 0x563100: a new asked stance takes
    /// the delay drawn from the stream, as `goto_stance`'s) and SetAiBit2(bit2)
    fn stance_restore(&mut self, s: usize, stance: i32, bit2: bool) -> Option<Result<(), String>> {
        let asks = match self.mover(s) {
            Ok(f) => f.asked != stance,
            Err(e) => return Some(Err(e)),
        };
        if asks {
            let r = 4.656_613e-10f32 * self.rand.next() as f32;
            let f = self.follow.followers.get_mut(&s).unwrap();
            f.m280 = 0.25 + (1.2f32 - 0.25) * r;
            f.asked = stance;
        }
        self.follow.followers.get_mut(&s).unwrap().bit2 = Some(bit2);
        Some(Ok(()))
    }
    /// Lane aibody19: the top blend's m_animType (-1: none) of a driven body as the frame began (`FollowFree::bodies`,
    /// the viewer's followers_pre: its last Tick's) -- the walk (priority 3.0) runs after the body's PreTick, which the
    /// body's frame checks left it so (`sim::play::Player::walk_anims_run`); not driven: not computed.
    fn top_anim(&mut self, s: usize) -> Option<i32> {
        if !self.follow.walk_ok.contains(&s) {
            return None;
        }
        let t = self.follow.bodies.get(&s)?.top_anim;
        self.follow.top_reads.insert(s, t);
        Some(t)
    }
    /// Lane ai11: m_health -- [`Free::health`]'s, else the constructor's 1.0.
    fn health(&mut self, s: usize) -> Option<f32> {
        Some(self.health.get(&s).copied().unwrap_or(1.0))
    }
    /// Lane aistate3: m_isAlive -- cleared by UpdateHealth when the health crosses to 0 (`sim::damage`: the viewer's combat
    /// writes the health after each hit, and none comes back up), so alive while the health is above 0
    fn alive(&mut self, s: usize) -> Option<bool> {
        Some(self.health.get(&s).is_none_or(|&h| h > 0.0))
    }
    /// Lane ai11: CTPaint::Tick on the mission's AI maps (`sim::aimap::AiMaps::paint`): the region cornered at the
    /// cell tiled (modes 1, 2) or its type set (3); a tile then calls ai::ResetPathPlan, which restarts the planner
    /// queue's front plan when it is mid-search -- refused then (no follower plan spans frames here).
    fn paint(&mut self, loc: u32, value: u16, flags: u32, mode: u8) -> Result<(), String> {
        let maps = self.maps.as_deref_mut().ok_or("ai::PAINT: no AI maps")?;
        let l = sim::aimap::Loc::from_word(loc);
        let tiles = matches!(mode, 1 | 2) && maps.region_at(l).is_some();
        if tiles && self.planning {
            return Err("ai::PAINT: ai::ResetPathPlan with a plan mid-search (the queue's restart not written)".into());
        }
        if std::env::var_os("AI11_PAINT").is_some()
            && let Some(r) = maps.region_at(l).cloned()
        {
            let mut h = std::collections::BTreeMap::<u32, usize>::new();
            for y in r.loc.y..r.loc.y + r.dy {
                for x in r.loc.x..r.loc.x + r.dx {
                    if let Some(c) = maps.first.cell(sim::aimap::Loc { map: 0, x, y }) {
                        *h.entry(c >> 19 & 3).or_default() += 1;
                    }
                }
            }
            eprintln!("[ai11] PAINT before: boundary histogram {h:?}");
        }
        let r = maps.paint(l, value, flags, mode).map_err(|e| e.to_string())?;
        if std::env::var_os("AI11_PAINT").is_some() {
            eprintln!("[ai11] PAINT {l:?} value {value} flags {flags:#x} mode {mode}: region {:?} changed {r}", maps.region_at(l).map(|r| (&r.name, r.dx, r.dy, r.kind)));
        }
        Ok(())
    }
    fn arg_seal(&mut self, index: i32) -> Option<usize> {
        let args = self.z.anims[self.a].args.as_ref()?;
        let mut sel = args.iter().filter_map(|x| if let Arg::Int(1, i) = x { Some(*i as usize) } else { None });
        sel.nth(usize::try_from(index).ok()?)
    }
    fn anim_name(&self, i: u16) -> Option<Vec<u8>> {
        self.z.name(self.a, i as usize).map(<[u8]>::to_vec)
    }
    fn anim(&self) -> String {
        self.z.name(self.a, self.z.anims[self.a].name_index as usize).map(|n| String::from_utf8_lossy(n).into_owned()).unwrap_or_default()
    }
    fn entity_by_name(&self, name: &[u8]) -> Option<sim::aitask::Ent> {
        // the census's SEALs (no other entity is made yet); m_bit13 not computed -- by name and by id find the
        // same SEAL here (the list does not change)
        let i = self.seals.iter().position(|s| s.name.eq_ignore_ascii_case(name))?;
        Some(sim::aitask::Ent { id: i as u32, seal: Some(i), bit13: false })
    }
    fn entity_by_id(&self, id: u32) -> Option<sim::aitask::Ent> {
        ((id as usize) < self.seals.len()).then_some(sim::aitask::Ent { id, seal: Some(id as usize), bit13: false })
    }
    fn seal_count(&self) -> usize {
        self.seals.len()
    }
    fn seal_team(&self, s: usize) -> u32 {
        self.seals[s].team
    }
    fn ctl(&mut self, s: usize) -> Option<&mut sim::aitask::Ctl> {
        self.ctls.get_mut(s)?.as_mut()
    }
    fn anim_index(&self) -> Option<usize> {
        Some(self.a)
    }
    fn rand(&mut self) -> i32 {
        self.rand.next()
    }
    /// Lane aigoto: SetRoute (`sim::gotoai::set_route`) on an enemy's own path from its m_mapLocValid; the planner
    /// GetDefaultRouteType's for a SEAL not a Navy SEAL -- the basic one: m_restrained is the constructor's false, and
    /// nothing restrains a SEAL in the free loop (the restraint is the player's action and the net state's). A Navy
    /// SEAL's GOTO (the stealth planner under state 8) is refused.
    fn goto_route(&mut self, s: usize, cells: &[u32]) -> Option<Result<bool, String>> {
        if self.seals.get(s)?.team & 2 != 0 {
            return Some(Err("ai::GOTO on a Navy SEAL (GetDefaultRouteType's state-8 planner) not written".into()));
        }
        let plan = self.follow.ai9.as_ref()?.plan.clone();
        let occ = self.follow.occupied.clone();
        let occupied = move |l: sim::aimap::Loc| occ.contains(&l);
        let locs: Vec<sim::aimap::Loc> = cells.iter().map(|&w| task_cell(w)).collect();
        let r = (|| -> Result<bool, String> {
            self.mover(s)?;
            let maps = self.maps.as_deref().ok_or("ai::GOTO: no AI maps")?;
            let w = sim::aipath::World { maps, occupied: &occupied };
            let f = self.follow.followers.get_mut(&s).unwrap();
            let ok = sim::gotoai::set_route(&plan, &w, f, &locs, sim::gotoai::enemy_route_type(false))?;
            if std::env::var_os("AG_TRACE").is_some() {
                eprintln!("[ag] {} SetRoute {locs:?} from {:?}: {ok} (path state {})", String::from_utf8_lossy(&self.seals[s].name), f.here, f.path.state);
            }
            Ok(ok)
        })();
        Some(r)
    }
    /// Lane aigoto: SetStanceDelayed(STAND, -1) / ChangeStanceDelayed(PRONE, STAND, -1) on the controller's stance words
    /// (CSealCtrlAi 0x563100 / 0x563050): the delay drawn from the stream when it asks.
    fn goto_stance(&mut self, s: usize, stand: bool) -> Option<Result<(), String>> {
        let f = match self.mover(s) {
            Ok(f) => f,
            Err(e) => return Some(Err(e)),
        };
        let asks = if stand { f.asked != 0 } else { f.stance == 2 || f.asked == 2 };
        if asks {
            let r = 4.656_613e-10f32 * self.rand.next() as f32;
            let f = self.follow.followers.get_mut(&s).unwrap();
            f.m280 = 0.25 + (1.2f32 - 0.25) * r;
            f.asked = 0;
        }
        Some(Ok(()))
    }
    /// Lane aigoto: func_005628F0 (the route given up) on the controller's path.
    fn goto_route_end(&mut self, s: usize) -> Option<Result<(), String>> {
        let occ = self.follow.occupied.clone();
        let occupied = move |l: sim::aimap::Loc| occ.contains(&l);
        let r = (|| -> Result<(), String> {
            self.mover(s)?;
            let maps = self.maps.as_deref().ok_or("ai::GOTO: no AI maps")?;
            let w = sim::aipath::World { maps, occupied: &occupied };
            sim::gotoai::drop_route(&w, self.follow.followers.get_mut(&s).unwrap())?;
            Ok(())
        })();
        Some(r)
    }
    /// lane aibody6: CSealCtrlAi::SetStance (OVL2 0x5631A0) -- m_stance_asked = stance, m_280 0, then DoSetStance
    /// (0x562B70): the stance already m_stance (PostTick's GetStanceFromState, the last frame's) keeps the body's state;
    /// else STAND / CROUCH the body's stateStand / stateCrouch (0 / 1), any other stance no state; m_stance taken, the
    /// asked one dropped (-1), m_280 0 (m_stance_delay's stamp: no reader). PRONE's func_00562C80 (the room to lie
    /// down: the AI's stack m_10 and its target's exposure) is refused; a Navy SEAL is not this host's.
    fn ai_stance(&mut self, s: usize, stance: i32) -> Option<Result<Option<i32>, String>> {
        if self.seals.get(s)?.team & 2 != 0 {
            return None;
        }
        let f = match self.mover(s) {
            Ok(f) => f,
            Err(e) => return Some(Err(e)),
        };
        if stance == 2 && f.stance != 2 {
            return Some(Err("ai::STANCE: DoSetStance(PRONE)'s func_00562C80 (the room to lie down) not given here".into()));
        }
        f.asked = stance;
        f.m280 = 0.0;
        let state = if f.stance == stance {
            None
        } else {
            match stance {
                0 | 1 => Some(stance),
                _ => None,
            }
        };
        f.stance = stance;
        f.asked = -1;
        f.m280 = 0.0;
        Some(Ok(state))
    }
    /// Lane aigoto: func_005629B0 on the controller's path (the constructor's, idle, when none was made: free).
    fn path_free(&mut self, s: usize) -> Option<bool> {
        if self.seals.get(s)?.team & 2 != 0 {
            return None;
        }
        Some(self.follow.followers.get(&s).is_none_or(|f| sim::gotoai::path_free(&f.path)))
    }
    /// Lane aigoto: func_00555890, m_route's state (lane aibody11: the follower's `route`, the constructor's none for a
    /// controller never moved; func_005558D0 and func_005558A0 write it). func_0055E3B0 is not written.
    fn ai_5bc(&mut self, s: usize) -> Option<i8> {
        (self.seals.get(s)?.team & 2 == 0).then(|| self.follow.followers.get(&s).map_or(0, |f| f.route.state as i8))
    }
    /// Lane aigoto: func_0054F6E0(seal, true, true, true) from the body the viewer ticks: its state or its top blend's
    /// on a ladder (5), anim type 46 or one of the three climb anim types current on top. No body: not computed.
    fn on_top(&mut self, s: usize) -> Option<bool> {
        on_top_of(self.follow, s)
    }
}

/// Lane aigoto: func_0054F6E0(seal, true, true, true) from the body the viewer ticks (TaskHost's, the target push's).
/// Lane aibody9: the host's parts of the suspended state's push and pop, taken off the controller's effects in order:
/// CAiSFollow::OnSignal(2) (the path's m_20 bit 0 off, SetDoAiMapCollide(true), SetAiBit2(false) of SIGNAL_2's part) and
/// (3) (m_20 bit 0 on, UpdatePhase(0), SetDoAiMapCollide(false)); StopThrottles(false) (the frame's last out dropped: the
/// body's throttles zero); func_005F6350(3)'s SetStanceDelayed(stance, -1) -- a draw from the stream when it asks -- and
/// SetAiBit2. TeleportTo stays for the body's caller ([`sim::aitask::Effect::Teleport`]).
fn suspend_effects(k: &mut sim::aitask::Ctl, follow: &mut FollowFree, i: usize, rand: &mut dyn FnMut() -> i32) {
    use sim::aitask::Effect;
    let mut err = None;
    k.effects.retain(|e| match e {
        Effect::FollowSignal(sig) => {
            match follow.followers.get_mut(&i) {
                Some(f) if *sig == 2 => {
                    f.path.set_flags20(0, 1);
                    f.collide = true;
                    f.bit2 = Some(false);
                }
                Some(f) => {
                    f.path.set_flags20(1, 0);
                    f.st.step = 0;
                    f.collide = false;
                }
                None => {
                    err.get_or_insert(format!("CAiSFollow::OnSignal({sig}): the follow's words not kept"));
                }
            }
            false
        }
        Effect::StopThrottles => {
            follow.outs.remove(&i);
            if let Some(f) = follow.followers.get_mut(&i) {
                f.thr = [0.0; 4];
                f.thg = [0.0; 3];
            }
            false
        }
        Effect::StanceRestore(stance, bit2) => {
            match follow.followers.get_mut(&i) {
                Some(f) => {
                    if f.asked != *stance {
                        let r = 4.656_613e-10f32 * rand() as f32;
                        f.m280 = 0.25 + (1.2f32 - 0.25) * r;
                        f.asked = *stance;
                    }
                    f.bit2 = Some(*bit2);
                }
                // (lane aibody26) a controller with no mover words: m_stance_asked is the constructor's STANCE_STAND
                // (OVL2 0x574080 writes m_stance_asked = STANCE_STAND) -- its writers (SetStance, SetStanceDelayed, ChangeStanceDelayed,
                // DoSetStance) all go through a mover here or refuse -- and m_aibit2 the constructor's false
                // ([`stance_bits`]). SetStanceDelayed(0, -1) on asked 0 draws nothing; SetAiBit2(false) leaves it.
                // cb-shoot-3's `p` lines: every non-mover `stn 0 0` from frame 1 through both films' releases. Any
                // other stance saved: PostTick's DoSetStance(m_stance_asked) on a stance not the asked one (the body
                // stood up a frame later) is not carried -- refused.
                None if *stance == 0 && !*bit2 => {}
                None => {
                    err.get_or_insert("func_005F6350(3): SetStanceDelayed on the host's stance words (not kept)".to_string());
                }
            }
            false
        }
        _ => true,
    });
    if let Some(e) = err {
        k.refused.get_or_insert(e);
    }
}

/// (lane n48) The `ai_posttick` passes between InitAi's Reset of `ai_slice1` and frame 0's PreTicks: three, so frame
/// 0's window starts at entity 2 -- FITTED to cb-shoot-3's turns, not derived: with every AI suspended (each one's
/// PreTick widens) the window's runs come every third frame, and the record's first ClearLook(9) run (frame 34, the
/// follows' push) and every one after (1124, 1127's glance by SEAL 5, 1131) fall on frames 1 mod 3.
const PRE_POSTTICKS: usize = 3;

/// (lane n48) A fresh follow's `m_f4 < data_00650C38` before its first Tick: m_f4 is the heap's (CAiState::Create's
/// new; the constructor's Z_PORT block clears the words beside it, not this one). The port's heap leaves it at 250 or
/// more (or NaN): on cb-shoot-3's frame 34 all ten follows the script pushed (3-9, 22-24) took their glance's turn
/// in the same frame as the push, before their first Tick, and each ClearLook(9)'d -- Virtual3C false with SIGNAL_0's
/// flag 8 set. As lan::CD_HEAP, the port's value, said.
const FOLLOW_F4_HEAP_CLOSE: bool = false;

/// (lane n48) `GetAiState()->Virtual3C(ai)` for the glance: CAiState's true; CAiSBreach, CAiSGrenade and
/// CAiSDeploy false; CAiSFollow's `m_f4 < data_00650C38 && (m_6c & 8)` (the distance to the master as its last
/// Tick left it, the close range 250.0 -- the image's, no writer); CAiSGoto's `!(m_flags & 4)` is not carried.
fn virtual3c(k: &sim::aitask::Ctl, follow: &FollowFree, i: usize) -> Result<bool, String> {
    let top = k.stack.as_ref().map(|s| s.top()).ok_or("the glance: the AI's state stack not carried")?;
    match top {
        sim::stack::BREACH | sim::stack::DEPLOY | 27 => Ok(false),
        sim::stack::FOLLOW => {
            let f = follow.followers.get(&i).ok_or("the glance: CAiSFollow::Virtual3C -- the follow's words not carried")?;
            let close = if f.st.f4_written { f.st.dist_master < 250.0 } else { FOLLOW_F4_HEAP_CLOSE };
            Ok(close && f.st.m6c & 8 != 0)
        }
        sim::stack::GOTO => Err("the glance: CAiSGoto::Virtual3C (m_flags & 4) not carried".into()),
        _ => Ok(true),
    }
}

/// (lane n48) SensorPreTick's func_00558640 on `ai_slice1` (`sim::glance`): when the AI's index is in the window, the
/// glance -- ClearLook(9) where it may not (bit 13, Virtual3C, mode 7), else its counts taken again once its cell
/// moved and a look in the direction that rose most (SetLookDirW(9)) -- and the window widened when it did not look.
/// With the window not known, the turn may or may not be the AI's: refused only where a turn would change
/// something (an eligible AI whose cell moved since its counts, an ineligible one in look 9).
#[allow(clippy::too_many_arguments)]
fn slice_glance(
    slice: &mut Option<Result<sim::glance::Slice, String>>,
    k: &mut sim::aitask::Ctl,
    i: usize,
    id: i32,
    navy: bool,
    follow: &FollowFree,
    maps: Option<&sim::aimap::AiMaps>,
    scan: Option<&sim::scan::Consts>,
    counts: &mut LookCounts,
    rand: &mut dyn FnMut() -> i32,
) -> Result<(), String> {
    // m_aibit13 (InitAiBrain's for a Navy SEAL) && Virtual3C && m_3f4 != 7: an enemy's test stops at the bit
    let eligible = |k: &sim::aitask::Ctl| -> Result<bool, String> { Ok(navy && virtual3c(k, follow, i)? && k.mode != 7) };
    let loc = || -> Result<sim::aimap::Loc, String> {
        follow.ai_valid.get(&i).copied().or_else(|| follow.followers.get(&i).and_then(|f| f.here)).ok_or_else(|| "the glance: the AI's m_mapLocValid not carried".to_string())
    };
    let look_mode = k.look.map(|l| l.mode as i32);
    let s = match slice {
        Some(Ok(s)) => s,
        Some(Err(why)) => {
            let e = eligible(k).map_err(|e| format!("{e} (and {why})"))?;
            let acts = if e { loc().map_err(|e| format!("{e} (and {why})"))?.word() != k.glance.loc } else { look_mode == Some(9) };
            return if acts { Err(format!("the glance's turn not known: {why}")) } else { Ok(()) };
        }
        None => return Err("ai_slice1 not made".into()),
    };
    if !s.has(id) {
        return Ok(());
    }
    let turn = (|| -> Result<sim::glance::Turn, String> {
        let e = eligible(k)?;
        if !e {
            return Ok(sim::glance::Turn::Clear);
        }
        let l = loc()?;
        let row2 = follow.bodies.get(&i).map(|b| b.row2).ok_or("the glance: the AI's body (its matrix) not ticked")?;
        let mut t = k.glance;
        let inp = sim::glance::In { eligible: true, loc: l, map: maps.and_then(|m| m.map(l.map)), row2, look_mode: look_mode.unwrap_or(0) };
        let r = sim::glance::glance(&mut t, &inp);
        if matches!(r, sim::glance::Turn::Looked(_)) && look_mode.is_none() {
            return Err("the glance: a direction rose -- the AI's look mode not carried".into());
        }
        k.glance = t;
        Ok(r)
    })();
    let turn = match turn {
        Ok(t) => t,
        Err(e) => {
            *slice = Some(Err(format!("ai_slice1: {e}")));
            return Err(e);
        }
    };
    let mut look = |k: &mut sim::aitask::Ctl, op: sim::goal::LookOp| -> Result<(), String> {
        if k.look.is_none() {
            return Ok(());
        }
        let sk = scan.ok_or("the glance's look: the look's constants not read")?;
        let mut n = 0usize;
        let mut rd = || {
            n += 1;
            rand()
        };
        let r = k.look_call(&sk.look, 9, &op, &mut rd).map(|_| ());
        counts.draws += n;
        r
    };
    match turn {
        sim::glance::Turn::Clear => {
            look(k, sim::goal::LookOp::Clear)?;
            s.set_size(s.size + 1, s.total);
        }
        sim::glance::Turn::Quiet => s.set_size(s.size + 1, s.total),
        sim::glance::Turn::Looked(dir) => {
            s.count += 1;
            counts.slice_looks += 1;
            if let Some(dir) = dir {
                look(k, sim::goal::LookOp::DirMap { dir })?;
            }
        }
    }
    Ok(())
}

/// (lane n50) Whether a dead AI's controller PreTick runs (its dead arm: the slices widened, func_005659E0):
/// CZSealBody::PreTick calls it only while the body is not yet in stateDead (8) -- the death anim running --, and
/// PostMortemPreTick after. corpseC: Road1 (id 6) widened ai_slice1 from its death (~1560) to its stateDead (1706); the
/// record's window stops at it from then (ids 3-5, then 8-24 the next frame), ours ran on through every AI in one
/// frame. Some(true) dying, Some(false) not (alive, or stateDead), None a dead AI whose body is not driven here.
/// Control N50_DEAD_WIDEN=1: every dead AI dying.
pub fn dying(follow: &FollowFree, i: usize, alive: bool) -> Option<bool> {
    if alive {
        return Some(false);
    }
    if std::env::var_os("N50_DEAD_WIDEN").is_some() {
        return Some(true);
    }
    follow.bodies.get(&i).map(|b| b.state != sim::body::STATE_DEAD)
}

/// (lane n47) CanPushAiState(AI_STATE_AVOID, 0) (`sim::stack::can_push`) over the controller's stack as it stands, for
/// func_00556370's push: the controller awake (bits 8, 9 its sleep and doze), alive (no death in the free loop), m_14's held-
/// script bit from its script, no stun; the follow's own answer the base's true. Asked lazily: only a push reads it.
fn avoid_can_push(k: &sim::aitask::Ctl) -> impl Fn() -> Result<bool, &'static str> + 'static {
    let st = k.stack.clone();
    let held = k.script.as_ref().is_some_and(|s| s.f.w.hold);
    let script = k.script.as_ref().map(|s| (s.f.w.hold, s.f.w.mode, s.f.w.m60, k.aware.band() as i32));
    let bits = (k.asleep as u32) << 8 | (k.snoozing as u32) << 9;
    move || {
        let st = st.as_ref().ok_or("CanPushAiState(AVOID): the state stack not computed")?;
        let held = held && st.kinds.contains(&sim::stack::SCRIPT);
        let pi = sim::stack::PushIn { bits, alive: true, m14: (held as u32) << 2, stun: false, script: None, own_rec: None };
        sim::stack::can_push(sim::stack::AVOID, 0, st, &pi, || sim::stack::own_can_push(st.top(), sim::stack::AVOID, script))
    }
}

/// (lane n47) What CAiSAvoid's Begin and Tick ask beyond the state: the game's stream, the AI maps' cells; the goal's
/// clears applied after. The side step (CanTravelLine, its SetGoalPos), FindDetour, step 3's free cell and step 1's
/// mode are not carried: each refuses by name where reached.
struct AvoidHost<'a> {
    rand: Option<&'a mut dyn FnMut() -> i32>,
    maps: &'a sim::aimap::AiMaps,
    /// (lane n50) the AI's m_path (the follower's): FindDetour's
    path: Option<&'a mut sim::aipath::Path>,
    clears: Vec<i32>,
    err: Option<&'static str>,
}

impl sim::avoid::Host for AvoidHost<'_> {
    fn rand(&mut self) -> i32 {
        match self.rand.as_mut() {
            Some(r) => r(),
            None => {
                self.err.get_or_insert("CAiSAvoid: a draw where none was expected");
                0
            }
        }
    }
    fn location(&self, p: [f32; 3]) -> Option<sim::aimap::Loc> {
        self.maps.location(p)
    }
    fn can_travel_line(&self, _: sim::aimap::Loc, _: sim::aimap::Loc) -> Result<bool, &'static str> {
        Err("CAiSAvoid::Begin's side step: AiMaps.CanTravelLine not carried here")
    }
    fn find_detour(&mut self, mine: sim::aimap::Loc, pos: [f32; 3], theirs: sim::aimap::Loc) -> Result<bool, &'static str> {
        // (lane n50) ai->m_path's FindDetour(mine, &m_posW, theirs, 3) (sim::aipath's, lane ai14). Control N50_NO_DETOUR=1
        if std::env::var_os("N50_NO_DETOUR").is_some() {
            return Err("CAiSAvoid::Begin: CAiPath::FindDetour not written");
        }
        let p = self.path.as_mut().ok_or("CAiSAvoid::Begin: the AI's m_path not carried here")?;
        p.find_detour(self.maps, mine, pos, theirs, 3)
    }
    fn set_goal_pos(&mut self, _: i32, _: [f32; 3], _: f32) {
        self.err.get_or_insert("CAiSAvoid: SetGoalPos (the side step's goal) not carried here");
    }
    fn set_goal_dir(&mut self, _: i32, _: [f32; 3]) {
        self.err.get_or_insert("CAiSAvoid: SetGoalDir not carried here");
    }
    fn set_ai_mode(&mut self, _: i32) {
        self.err.get_or_insert("CAiSAvoid's step 1: SetAiMode(4) not carried here");
    }
    fn clear_goal(&mut self, kind: i32) {
        self.clears.push(kind);
    }
    fn free_cell(&mut self, _: [f32; 3]) -> Result<Option<sim::aimap::Loc>, &'static str> {
        Err("CAiSAvoid's step 3: func_00559580 not written")
    }
    fn set_goal_cell(&mut self, _: i32, _: sim::aimap::Loc, _: f32) {
        self.err.get_or_insert("CAiSAvoid's step 3: SetGoalPos(cell) not carried here");
    }
}

/// (lane n47) func_00556370's `PushAiState(AI_STATE_AVOID, 0)` once it took on a follower (`Follower::avoid_pushed`, its
/// frame having run the rest of PreTick: the follow's Tick skipped, mode 4's CreepTick): CAiStateStack::Push --
/// [`sim::aitask::Ctl::stack_push`]: SIGNAL_2 to the follow (func_005F6350(2)'s saves, the stance and bit 2 from the
/// follower's words, CAiSFollow::OnSignal(2)'s host part at once), the avoidance on and SIGNAL_0 (SetAiMode(1) -- m_3f5 the
/// follow's 6 --, func_00570F90(1.0), ClearGoal; the stack's clock 0); CAiSAvoid::OnSignal(0)'s stand-up (refused for a
/// prone SEAL); then `s->Begin(seal, m_who, 20)` and SetActive(true) (`sim::avoid::Avoid::begin`: its one draw on the
/// game's stream when the SEALs move together), and StateTick's first Tick of it ([`avoid_tick`]; done, the pop at once).
#[allow(clippy::too_many_arguments)]
fn avoid_push(
    k: &mut sim::aitask::Ctl,
    follow: &mut FollowFree,
    seals: &[FreeSeal],
    maps: Option<&sim::aimap::AiMaps>,
    i: usize,
    c: &sim::aitask::Consts,
    top: Option<bool>,
    dt: f32,
    rand: &mut dyn FnMut() -> i32,
) -> Result<(), String> {
    let Some(other) = follow.followers.get_mut(&i).and_then(|f| f.avoid_pushed.take()) else { return Ok(()) };
    let maps = maps.ok_or("no AI maps")?;
    // func_005F6350(2)'s saves, taken before SIGNAL_0's SetAiBit2(false)
    let bits = stance_bits(follow, i);
    if !k.stack_push(c, sim::stack::AVOID, top).ok_or_else(|| k.refused.clone().unwrap_or_default())? {
        return Err("CAiStateStack::Push did not take".into());
    }
    let cv = k.follow_covered.as_mut().filter(|cv| cv.stance.is_none()).ok_or("the follow's SIGNAL_2 saves not made")?;
    cv.stance = bits.map(|b| b.0);
    cv.bit2 = bits.and_then(|b| b.1);
    suspend_effects(k, follow, i, rand);
    if let Some(e) = &k.refused {
        return Err(e.clone());
    }
    let fo = follow.followers.get(&i).ok_or("the follower's words")?;
    if fo.stance == 2 {
        return Err("CAiSAvoid::OnSignal(0): SetStance(CROUCH) for a prone SEAL not carried".into());
    }
    let body = follow.bodies.get(&i).ok_or("the follower's body")?;
    // the ids are the census places + 1 (followai's AlertIn); the player's place is the master's words
    let j = (other as usize).checked_sub(1).ok_or("CAiSAvoid::Begin: no SEAL to step away from")?;
    let (opos, ovel) = if seals.get(j).is_some_and(|s| s.player) {
        follow.master.map(|p| (p.0, p.1))
    } else {
        follow.bodies.get(&j).map(|b| (b.pos, b.vel))
    }
    .ok_or("CAiSAvoid::Begin: the SEAL stepped away from not ticked")?;
    let bi = sim::avoid::BeginIn {
        other,
        sv: body.vel,
        pos: body.pos,
        row2: body.row2,
        ov: ovel,
        opos,
        // its m_mapLoc: the cell under it now (read only by FindDetour, refused)
        theirs: maps.location(opos),
        mine: fo.here,
        mode: k.mode_prev as i32,
        follow: Some((fo.st.m7c, fo.st.m7d)),
        // HasPoints(): points, and the path COMPLETE
        path_points: fo.path.has_points(),
        goal_pos: k.goal.pos_valid.then_some(k.goal.pos),
        goal_type: k.goal.kind,
        goal_dir: k.goal.dir_valid.then_some(k.goal.dir),
    };
    let path = follow.followers.get_mut(&i).map(|f| &mut f.path);
    let mut h = AvoidHost { rand: Some(rand), maps, path, clears: vec![], err: None };
    let mut s = sim::avoid::Avoid::begin(&bi, &mut h)?;
    if let Some(e) = h.err {
        return Err(e.into());
    }
    for kind in h.clears {
        sim::goal::clear_goal(&mut k.goal, kind);
    }
    s.active = true;
    k.savoid = Some(s);
    if let Some(fo) = follow.followers.get_mut(&i) {
        fo.timer = 0.0;
    }
    if avoid_tick(k, follow, seals, i, dt)? {
        // (lane n50) the pop's SetStanceDelayed(saved, -1) draws on the game's stream (sn5-meet6B 2661: SEAL 4's avoid done at
        // once, asked -1 -- the record's draw at 0x83fad85 before its `s` line); a stand-in stream lost it. Control
        // N76_POP_STUB_RAND=1 (delete at merge): the old stand-in
        if std::env::var_os("N76_POP_STUB_RAND").is_some() {
            avoid_pop(k, follow, i, c, top, &mut || 0, true)?;
        } else {
            avoid_pop(k, follow, i, c, top, rand, true)?;
        }
    }
    Ok(())
}

/// (lane n47) CAiStateStack::Tick of the avoidance on top: inactive, done; else CAiSAvoid::Tick (`sim::avoid::Avoid::tick`:
/// the SEAL stepped away from alive, the goal's valid bits, the stamp byte -- the alert record's level -- and the stack's
/// dT); running, the stack's clock (the follower's `timer`). Answers done (the caller pops). Step 5 (the other's AI state)
/// is refused: nothing here sets it.
fn avoid_tick(k: &mut sim::aitask::Ctl, follow: &mut FollowFree, seals: &[FreeSeal], i: usize, dt: f32) -> Result<bool, String> {
    let mut s = k.savoid.take().ok_or("the avoidance's words (pushed before this side kept them)")?;
    if s.phase == sim::avoid::STEP_5 {
        return Err("CAiSAvoid::Tick's step 5: the other SEAL's AI state not carried".into());
    }
    let fo = follow.followers.get_mut(&i).ok_or("the follower's words")?;
    let other_alive = (s.other as usize).checked_sub(1).and_then(|j| seals.get(j)).is_some_and(|x| x.alive);
    let goal_valid = k.goal.pos_valid || k.goal.dir_valid;
    let stamp8 = fo.alert.level as u32;
    let done = if s.active {
        let mut h = AvoidTickHost { clears: vec![], err: None };
        let d = s.tick(&mut h, other_alive, None, goal_valid, stamp8, dt)?;
        if let Some(e) = h.err {
            return Err(e.into());
        }
        for kind in h.clears {
            sim::goal::clear_goal(&mut k.goal, kind);
        }
        d
    } else {
        true
    };
    if !done {
        k.savoid = Some(s);
        fo.timer += dt;
    }
    Ok(done)
}

/// (lane n47) CAiStateStack::Pop of the avoidance: SIGNAL_1 -- CAiSAvoid::OnSignal(1)'s ClearGoal(GOAL_AVOID) (the own
/// part's ClearGoal(GOAL_NONE) clears every kind) and m_stamp.Reset() (the alert record: cb-shoot-3's SEAL 5 at 1132, level
/// 0 timed at 1131's clock, its tick count running on) --, then SIGNAL_3 to the follow ([`sim::aitask::Ctl::pop_target`]:
/// func_005F6350(3) from the push's saves, SetAiMode(6), CAiSFollow::OnSignal(3)'s host part -- the path flag, UpdatePhase(0),
/// the collision off). The saved stance's SetStanceDelayed draws when it asks.
fn avoid_pop(k: &mut sim::aitask::Ctl, follow: &mut FollowFree, i: usize, c: &sim::aitask::Consts, top: Option<bool>, rand: &mut dyn FnMut() -> i32, reset_alert: bool) -> Result<(), String> {
    let clock = follow.clock;
    k.savoid = None;
    let fo = follow.followers.get_mut(&i).ok_or("the follower's words")?;
    if reset_alert {
        fo.alert.reset(clock);
    }
    if let Some((stance, bit2)) = k.pop_target(c, top)? {
        if fo.asked != stance {
            let r = 4.656_613e-10f32 * rand() as f32;
            fo.m280 = 0.25 + (1.2f32 - 0.25) * r;
            fo.asked = stance;
        }
        fo.bit2 = Some(bit2);
    }
    suspend_effects(k, follow, i, rand);
    if let Some(e) = &k.refused {
        return Err(e.clone());
    }
    Ok(())
}

/// (lane n47) CAiSAvoid::Tick's host: the goal's clears; the rest refused where reached (see [`AvoidHost`]).
struct AvoidTickHost {
    clears: Vec<i32>,
    err: Option<&'static str>,
}

impl sim::avoid::Host for AvoidTickHost {
    fn rand(&mut self) -> i32 {
        self.err.get_or_insert("CAiSAvoid::Tick: a draw");
        0
    }
    fn location(&self, _: [f32; 3]) -> Option<sim::aimap::Loc> {
        None
    }
    fn can_travel_line(&self, _: sim::aimap::Loc, _: sim::aimap::Loc) -> Result<bool, &'static str> {
        Err("CAiSAvoid::Tick: CanTravelLine")
    }
    fn find_detour(&mut self, _: sim::aimap::Loc, _: [f32; 3], _: sim::aimap::Loc) -> Result<bool, &'static str> {
        Err("CAiSAvoid::Tick: FindDetour")
    }
    fn set_goal_pos(&mut self, _: i32, _: [f32; 3], _: f32) {
        self.err.get_or_insert("CAiSAvoid's step 1: SetGoalPos (the goal it displaced) not carried here");
    }
    fn set_goal_dir(&mut self, _: i32, _: [f32; 3]) {
        self.err.get_or_insert("CAiSAvoid's step 1: SetGoalDir not carried here");
    }
    fn set_ai_mode(&mut self, _: i32) {
        self.err.get_or_insert("CAiSAvoid's step 1: SetAiMode(4) not carried here");
    }
    fn clear_goal(&mut self, kind: i32) {
        self.clears.push(kind);
    }
    fn free_cell(&mut self, _: [f32; 3]) -> Result<Option<sim::aimap::Loc>, &'static str> {
        Err("CAiSAvoid's step 3: func_00559580 not written")
    }
    fn set_goal_cell(&mut self, _: i32, _: sim::aimap::Loc, _: f32) {
        self.err.get_or_insert("CAiSAvoid's step 3: SetGoalPos(cell) not carried here");
    }
}

/// (lane aibody24) A TARGET or PURSUE push over a follow (Road4 behind Road3): CAiStateStack::Push's SIGNAL_2 to the
/// follow -- func_005F6350(2)'s saves (the controller's m_stance and m_aibit2, as the mover keeps them, taken before the
/// push's SetAiBit2(false)) into [`sim::aitask::Ctl::follow_covered`], then CAiSFollow::OnSignal(2)'s host part at once
/// (`suspend_effects`: the path flag, the collision, bit 2), as the shot-at push's. Before this the saves stayed unset
/// and the pop back to the follow refused (func_005F6350(3)'s saved stance). The push leaves no StanceRestore, so no
/// draw is asked: one asked refuses. AB24_FOLLOW_SAVES=1 the control (the saves left unset).
fn follow_covered_push(k: &mut sim::aitask::Ctl, follow: &mut FollowFree, i: usize, pushed: bool, bits: Option<(i32, Option<bool>)>) {
    if !pushed {
        return;
    }
    // the pushed state's SIGNAL_0 own part ClearGoal(GOAL_NONE): the game's one m_goal, so the follow's walk point (its
    // hide goal, kind 3: `Follower::goal`) goes too -- else a Navy SEAL's mode-4 frame finds the follow's point held
    if let Some(fo) = follow.followers.get_mut(&i) {
        fo.goal = None;
    }
    let Some(cv) = k.follow_covered.as_mut().filter(|cv| cv.stance.is_none()) else { return };
    cv.stance = bits.map(|b| b.0);
    cv.bit2 = bits.and_then(|b| b.1);
    let mut drew = false;
    suspend_effects(k, follow, i, &mut || {
        drew = true;
        0
    });
    if drew {
        k.refused.get_or_insert("CAiSFollow::OnSignal(2) under a TARGET/PURSUE push: a draw asked (not the push's)".into());
    }
}

/// func_005F6350(2)'s saves: the controller's m_stance and m_aibit2 as they stand. A mover keeps both (`Follower`); a
/// controller with no mover words (lane aibody25) has had no writer of either but the game's own: m_stance is
/// PostTick's / OnStateChange's GetStanceFromState(the body's m_state, m_stance) -- stand 0, crouch 1, prone 2 (OVL2
/// 0x5FC910), any other state keeping the last value (refused: not carried) -- and m_aibit2 the constructor's false (its
/// setters -- the pursuit's step 1, the target's, the follow's -- write through a mover here, or refuse). cb-shoot-3's
/// frame-0 `p` lines: every AI `stn 0`, bit 2 clear.
fn stance_bits(follow: &FollowFree, i: usize) -> Option<(i32, Option<bool>)> {
    if let Some(f) = follow.followers.get(&i) {
        return Some((f.stance, f.bit2));
    }
    let b = follow.bodies.get(&i)?;
    matches!(b.state, 0..=2).then_some((b.state, Some(false)))
}

/// Lane aigoto2: CAiSFollow::OnSignal(1) on the follower's words (TaskHost's `follow_end`; lane n50 the dead master's
/// pop): AbortPathPlan, the path's m_20 bit 0 and m_1c bit 3 cleared and its template dropped, SetDoAiMapCollide(true); a
/// prone SEAL's SetStance(1) refused. The follow's own words are deleted with the state (a later push makes them anew).
/// `None`: the follower's words never made.
fn follow_leave(follow: &mut FollowFree, maps: &sim::aimap::AiMaps, s: usize) -> Option<Result<(), String>> {
    let occ = follow.occupied.clone();
    let occupied = move |l: sim::aimap::Loc| occ.contains(&l);
    let w = sim::aipath::World { maps, occupied: &occupied };
    let f = follow.followers.get_mut(&s)?;
    if f.stance == 2 {
        return Some(Err("CAiSFollow::OnSignal(1): a prone follower's SetStance(1) not written".into()));
    }
    if let Err(e) = f.path.abort_plan(&w) {
        return Some(Err(format!("CAiSFollow::OnSignal(1): AbortPathPlan: {e}")));
    }
    f.path.set_flags20(0, 1);
    f.path.set_template(None);
    f.path.flags &= !8;
    f.collide = true;
    let off = f.st.off;
    f.st = sim::followtick::State::pushed(off, 15.0);
    follow.outs.remove(&s);
    Some(Ok(()))
}

impl Free {
    /// (n50 WIP 40) CSealCtrlAi::OnDeath's ClearAiState(true) -- the controller's stack PopAll'd (seal_aistate.cpp
    /// 0x5F5F20), its draws on the game's stream, after the death's cry and before SetTarget(0) and the dying burst's
    /// Chance. Written for the shot-at state on top (corpseC 1560: Road1 killed under SHOTAT with the hide plan on its
    /// own stack): CAiState::Signal(SIGNAL_1) pops the plan first (its leave draws nothing), then CAiSShotAt::OnSignal(1)
    /// -- SetStanceDelayed(m_stance, Random(0.25, 0.25)), one draw --; the uncovered state's func_005F6350(3)
    /// (`Ctl::pop_target`: SetStanceDelayed(its stance, -1), a draw when the asked stance changes), and so on down the
    /// stack. Any other top: none popped here (refused when it is not the base: its OnSignal(1)s not checked).
    pub fn death_pops(&mut self, i: usize, rand: &mut dyn FnMut() -> i32) -> Result<(), String> {
        if std::env::var_os("N50_DEATH_NOPOP").is_some() {
            return Ok(());
        }
        let Some(c) = self.ai_consts else { return Ok(()) };
        let Some(Some(k)) = self.ctls.get_mut(i) else { return Ok(()) };
        // (lane n50) the pops run whatever is on top: a TARGET over the script (sn5-meet6B's Road1 at 1584, its PLAN
        // sub-state's OnSignal(1) drawing nothing) pops too, and the uncovered script's SetStanceDelayed(stance, -1)
        // draws (the record's 83fad85 before the death pick). Was: nothing at all without a SHOTAT on top -- the pick
        // took that draw. Control N50_POPS_SHOTAT_ONLY=1
        let shotat = k.sshotat.take();
        if shotat.is_none() && std::env::var_os("N50_POPS_SHOTAT_ONLY").is_some() {
            return Ok(());
        }
        k.splan = None;
        let fo = self.follow.followers.get_mut(&i).ok_or("ClearAiState: the controller's stance words not made")?;
        if let Some(st) = shotat {
            // CAiSShotAt::OnSignal(1): Random(0.25, 0.25) -- Rfloat(min, range) -- then SetStanceDelayed(m_stance, d)
            let d = 0.25 + 0.25 * (4.656_613e-10f32 * rand() as f32);
            // ... ClearLook(6) and m_718 (m_underfire's value) = 0
            if std::env::var_os("N50_KEEP_718").is_none() {
                k.underfire.value = 0.0;
            }
            if st.stance != fo.asked {
                fo.asked = st.stance;
                fo.m280 = d;
            }
        }
        let top = on_top_of(&self.follow, i);
        let k = self.ctls[i].as_mut().unwrap();
        while k.stack.as_ref().is_some_and(|s| s.kinds.len() > 1) {
            k.starget = None;
            k.spursue = None;
            match k.pop_target(&c, top)? {
                Some((stance, _)) => {
                    let fo = self.follow.followers.get_mut(&i).unwrap();
                    if fo.asked != stance {
                        let r = 4.656_613e-10f32 * rand() as f32;
                        fo.m280 = 0.25 + (1.2f32 - 0.25) * r;
                        fo.asked = stance;
                    }
                }
                None => break,
            }
        }
        Ok(())
    }
}

fn on_top_of(follow: &FollowFree, s: usize) -> Option<bool> {
    let b = follow.bodies.get(&s)?;
    let ladder = follow.ai9.as_ref()?.ladder_anims;
    Some(b.state == 5 || b.top_state == 5 || b.top_anim == 46 || ladder.contains(&b.top_anim))
}

impl MHost<'_> {
    /// A command's begin with no record: an AI command's refused (its Begin is `sim::ai`'s), any other taken.
    pub(crate) fn free_begin(&mut self, z: &mut Zanim, ty: u16, pc: usize) -> bool {
        if sim::aitask::runs(ty) {
            match self.ai_task(z, ty, pc, None, 0) {
                Some(Ok(_)) => return true,
                Some(Err(e)) => {
                    z.refused.get_or_insert(e);
                    return true;
                }
                None => {}
            }
        }
        if ty == sim::aitask::GROUP {
            self.ai_group_unrun(z);
        }
        if let Some(n) = ai_cmd(ty) {
            z.refused.get_or_insert(format!("ai::{n}: the AI's command (sim::ai does not run it record-free)"));
        }
        true
    }

    /// The walk's stream with no record (the game's one rand, continued from the mission's start).
    pub(crate) fn free_rand(&mut self) -> i32 {
        self.ps.rand.next()
    }

    /// A command a record fed, with no record: refused (the anim holds there).
    pub(crate) fn free_cmd(&mut self, z: &mut Zanim, ty: u16, pc: Option<usize>, dt: Option<&mut f32>) -> bool {
        if let Some(t) = self.free.as_ref().and_then(|f| f.third_person)
            && REGISTERED.iter().any(|x| x.0 == ty && x.1 == "CAMERA_3RD_PERSON")
        {
            return t;
        }
        if sim::aitask::runs(ty)
            && let (Some(pc), Some(dt)) = (pc, dt)
        {
            match self.ai_task(z, ty, pc, Some(dt), 1) {
                Some(Ok(done)) => return done,
                Some(Err(e)) => {
                    z.refused.get_or_insert(e);
                    return false;
                }
                None => {}
            }
        }
        let name = ai_cmd(ty)
            .map(|n| format!("ai::{n}"))
            .or_else(|| ui::zanim::cmd_name(ty).map(str::to_string))
            .or_else(|| REGISTERED.iter().find(|x| x.0 == ty).map(|x| x.1.to_string()))
            .unwrap_or(format!("{ty:#x}"));
        let name = match (std::env::var_os("PW_REFUSED_ANIM"), z.cur_cmd()) {
            (Some(_), Some((a, _, _))) => format!("{name} ({})", a.split('#').next().unwrap_or(&a)),
            _ => name,
        };
        let why = if ai_cmd(ty).is_some() { "the AI's command (sim::ai does not run it record-free)" } else { "a record fed it: not computed here" };
        z.refused.get_or_insert(format!("{name}: {why}"));
        false
    }
}

impl MHost<'_> {
    /// Lane ai4: an AI task command's Begin (`step` 0), Tick (1) or End (2) on its own block (`pc` the command's
    /// offset in the running anim's data), through `sim::aitask` -- `None` where the AI's commands are not set up
    /// (`Free::set_ai`).
    fn ai_task(&mut self, z: &mut Zanim, ty: u16, pc: usize, dt: Option<&mut f32>, step: u8) -> Option<Result<bool, String>> {
        let a = z.cur_anim?;
        let f = self.free.as_deref_mut()?;
        if ty == sim::aitask::GOTO && std::env::var_os("AG_TRACE").is_some() {
            eprintln!("[ag] ai_task GOTO step {step}: consts {}", f.ai_consts.is_some());
        }
        let c = f.ai_consts?;
        let seq = &z.anims[a].seq;
        let w0 = u32::from_le_bytes(seq.get(pc..pc + 4)?.try_into().ok()?);
        let mut block = seq.get(pc..pc + (w0 >> 18) as usize)?.to_vec();
        let planning = f.follow.followers.values().any(|x| x.path.is_planning());
        let mut h = TaskHost { maps: self.aimaps.as_deref_mut(), planning, health: &f.health, seals: &f.seals, ctls: &mut f.ctls, z, a, rand: &mut self.ps.rand, follow: &mut f.follow, views: &f.views, sounds: vec![] };
        let r = match (step, dt) {
            (0, _) => sim::aitask::begin(ty, &mut block, &c, &mut h).map(|_| true),
            (1, Some(dt)) => sim::aitask::tick(ty, &mut block, dt, &c, &mut h),
            _ => sim::aitask::end(ty, &mut block, &c, &mut h).map(|_| true),
        };
        // (lane snd6) the task's sounds, at the SEAL's place (its body's, else the census's) with its id
        let played = std::mem::take(&mut h.sounds);
        z.anims[a].seq[pc..pc + block.len()].copy_from_slice(&block);
        if let Some(snd) = self.sound.as_deref_mut() {
            for (seal, name, sitrep, flat) in played {
                // `at` is the SEAL's place (None: the broadcast with no SEAL)
                let at = seal.map(|k| f.follow.bodies.get(&k).map_or(f.seals[k].pos, |b| b.pos));
                let id = seal.map_or(0, |k| k as u32 + 2);
                if self.task_prio.is_some_and(|p| p >= crate::mzanim::SOUND_POST_TICK) {
                    snd.late.push(ui::sound::Late::Ai { task: (a, pc), name, at, id, sitrep, flat });
                } else {
                    snd.ai_sound((a, pc), &name, at, id, sitrep, flat);
                }
            }
            if ty == sim::aitask::SOUND && step != 1 {
                snd.ai_sound_end((a, pc), step == 2);
            }
        }
        // (lane n48) a task's SetAiMode(2) or (6) (CTHold::Begin, RestoreAiMode): ZeroThrottles at once -- the
        // controller's goals and throttles zero, the frame's out dropped (cb-shoot-3 1470: SEAL 7's ai::HOLD; the record's
        // 1471 PreTick ramps its turn from 0)
        for (i, k) in f.ctls.iter_mut().enumerate() {
            let Some(k) = k.as_mut() else { continue };
            let n = k.effects.len();
            k.effects.retain(|e| !matches!(e, sim::aitask::Effect::StopThrottles));
            if k.effects.len() != n {
                f.follow.outs.remove(&i);
                if let Some(fo) = f.follow.followers.get_mut(&i) {
                    fo.thr = [0.0; 4];
                    fo.thg = [0.0; 3];
                }
            }
        }
        apply_routes(&mut f.ctls, &mut f.follow, &f.seals, self.aimaps.as_deref());
        apply_deploys(&mut f.ctls, &mut f.follow, &f.seals, self.aimaps.as_deref());
        // lane ai7: the states' sequence calls (a sleeping script's pause) made before the walk goes on
        f.apply_seq(z);
        Some(r.map_err(|e| match (std::env::var_os("PW_REFUSED_ANIM"), z.cur_cmd()) {
            (Some(_), Some((n, _, _))) => format!("{e} ({})", n.split('#').next().unwrap_or(&n)),
            _ => format!("{e}"),
        }))
    }

    /// Lane ai5: an ai::GROUP's Begin not run (`sim::aitask::group_unrun`): every AI's InGroup unknown from here.
    fn ai_group_unrun(&mut self, z: &Zanim) {
        let (Some(a), Some(f)) = (z.cur_anim, self.free.as_deref_mut()) else { return };
        let planning = f.follow.followers.values().any(|x| x.path.is_planning());
        let mut h = TaskHost { maps: self.aimaps.as_deref_mut(), planning, health: &f.health, seals: &f.seals, ctls: &mut f.ctls, z, a, rand: &mut self.ps.rand, follow: &mut f.follow, views: &f.views, sounds: vec![] };
        sim::aitask::group_unrun(&mut h);
    }

    /// Lane ai4: a command's End with no record (CmdTick's `cmd->end`): the AI's tasks' through `sim::aitask`.
    pub(crate) fn free_end(&mut self, z: &mut Zanim, ty: u16, pc: usize) {
        if sim::aitask::runs(ty)
            && let Some(Err(e)) = self.ai_task(z, ty, pc, None, 2)
        {
            z.refused.get_or_insert(e);
        }
    }
}

impl crate::mzanim::Mission {
    /// (lane aifirst) The film's SetAiEnabled where the game calls it: in the walk (PlayCamera / CleanupCamera, the
    /// scheduler's 3.0), so the release's pops -- CAiSSuspended::OnSignal(1)'s TeleportTo(&m_matrix), whose ToQuat
    /// turns each SEAL's m_quat to the w >= 0 hemisphere -- land in the walk's frame (cb-shoot-3: frame 33), not at the
    /// next frame's AI tick ([`Mission::ai_tick`] still applies a change not yet applied).
    pub fn film_ai_enabled(&mut self) {
        if let Some(f) = self.free.as_mut() {
            let en = self.film.as_ref().is_none_or(|m| m.ai_enabled);
            if en != f.ai_enabled {
                let r = &mut self.ps.rand;
                f.set_ai_enabled(en, &mut || r.next());
                f.ai_enabled = en;
            }
        }
    }

    /// Lane ai7: [`Free::ai_tick`] on the walk's anims (each awake AI's state frame, as far as computed).
    /// (lane ai3) `pre_ai(Some(i), ..)` at AI i's turn, before its StateTick (its sensing: CSealCtrlAi::PreTick's
    /// SensorPreTick), and `pre_ai(None, ..)` after the last AI's: each AI's whole PreTick in turn on the one stream, as
    /// the game's entity_pre_tick runs them -- with the free walk, the AI maps and the stream as they stand then.
    pub fn ai_tick(
        &mut self,
        dt: f32,
        sense: &dyn Fn(usize) -> Result<(), String>,
        target: &dyn Fn(usize) -> Result<TargetView, String>,
        pre_ai: &mut dyn FnMut(Seat, &mut Free, Option<&sim::aimap::AiMaps>, &mut crate::particles::Rand),
    ) {
        if let Some(f) = self.free.as_mut() {
            let en = self.film.as_ref().is_none_or(|m| m.ai_enabled);
            // (lane pplayer18) a film's SetAiEnabled (PlayCamera: false; CleanupCamera: true) on every AI SEAL
            // once OPT-IN (PP18_AI_ENABLE=1): pushed, 26 of m51's controllers refuse at the pop (func_005F6350(3): the script's
            // stance saves) and 9 at their next PreTick (a suspended AI awake: not written) -- the AI's side to write first
            // (lane aibody25) the release's saves (`stance_bits`), PreTick's suspended arm (`Ctl::pretick_held`), the
            // script's own binds and a suspension over a doze written: cb-shoot-3's Road1 holds to the record ~2 units to
            // frame 900 (6-13 without). Still OPT-IN: on the full-pad s37 bench bravo2 meets FollowRouteBack past its
            // path's last point (func_0056C080, the alert tick's step 3) at ~513 after the second freeze, and its refused
            // body stops every enemy's sightings of it (4 rounds, no fight) -- the next piece before the default flips
            // (lane aibody26) ON BY DEFAULT: FollowRouteBack's end of path (func_0056C080's first arm) and the release's
            // restore for a controller with no mover written -- the s37 full-pad bench runs to 3600 with no refusal
            // (7 rounds)
            if en != f.ai_enabled {
                let r = &mut self.ps.rand;
                f.set_ai_enabled(en, &mut || r.next());
            }
            f.ai_enabled = en;
            let maps = self.aimaps.as_ref();
            let r = std::cell::RefCell::new(&mut self.ps.rand);
            let mut seat = |i: Seat, f: &mut Free| pre_ai(i, f, maps, &mut r.borrow_mut());
            f.ai_tick(&mut self.z, maps, dt, sense, target, &mut || r.borrow_mut().next(), &mut seat);
        }
    }

    /// The walk with no record from here on: the SEALs (in the mission's start's order, the first the player) and the
    /// AI maps; the stream's state (`rand`: newlib's LCG state after the mission's start's draws); the game's
    /// activations at the mission's start queued (OnMissionStart's). The ai set's ids named (INREGION's handler
    /// finds its id by name).
    pub fn start_free(&mut self, seals: Vec<FreeSeal>, maps: sim::aimap::AiMaps, rand: u64) {
        for (k, n) in AI_CMDS.iter().enumerate() {
            self.cmd_names.entry(0x201 + k as u16).or_insert_with(|| n.to_string());
        }
        for (t, n) in REGISTERED {
            self.cmd_names.entry(t).or_insert_with(|| n.to_string());
        }
        self.aimaps.get_or_insert(maps);
        self.ps.rand.state = rand;
        let mut pending = vec![];
        for (i, s) in seals.iter().enumerate() {
            if s.player {
                continue;
            }
            let node = s.child.map(|c| self.nodes.id(Place::World(vec![c])));
            let args = || {
                let mut v = vec![Arg::Int(1, i as i32)];
                if let Some(n) = node {
                    v.push(Arg::Node(3, n));
                }
                Some(v)
            };
            let name = String::from_utf8_lossy(&s.name).into_owned();
            // m_navyseal: the team mask's bit 1 (CSealCtrlAi's constructor)
            if s.team & 2 == 0 {
                pending.push((format!("{name}_start"), args()));
            }
            pending.push((format!("{name}_ambient"), args()));
        }
        load_valves(&mut self.z, &seals);
        // (lane ai7) aiEnabled (OVL1 0x3DF188) is AcquireDatabaseHandles' 1 at the mission's load: frame 0's "ai_pre_tick"
        // counts its dT before the film's PlayCamera (corpseC's first snooze pass at 159, not 160)
        self.free = Some(Free { seals, pending, ai_enabled: true, ..Default::default() });
    }


    /// (lane ai7) The snoozer's "ai_pre_tick" ahead of the frame's PreTicks (`Free::snooze_pre`) on the stream.
    pub fn snooze_pre(&mut self, dt: f32) {
        if let Some(f) = self.free.as_mut() {
            let r = &mut self.ps.rand;
            f.snooze_pre(dt, &mut || r.next());
        }
    }

    /// (lane ai7) `CZSealBody::HandleWater` and SealProcessAltitude's end on SEAL `seal` (the census's index), as its body's
    /// tick asked them (`sim::play::Water`): `m_wateranimnode` placed at the hit; in the surface's band the small ripple
    /// stopped and the big one of the gait activated on the node (ActivateArg(1, 3, node, 0)) unless the last one still
    /// runs (CZAnim::Running: its state or a particle source still going), the fall's splash queued; in the band over
    /// the head the other way round; dead or out of the water both stopped (`func_002707C0(anim, false)`). Made where
    /// the body asks them (its Tick): the copy joins the scheduler for the next walk. The ripple anims (czanim.zar) have
    /// no node of their own and no activation sequence, so the scheduler's host is not needed here; the splash
    /// (`seal_fall_in_water`: a node of its own, a point argument) is queued for the next walk's activations.
    pub fn seal_water(&mut self, seal: usize, events: &[sim::play::Water]) {
        // (the scene's calls are not made by these anims' activation or stop: one asked is said, as a refusal)
        struct WHost<'a> {
            ps: &'a mut crate::particles::System,
            sources: &'a BTreeMap<(usize, u8), usize>,
            asked: bool,
        }
        impl ui::exec::Host for WHost<'_> {
            fn database_node(&mut self, _: &[u8], _: u8) -> Option<usize> {
                self.asked = true;
                None
            }
            fn find_child(&mut self, _: usize, _: &[u8]) -> Option<usize> {
                self.asked = true;
                None
            }
            fn set_active(&mut self, _: usize, _: bool) {
                self.asked = true;
            }
            fn active(&self, _: usize) -> bool {
                false
            }
            fn opacity(&self, _: usize) -> f32 {
                0.0
            }
            fn set_opacity(&mut self, _: usize, _: f32) {
                self.asked = true;
            }
            fn position(&self, _: usize) -> [f32; 3] {
                [0.0; 3]
            }
            fn set_position(&mut self, _: usize, _: [f32; 3]) {
                self.asked = true;
            }
            fn has_c2d(&self, _: usize) -> bool {
                false
            }
            fn c2d_command(&mut self, _: &mut Zanim, _: usize, _: &[u8]) -> Option<bool> {
                self.asked = true;
                None
            }
            fn ui_command(&mut self, _: &mut Zanim, _: Option<&[u8]>, _: Option<&[u8]>) -> Option<bool> {
                self.asked = true;
                None
            }
            fn sources_live(&self, a: usize) -> bool {
                self.sources.iter().any(|(k, &s)| k.0 == a && self.ps.live_source(s))
            }
            fn stop_particles(&mut self, _z: &mut Zanim, a: usize) {
                let mine: Vec<usize> = self.sources.iter().filter(|(k, _)| k.0 == a).map(|(_, &s)| s).collect();
                for s in mine {
                    self.ps.shut_off(s);
                }
            }
        }
        const BIG: [&str; 3] = ["big_ripple_anim", "big_ripple_anim_walk", "big_ripple_anim_run"];
        const SMALL: [&str; 3] = ["small_ripple_anim", "small_ripple_anim_walk", "small_ripple_anim_run"];
        let Some(f) = self.free.as_mut() else { return };
        let mut h = WHost { ps: &mut self.ps, sources: &self.sources, asked: false };
        let z = &mut self.z;
        let slots = f.water.entry(seal).or_default();
        let name = format!("#water{seal}").into_bytes();
        let running = |z: &Zanim, h: &WHost, a: Option<usize>| a.is_some_and(|a| z.anim_running(a) || ui::exec::Host::sources_live(h, a));
        // StopRipple: a running one stopped and forgotten
        let stop = |z: &mut Zanim, h: &mut WHost, slot: &mut Option<usize>| {
            if running(z, h, *slot) {
                z.stop(h, slot.unwrap());
                *slot = None;
            }
        };
        for e in events {
            match *e {
                sim::play::Water::Hit { pos, gait, band, splash, alive } => {
                    let mut m = crate::particles::IDENTITY;
                    m[12] = pos[0];
                    m[13] = pos[1];
                    m[14] = pos[2];
                    self.nodes.named.insert(name.clone(), m);
                    let node = self.nodes.id(Place::Named(name.clone()));
                    let (k, other, set) = match band {
                        0 => (0, 1, &BIG),
                        1 => (1, 0, &SMALL),
                        _ => (2, 2, &BIG),
                    };
                    if k < 2 {
                        stop(z, &mut h, &mut slots[other]);
                        if !running(z, &h, slots[k]) && alive {
                            if let Some(a) = z.get_anim(set[gait as usize].as_bytes()) {
                                slots[k] = z.activate(&mut h, a, Some(vec![Arg::Node(3, node)]));
                            }
                        }
                        if splash {
                            f.pending.push(("seal_fall_in_water".to_string(), Some(vec![Arg::Pnt(5, pos)])));
                        }
                    }
                    if !alive {
                        stop(z, &mut h, &mut slots[1]);
                        stop(z, &mut h, &mut slots[0]);
                    }
                }
                sim::play::Water::Left => {
                    stop(z, &mut h, &mut slots[1]);
                    stop(z, &mut h, &mut slots[0]);
                }
            }
        }
        if h.asked {
            *f.refused.entry("HandleWater's ripple: the anim asked the scene (not modelled here)".into()).or_default() += 1;
        }
    }

    /// Lane pworld8: the node universe's camera as the walk left it (a mission camera's anim moves it while the
    /// dynamics are released: the view then).
    /// Lane pworld12: the turrets and vehicles the load made, given after `start_free` (CMission::LoadVehicles makes
    /// them before the SEALs' last RefreshTeamValves): the team valves recomputed and known from here on.
    pub fn set_hookups(&mut self, hookups: Vec<Hookup>) {
        if let Some(f) = self.free.as_mut() {
            let extra: Vec<u32> = f.lan_remote.into_iter().collect();
            if !f.lan_client {
                refresh_team_valves(&mut self.z, &f.seals, &hookups, &extra);
            }
            f.hookups = Some(hookups);
        }
    }

    /// (lane n35) This side a LAN round's client (`Free::lan_client`): no team count of its own from here on.
    pub fn set_lan_client(&mut self) {
        if let Some(f) = self.free.as_mut() {
            f.lan_client = true;
        }
    }

    /// (lane n35) This side the session master after all (zDoClientLeavesCallback: the master left, this client the new
    /// one): RefreshTeamValves counts again.
    pub fn set_lan_master(&mut self) {
        if let Some(f) = self.free.as_mut() {
            f.lan_client = false;
        }
    }

    /// (lane n29) A LAN round's teams as RefreshTeamValves reads them: the player's SEAL on its persona's team
    /// (`player_team`: CZNetPersona's first word -- not the campaign mask the census loads), the remote SEAL another live
    /// entity on its own (`remote`: CreateRemoteSeal's Create ends in RefreshTeamValves; None once CZSealBody::Destroy
    /// set its team mask 0 -- the Destroy's own RefreshTeamValves), the team valves counted again. With the turrets and
    /// vehicles not given the valves stay unknown, as `kill` leaves them.
    pub fn set_lan_teams(&mut self, player_team: u32, remote: Option<u32>) {
        if let Some(f) = self.free.as_mut() {
            for s in f.seals.iter_mut().filter(|s| s.player) {
                s.team = player_team;
            }
            f.lan_remote = remote;
            if let Some(h) = f.hookups.clone().filter(|_| !f.lan_client) {
                let extra: Vec<u32> = remote.into_iter().collect();
                refresh_team_valves(&mut self.z, &f.seals, &h, &extra);
            }
        }
    }

    /// (lane n35) CMPExitState's RemoteRespawn on every SEAL (a LAN round's restart): the player alive again (ReCreate; its
    /// alive valve is the census's, none for the player), the remote SEAL counted again (`remote`), RefreshTeamValves.
    pub fn lan_respawn(&mut self, player_team: u32, remote: Option<u32>) {
        if let Some(f) = self.free.as_mut() {
            for s in f.seals.iter_mut().filter(|s| s.player) {
                s.alive = true;
            }
        }
        self.set_lan_teams(player_team, remote);
    }

    /// (lane combat2) a draw from the mission's one stream (`rand()`, continued from the start): the death anim's pick.
    /// (lane n37) CZKit::Fire's fire anim (`GetFireAnim(m_200 > 0)`: the weapon's FireAnimName, `<name>_zoom` zoomed),
    /// queued for the next walk as the shot's activation: `ActivateArg(3, 3, fire, 5, from, 6, v)` -- `fire` the SEAL's
    /// firepoint node (a node of the host's: `#fire<seal>` with the world matrix given), `from` m_curr_firept's place,
    /// `v` the shot's carrier velocity. The game activates in the SEAL's Tick (entity_tick, 4.6): the walk (3.0) of the
    /// next frame is the first to run it, as here. `false` when the anim is not loaded (the game's null: no anim).
    pub fn fire_anim(&mut self, seal: usize, name: &[u8], zoomed: bool, fire: [f32; 16], from: Option<[f32; 3]>, v: [f32; 3]) -> bool {
        if self.free.is_none() {
            return false;
        }
        let name = if zoomed { [name, b"_zoom"].concat() } else { name.to_vec() };
        if self.z.get_anim(&name).is_none() {
            return false;
        }
        let node_name = format!("#fire{seal}").into_bytes();
        self.nodes.named.insert(node_name.clone(), fire);
        let node = self.nodes.id(Place::Named(node_name));
        let mut args = vec![Arg::Node(3, node)];
        if let Some(p) = from {
            args.push(Arg::Pnt(5, p));
        }
        args.push(Arg::Pnt(6, v));
        let f = self.free.as_mut().unwrap();
        f.pending.push((String::from_utf8_lossy(&name).into_owned(), Some(args)));
        true
    }

    /// (lane n37) HandleImpact's hit anim, `ActivateArg(1, 5, &hitpos, 7, &norm, 6, &m_vel, 3, node)`, queued for the next
    /// walk (the round lands in the projectiles' PostTick, 8.0: the next walk is the first to run it). The node is a
    /// host node at the hit (`#hit`, unturned). `false` when no anim has the name (GetHitAnim's null).
    pub fn impact_anim(&mut self, name: &[u8], pos: [f32; 3], norm: [f32; 3], vel: [f32; 3]) -> bool {
        if self.free.is_none() || self.z.get_anim(name).is_none() {
            return false;
        }
        let mut m = crate::particles::IDENTITY;
        m[12] = pos[0];
        m[13] = pos[1];
        m[14] = pos[2];
        let f = self.free.as_mut().unwrap();
        // (a ring of 64 places: a hit anim's node is read while it runs, a few seconds at most)
        f.hits_made += 1;
        let node_name = format!("#hit{}", f.hits_made % 64).into_bytes();
        self.nodes.named.insert(node_name.clone(), m);
        let node = self.nodes.id(Place::Named(node_name));
        let f = self.free.as_mut().unwrap();
        f.pending.push((String::from_utf8_lossy(name).into_owned(), Some(vec![Arg::Pnt(5, pos), Arg::Pnt(7, norm), Arg::Pnt(6, vel), Arg::Node(3, node)])));
        true
    }

    /// (lane n37) A node of the game's this side holds no tree for (a flyout's xref), by name, at the world matrix given:
    /// its id for an anim's argument.
    pub fn host_node(&mut self, name: &[u8], m: [f32; 16]) -> ui::exec::NodeId {
        self.nodes.named.insert(name.to_vec(), m);
        self.nodes.id(Place::Named(name.to_vec()))
    }

    /// (lane n50) A SEAL's parts' world matrices under its stand-in node `key` (`key/<part>`, [`Nodes::parts_asked`]):
    /// every part when `all` (a callback's anims about to look), else only those an anim asked for.
    pub fn host_parts(&mut self, key: &[u8], all: bool, mut parts: impl FnMut(&mut dyn FnMut(&str) -> bool) -> Vec<(String, [f32; 16])>) {
        let mut pre = key.to_vec();
        pre.push(b'/');
        let asked: Vec<Vec<u8>> = self.nodes.parts_asked.range(pre.clone()..).take_while(|k| k.starts_with(&pre)).cloned().collect();
        if !all && asked.is_empty() {
            return;
        }
        let mut want = |n: &str| all || asked.iter().any(|k| &k[pre.len()..] == n.as_bytes());
        for (n, m) in parts(&mut want) {
            let mut k = pre.clone();
            k.extend_from_slice(n.as_bytes());
            self.nodes.named.insert(k, m);
        }
    }

    /// (lane n37) A node the game makes (CNode::CreateInstance: a network pickup's), by name: its world matrix its own
    /// (no parent chain), its box the model's (`None`: not known -- OBJECT_MOTION's ground then refuses).
    pub fn game_node(&mut self, name: &[u8], m: [f32; 16], bbox: Option<[f32; 6]>) -> ui::exec::NodeId {
        self.nodes.named.insert(name.to_vec(), m);
        if let Some(b) = bbox {
            self.nodes.bboxes.insert(name.to_vec(), b);
        }
        self.nodes.own_only.insert(name.to_vec());
        self.nodes.id(Place::Named(name.to_vec()))
    }

    /// (lane n37) An activation of the game's queued for the next walk (`Free::pending`); `false` when no anim has the
    /// name (the game's null) or there is no free walk.
    pub fn queue_anim(&mut self, name: &str, args: Option<Vec<Arg>>) -> bool {
        if self.free.is_none() || self.z.get_anim(name.as_bytes()).is_none() {
            return false;
        }
        // (lane n50) GetAvailable runs at the activation instant (CZAnim::Activate), the commands at the next walk
        if std::env::var_os("N50_GA_WALK").is_none() {
            let a = self.z.get_anim(name.as_bytes()).unwrap();
            let (sources, ps) = (&self.sources, &self.ps);
            self.z.queue_busy(a, &|x| sources.iter().any(|(k, &s)| k.0 == x && ps.live_source(s)));
        }
        self.free.as_mut().unwrap().pending.push((name.to_string(), args));
        true
    }

    pub fn draw(&mut self) -> i32 {
        self.ps.rand.next()
    }

    /// Lane combat: SEAL `i` (the free walk's order) dead -- `kill_seal` on the walk's valves; the team valves stay
    /// unknown while the turrets and vehicles are not given (`set_hookups`).
    pub fn kill(&mut self, i: usize) {
        if let Some(f) = self.free.as_mut() {
            let known = f.hookups.is_some();
            let h = f.hookups.clone().unwrap_or_default();
            let extra: Vec<u32> = f.lan_remote.into_iter().collect();
            kill_seal(&mut self.z, &mut f.seals, &h, &extra, i, !f.lan_client);
            // (lane n50) CSealUnit's tick after a member's death (seal_unit.cpp ~670: m_a3, the dead to m_dead_guys,
            // `told = m_unit_num - 1 < 3`, offline func_005750A0 false): the top squad's voice, func_005EAF20(TopOf(unit),
            // dead->IsPlayer() ? 58 : 57, false, 1.0) -- the squad's live AI SEALs, then each squad under it (only
            // Alpha, 1, has any: 2, 3), a Navy SEAL from no point (p12-lift-n50 1342: `B 58` by SEALs 3, 4, 5).
            // Control N50_NO_SQUAD_CRY=1
            let unit = sim::aitask::sp_unit_of(f.seals[i].team);
            if (1..=3).contains(&unit) && !f.lan_client && std::env::var_os("N50_NO_SQUAD_CRY").is_none() {
                let mut seals = Vec::new();
                let mut bad = None;
                for u in [1, 2, 3] {
                    for (c, s) in f.seals.iter().enumerate() {
                        if sim::aitask::sp_unit_of(s.team) == u && !s.player && s.alive {
                            if s.team & 2 == 0 {
                                bad.get_or_insert(c);
                            }
                            seals.push(c);
                        }
                    }
                }
                match bad {
                    None => f.squad_cry = Some((seals, if f.seals[i].player { 58 } else { 57 })),
                    Some(c) => {
                        if let Some(Some(k)) = f.ctls.get_mut(c) {
                            k.refused.get_or_insert(format!("the squad's cry: census {c} is not a Navy SEAL (its m_posW not passed)"));
                        }
                    }
                }
            }
            // (lane n50) CSealCtrlAi::OnDeath's SetAiAware(0.0f, 3): value and goal to none (the next Tick finds the band
            // changed against the alert valve: func_005604C0). Its asleep guard (IsSleeping && bit 15) is not carried:
            // an asleep AI's death refuses. Control N50_NO_DEATH_AWARE=1
            if std::env::var_os("N50_NO_DEATH_AWARE").is_none()
                && !f.seals[i].player
                && let Some(Some(k)) = f.ctls.get_mut(i)
            {
                if k.asleep {
                    k.refused.get_or_insert("CSealCtrlAi::OnDeath's SetAiAware(0, 3) on an asleep AI: bit 15 not carried".into());
                } else {
                    k.aware.set_value(sim::aware::Who { asleep15: false, alive: false }, 0.0, 3);
                }
            }
            if !known && !f.lan_client {
                for t in 0..32 {
                    let v = self.z.valve_create(format!("aiteam_{t:02}").as_bytes(), 2);
                    if !self.z.unknown_valves.iter().any(|u| u.0 == v) {
                        self.z.unknown_valves.push((v, format!("aiteam_{t:02}: RefreshTeamValves' count of the world's turrets and vehicles not made here")));
                    }
                }
            }
        }
    }

    pub fn walk_camera(&self) -> Option<[f32; 16]> {
        self.nodes.named.get(&b"camera"[..]).copied()
    }

    /// One walk with no record at `dt` (the scheduler's), the camera `cam` (the node universe's, the last frame's).
    /// `Err` only where the walk itself cannot go on.
    pub fn tick_free(&mut self, tree: &mut gamez::node::Node, assets: &mut gamez::world::Assets, dt: f32, cam: Option<[f32; 16]>) -> Result<(), String> {
        let f = self.free.as_mut().ok_or("not started (start_free)")?;
        f.walks += 1;
        let frame = f.walks;
        // INREGION's census: every SEAL where it stands (no pickups: none made)
        let ents = f
            .seals
            .iter()
            .enumerate()
            .map(|(i, s)| REnt {
                id: i as u32,
                name: String::from_utf8_lossy(&s.name).into_owned(),
                team: s.team,
                alive: true,
                map_loc: 0,
                map_loc_valid: 0,
                pos: s.pos,
            })
            .collect();
        let rec = crate::mzanim::RecFrame {
            frame,
            dt,
            wt: Some(dt),
            walked: true,
            cam,
            census: vec![Census { at: 0, ents, pickups: vec![] }],
            ..Default::default()
        };
        let before = self.z.task_names();
        let r = self.tick(tree, assets, &rec);
        let f = self.free.as_mut().unwrap();
        let mut new: Vec<String> = self.z.task_names().difference(&before).cloned().collect();
        new.sort();
        for n in new {
            f.events.push((frame, n));
        }
        r
    }

    /// The frame's particles with no record (Particle::Render of the last tick's state, then Particle::Tick: the
    /// wind by the walk's dT, the instances, every live source on its node's world matrix) on the stream as it runs.
    /// The frame time is the walk's dT and the dynamic LOD the `lodLevel` valve's (the host's clock sets both in the
    /// game: said).
    pub(crate) fn particle_free(&mut self, _tree: &mut gamez::node::Node, rec: &crate::mzanim::RecFrame) -> Result<(), String> {
        // lane pworld8: while a film has the dynamics released, the world camera is the node the walk's anim placed
        // (CAppCamera::Tick does not run): the frame's camera is the walk's, not the caller's
        let released = self.film.as_ref().is_some_and(|f| !f.dynamics);
        let walked = if released { self.nodes.named.get(&b"camera"[..]).copied() } else { None };
        let Some(cam) = walked.or(rec.cam).or(self.last_cam) else { return Ok(()) };
        self.nodes.named.insert(b"camera".to_vec(), cam);
        let campos = [cam[12], cam[13], cam[14]];
        // (lane ai4) the wind is RenderWorld's (CWorld::Update), after the scheduler's tasks: queued (`wind_free_tick`)
        self.wind_free.push(rec.dt);
        // lane pworld6: the world camera's far plane after the walk (a recycled source's defaults read it)
        if let Some(c) = &self.campar {
            self.ps.far = Some(c.cam.p[pkt::camera::p::FAR]);
        }
        let f = self.free.as_mut().unwrap();
        match self.ps.render(campos, &mut |_| None) {
            Ok(el) => self.drawn = Some((rec.frame, self.ps.drawn(&el))),
            Err(e) => *f.refused.entry(format!("Particle::Render: {e}")).or_default() += 1,
        }
        self.ps.ref_pos = campos;
        Ok(())
    }

    /// (lane ai4) RenderWorld's CWorld::Update on a run with no record: the wind ticked by each queued dT
    /// (`particle_free`'s), its three draws after the entities' Ticks and the jukebox, before RandomizeOverlay (corpseC
    /// frame 0: the bodies' ScanTicks, PlayRandom, then the wind; in the walk they had taken the scans' values)
    pub fn wind_free_tick(&mut self) {
        for dt in std::mem::take(&mut self.wind_free) {
            if self.ps.wind_known {
                let mut r = self.ps.rand;
                if self.ps.wind.tick(dt, &mut r).is_err() {
                    self.ps.wind_known = false;
                }
                self.ps.rand = r;
            }
        }
    }

    /// (lane n40) `CSnd::OnListenerDeath` (OVL1 0x341A30, the player's OnDeath -- its local arm, after ResetLensColors):
    /// CSndJukebox::FadeOut -- a sequence on a pause entry has its timer run out, so the next Tick ends it and plays at
    /// random (ckl1's joiner 1157: PlayRandom's draw the frame its player died) --, then StopAllSounds(3) (the port's
    /// voices are answered silent before every Tick: nothing more to stop here).
    pub fn listener_death(&mut self) {
        if self.free.is_none() {
            return;
        }
        if let Some(j) = self.jukebox.as_mut() {
            j.fade_out();
        }
    }

    /// (lane ai2) CSnd::PostTick's CSndJukebox::Tick (the scheduler's "sound_post_tick", 11.0: after the AIs, the walk and
    /// the entities, before RenderWorld and the overlay's noise) on a run without a record's `[ms] Jb` lines: the jukebox
    /// as CMission::Open's and OnMissionStart's Start leave it (playing, intensity 0, nothing current or queued), the
    /// walk's music cues (zAnimSoundTick's CSndJukebox::Play) played first, the voices answered (the port's silent sound
    /// server: a sound entry ends at the next tick), then the tick -- PlayRandom's draws on the game's one stream.
    /// TickInFirefight's SetIntensity is not written (the intensity stays 0).
    pub fn jukebox_free_tick(&mut self, dt: f32) {
        let Some(f) = self.free.as_mut() else { return };
        if self.jukebox.is_none() {
            let Some(p) = self.playlists.clone() else { return };
            let mut j = crate::jukebox::Jukebox::with_playlists(p);
            j.stopped = false;
            self.jukebox = Some(j);
        }
        let j = self.jukebox.as_mut().unwrap();
        for start in std::mem::take(&mut f.jb_round) {
            if start {
                j.start();
            } else {
                j.stop();
            }
        }
        // (lane n48) CMission::TickInFirefight (CMission::Tick, after the spawners: ahead of the walk's cues and this tick):
        // a danger over 1 raises the intensity once the hold has run out and holds it data_003DE618 (10 s); with none the
        // hold runs down and the intensity drops to 0
        match f.firefight.take() {
            Some(Ok(intensity)) => {
                if intensity > 1.0 {
                    if f.music_hold <= 0.0 {
                        j.set_intensity(intensity);
                        f.music_hold = MUSIC_HOLD;
                    }
                    f.music_hold -= dt;
                } else if f.music_hold != 0.0 {
                    f.music_hold -= dt;
                    if f.music_hold <= 0.0 {
                        f.music_hold = 0.0;
                        j.set_intensity(0.0);
                    }
                }
            }
            Some(Err(e)) => *f.refused.entry(format!("the music's intensity (TickInFirefight): {e}")).or_default() += 1,
            None => {}
        }
        let rand = &mut self.ps.rand;
        let mut draws = 0u32;
        let mut draw = || Some(rand.next());
        for (m, name) in std::mem::take(&mut self.cues) {
            if let Err(e) = j.play(m, name, &mut draws, &mut draw) {
                *f.refused.entry(format!("the jukebox's music cue: {e}")).or_default() += 1;
            }
        }
        j.answer_voices();
        if let Err(e) = j.tick(dt, &mut draw) {
            *f.refused.entry(format!("the jukebox's tick: {e}")).or_default() += 1;
        }
        // (lane n48) PostTick's last: the voice queue's Tick (data_0048DEE0.Tick(dT)), the listener the camera node as the
        // last camera tick left it (`last_cam`: set after this, at the frame's render)
        if let Some(v) = self.vocal.as_mut() {
            let was = v.refused.is_some();
            let state = rand.state;
            v.tick(dt, self.last_cam, state, &mut || rand.next() as u32);
            if !was && let Some(e) = &v.refused {
                *f.refused.entry(format!("the voice queue: {e}")).or_default() += 1;
            }
        }
    }

    /// (lane rand1) Particle::Tick, the scheduler's "ParticleTick" task (zparticle.cpp, priority 0.2: the frame's FIRST
    /// task, before the AIs' PreTicks) -- the instances, then every live source on its node's world matrix as the last
    /// frame left it, the frame's dT. Was run at the walk's end (cb-die-1: the sources' draws a frame early -- ours at
    /// 7, 10, 16, ... where the record's are at 8, 11, 17, ...). The reference position is the camera's as RenderWorld
    /// last set it (`ps.ref_pos`).
    pub fn particle_tick(&mut self, tree: &mut gamez::node::Node, dt: f32) {
        let Some(f) = self.free.as_mut() else { return };
        let lod = self.z.valve_by_name(b"lodLevel").map(|v| self.z.valves[v].value as i32);
        if let (Some(t), Some(v)) = (self.age_rates, lod)
            && let Some(&(_, k)) = t.iter().find(|x| x.0 == v)
        {
            self.ps.age_factor = k;
        }
        if let Err(e) = self.ps.instances_tick(dt) {
            *f.refused.entry(format!("the instances' tick: {e}")).or_default() += 1;
            return;
        }
        for s in 0..self.ps.sources.len() {
            if self.ps.sources[s].deleted {
                continue;
            }
            let mtw = self.ps.sources[s].node.and_then(|n| crate::mzanim::node_world_matrix(tree, &self.nodes, n));
            if let Err(e) = self.ps.source_tick(s, dt, mtw) {
                *f.refused.entry(format!("a source's tick: {e}")).or_default() += 1;
            }
        }
    }
}

/// Lane pworld7: what TRUE_COLOR_SCALE and MESSAGE write, computed in both walks (`Mission::lens`; `None`: fed or
/// refused). TRUE_COLOR_SCALE (zanim_cmd_tick.cpp's func_002642F0) sets `zdb::CVisual::m_lensColor[4]` (vis_vu.cpp: four
/// (1, 1, 1, 0) at start; thezoom.cpp's lens effects read them) -- the chosen channels' rgb (flag 0x10) and/or a (0x20),
/// then an expression (zAnimColorExpr: before its first key eased from the first chosen channel's colour, between
/// keys interpolated, past the last the last's) over a time. MESSAGE (zAnimMessageTick) adds a line to the mission's
/// message queue (`C2DMessage_Q::Add_Message(text, MSGTYPE_PLAYER, centered, 0, scale)`: the text the string table's by
/// id, or the anim's own name): kept here in order, its drawing the HUD's (not written).
#[derive(Clone, Debug, PartialEq)]
pub struct Lens {
    pub color: [[f32; 4]; 4],
    pub messages: Vec<Message>,
    /// TRUE_COLOR_SCALE ticks run
    pub ticks: usize,
    /// Lane pworld8: SCALE_COLOR's writes (vis_vu.cpp's statics): `CVisual::m_lightTint`, `m_lightTintTarget`,
    /// `m_lightTintRate` (the particles' Draw functions read the tint), the tint switch (data_004B4A68) and its time
    /// (data_004B4A78); the commands run
    pub tint: [[f32; 4]; 4],
    pub tint_target: [[f32; 4]; 4],
    pub tint_rate: [[f32; 4]; 4],
    pub tint_on: bool,
    pub tint_time: f32,
    pub scale_ticks: usize,
    /// Lane pworld8: the lens state unknown (CleanupCamera's ReleaseLensFx(1) lens anims not written): the colours'
    /// and tints' commands refused from here; MESSAGE (the queue) goes on.
    pub dropped: bool,
}

impl Default for Lens {
    fn default() -> Self {
        Lens {
            color: [[1.0, 1.0, 1.0, 0.0]; 4],
            messages: vec![],
            ticks: 0,
            tint: [[0.33, 0.33, 0.33, 0.0]; 4],
            tint_target: [[0.33, 0.33, 0.33, 0.0]; 4],
            tint_rate: [[1.0, 1.0, 1.0, 0.0]; 4],
            tint_on: false,
            tint_time: 0.0,
            scale_ticks: 0,
            dropped: false,
        }
    }
}

impl Lens {
    /// Lane pworld8: SCALE_COLOR (zanim_cmd_tick.cpp's func_00264580, timeless: true, the dT untouched) on its record
    /// (`zanim_cmd_scalecolor`: the channels byte 4, the colour at 8, the scale -- SetLightTint(s)' time -- at 0x18):
    /// every channel (flag 0x10, CVisual::SetLightTints) or each whose bit 0-3 is set (SetLightTint).
    pub fn scale_color(&mut self, rec: &[u8]) -> Result<bool, String> {
        let ch = *rec.get(4).ok_or("SCALE_COLOR: a short record")?;
        let f = |o: usize| rec.get(o..o + 4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).ok_or_else(|| format!("SCALE_COLOR: the record ends before {o}"));
        let color = [f(8)?, f(12)?, f(16)?, f(20)?];
        let time = f(24)?;
        self.scale_ticks += 1;
        if ch & 0x10 != 0 {
            self.set_light_tints(color, time);
        } else {
            for i in 0..4 {
                if ch & (1 << i) != 0 {
                    self.set_light_tint(color, i, time);
                }
            }
        }
        Ok(true)
    }

    /// The colour's rgb to a third, its alpha thrice (`1.0f / 0.33f` folded in f32).
    fn tint_of(color: [f32; 4]) -> [f32; 4] {
        [color[0] * 0.33, color[1] * 0.33, color[2] * 0.33, color[3] * (1.0f32 / 0.33f32)]
    }

    /// CVisual::SetLightTints (0x3B78D0): at once for no time, else each target the colour and each rate the step
    /// from the tint over the time.
    pub fn set_light_tints(&mut self, color: [f32; 4], time: f32) {
        self.tint_on = true;
        self.tint_time = time;
        let c = Self::tint_of(color);
        if time == 0.0 {
            self.tint_target = [c; 4];
            self.tint = [c; 4];
        } else {
            let inv = 1.0 / time;
            for i in 0..4 {
                self.tint_target[i] = c;
                self.tint_rate[i] = std::array::from_fn(|k| (c[k] - self.tint[i][k]) * inv);
            }
        }
    }

    /// CVisual::SetLightTint (0x3B76B0): one channel likewise (the rate's `* (1.0f / time)`).
    pub fn set_light_tint(&mut self, color: [f32; 4], i: usize, time: f32) {
        self.tint_on = true;
        self.tint_time = time;
        let c = Self::tint_of(color);
        self.tint_target[i] = c;
        if time == 0.0 {
            self.tint[i] = c;
        } else {
            self.tint_rate[i] = std::array::from_fn(|k| (c[k] - self.tint[i][k]) * (1.0 / time));
        }
    }

    /// CVisual::UpdateLightTints' tint half (the frame's, `dT`): while the switch is up and a target or a tint is off
    /// the default, the tints stepped by their rates, set to their targets once the time runs out. (The lens
    /// colours' product, `m_lensScale`, is [`Lens::lens_scale`].)
    pub fn update_light_tints(&mut self, dt: f32) {
        if !self.tint_on {
            return;
        }
        let def = [0.33f32, 0.33, 0.33, 0.0];
        self.tint_on = self.tint_target.iter().any(|t| *t != def) || self.tint.iter().any(|t| *t != def);
        if self.tint_on {
            self.tint_time -= dt;
            for k in 0..4 {
                let step: [f32; 4] = std::array::from_fn(|c| self.tint_rate[k][c] * dt);
                for c in 0..4 {
                    self.tint[k][c] += step[c];
                }
            }
            if self.tint_time <= 0.0 {
                self.tint_time = 0.0;
                self.tint = self.tint_target;
            }
        }
    }

    /// UpdateLightTints' lens half: `m_lensScale` -- the lens colours' rgb multiplied, their alphas summed, plus 0.5.
    pub fn lens_scale(&self) -> [f32; 4] {
        let mut s = self.color[0];
        for c in &self.color[1..] {
            s[0] *= c[0];
            s[1] *= c[1];
            s[2] *= c[2];
            s[3] += c[3];
        }
        s[3] += 0.5;
        s
    }
}

/// One MESSAGE: the string table's id (`text` > 0) or the anim's name, centred, the scale (the record's `time`).
#[derive(Clone, Debug, PartialEq)]
pub enum MessageText {
    Id(u16),
    Name(Vec<u8>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub text: MessageText,
    pub centered: bool,
    pub scale: f32,
}

fn f32_at(rec: &[u8], o: usize) -> Result<f32, String> {
    rec.get(o..o + 4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).ok_or_else(|| format!("TRUE_COLOR_SCALE: the record ends before {o}"))
}

impl Lens {
    /// TRUE_COLOR_SCALE's tick on its record `rec` (the command's bytes): `cmd_timer` the sequence's, `dt` the walk's.
    pub fn true_color_scale(&mut self, rec: &[u8], cmd_timer: f32, dt: &mut f32) -> Result<bool, String> {
        self.ticks += 1;
        let ch = *rec.get(4).ok_or("TRUE_COLOR_SCALE: a short record")?;
        let rgba = [f32_at(rec, 8)?, f32_at(rec, 12)?, f32_at(rec, 16)?, f32_at(rec, 20)?];
        let expr_len = i16::from_le_bytes([rec[24], rec[25]]);
        let expr_off = i16::from_le_bytes([rec[26], rec[27]]);
        let time = f32_at(rec, 28)?;
        if ch & 0x30 != 0 {
            for i in 0..4 {
                if ch & (1 << i) != 0 {
                    if ch & 0x10 != 0 {
                        self.color[i][..3].copy_from_slice(&rgba[..3]);
                    }
                    if ch & 0x20 != 0 {
                        self.color[i][3] = rgba[3];
                    }
                }
            }
        }
        if expr_len > 0 {
            let n = expr_len as usize;
            let o = expr_off as usize;
            let key = |i: usize| -> Result<(f32, [f32; 4]), String> {
                let b = o + 20 * i;
                Ok((f32_at(rec, b)?, [f32_at(rec, b + 4)?, f32_at(rec, b + 8)?, f32_at(rec, b + 12)?, f32_at(rec, b + 16)?]))
            };
            let mut t = *dt + cmd_timer;
            if !(time <= 0.0) && !(t <= time) {
                t = time;
            }
            let first = (0..4).find(|&i| ch & (1 << i) != 0);
            let mut c = first.map_or([0.0; 4], |i| self.color[i]);
            // zAnimColorExpr
            let (t0, k0) = key(0)?;
            if t < t0 {
                let f = t / t0;
                for k in 0..4 {
                    c[k] += f * (k0[k] - c[k]);
                }
            } else {
                let mut found = false;
                for i in 0..n - 1 {
                    let (ta, ka) = key(i)?;
                    let (tb, kb) = key(i + 1)?;
                    if t <= tb {
                        let f = (t - ta) / (tb - ta);
                        for k in 0..4 {
                            c[k] = ka[k] + f * (kb[k] - ka[k]);
                        }
                        found = true;
                        break;
                    }
                }
                if !found {
                    c = key(n - 1)?.1;
                }
            }
            for i in 0..4 {
                if ch & (1 << i) != 0 {
                    self.color[i] = c;
                }
            }
        }
        let mut done = true;
        if !(time <= 0.0) {
            let t = cmd_timer;
            if !(*dt + t <= time) {
                *dt -= time - t;
            } else {
                done = false;
                *dt = 0.0;
            }
        }
        // MZ_NC=lensnotdone: the command never done (a negative control: the walk's answer)
        Ok(done && !std::env::var("MZ_NC").is_ok_and(|v| v == "lensnotdone"))
    }

    /// MESSAGE's tick on its record: the line queued; `name` the anim's name of the record's index. Always done.
    pub fn message(&mut self, rec: &[u8], name: impl Fn(usize) -> Option<Vec<u8>>) -> Result<bool, String> {
        let b = rec.get(..16).ok_or("MESSAGE: a short record")?;
        let ni = u16::from_le_bytes([b[4], b[5]]);
        let text = u16::from_le_bytes([b[6], b[7]]);
        let text = if text > 0 {
            MessageText::Id(text)
        } else {
            MessageText::Name(name(ni as usize).ok_or("MESSAGE: the anim has no such name")?)
        };
        self.messages.push(Message { text, centered: b[11] != 0, scale: f32::from_le_bytes(b[12..16].try_into().unwrap()) });
        Ok(true)
    }
}

/// Lane pworld8: the camera's switches and the mission's films, computed (`Mission::film`; `None`: fed or refused).
///
/// **Both walks**: DYNAMICS_RELEASE_CAMERA / DYNAMICS_ACQUIRE_CAMERA (zcam_main.cpp's CmdTickControlSwitch: the
/// command's `_camera_control_cmd` -- release the byte 4's bit 0, acquire its bit 1, MW's bit-fields from the low bit
/// -- clears or sets the static `CCamera::m_dynamics_controlled`, OVL1 0x3DE200, the image's 1 to begin with;
/// CAppCamera::Tick runs only while it is set, `func_00299C00`), SET_CAMERA_REGION_TEST (CmdTickSetRegions: the byte
/// 4's bit 0 sets `m_do_region_test`, 0x3DE208, the image's 0) and GET_CAMERA_REGION_TEST (its answer) -- each
/// timeless, done at once.
///
/// **The free walk only**: CZHudMissionCams (hud_missioncams.cpp) as the walk drives it. HUD_TRIGGER_MISSION_CAM's
/// Begin calls PlayCamera(identifier): refused by the game while a camera plays, with the HUD owner (offline the
/// player) not alive (`m_socom2_e1_4`), the `mission_abort` valve at 1 or 2, or the score pop-up up (offline never:
/// hudTickScorePopup opens it only in a network game); else the camera's anim refreshed and activated
/// (`Refresh(false)`, `ActivateArg(0, 0)`), the weapons' tick / the AI / the controllers switched off
/// (`CSealCtrl::SetEnabled(false)`: data_003DF1B0, the image's 1), the camera's zoom kept and set to 1 and the lens
/// effects held (`cam_hold`, the caller's camera), the menu state kept and set to 5 (stateFullScreenMapAnim).
/// HudTick (after the frame: here before the next walk) -- the cross KEY_RISING with the owner's input on stops the
/// anim and holds three frames; the held frames counted down; else once the anim no longer runs CleanupCamera: the
/// AI and controllers on, the menu state given back, the zoom given back and ReleaseLensFx(1) (`cam_hold`), the
/// player's pad flushed (func_00592CA0: Flush, then the buttons 9, 8, 6, 7 KEY_UP -- `pad_flush`).
/// Not modelled, said: the letterbox and its strings, the HUD off/on, the master volume, the film's music, the
/// dialogue voices, the heartbeat sensor, the rumble, the recogniser, the core state's skipped swaps. The lens anims
/// (HoldLensFx / ReleaseLensFx) are [`LensFx`]'s; the night mission's lens swap runs only without LensFxOn (refused
/// then).
#[derive(Clone, Debug, PartialEq)]
pub struct Film {
    /// the four command ids (release, acquire, set region test, get region test) by the walk's names
    pub ids: [Option<u16>; 4],
    /// `CCamera::m_dynamics_controlled`
    pub dynamics: bool,
    /// `CCamera::m_do_region_test`
    pub region_test: bool,
    /// the four commands' ticks
    pub ticks: [usize; 4],
    /// `CSealCtrl::SetEnabled`'s switch (data_003DF1B0) and the AI's (`CSealCtrlAi::SetAiEnabled`)
    pub ctrl_switch: bool,
    pub ai_enabled: bool,
    /// the player's menu state: the caller's before the walk, the films' after it
    pub menu: i32,
    /// `m_lastmenustate`
    pub last_menu: i32,
    /// the caller's: the HUD owner's controller's `m_input_enabled`, this frame's cross KEY_RISING, the owner alive
    pub input_enabled: bool,
    pub cross_rising: bool,
    pub owner_alive: Option<bool>,
    /// the world's `m_night_mission` and the HUD owner's `m_zoomstate` (-1 ZOOMSTATE_UNKNOWN), the caller's
    pub night: Option<bool>,
    pub zoom_state: Option<i32>,
    /// `CameraZoom::LensFxOn()` (data_003DC360, the image's 1)
    pub lens_on: bool,
    /// `m_pause_for_frame`
    pub pause_for_frame: u8,
    /// the camera's hold (true: PlayCamera's SetZoom(1) / HoldLensFx(1); false: CleanupCamera's zoom back /
    /// ReleaseLensFx(1)), in order, for the caller's camera
    pub cam_hold: Vec<bool>,
    /// func_00592CA0 due on the player's pad
    pub pad_flush: bool,
    /// (lane pplayer18) PlayCamera's StopRumbler on the owner's controller (hud_missioncams.cpp): the pad ticked at dT 0,
    /// then CInput::Flush (every button KEY_UP) -- the caller's
    pub stop_rumbler: bool,
    /// PlayCamera's films played (the anim's name), skips, clean-ups, refusals by the game's rule
    pub played: Vec<String>,
    pub skips: usize,
    pub cleanups: usize,
    pub refused_by_game: usize,
}

impl Default for Film {
    fn default() -> Self {
        Film {
            ids: [None; 4],
            dynamics: true,
            region_test: false,
            ticks: [0; 4],
            ctrl_switch: true,
            ai_enabled: true,
            menu: 0,
            last_menu: 0,
            input_enabled: true,
            cross_rising: false,
            owner_alive: None,
            night: None,
            zoom_state: None,
            lens_on: true,
            pause_for_frame: 0,
            cam_hold: vec![],
            pad_flush: false,
            stop_rumbler: false,
            played: vec![],
            skips: 0,
            cleanups: 0,
            refused_by_game: 0,
        }
    }
}

/// The names of [`Film::ids`]' commands, in order.
pub const FILM_CMDS: [&str; 4] = ["DYNAMICS_RELEASE_CAMERA", "DYNAMICS_ACQUIRE_CAMERA", "SET_CAMERA_REGION_TEST", "GET_CAMERA_REGION_TEST"];

impl Film {
    /// One of the camera's switch commands (`k` its place in [`FILM_CMDS`]) on its record `rec`: its answer.
    pub fn cmd(&mut self, k: usize, rec: &[u8]) -> Result<bool, String> {
        let b = *rec.get(4).ok_or_else(|| format!("{}: a short record", FILM_CMDS[k]))?;
        self.ticks[k] += 1;
        Ok(match k {
            // CmdTickControlSwitch: release, else acquire (a record with neither changes nothing)
            // MZ_NC=filmnoswitch: the switch never changed (a negative control)
            0 | 1 if crate::particles::nc("filmnoswitch") => true,
            0 | 1 => {
                if b & 1 != 0 {
                    self.dynamics = false;
                } else if b & 2 != 0 {
                    self.dynamics = true;
                }
                true
            }
            2 => {
                self.region_test = b & 1 != 0;
                true
            }
            _ => self.region_test,
        })
    }

    /// PlayCamera's tests before its anim is activated (`playing` a camera already up, `abort` the `mission_abort`
    /// valve's value): whether it goes on. `Err` where the game's state is not known here.
    pub fn may_play(&mut self, playing: bool, abort: Option<u16>) -> Result<bool, String> {
        if playing {
            return Ok(false);
        }
        let alive = self.owner_alive.ok_or("PlayCamera: the HUD owner's life (m_socom2_e1_4) not given")?;
        let go = alive && !matches!(abort, Some(1 | 2));
        if !go {
            self.refused_by_game += 1;
            return Ok(false);
        }
        // the lens swap after the anim's activation -- only without LensFxOn (lane pworld9: data_003DC360, the image's
        // 1: never here); HoldLensFx(1)'s lens anims are `LensFx::hold_fx`
        if !self.lens_on {
            let night = self.night.ok_or("PlayCamera: the world's m_night_mission not given")?;
            let zs = self.zoom_state.ok_or("PlayCamera: the owner's m_zoomstate not given")?;
            if night && zs != -1 {
                return Err(format!("PlayCamera: the night mission's lens swap without LensFxOn (zoom state {zs}) not written"));
            }
        }
        Ok(true)
    }

    /// PlayCamera after its anim is activated: the switches off, the camera held, the menu state kept and set to 5.
    pub fn play(&mut self, anim: &[u8]) {
        self.played.push(String::from_utf8_lossy(anim).into_owned());
        self.pause_for_frame = 0;
        self.ai_enabled = false;
        self.ctrl_switch = false;
        self.cam_hold.push(true);
        self.last_menu = self.menu;
        self.menu = 5;
        self.stop_rumbler = true;
    }

    /// HudTick while a camera plays (`running`: its anim still on the scheduler): `Some(true)` the anim to be stopped
    /// (the skip), `Some(false)` the camera cleaned up (CleanupCamera run here), `None` nothing.
    pub fn hud_tick(&mut self, running: bool) -> Option<bool> {
        let mut stop = None;
        if self.cross_rising && self.input_enabled {
            stop = Some(true);
            self.skips += 1;
            self.pause_for_frame = 3;
        }
        if self.pause_for_frame > 0 {
            self.pause_for_frame -= 1;
            return stop;
        }
        // (a skip this frame sets three held frames first: the clean-up is not reached the same tick)
        if !running {
            self.cleanup();
            return Some(false);
        }
        stop
    }

    /// CleanupCamera's state.
    fn cleanup(&mut self) {
        self.ai_enabled = true;
        self.ctrl_switch = true;
        self.menu = self.last_menu;
        self.cam_hold.push(false);
        self.pad_flush = true;
        self.cleanups += 1;
    }
}

impl MHost<'_> {
    /// Lane pworld8: CZHudMissionCams::PlayCamera(identifier) with no record (HUD_TRIGGER_MISSION_CAM's Begin): the
    /// camera by its identifier (GetMissionCamByIdentifier: the list's first equal), the game's tests, its anim
    /// refreshed and activated, then [`Film::play`].
    pub(crate) fn film_play(&mut self, z: &mut Zanim, id: Option<Vec<u8>>) -> Result<(), String> {
        let Some(cam) = id.and_then(|id| self.missioncams.iter().find(|c| c.0 == id).cloned()) else {
            self.mcam.2 += 1;
            return Ok(());
        };
        let abort = z.valve_by_name(b"mission_abort").map(|v| z.valves[v].value);
        let film = self.film.as_deref_mut().ok_or("no film state")?;
        if !film.may_play(self.hud_cam.is_some(), abort)? {
            self.mcam.1 += 1;
            return Ok(());
        }
        // a camera with no ON_CALL_ANIMATION: CMissionCam's m_anim null -- PlayCamera returns
        let Some(name) = cam.1 else { return Ok(()) };
        let Some(a) = z.get_anim(&name) else { return Err(format!("PlayCamera: the camera's anim {} not loaded", String::from_utf8_lossy(&name))) };
        z.refresh_anim(self, a);
        if std::env::var_os("PW_FILM_DBG").is_some() {
            for i in 1..6 {
                let n = z.get_node(self, a, i, true);
                let names: Vec<String> = (0..8).filter_map(|k| z.name(a, k).map(|x| String::from_utf8_lossy(x).into_owned())).collect();
                eprintln!("[pw] film {}: node {i} word {:?} -> {:?} {:?}; names {names:?}", String::from_utf8_lossy(&name), z.node_ref_word(a, i), n, n.and_then(|n| self.nodes.places.get(n).cloned()));
            }
        }
        if z.activate(self, a, None).is_none() {
            return Ok(());
        }
        self.hud_cam = Some(name.clone());
        self.mcam.0 += 1;
        self.film.as_deref_mut().unwrap().play(&name);
        // (lane aiframe1) CSealCtrlAi::SetAiEnabled(false, false) where PlayCamera calls it, inside the walk: every AI's
        // suspension pushed and its script's anim paused (CAiSScript::OnSignal(2)'s func_00270BE0) before the anims after
        // the film's run this walk -- cb-shoot-3 frame 1: Path1's aware-0 sequence (started by that frame's PreTick) held
        // its ai::SETANIMSET until the release (frame 34, `aa 1 268 2`); applied after the walk, it ran at frame 1
        if let Some(f) = self.free.as_deref_mut()
            && f.ai_enabled
        {
            let r = &mut self.ps.rand;
            f.set_ai_enabled(false, &mut || r.next());
            f.ai_enabled = false;
            f.apply_seq(z);
        }
        // CameraZoom::HoldLensFx(1) (thezoom.cpp): the hold taken (the caller's camera: `cam_hold`, SeeFarther(false)),
        // the playing lens anim stopped, the first-person lens anim activated when not running, the blindplayer anims
        // paused (lane pworld9: `LensFx::hold_fx`), ResetLensColorsOnly (the lens colours white with no alpha, the light
        // tints white at once) and thePipe's two words (0x6E0: BLUR3D's level; 0x6D0) cleared
        if let Some(f) = self.free.as_deref_mut() {
            let mut lf = std::mem::take(&mut f.lensfx);
            lf.hold_fx(1, z, self);
            self.free.as_deref_mut().unwrap().lensfx = lf;
        }
        if let Some(l) = self.lens.as_deref_mut() {
            l.color = Lens::default().color;
            l.set_light_tints([1.0, 1.0, 1.0, 0.0], 0.0);
        }
        self.effect.color0.m_0 = 0;
        self.effect.out[0] = 0;
        Ok(())
    }
}

/// Lane pworld11: the valves the mission's load leaves before its first walk, which a record-free run never had
/// (each the anims then made at 0 on first use: objectives' `Foreman_dead` sequence, started with the anim, waits
/// only while `Foreman_valve_alive` is 1, so at 0 it failed SOBJ7 -- "OBJECTIVE FAILED: FOREMAN KILLED" -- on the
/// first walk). In the game's order:
/// - CMission::InitalizeTeamValves (fts_player.cpp, OVL1 0x2B2840): `aiteam_00`..`aiteam_31`, then
///   `player_valve_alive`, each CValve::Create(name, 0, 2);
/// - each AI SEAL's CSealCtrlAi::Initalize (seal_ai.cpp, OVL2 0x573D20; ftsCreateSeal's PostCreateSeal calls it,
///   LoadVehicle's InitAiBrain repeats it on the same names): `<node>_error`, `<node>_valve_alive`,
///   `<node>_valve_aware` (get_valve 0, 1, 2), the alive one set to 1 -- every AI SEAL the mission makes, whatever
///   its kit (the Informant's and the Foreman's too);
/// - CMission::RefreshTeamValves (fts_player.cpp, OVL1 0x2B23A0; every creation's last call): offline, the team
///   valves cleared, then each live entity counted on every bit of its team mask, the player's alive valve set from
///   the player's SEAL (made alive); the respawners' waiting list is empty at the start. The SEALs' share is
///   set, but the turrets' and vehicles' is not, so the team valves are marked unknown (a VALVE test refuses).
///
/// Held to rec22v's valve list at the mission's start (`[fe] v`): the SEALs' three valves each, in this order, and
/// the SEALs' share of the team counts (29 of 32 whole; the three the turrets join, not).
pub fn load_valves(z: &mut Zanim, seals: &[FreeSeal]) {
    let teams: Vec<usize> = (0..32).map(|i| z.valve_create(format!("aiteam_{i:02}").as_bytes(), 2)).collect();
    let player = z.valve_create(b"player_valve_alive", 2);
    for s in seals.iter().filter(|s| !s.player) {
        let name = String::from_utf8_lossy(&s.name);
        let _ = z.valve_create(format!("{name}_error").as_bytes(), 2);
        let alive = z.valve_create(format!("{name}_valve_alive").as_bytes(), 2);
        let _ = z.valve_create(format!("{name}_valve_aware").as_bytes(), 2);
        z.set_valve(alive, 1);
    }
    if seals.iter().any(|s| s.player) {
        z.set_valve(player, 1);
    }
    // the SEALs' share only until the turrets and vehicles are given (`refresh_team_valves`): a test of a team valve
    // refuses meanwhile (rec22v: aiteam_26 5, _27 2, _30 34 where the SEALs as made give 2, 0, 32)
    let count = team_counts(seals, &[]);
    for (i, &v) in teams.iter().enumerate() {
        z.set_valve(v, count[i]);
        z.unknown_valves.push((v, format!("aiteam_{i:02}: RefreshTeamValves' count of the world's turrets and vehicles not made here")));
    }
}

/// Lane pworld12: a SEAL's team mask as RefreshTeamValves reads it after the load: an AI SEAL on team 1 (the navy
/// SEALs) joined team 26 by LoadVehicle's InitAiBrain (seal_ai.cpp, OVL2 0x573130: `m_team & 2` -> JoinTeam(26)).
/// (FreeSeal's `team` stays the vehicles.rdr mask the other lanes read.)
pub fn loaded_team(s: &FreeSeal) -> u32 {
    if !s.player && s.team & 2 != 0 { s.team | 1 << 26 } else { s.team }
}

/// Lane pworld12: CMission::RefreshTeamValves' counts (fts_player.cpp, OVL1 0x2B23A0; offline): every live entity on
/// each bit of its mask -- the SEALs (alive: the free loop computes no death) and the turrets and vehicles; the
/// spawners' waiting list (none: M51's vehicles.rdr recycles no entry -- `sim::mstart::Outcome::Spawner`, said by the
/// caller) adds nothing.
pub fn team_counts(seals: &[FreeSeal], hookups: &[Hookup]) -> [i32; 32] {
    let mut count = [0i32; 32];
    let masks = seals.iter().filter(|s| s.alive).map(loaded_team).chain(hookups.iter().filter(|h| h.alive).map(|h| h.team));
    for m in masks {
        for (i, c) in count.iter_mut().enumerate() {
            if m & (1 << i) != 0 {
                *c += 1;
            }
        }
    }
    count
}

/// Lane pworld12: RefreshTeamValves with the turrets and vehicles known: the 32 team valves set to `team_counts` (the
/// valve made by load_valves; SetValue, so the look lists a change) and no longer unknown; `player_valve_alive` from
/// the player's SEAL (alive). The game runs it at the load and on a SEAL's Destroy / ReCreate and the TEAM command,
/// not each frame; the free loop computes no death, so the start's counts hold.
///
/// (lane n29) `extra`: the masks of the live entities past the census (a LAN round's remote SEAL), counted the same.
pub fn refresh_team_valves(z: &mut Zanim, seals: &[FreeSeal], hookups: &[Hookup], extra: &[u32]) {
    let mut count = team_counts(seals, hookups);
    for m in extra {
        for (i, c) in count.iter_mut().enumerate() {
            if m & (1 << i) != 0 {
                *c += 1;
            }
        }
    }
    for (i, c) in count.iter().enumerate() {
        let v = z.valve_create(format!("aiteam_{i:02}").as_bytes(), 2);
        z.set_valve(v, *c);
        z.unknown_valves.retain(|u| u.0 != v);
    }
    if let Some(pl) = seals.iter().find(|s| s.player) {
        let p = z.valve_create(b"player_valve_alive", 2);
        z.set_valve(p, pl.alive as i32);
    }
}

/// Lane combat: a SEAL's death as the world sees it (CZSealBody::SetHealth's OnDeath, seal.cpp): `m_isAlive` cleared;
/// CEntity::OnDeath's controller OnDeath -- an AI's (CSealCtrlAi::OnDeath, seal_ai.cpp OVL2 0x5714B0) shuts its
/// `<node>_valve_alive` first (SetValveValue 0); then CMission::RefreshTeamValves (CZSealBody::OnDeath's, offline:
/// the team valves counted again over the living, `player_valve_alive` from the player's `m_isAlive`). The rest of
/// the AI's OnDeath (its group aborted, the throttles, the cry, the squad told, the dying burst's draw) is the AI
/// lanes': not done here.
///
/// (lane n35) `refresh` false on a LAN round's client: its RefreshTeamValves returns at once.
pub fn kill_seal(z: &mut Zanim, seals: &mut [FreeSeal], hookups: &[Hookup], extra: &[u32], i: usize, refresh: bool) {
    if !seals[i].alive {
        return;
    }
    seals[i].alive = false;
    if !seals[i].player {
        let name = String::from_utf8_lossy(&seals[i].name).into_owned();
        let v = z.valve_create(format!("{name}_valve_alive").as_bytes(), 2);
        z.set_valve(v, 0);
    }
    if refresh {
        refresh_team_valves(z, seals, hookups, extra);
    }
}
