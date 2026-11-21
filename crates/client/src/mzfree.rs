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
        let name = ai_cmd(ty).map(|n| format!("ai::{n}")).or_else(|| ui::zanim::cmd_name(ty).map(str::to_string)).unwrap_or(format!("{ty:#x}"));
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
