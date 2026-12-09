//! Lane sense5: hearing live -- the AI event pool (`sim::aievent`) fed from the frame's `combat::Noise` and each
//! census SEAL's own event, and each AI controller's EventTick walks over it.
//!
//! Lane aibody5: the walks JUDGE what they meet -- `sim::handle::handle_event` (HandleEvent, held to the sense5
//! records' answers by `sim/tests/handle_record.rs`) -- and its effects are APPLIED: the seen bits (MarkEvent), SetAiAware
//! (through `sim::aware::Aware::set_band`, the -1 delay the difficulty's; an asleep deep sleeper -- PARAM_DEEPSLEEPER,
//! bit 15 -- ignores it), the AI's own event (SetOwnEvent: kind, place, RandBetween's duration, aged at each EventTick),
//! the shooter's CTarget 0x400. Each EventTick: the own event's Tick, the alternate-frame return (`(zVid.frameNumber ^
//! id) & 1` clear: no walk; the frame number is the seed record's at its start frame plus the frames since -- a run
//! parameter as the seed's rand is), the in-use walk, then -- awake, none taken -- the persistent walk. m_eventMask is
//! UpdateEventMask's at SetSleeping (the asleep bit as the controller holds it). An answer whose effect is not written
//! here (`Out::unwritten`: a state pushed, the corpse's state, a comrade's target) refuses that AI for good
//! ([`Hearing::lost`], read by the world tick's `sense(i)`), as does an input not computed (an AI's held target, the
//! voice's sound).
//!
//! The frame's order against the game's scheduler: the viewer's AI pass stands after the frame's combat, so it is
//! the NEXT game frame's ai_pre_tick -- before it, that frame's weapon_pre_tick impacts (kind 6), the "CAiEventTick"
//! task (4.5: every running event aged by dT), then entity_tick's fire events (kind 7); the SEALs' own events as
//! PrePostTick (4.7) left them, at the target lists' places. **The pass-by** (CSealCtrlAi::OnWeaponEvent, seal_ai.cpp
//! 0x5729F0: an awake AI not of the shooter's team that a round passes within 70 has the PLAYER make an AIE_HELPME at
//! the player's place, 1500, 0.5 s; within its thip_range an alert, func_00572240): each round's whole line (the fire
//! position out to 1.1 of the weapon's range) bounds every frame segment the projectile hands OnWeaponEvent, so an AI
//! farther than 70 and its thip_range (plus 10 for the carrier's drift) from the line is passed by nothing -- computed;
//! a nearer one is refused (the frame segments not modelled), and so is every comrade of the player within the call's
//! 1500 (an enemy answers a player's call false: nothing done). Not modelled: m_audiofactor's changes (OnStunDamage).
//! The draws: HandleEvent's draws are taken from the game's stream in the census order, after the frame's sensing
//! (lane aibody4's react draws) -- the game runs each AI's sensing and events in its own PreTick: a frame where both
//! draw has its order not measured, and is refused ([`Hearing::drew`]).

use sim::aievent::{self, Event, Pool, Range};
use sim::handle::{self, Fx};

