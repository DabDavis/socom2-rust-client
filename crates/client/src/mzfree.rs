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

/// A SEAL as the walk's census sees it (it stands where the mission's start put it: nothing moves it yet).
#[derive(Clone, Debug, Default)]
pub struct FreeSeal {
    pub name: Vec<u8>,
    pub team: u32,
    pub player: bool,
    pub pos: [f32; 3],
    /// its world child, when made
    pub child: Option<usize>,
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

/// The walk's state with no record.
#[derive(Clone, Debug, Default)]
pub struct Free {
    pub seals: Vec<FreeSeal>,
    /// refusals by kind (the anim holds there)
    pub refused: BTreeMap<String, usize>,
    /// the game's activations queued for the next walk: the anim and its arguments
    pub pending: Vec<(String, Option<Vec<Arg>>)>,
    /// the walks run, and the anims that started running at each (the mission's events)
    pub walks: u32,
    pub events: Vec<(u32, String)>,
    /// Lane pworld5: the player body's `m_inside` as its tick left it (PLAYER_INDOORS' answer), the caller's each frame
    /// (`None`: the player not ticked -- the command refused).
    pub player_inside: Option<bool>,
}

impl MHost<'_> {
    /// A command's begin with no record: an AI command's refused (its Begin is `sim::ai`'s), any other taken.
    pub(crate) fn free_begin(&mut self, z: &mut Zanim, ty: u16, _pc: usize) -> bool {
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
    pub(crate) fn free_cmd(&mut self, z: &mut Zanim, ty: u16, _pc: Option<usize>, _dt: Option<&mut f32>) -> bool {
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

impl crate::mzanim::Mission {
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
        self.free = Some(Free { seals, pending, ..Default::default() });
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
    pub(crate) fn particle_free(&mut self, tree: &mut gamez::node::Node, rec: &crate::mzanim::RecFrame) -> Result<(), String> {
        let Some(cam) = rec.cam.or(self.last_cam) else { return Ok(()) };
        self.nodes.named.insert(b"camera".to_vec(), cam);
        let campos = [cam[12], cam[13], cam[14]];
        if self.ps.wind_known {
            let mut r = self.ps.rand;
            if self.ps.wind.tick(rec.dt, &mut r).is_err() {
                self.ps.wind_known = false;
            }
            self.ps.rand = r;
        }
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
        let lod = self.z.valve_by_name(b"lodLevel").map(|v| self.z.valves[v].value as i32);
        if let (Some(t), Some(v)) = (self.age_rates, lod)
            && let Some(&(_, k)) = t.iter().find(|x| x.0 == v)
        {
            self.ps.age_factor = k;
        }
        if let Err(e) = self.ps.instances_tick(rec.dt) {
            *f.refused.entry(format!("the instances' tick: {e}")).or_default() += 1;
            return Ok(());
        }
        for s in 0..self.ps.sources.len() {
            if self.ps.sources[s].deleted {
                continue;
            }
            let mtw = self.ps.sources[s].node.and_then(|n| crate::mzanim::node_world_matrix(tree, &self.nodes, n));
            if let Err(e) = self.ps.source_tick(s, rec.dt, mtw) {
                *f.refused.entry(format!("a source's tick: {e}")).or_default() += 1;
            }
        }
        Ok(())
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
}

impl Default for Lens {
    fn default() -> Self {
        Lens { color: [[1.0, 1.0, 1.0, 0.0]; 4], messages: vec![], ticks: 0 }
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
