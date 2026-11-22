//! Lane sense4: the target lists LIVE in the free loop -- CEntity::UpdateTargetList (`sim::tlist::Lists::update`,
//! held to the records by `tests/tlist_record.rs`) once a frame at PreTickAll, before any PreTick and so before
//! CollidePlayers, over CEntity::m_list in the game's creation order: the turrets LoadTurrets made (before any SEAL:
//! `sim::hookups::turret_ents`, held to the records' E lines by `tests/turret_ents.rs`), then the walk's census of
//! SEALs (the player among them where the census has it). Entity ids: a turret its place, a SEAL the turrets' count
//! plus its census place.
//!
//! The flags each frame from what writes them: a turret upd/inc/alive (made so, never changed offline); the player
//! upd/inc; an AI SEAL asleep (SetSleeping(true): SetUpdateTargetList(false), SetIncludeInTargetList(false)) out of
//! both, awake in both; a dead SEAL m_isAlive 0 and its upd off (the death's SetUpdateTargetList(false)). The flag
//! changes go in as the calls that made them in m_list order (the record test's rule: a frame with two additions
//! takes them in that order -- the game's is the order of the SetSleeping(false) calls, which the walk makes in its
//! census order too). Seeded at the first frame as every record's first `I` line has it: m_target_inc every entity,
//! in m_list order, every flag on (the changes since creation then applied as calls).
//!
//! Refused (the lists then answer `Err` with the reason, and every consumer refuses rather than guessing): a SEAL's
//! death (the corpse's fade -- seal_ai.cpp's m_6f0 against times[3] while appCamera->m_bc -- takes it out of the
//! lists later: not modelled), a turret whose yaw joint or fire point was not found (its m_posW), and anything
//! `Lists::update` refuses.

use sim::tlist::{Ent, Lists, ENT_TYPE_SEAL};

/// CEntity's constructor's m_max_target_range_sq (ent_main.cpp: 5000 squared) -- every SEAL's.
const SEAL_RANGE_SQ: f32 = 25_000_000.0;
const ENT_TYPE_TURRET: i32 = 3;

#[derive(Default)]
pub(crate) struct Live {
    pub lists: Lists,
    pub turrets: Vec<sim::hookups::TurretEnt>,
    /// the flags (upd, inc) as the last frame left them, by entity id
    prev: Vec<(bool, bool)>,
    pub seeded: bool,
    pub frames: u32,
    /// the first thing refused: the lists stop there
    pub refused: Option<String>,
    /// the branches taken (removals, additions, robins) for the bench's line
    pub branches: [usize; 3],
    /// every list as the LAST frame's update left it (SensorPreTick runs in ai_pre_tick, before PreTickAll)
    last: Option<std::collections::HashMap<u32, Vec<sim::tlist::Tgt>>>,
    /// the player's m_targetSum's refusal once an enemy came within its sight range (sticky: its flags are the ray's)
    pub sum_lost: Option<String>,
    /// lane sense4: by census place, the AIs whose sightings stopped being computable (sticky; see [`Live::ai_sight`])
    pub sight_lost: std::collections::BTreeMap<usize, String>,
    /// lane sense5: the census SEALs as this frame's update read them (the hearing's places)
    pub ins: Vec<SealIn>,
    /// (lane aibody2) the AIs' cone tests made live (an enemy within range) and how many perceived nothing
    pub cone_tests: usize,
}

/// A census SEAL as the lists read it this frame.
#[derive(Clone)]
pub(crate) struct SealIn {
    pub pos: [f32; 3],
    pub team: u32,
    pub alive: bool,
    pub player: bool,
    pub asleep: bool,
}

impl Live {
    pub(crate) fn new(turrets: Vec<sim::hookups::TurretEnt>) -> Live {
        let refused = turrets
            .iter()
            .find(|t| t.pos.is_none())
            .map(|t| format!("the turret {}'s m_posW (its yaw joint or fire point not found)", String::from_utf8_lossy(&t.name)));
        Live { turrets, refused, ..Default::default() }
    }

    /// A census SEAL's entity id.
    pub(crate) fn seal_id(&self, census: usize) -> u32 {
        (self.turrets.len() + census) as u32
    }