#[derive(Default)]
pub(crate) struct Hearing {
    pub pool: Pool,
    /// (lane pplayer15) the last heard frame's dT: its CAiEventTick's (`Pool::frame_start`)
    pub prev_dt: Option<f32>,
    pub k: Option<aievent::Consts>,
    /// by census place: the AIs whose hearing stopped being computable (sticky), why
    pub lost: std::collections::BTreeMap<usize, String>,
    /// the walks run and the frames heard (the bench's line)
    pub walks: u64,
    /// (lane aibody8) the callouts' voice events put in the pool
    pub voices: u64,
    pub frames: u32,
    /// (lane aibody5) zVid.frameNumber at the seed's start frame (Play::frame0); theMission's ambient_noise
    pub frame0: Option<u32>,
    pub ambient: Option<f32>,
    /// (lane aibody14) theMission's ai_params.stealth_noise (func_00550A80's factor)
    pub stealth_noise: Option<f32>,
    /// (lane aibody14) the player's func_00550A80 reading the frame's EventTicks read (the tick before this frame's
    /// one: `Play::foot`); None where this frame did not run exactly one player tick after it -- the bound then
    pub player_foot: Option<([f32; 2], [f32; 3], Option<f32>)>,
    /// (lane aibody15) each driven AI body's (census place) footstep reading, as the player's
    pub ai_foot: std::collections::HashMap<usize, ([f32; 2], [f32; 3], Option<f32>)>,
    /// (lane aibody14) frames whose player footstep was exact / only bounded
    pub foot_exact: u64,
    pub foot_bound: u64,
    /// (lane n50) each SEAL's m_isAlive as the last frame's hearing saw it (census place): what its PrePostTick
    /// (func_00550A80) read when it last set the SEAL's own event -- see `hear_pool`
    pub pp_alive: std::collections::HashMap<usize, bool>,
    /// (lane aibody5) each AI's own event (SEAL_AI_PARAMS' CAiEvent at 0x628): kind, duration, place
    pub own: std::collections::BTreeMap<usize, (u8, f32, [f32; 3])>,
    /// (lane aibody5) the seen bits: (running event id, census place)
    pub seen: std::collections::HashSet<(u32, usize)>,
    /// (lane aibody23) the seen bits of the persistent events (a corpse's: its SEAL's own CAiEvent, kept across
    /// frames): (owner's entity id, census place)
    pub seen_persist: std::collections::HashSet<(u32, usize)>,
    /// (lane aibody5) the bench's counts: HandleEvent calls, taken, by kind; SetAiAware calls; own events set
    pub calls: u64,
    pub taken: std::collections::BTreeMap<u8, u64>,
    pub awares: u64,
    pub owns: u64,
    /// (lane aibody18) EventTick's SetLookPosW(5) on a carried look
    pub event_looks: u64,
    /// (lane aibody5) HandleEvent's draws this frame
    pub drew: u32,
    /// (lane aibody14) this frame's walks' inputs as the pool's part left them: zVid.frameNumber, dT, func_005750D0(6)
    pub cur: Option<(u32, f32, f32)>,
    /// (lane aibody5) the AIs heard to react (frame, census, kind) for the bench
    pub reacted: Vec<(u32, usize, u8)>,
    /// (lane aibody10) the player's m_event_time[AIE_HELPME] (CreateAiEvent's rate), the HELPMEs made, the
    /// OnWeaponEvent segments met inside an AI's DistToVector
    pub helpme_time: Option<f32>,
    pub helpmes: u64,
    pub passes: u64,
    /// (lane aibody11) func_00572240's takes from OnWeaponEvent: (census, the shooter's id, the round's distance)
    pub alerts: Vec<(usize, u32, f32)>,
}

/// CPnt3D::DistToVector(a, b, &dist): beyond either end the distance to it (0), else to the line (1) -- the old bound's
/// form, kept for its unit test (OnWeaponEvent takes `sim::ai::dist_to_vector`, the VU0 form).
#[cfg(test)]
fn dist_to_vector(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> (bool, f32) {
    let sub = |x: [f32; 3], y: [f32; 3]| [x[0] - y[0], x[1] - y[1], x[2] - y[2]];
    let dot = |x: [f32; 3], y: [f32; 3]| x[0] * y[0] + x[1] * y[1] + x[2] * y[2];
    let (ab, ap) = (sub(b, a), sub(p, a));
    if dot(ab, ap) <= 0.0 {
        return (false, dot(ap, ap).sqrt());
    }
    let (ba, bp) = (sub(a, b), sub(p, b));
    if dot(ba, bp) <= 0.0 {
        return (false, dot(bp, bp).sqrt());
    }
    let c = [bp[1] * ba[2] - bp[2] * ba[1], bp[2] * ba[0] - bp[0] * ba[2], bp[0] * ba[1] - bp[1] * ba[0]];
    (true, (dot(c, c) / dot(ba, ba)).sqrt())
}

struct Wld<'a> {
    maps: &'a sim::aimap::AiMaps,
    pos: [f32; 3],
    ambient: f32,
    /// (lane aibody6) the own target (CAiTarget at 0x67C) as TargetGone reads it: `None` none valid (func_0060A850),
    /// else whether held (its flags' 0x200, m_6a8) and GetTimeSinceLastSighting (theMission.m_time less m_time_lost_sight)
    gone: Option<(bool, f32)>,
    rand: &'a mut client::particles::Rand,
    draws: u32,
    /// (lane aibody15) each census SEAL's answer to HandleEvent's comrade's shot, by its entity id
    comrades: std::collections::HashMap<u32, Result<handle::Comrade, String>>,
    /// (lane aibody23) the AI's view cone as this frame's UpdateViewCone left it (PreTick's, before SensorPreTick's
    /// EventTick: an awake AI's), m_mapLocValid (its cell now: the last valid one not carried), data_00650BF8
    cone: Result<sim::sense::Cone, String>,
    loc: Option<sim::aimap::Loc>,
    vis_factor: Option<f32>,
    /// (lane aibody23) func_00558AE0's inputs: by entity id each SEAL's team; the AI's own docorpse, current state,
    /// sniper rifle, region of kind 6
    teams: std::collections::HashMap<u32, u32>,
    corpse_self: handle::Corpse,
}