    /// The census place of an entity id (None: a turret).
    pub(crate) fn census_of(&self, id: u32) -> Option<usize> {
        (id as usize).checked_sub(self.turrets.len())
    }

    /// UpdateTargetList for this frame (PreTickAll's) over the turrets and the census's SEALs.
    pub(crate) fn tick(&mut self, seals: &[SealIn]) {
        self.ins = seals.to_vec();
        if self.refused.is_some() {
            return;
        }
        self.last = self.seeded.then(|| self.lists.targets.clone());
        let mut ents: Vec<Ent> = self
            .turrets
            .iter()
            .enumerate()
            .map(|(i, t)| Ent {
                id: i as u32,
                ty: ENT_TYPE_TURRET,
                upd: true,
                inc: true,
                alive: true,
                team: t.team,
                pos: t.pos.unwrap_or_default(),
                max_range_sq: t.max_range_sq,
            })
            .collect();
        for (j, s) in seals.iter().enumerate() {
            if !s.alive {
                self.refused = Some(format!(
                    "SEAL {j} died (the corpse's fade out of the target lists -- m_6f0 against times[3] -- not modelled)"
                ));
                return;
            }
            let on = s.player || !s.asleep;
            ents.push(Ent {
                id: self.seal_id(j),
                ty: ENT_TYPE_SEAL,
                upd: on,
                inc: on,
                alive: s.alive,
                team: s.team,
                pos: s.pos,
                max_range_sq: SEAL_RANGE_SQ,
            });
        }
        if !self.seeded {
            // every record's first frame: m_target_inc every entity in m_list order, the lists not yet made
            self.lists.inc = ents.iter().map(|e| e.id).collect();
            self.prev = vec![(true, true); ents.len()];
            self.seeded = true;
            if std::env::var("SN4_TRACE").is_ok() {
                for e in &ents {
                    eprintln!("[sn4] E {} {} {} {} {} {:08x} {:?} {}", e.id, e.ty, e.upd as u8, e.inc as u8, e.alive as u8, e.team, e.pos, e.max_range_sq);
                }
            }
        }
        if self.prev.len() != ents.len() {
            self.refused = Some(format!("the census changed size ({} entities, {} before): a SEAL made mid-run", ents.len(), self.prev.len()));
            return;
        }
        for e in &ents {
            let (upd, inc) = self.prev[e.id as usize];
            self.lists.set_update(e.id, upd, e.upd);
            self.lists.set_include(e.id, inc, e.inc);
            self.prev[e.id as usize] = (e.upd, e.inc);
        }
        match self.lists.update(&ents) {
            Ok((b, _)) => {
                self.branches[match b {
                    sim::tlist::Branch::Removed => 0,
                    sim::tlist::Branch::Added => 1,
                    _ => 2,
                }] += 1;
                self.frames += 1;
                if std::env::var("SN4_TRACE").is_ok() && self.frames <= 40 {
                    eprintln!("[sn4] frame {}: {b:?} rr {} {} inc {}", self.frames, self.lists.rr_first, self.lists.rr_count, self.lists.inc.len());
                }
            }
            Err(e) => self.refused = Some(format!("UpdateTargetList: {e}")),
        }
    }

    /// The census SEAL's target list (its m_targets in order: entity ids and m_distSq), as the last update left it.
    pub(crate) fn list_of(&self, census: usize) -> Result<Vec<(u32, f32)>, String> {
        if let Some(r) = &self.refused {
            return Err(r.clone());
        }
        if !self.seeded {
            return Err("the target lists not yet made".into());
        }
        Ok(self.lists.list(self.seal_id(census)).iter().map(|t| (t.id, t.dist_sq)).collect())
    }

    /// The census SEALs in `census`'s list, in its order (turrets left out).
    pub(crate) fn seal_order(&self, census: usize) -> Result<Vec<usize>, String> {
        Ok(self.list_of(census)?.into_iter().filter_map(|(id, _)| self.census_of(id)).collect())
    }
}