impl handle::World for Wld<'_> {
    fn known(&self, pos: [f32; 3]) -> bool {
        self.maps.location(pos).is_some()
    }
    /// (lane aibody23) CSensorCone::Contains on this frame's cone (EventInCone, seal_aievent.cpp)
    fn in_cone(&self, pos: [f32; 3]) -> Result<bool, String> {
        Ok(self.cone.as_ref().map_err(|e| e.clone())?.contains(pos).0)
    }
    /// (lane aibody23) ComputeLineVisibility(myLoc, pos, 0, 15) x data_00650BF8: `_VisSeeLineCallback` from the cell's
    /// centre 15 up; the doors' state the file's, as CanSeePoint's here (`sight::can_see_point`)
    fn line_chance(&self, pos: [f32; 3]) -> Result<f32, String> {
        let loc = self.loc.ok_or("ComputeLineVisibility: the AI's m_mapLocValid off the maps (its last not carried)")?;
        let k = self.vis_factor.ok_or("data_00650BF8 not read")?;
        Ok(sim::sight::line_visibility_from_cell(self.maps, loc, pos, 0, 15.0) * k)
    }
    fn corpse(&mut self, owner: u32) -> Result<handle::Corpse, String> {
        let team = *self.teams.get(&owner).ok_or("func_00558AE0: the corpse not in the census")?;
        Ok(handle::Corpse { team, ..self.corpse_self })
    }
    fn see_point(&self, pos: [f32; 3], range_sq: f32) -> Result<sim::sight::SeePoint, String> {
        Ok(sim::sight::can_see_point(self.maps, self.pos, pos, range_sq * self.ambient))
    }
    /// (lane aibody6) TargetGone(limit) (seal_aievent.cpp's inline): no valid target, or not held and its last sighting
    /// more than `limit` s ago (`t > limit`)
    fn target_gone(&self, limit: f32) -> Result<bool, String> {
        Ok(match self.gone {
            None => true,
            Some((held, since)) => !held && since > limit,
        })
    }
    fn rand(&mut self) -> i32 {
        self.draws += 1;
        self.rand.next()
    }
    fn comrade(&self, owner: u32) -> Result<handle::Comrade, String> {
        self.comrades.get(&owner).cloned().unwrap_or(Ok(handle::Comrade::NotSeal))
    }
}

impl crate::Scene {
    /// The frame's hearing (before the world tick's AI pass): the noises drained into the pool, the SEALs' own events,
    /// each controller's EventTick. `dt` the frame's.
    pub(crate) fn hear_pool(&mut self, dt: f32) {
        let mut h = std::mem::take(&mut self.hear);
        if h.k.is_none() {
            h.k = aievent::Consts::new(&self.ovl.zsealetc);
        }
        h.drew = 0;
        h.cur = None;
        let noises = self.combat.as_mut().map(|c| std::mem::take(&mut c.noises)).unwrap_or_default();
        let passes = self.combat.as_mut().map(|c| std::mem::take(&mut c.passes)).unwrap_or_default();
        let r: Result<(), String> = (|| {
            let k = h.k.ok_or("the footstep's constants (OVL2 0x64FCA0/0x64FCA8) not read")?;
            let frame0 = h.frame0.ok_or("zVid.frameNumber's parity (no seed record's start frame)")?;
            h.ambient.ok_or("theMission's ambient_noise (mission.rdr) not read")?;
            let m = self.mz.as_mut().ok_or("no mission")?;
            let f = m.free.as_mut().ok_or("no free walk")?;
            let live = self.tlive.as_mut().ok_or("the target lists not set up")?;
            let clock = f.follow.clock;
            if live.ins.len() != f.seals.len() {
                return Err("the target lists' places not taken this frame".into());
            }
            h.frames += 1;
            let fnum = frame0.wrapping_add(h.frames);
            let ev = |n: &crate::combat::Noise, dur: f32| Event {
                id: 0,
                ty: n.kind,
                duration: dur,
                pos: n.pos,
                range_sq: Range::Exact(n.range_sq),
                owner: n.owner,
                visible: false,
                userdata: Some(0),
            };
            // (lane pplayer15) every noise here the LAST frame made (this runs at its frame's start, the EventTicks'
            // place): its CAiEventTick (4.5, its dT) ran first -- `Pool::frame_start` --, then entity_tick's fires and
            // voices (4.6) and weapon_post_tick's impacts and OnWeaponEvent calls (8.0), all met at full duration
            // (tests/hear_age_record.rs on sense's Q lists)
            h.pool.frame_start(h.prev_dt);
            for n in noises.iter().filter(|n| n.kind == aievent::AIE_WEPFIRE) {
                h.pool.create(ev(n, 0.1));
            }
            // (lane pplayer16) the voices after the fires and before the impacts (`aievent::creation_rank`: the ids sense's
            // and ab8's Q lists give each frame's events -- sn5-meet6A 4623 a voice 151 then an impact 152, ab8-pv 4326 a
            // fire 88 then a voice 89; tests/hear_age_record.rs)
            let voices = std::mem::take(&mut live.voices);
            let voice_dur = if voices.is_empty() { 0.0 } else { k.voice_dur.ok_or("the voice event's duration (data_00650380) not read")? };
            let voice_evs: Vec<Event> = voices
                .iter()
                .map(|&(c, pos, kind)| Event { id: 0, ty: aievent::AIE_VOICE, duration: voice_dur, pos, range_sq: Range::Exact(200.0 * 200.0), owner: live.seal_id(c), visible: false, userdata: Some(kind as u32) })
                .collect();
            for e in voice_evs {
                h.pool.create(e);
                h.voices += 1;
            }
            // (lane aibody10) each round's HandleIntersections: its impacts' noises, then MakeWeaponEventCallbacks(1) --
            // every SEAL's OnWeaponEvent in entity order (CSealCtrlAi's; the player's CSealCtrl does nothing)
            let teams: Vec<u32> = live.ins.iter().map(|s| s.team).collect();
            // (lane aibody11) a shooter's GetTargetPosW: its spinehi through its node, the body as last posed
            let mut spot_vu0 = sim::body::Vu0::new(&self.ovl.ftscore);
            let bodies = &self.collide.bodies;
            let mut spot = |c: usize| -> Result<[f32; 3], String> {
                let vu0 = spot_vu0.as_mut().ok_or("the VU0 microcode")?;
                let b = bodies.iter().find(|b| b.id == c as u32 + 1).and_then(|b| b.src.as_ref()).ok_or("GetTargetPosW: the shooter's body not posed")?;
                Ok(b.part_w(vu0, "spinehi")?.0)
            };
            let player = live.ins.iter().position(|s| s.player);
            let mut pi = 0;
            for (ni, n) in noises.iter().enumerate() {
                if n.kind == aievent::AIE_WEPFIRE {
                    continue;
                }
                while pi < passes.len() && passes.get(pi + 1).is_some_and(|q| q.3 <= ni) {
                    on_weapon_event(&mut h, f, live, &mut spot, &teams, player, clock, passes[pi])?;
                    pi += 1;
                }
                h.pool.create(ev(n, 0.1));
            }
            while pi < passes.len() {
                on_weapon_event(&mut h, f, live, &mut spot, &teams, player, clock, passes[pi])?;
                pi += 1;
            }
            for (c, ty, dur, pos) in std::mem::take(&mut live.ai_events) {
                h.own.insert(c, (ty, dur, pos));
            }
            let live_ids: std::collections::HashSet<u32> = h.pool.inuse.iter().map(|e| e.id).collect();
            h.seen.retain(|(id, _)| live_ids.contains(id));
            let consts = f.ai_consts.ok_or("the AI's constants not read")?;
            let row6 = consts.difficulty_table.map(|t| t[consts.difficulty as usize][6]).ok_or("func_005750D0(6): the difficulty table not read")?;
            // each SEAL's own event (func_00550A80), the corpse's kind kept (a corpse's event is judged unwritten)
            h.pool.persist.clear();
            // (lane n50) A SEAL's own event is set by its PrePostTick (func_00550A80, the body tick), before the frame's
            // rounds land (weapon_post_tick 8.0): a SEAL killed in frame N is still its ENTITY event at N + 1's
            // EventTicks and its corpse's (kind 5) from N + 2 -- the m_isAlive this hearing saw the frame before.
            // corpseC 1561: SEAL 6 (killed 1560) heard as kind 3 (`[sn] H 7 4 3 6`); cb-shoot-3 1563: its corpse.
            let pp_alive: std::collections::HashMap<usize, bool> = live.ins.iter().enumerate().map(|(j, s)| (j, s.alive)).collect();
            for (j, s) in live.ins.iter().enumerate() {
                let alive = if std::env::var_os("N62_NOW_ALIVE").is_some() { s.alive } else { h.pp_alive.get(&j).copied().unwrap_or(s.alive) };
                let ai_asleep = f.ctls.get(j).and_then(|c| c.as_ref()).is_some_and(|c| c.asleep || c.snoozing);
                // (lane aibody14) the player's footstep exact (`aievent::foot_range`, held by tests/foot_record.rs: the
                // tick before's PrePostTick reading; m_invisible the player's false -- m_vehicleFilter's 0x2000, none
                // in the records); an AI's still the bound (its body's reading not carried here)
                if let Some(mut e) = aievent::own_event(&k, live.seal_id(j), s.pos, alive, ai_asleep, true) {
                    // (lane aibody15) an awake AI's from its own body's reading (m_invisible: the mission's filter's
                    // 0x2000 / InitAiBrain's theMission+0x140, 0 offline)
                    let reading = if s.player { h.player_foot } else { h.ai_foot.get(&j).copied() };
                    if alive && matches!(e.range_sq, Range::AtMost(_)) {
                        match (reading, h.stealth_noise) {
                            (Some((thr, vel, soil)), Some(sn)) => {
                                let r = aievent::foot_range(&k, thr, vel, soil, false, sn)?;
                                e.range_sq = Range::Exact(r * r);
                                h.foot_exact += 1;
                            }
                            _ => h.foot_bound += 1,
                        }
                    }
                    h.pool.persist.push(e);
                }
            }
            h.pp_alive = pp_alive;
            h.cur = Some((fnum, dt, row6));
            h.prev_dt = Some(dt);
            Ok(())
        })();
        if let Err(e) = r
            && !h.lost.contains_key(&usize::MAX)
        {
            h.lost.insert(usize::MAX, e.clone());
            eprintln!("[ab5] hearing not computed: {e}");
        }
        self.hear = h;
    }
}