impl Live {
    /// The census SEAL's list as the LAST frame's UpdateTargetList left it (SensorPreTick's): census places of the
    /// SEALs in it and their m_distSq (turrets left out). Err: refused, or no list made before this frame.
    pub(crate) fn last_seals(&self, census: usize) -> Result<Vec<(usize, f32)>, String> {
        if let Some(r) = &self.refused {
            return Err(r.clone());
        }
        let last = self.last.as_ref().ok_or("no target list before this frame")?;
        Ok(last
            .get(&self.seal_id(census))
            .map(|v| v.iter().filter_map(|t| Some((self.census_of(t.id)?, t.dist_sq))).collect())
            .unwrap_or_default())
    }
}

impl crate::Scene {
    /// Lane sense4: the player's m_targetSum this frame ([`Live::player_sum`]): its view range CSealCtrl's
    /// constructor's SetViewRange(1000) under the world camera's reach, the camera's m_mid_plane now the world's plus
    /// SeeFarther's (the scope's) factor.
    pub(crate) fn player_target_sum(&mut self, p: &crate::play::Play) -> Result<u32, String> {
        let f = self.mz.as_ref().and_then(|m| m.free.as_ref()).ok_or("no free walk")?;
        let me = f.seals.iter().position(|s| s.player).ok_or("no player in the census")?;
        let team = client::mzfree::loaded_team(&f.seals[me]);
        let seals: Vec<(u32, bool)> = f.seals.iter().map(|s| (client::mzfree::loaded_team(s), s.alive)).collect();
        let w = self.world.as_ref().ok_or("no world")?;
        let wmid = sim::play::world_mid_plane(w).ok_or("the world's camera key shorter than its read")?;
        let vc = sim::sense::ViewConsts::new(&self.ovl.zsealetc).ok_or("the view constants")?;
        let visrange = sim::sense::set_view_range(&vc, 1000.0, sim::sense::view_far(Some(wmid)));
        let see = p.cam.as_ref().and_then(|c| c.0.see_farther).ok_or("SeeFarther's factor for this zoom state not known")?;
        let live = self.tlive.as_mut().ok_or("the target lists not set up")?;
        live.player_sum(me, team, visrange, see + wmid, &seals)
    }

    /// Lane sense4: the census SEAL's live target list as `collide::collide_one`'s order (its Seen ids: census + 1).
    pub(crate) fn live_order(&self, census: usize) -> Result<Vec<u32>, String> {
        let l = self.tlive.as_ref().ok_or("the target lists not set up")?;
        Ok(l.seal_order(census)?.into_iter().map(|j| j as u32 + 1).collect())
    }
}

impl Live {
    /// Lane sense4: the player's m_targetSum (CSealCtrl::SensorTick's count of its list's targets flagged seen,
    /// `sim::tlist::target_sum_t`) while it is computable: a target's 0x200 is written only by the player's own
    /// SensorTick from a ray's answer, and _GetTargetPerception asks a ray only for a target within
    /// min(m_visrange², the camera's m_mid_plane²) by the list's m_distSq (the LAST frame's: SensorPreTick runs in
    /// ai_pre_tick). So while no perceivable enemy (a living SEAL sharing no team, awake -- an asleep one is in no
    /// list; a turret by TurretSensed) has come that near, no enemy's flag was ever set and the count is the
    /// computed 0. From the first that has, refused for good (the ray's answer and the flags after it are not live).
    /// `visrange` the player's (CSealCtrl's constructor: SetViewRange(1000)); `far` the camera's m_mid_plane now.
    pub(crate) fn player_sum(&mut self, census: usize, team: u32, visrange: f32, far: f32, seals: &[(u32, bool)]) -> Result<u32, String> {
        if let Some(r) = &self.sum_lost {
            return Err(r.clone());
        }
        let last = self.last_seals(census).or_else(|e| if self.seeded && self.last.is_none() { Ok(vec![]) } else { Err(e) })?;
        let mut range = visrange * visrange;
        let f = far * far;
        if f < range {
            range = f;
        }
        for (j, d) in last {
            let Some(&(t, alive)) = seals.get(j) else { continue };
            if alive && t & team == 0 && d <= range {
                let r = format!("an enemy (census {j}) within the player's sight range: its ray's answer (the flags) not computed live");
                self.sum_lost = Some(r.clone());
                return Err(r);
            }
        }
        // the turrets: perceivable only if TurretSensed (none on m51); a sensed one in range refuses likewise
        if let Some(l) = self.last.as_ref().and_then(|m| m.get(&self.seal_id(census))) {
            for tg in l {
                if let Some(tu) = self.turrets.get(tg.id as usize)
                    && tu.sensed
                    && tu.team & team == 0
                    && tg.dist_sq <= range
                {
                    let r = format!("a sensed turret ({}) within the player's sight range", String::from_utf8_lossy(&tu.name));
                    self.sum_lost = Some(r.clone());
                    return Err(r);
                }
            }
        }
        // no enemy's 0x200 ever set: the count (sim::tlist::target_sum_t) over the current list is 0
        sim::tlist::target_sum_t(self.lists.list(self.seal_id(census)), team, false, |id| {
            match self.census_of(id) {
                Some(j) => seals.get(j).map(|&(t, a)| (sim::tlist::ENT_TYPE_SEAL, a, t, None)),
                None => self.turrets.get(id as usize).map(|t| (3, true, t.team, Some(t.sensed))),
            }
        })
        .map_err(|e| e.to_string())
    }
}