/// (lane aibody14) CSealCtrlAi::EventTick for the AI at census `j`, where the decomp runs it: inside SensorPreTick
/// (seal_sensors.cpp 1722: AttackTick, the callout's SensorChance, **EventTick**, then the sightings), per AI in entity
/// order (a dozing or sleeping AI's in PreTick's own branch, seal_ai.cpp 7444) -- the sensing pass calls it with the
/// pass's rand (`rand`) and its controller (`c`: a copy, the alertness the pass's own, written back after the pass).
/// The pool as `Scene::hear_pool` left it this frame. A refusal is kept in `h.lost`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn hear_ai(
    h: &mut Hearing,
    j: usize,
    c: &mut sim::aitask::Ctl,
    f: &client::mzfree::Free,
    live: &mut crate::tlist::Live,
    maps: &sim::aimap::AiMaps,
    rand: &mut client::particles::Rand,
    spot: &mut dyn FnMut(usize) -> Result<[f32; 3], String>,
    aim: &dyn Fn(usize) -> Option<[f32; 3]>,
    cone: &mut dyn FnMut(usize, &sim::sense::View) -> Result<sim::sense::Cone, String>,
    sniper: &dyn Fn(usize) -> Option<bool>,
) {
    let Some((fnum, dt, row6)) = h.cur else { return };
    let (Some(ambient), Some(consts)) = (h.ambient, f.ai_consts) else { return };
    if h.lost.contains_key(&usize::MAX) {
        return;
    }
    let teams: Vec<u32> = live.ins.iter().map(|s| s.team).collect();
    let clock = f.follow.clock;
    let delay = consts.aware_delay();
    if c.refused.is_some() || h.lost.contains_key(&j) || !live.ins.get(j).is_some_and(|s| s.alive) {
        return;
    }
        if c.refused.is_some() || h.lost.contains_key(&j) || !live.ins[j].alive {
            return;
        }
        let id = live.seal_id(j);
        let team = teams[j];
        let awake = !(c.asleep || c.snoozing);
        let own = h.own.entry(j).or_insert((0, 0.0, [0.0; 3]));
        aievent::own_tick(&mut own.1, dt);
        let own_now = *own;
        let n61 = std::env::var("N61H").is_ok();
        if n61 {
            eprintln!("[n61h] hf {} id {} awake {} par {} own {:?}", h.frames, id, awake, (fnum ^ id) & 1, own_now);
        }
        if (fnum ^ id) & 1 == 0 {
            return;
        }
        let top = match c.stack.as_ref() {
            Some(s) => s.kinds.first().copied(),
            None => {
                h.lost.insert(j, "hearing: the AI's state stack not computed (HandleEvent's Virtual34)".into());
                return;
            }
        };
        let navy = team & 2 != 0;
        let ai = handle::Ai {
            id,
            index: j as u32,
            team,
            mode4: false,
            navy,
            pos: live.ins[j].pos,
            own: (own_now.0, own_now.1),
            top,
            band: c.aware.band(),
            bit16: false,
            bit17: false,
        };
        let tent = live.own.get(&j).map_or(0, |o| o.t.ent);
        // (lane aibody6) the own target the sightings keep (`tlist::Own`: SetTarget's copy, OnSetVisible's flags and
        // m_time_lost_sight), on the clock the sightings read (theMission's m_time: `Follow::clock`)
        let gone = live.valid(tent).then(|| {
            let t = live.own_tg(j);
            (t.held(), sim::target::time_since_last_sighting(clock, t.time_lost_sight))
        });
        // (lane aibody15) HandleEvent's comrade's shot reads the shooter: an AI's own target valid (func_0060A850(m_67c)) --
        // the target's m_posW (its census place, the pass's); else the SEAL's m_1458 (its body's aim point)
        let comrades = (0..live.ins.len())
            .map(|o| {
                let id = live.seal_id(o);
                let r = (|| {
                    if !live.ins[o].player {
                        let ent = live.own.get(&o).map_or(0, |x| x.t.ent);
                        if live.valid(ent) {
                            let t = live.census_of(ent).filter(|&t| t < live.ins.len()).ok_or("HandleEvent's comrade's shot: the comrade's target not in the census")?;
                            return Ok(handle::Comrade::Target(live.ins[t].pos));
                        }
                    }
                    aim(o).map(handle::Comrade::Aim).ok_or_else(|| "HandleEvent's comrade's shot: the comrade's m_1458 (its body not posed)".to_string())
                })();
                (id, r)
            })
            .collect();
        // EventTick's `held`: func_0060A850(m_67c) and m_6a8's 0x200
        let held = gone.is_some_and(|g| g.0);
        // (lane aibody23) the cone: UpdateViewCone runs in an awake AI's PreTick before SensorPreTick (seal_ai.cpp 7456);
        // a dozing or sleeping one's EventTick reads the cone its last active frame left (not carried)
        let cone = if awake {
            c.view.as_ref().ok_or_else(|| "the view cone: the AI's view (SetViewFOV) not computed".to_string()).and_then(|v| cone(j, v))
        } else {
            Err("a dozing or sleeping AI's view cone (its last active frame's UpdateViewCone) not carried".into())
        };
        let loc = maps.location(ai.pos);
        let hold_broken = match top {
            Some(sim::stack::HOLD) => None,
            _ => Some(false),
        };
        let region6 = loc.map(|l| maps.maps().any(|mp| mp.regions.iter().any(|r| r.kind == 6 && r.contains(l))));
        let corpse_self = handle::Corpse {
            team: 0,
            docorpse: c.params.get(&13).is_none_or(|v| *v != 0),
            hold_broken,
            sniper: sniper(j),
            region6,
        };
        let teams_by_id = (0..live.ins.len()).map(|o| (live.seal_id(o), teams[o])).collect();
        let mut w = Wld {
            maps,
            pos: ai.pos,
            ambient,
            gone,
            rand,
            draws: 0,
            comrades,
            cone,
            loc,
            vis_factor: h.k.and_then(|k| k.visible_factor),
            teams: teams_by_id,
            corpse_self,
        };
        let mut fx: Vec<(Fx, u32, bool, u8)> = vec![];
        let mut unwritten: Option<String> = None;
        let seen = |e: &Event| if e.persistent() { h.seen_persist.contains(&(e.owner, j)) } else { h.seen.contains(&(e.id, j)) };
        let mask = aievent::event_mask(team, !c.asleep, false);
        let mut calls = 0u64;
        let mut took: Option<u8> = None;
        let res = aievent::event_walks_judged(&h.pool, ai.pos, id, mask, row6, awake, &seen, &mut |met| {
            let owner = live.census_of(met.ev.owner).filter(|&o| o < live.ins.len()).map(|o| handle::Owner { team: teams[o], seal: true, player: live.ins[o].player });
            calls += 1;
            let d0 = w.draws;
            let out = handle::handle_event(&ai, met.ev, false, owner, met.dist_sq, &mut w);
            if n61 {
                eprintln!("[n61h]   id {} ev {} ty {} owner {} persist {} dsq {} pos {:?} -> {:?} draws {}", id, met.ev.id, met.ev.ty, met.ev.owner, met.persist, met.dist_sq, met.ev.pos, out.as_ref().map(|o| (o.taken, o.fx.len())), w.draws - d0);
            }
            let out = out?;
            if met.bounded && (out.taken || !out.fx.is_empty() || out.unwritten.is_some()) {
                return Err(format!(
                    "hearing: a footstep of census {:?} within its range's bound ({:.1} away): its exact range not computed",
                    live.census_of(met.ev.owner),
                    met.dist_sq.sqrt()
                ));
            }
            for x in out.fx {
                fx.push((x, if met.persist { met.ev.owner } else { met.ev.id }, met.persist, met.ev.ty));
            }
            if let Some(u) = out.unwritten {
                unwritten = Some(u);
            }
            if out.taken {
                took = Some(met.ev.ty);
            }
            Ok(out.taken)
        });
        h.walks += 1;
        h.calls += calls;
        h.drew += w.draws;
        let r = res.and_then(|_| unwritten.map_or(Ok(()), Err));
        if let Err(why) = r {
            eprintln!("[ab5] {}: its hearing stops being computed: {why}", String::from_utf8_lossy(&f.seals[j].name));
            if !awake {
                c.refused.get_or_insert(format!("CSealCtrlAi::EventTick (asleep): {why}"));
            }
            h.lost.insert(j, why);
            return;
        }
        if let Some(t) = took {
            *h.taken.entry(t).or_default() += 1;
            h.reacted.push((h.frames, j, t));
        }
        // the effects, in order
        let who = sim::aware::Who { asleep15: c.asleep && c.params.get(&14).is_some_and(|v| *v != 0), alive: true };
        for (x, eid, persist, ty) in fx {
            let e: Result<(), String> = match x {
                // (lane aibody23) a persistent event's bit is on its SEAL's own CAiEvent: kept across frames
                Fx::Mark if persist => {
                    let _ = ty;
                    h.seen_persist.insert((eid, j));
                    Ok(())
                }
                Fx::Unmark if persist => {
                    h.seen_persist.remove(&(eid, j));
                    Ok(())
                }
                Fx::Mark => {
                    h.seen.insert((eid, j));
                    Ok(())
                }
                Fx::Unmark => {
                    h.seen.remove(&(eid, j));
                    Ok(())
                }
                // (lane aibody23) CAiEventQ::Create(ev.id): the handle list has no reader in r0001 (Create, Clear on
                // OnDeath and the destructor are its only users): nothing kept
                Fx::Queue => Ok(()),
                Fx::Aware(b) => {
                    h.awares += 1;
                    c.aware.set_band(who, b, -1.0, navy, delay).map_err(|e| e.to_string())
                }
                Fx::Own { ty, pos, duration } => {
                    h.owns += 1;
                    h.own.insert(j, (ty, duration, pos));
                    Ok(())
                }
                Fx::Flag400(o) => {
                    if let Some(oc) = live.census_of(o)
                        && live.in_list(j, o) == Some(true)
                    {
                        live.slots.entry((j, oc)).or_default().flags |= 0x400;
                    }
                    Ok(())
                }
                // (lane aibody12) HandleEvent's AIE_WEPHIT seen: func_00572240(this, the event's owner, 0) --
                // data_0064FDD8 added to m_underfire, m_724 the owner's GetTargetPosW (spinehi), m_730, ScaleRange
                Fx::Take(o) => (|| -> Result<(), String> {
                    let oc = live.census_of(o).ok_or("func_00572240: the event's owner not in the census")?;
                    let pos = spot(oc)?;
                    c.take_alert(&consts, o, pos, 0.0)
                })(),
            };
            if let Err(why) = e {
                h.lost.insert(j, format!("hearing: {why}"));
                if !awake {
                    c.refused.get_or_insert(format!("CSealCtrlAi::EventTick (asleep): {why}"));
                }
                break;
            }
        }
        // EventTick's look: awake, the target not held, the own event lasting (not Expired) -- SetLookPosW(5) at the
        // own event's place. (lane aibody18) On the carried look words (any AI's, the Navy's included: InitAiBrain's
        // look carried for team 2), its SetDefaultLookParams draws on the pass's stream; an AI whose look is not
        // carried keeps no look (a Navy SEAL's is refused: its follow reads the look mode)
        let own = h.own[&j];
        if awake && !held && !(own.1 != aievent::NO_EXPIRE && own.1 <= 0.0) && !h.lost.contains_key(&j) {
            match (c.look.is_some(), f.scan.as_ref()) {
                // asked here, run after PreTick's target look (`Ctl::event_look`, mzfree's ai_tick)
                (true, Some(_)) => {
                    h.event_looks += 1;
                    c.event_look = Some(own.2);
                }
                _ if navy => {
                    h.lost.insert(j, "hearing: its own event's look (SetLookPosW(5)): the look words not carried".into());
                }
                _ => {}
            }
        }
    }

/// (lane aibody10) CZSealBody::HandleWeaponEvent (OVL2 0x5A4F80) for one round: every SEAL's controller's
/// OnWeaponEvent in entity order -- CSealCtrlAi's (seal_ai.cpp 0x5729F0): awake (neither m_aibit8 nor 9) and alive,
/// the shooter taken (func_00572D30: m_26c 4 -- no writer offline -- or not of its team), the round's segment
/// (m_framestartpos, m_frameendpos: the walk's end) passing inside DistToVector's ends: within data_0064FFF8 (70) of
/// the PLAYER's round, the player's CSealCtrl::CreateAiEvent(AIE_HELPME, 0.5, 1500, false, the player's m_posW, the
/// AI's id) -- its rate (GetEventRate: 5 s) on the player's m_event_time[9]; within its thip_range the alert
/// (func_00572240 with 2 * (1 - d / thip) unless a grenade's or an explosive's -- the rounds here are bullets) and
/// the shooter's target flagged 0x400 (lane aibody11: `Ctl::take_alert` -- m_underfire, m_724 the shooter's
/// GetTargetPosW (spinehi through its node, the body as last posed), m_730, ScaleRange; the group's Abort refused; the
/// SHOTAT push it leads to refuses in CSealCtrlAi::Tick, `Ctl::aware_tick`).
fn on_weapon_event(
    h: &mut Hearing,
    f: &mut client::mzfree::Free,
    live: &mut crate::tlist::Live,
    spot: &mut dyn FnMut(usize) -> Result<[f32; 3], String>,
    teams: &[u32],
    player: Option<usize>,
    clock: f32,
    (shooter, from, to, _): (u32, [f32; 3], [f32; 3], usize),
) -> Result<(), String> {
    let st = live.census_of(shooter).and_then(|c| teams.get(c)).copied();
    let k = f.ai_consts;
    for (j, c) in f.ctls.iter_mut().enumerate() {
        let Some(c) = c.as_mut() else { continue };
        if c.asleep || c.snoozing || !live.ins[j].alive {
            continue;
        }
        // func_00572D30: no shooter entity, not taken
        let Some(st) = st else { continue };
        if teams[j] & st != 0 {
            continue;
        }
        if c.refused.is_some() {
            continue;
        }
        let (inside, _, d) = sim::ai::dist_to_vector(live.ins[j].pos, from, to);
        if !inside {
            continue;
        }
        let thip = c.ai_params.map(|p| p.thip_range).ok_or("OnWeaponEvent: the AI's thip_range (m_aiParams) not read")?;
        if d < 70.0
            && let Some(p) = player
            && shooter == live.seal_id(p)
        {
            let last = h.helpme_time.unwrap_or(0.0);
            if clock - last > 5.0 {
                h.helpme_time = Some(clock);
                h.pool.create(Event {
                    id: 0,
                    ty: aievent::AIE_HELPME,
                    duration: 0.5,
                    pos: live.ins[p].pos,
                    range_sq: Range::Exact(1500.0 * 1500.0),
                    owner: live.seal_id(p),
                    visible: false,
                    userdata: Some(live.seal_id(j)),
                });
                h.helpmes += 1;
            }
        }
        if d < thip {
            // (lane aibody11) func_00572240(this, shooter, data_0064FDE0 * (1 - d / thip)) -- the rounds here are bullets
            // (no grenade's or explosive's) -- then the shooter's entry in the AI's target list flagged 0x400
            let r = (|| -> Result<(), String> {
                let k = k.ok_or("func_00572240: the AI's constants not read")?;
                let (_, _, scale) = k.under.ok_or("OnWeaponEvent: data_0064FDE0 not read")?;
                let pos = spot(live.census_of(shooter).ok_or("GetTargetPosW: the shooter not in the census")?)?;
                c.take_alert(&k, shooter, pos, scale * (1.0 - d / thip))
            })();
            match r {
                Ok(()) => {
                    h.alerts.push((j, shooter, d));
                    if let Some(t) = live.lists.targets.get_mut(&live.seal_id(j)).and_then(|v| v.iter_mut().find(|t| t.id == shooter)) {
                        t.flags |= 0x400;
                    }
                }
                Err(e) => {
                    c.refused.get_or_insert(format!("OnWeaponEvent (a round {d:.1} away, thip_range {thip}): {e}"));
                    h.lost.entry(j).or_insert_with(|| format!("OnWeaponEvent's alert: {e}"));
                }
            }
        }
        h.passes += 1;
    }
    Ok(())
}

impl Hearing {
    /// The AI at census `j`'s hearing this frame: Ok (computed) or why not.
    pub(crate) fn of(&self, j: usize) -> Result<(), String> {
        if let Some(e) = self.lost.get(&usize::MAX) {
            return Err(format!("hearing not computed: {e}"));
        }
        if self.frames == 0 {
            return Err("hearing not computed (no frame yet)".into());
        }
        match self.lost.get(&j) {
            Some(e) => Err(e.clone()),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn dist_to_vector() {
        let (hit, d) = super::dist_to_vector([5.0, 3.0, 0.0], [0.0; 3], [10.0, 0.0, 0.0]);
        assert!(hit && (d - 3.0).abs() < 1e-5);
        let (hit, d) = super::dist_to_vector([-4.0, 3.0, 0.0], [0.0; 3], [10.0, 0.0, 0.0]);
        assert!(!hit && (d - 5.0).abs() < 1e-5);
    }
}