impl Live {
    /// Lane sense4: the AI at `census`'s sightings this frame while computable. CSealCtrlAi::SensorPreTick asks a ray
    /// only for a target _GetTargetPerception passes, and that needs the target within min(m_visrange², the camera's
    /// m_mid_plane²) by the list's m_distSq (the LAST frame's) -- an enemy (no team shared), alive, perceivable (a
    /// SEAL; a turret by TurretSensed), not dozing (an asleep SEAL is in no list). While none has been, no ray was
    /// asked, no target ever visible: OnSetTargetVisible made no sighting, no lost event, no SetAiAware -- the AI's
    /// sightings are computed: none (Ok). From the first such target, refused for good (the ray's answer, the cone
    /// test and the reactions after it are not live). `view` the AI's (InitAiBrain's: `Ctl::view`; m_visrange's value
    /// as set -- the reactions that scale it are not run here, and an AI whose controller refused is not asked).
    ///
    /// (lane aibody2) An enemy within range is asked of `perceive` (target census, its m_distSq): _GetTargetPerception's
    /// cone test on the AI's posed head and look and the target's neck and m_velW (the frame's start). One not
    /// perceived asks no ray and stays unseen (its visibility 0 decays to 0, OnSetTargetVisible(false) changes
    /// nothing): still computed. A perceived one refuses for good (its ray: the DI pool, line_left, answer, blend,
    /// on_visible -- not live).
    pub(crate) fn ai_sight(
        &mut self,
        census: usize,
        view: Option<&sim::sense::View>,
        team: u32,
        far: f32,
        seals: &[(u32, bool)],
        perceive: &mut dyn FnMut(usize, f32) -> Result<bool, String>,
    ) -> Result<(), String> {
        if let Some(r) = self.sight_lost.get(&census) {
            return Err(r.clone());
        }
        let r: Result<(), String> = (|| {
            let v = view.ok_or("its view (InitAiBrain's SetViewRange) not set up")?;
            let last = match self.last_seals(census) {
                Ok(l) => l,
                Err(_) if self.seeded && self.last.is_none() => vec![],
                Err(e) => return Err(e),
            };
            let mut range = v.visrange * v.visrange;
            let f = far * far;
            if f < range {
                range = f;
            }
            for (j, d) in last {
                let Some(&(t, alive)) = seals.get(j) else { continue };
                if alive && t & team == 0 && d <= range {
                    self.cone_tests += 1;
                    match perceive(j, d) {
                        Ok(false) => {}
                        Ok(true) => return Err(format!("an enemy (census {j}) perceived (in its view cone): the ray's answer not computed live")),
                        Err(e) => return Err(format!("an enemy (census {j}) within its sight range, the cone test refused: {e}")),
                    }
                }
            }
            if let Some(l) = self.last.as_ref().and_then(|m| m.get(&self.seal_id(census))) {
                for tg in l {
                    if let Some(tu) = self.turrets.get(tg.id as usize)
                        && tu.sensed
                        && tu.team & team == 0
                        && tg.dist_sq <= range
                    {
                        return Err("a sensed turret within its sight range".into());
                    }
                }
            }
            Ok(())
        })();
        if let Err(e) = &r {
            self.sight_lost.insert(census, e.clone());
        }
        r
    }
}
