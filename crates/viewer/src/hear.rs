//! Lane sense5: hearing live -- the AI event pool (`sim::aievent`) fed from the frame's `combat::Noise` and each
//! census SEAL's own event, and each AI controller's EventTick walks over it. A walk that meets no event is the
//! game's (nothing handled); one that meets an event HandleEvent would have to judge (or whose range is only
//! bounded here) makes that AI's hearing refused for good -- [`Hearing::lost`], read by the world tick's `sense(i)`
//! (awake AIs) and refusing an asleep AI's controller (its in-use walk runs asleep: a shot may wake it).
//!
//! The frame's order against the game's scheduler: the viewer's AI pass stands after the frame's combat, so it is
//! the NEXT game frame's ai_pre_tick -- before it, that frame's weapon_pre_tick impacts (kind 6), the "CAiEventTick"
//! task (4.5: every running event aged by dT), then entity_tick's fire events (kind 7); the SEALs' own events as
//! PrePostTick (4.7) left them, at the target lists' places (UpdateTargetList's, as sense4's lists read them).
//! Not modelled, so refused where they could be heard: a round's pass-by events (seal_control.cpp's DistToVector
//! within 70: AIE_HELPME at 1500, 0.5 s -- entered as heard everywhere while it lasts), m_audiofactor's changes
//! (the hit reactions: an AI hit is refused), the alternate-frame return (an event any walk could meet counts).

use sim::aievent::{self, Event, Heard, Pool, Range};

#[derive(Default)]
pub(crate) struct Hearing {
    pub pool: Pool,
    pub k: Option<aievent::Consts>,
    /// by census place: the AIs whose hearing stopped being computable (sticky), why
    pub lost: std::collections::BTreeMap<usize, String>,
    /// the walks run and the census places that heard nothing this frame (the bench's line)
    pub walks: u64,
    pub frames: u32,
}

fn what(h: &Heard) -> String {
    match h {
        Heard::None => "nothing".into(),
        Heard::Found { persist, ty, owner, dist_sq, .. } => {
            format!("met a {} event of kind {ty} (owner {owner}, {:.1} away): HandleEvent (OVL2 0x5F95D0) not written", if *persist { "persistent" } else { "running" }, dist_sq.sqrt())
        }
        Heard::Maybe { ty, owner, dist_sq, .. } => {
            format!("an event of kind {ty} (owner {owner}, {:.1} away) within its range's bound: its exact range (the footstep's speed and ground, a pass-by) not computed", dist_sq.sqrt())
        }
    }
}

impl crate::Scene {
    /// The frame's hearing (before the world tick's AI pass): the noises drained into the pool, the SEALs' own events,
    /// each controller's walks. `dt` the frame's.
    pub(crate) fn hear_frame(&mut self, dt: f32) {
        let mut h = std::mem::take(&mut self.hear);
        if h.k.is_none() {
            h.k = aievent::Consts::new(&self.ovl.zsealetc);
        }
        let noises = self.combat.as_mut().map(|c| std::mem::take(&mut c.noises)).unwrap_or_default();
        let r: Result<(), String> = (|| {
            let k = h.k.ok_or("the footstep's constants (OVL2 0x64FCA0/0x64FCA8) not read")?;
            let f = self.mz.as_mut().and_then(|m| m.free.as_mut()).ok_or("no free walk")?;
            let live = self.tlive.as_ref().ok_or("the target lists not set up")?;
            if live.ins.len() != f.seals.len() {
                return Err("the target lists' places not taken this frame".into());
            }
            h.frames += 1;
            let ev = |n: &crate::combat::Noise, dur: f32| Event {
                id: 0,
                ty: n.kind,
                duration: dur,
                pos: n.pos,
                range_sq: Range::Exact(n.range_sq),
                owner: n.owner,
                visible: false,
            };
            // weapon_pre_tick's impacts, the event task's ageing, entity_tick's fire (and its pass-bys, not modelled)
            for n in noises.iter().filter(|n| n.kind != aievent::AIE_WEPFIRE) {
                h.pool.create(ev(n, 0.1));
            }
            h.pool.tick(dt);
            for n in noises.iter().filter(|n| n.kind == aievent::AIE_WEPFIRE) {
                h.pool.create(ev(n, 0.1));
                h.pool.create(Event {
                    id: 0,
                    ty: aievent::AIE_HELPME,
                    duration: 0.5,
                    pos: n.pos,
                    range_sq: Range::AtMost(f32::INFINITY),
                    owner: u32::MAX,
                    visible: false,
                });
            }
            // each SEAL's own event (func_00550A80), the corpse's kind kept (no HandleEvent clears it here)
            h.pool.persist.clear();
            // (lane aibody4) an AI's EnemyCallout played its sighting sound: PlayAiSound(.., AIE_UNKNOWN) makes an AIE_VOICE
            // event at its place (func_0055FEE0: CreateAiEvent with GetEventRange(0)) unless the sound's gap holds it -- the gap
            // tables and the event's range not modelled: every other AI's hearing refused
            for &c in &live.voices {
                for (j, k) in f.ctls.iter().enumerate() {
                    if j != c && k.is_some() && !h.lost.contains_key(&j) {
                        h.lost.insert(j, format!("hearing: census {c}'s sighting callout (its AIE_VOICE event: func_0055FEE0) not put in the pool"));
                    }
                }
            }
            for (j, s) in live.ins.iter().enumerate() {
                let ai_asleep = f.ctls.get(j).and_then(|c| c.as_ref()).is_some_and(|c| c.asleep || c.snoozing);
                if let Some(e) = aievent::own_event(&k, live.seal_id(j), s.pos, s.alive, ai_asleep, true) {
                    h.pool.persist.push(e);
                }
            }
            let row6 = f.ai_consts.and_then(|c| Some(c.difficulty_table?[c.difficulty as usize][6])).ok_or("func_005750D0(6): the difficulty table not read")?;
            let teams: Vec<u32> = live.ins.iter().map(|s| s.team).collect();
            for (j, c) in f.ctls.iter_mut().enumerate() {
                let Some(c) = c.as_mut() else { continue };
                if c.refused.is_some() || h.lost.contains_key(&j) {
                    continue;
                }
                let awake = !(c.asleep || c.snoozing);
                let team = teams[j];
                let top = c.stack.as_ref().map(|s| s.kinds.first().copied());
                // Virtual34 the base's (true, nothing done) but in CAiSAction and CAiSBreach; an unknown stack: not known
                let base34 = matches!(top, Some(t) if !matches!(t, Some(sim::stack::ACTION) | Some(sim::stack::BREACH)));
                let comrade = |owner: u32| base34 && live.census_of(owner).and_then(|o| teams.get(o)).is_some_and(|t| t & team != 0);
                // m_eventMask is UpdateEventMask's at its last call (SetSleeping, InitAiBrain; a TEAM task is not run
                // here), with bit 9 as it was then: the awake mask is the superset of the team's two (tests/hear_record.rs)
                let mask = aievent::event_mask(team, true, false);
                // m_audiofactor: the constructor's 1, its goal 1 (DecayTick holds it); the hit reactions not run
                let heard = aievent::event_walks(&h.pool, s_pos(&live.ins, j), live.seal_id(j), mask, 1.0 * row6, awake, &comrade);
                h.walks += 1;
                if heard != Heard::None {
                    let why = format!("hearing: {}", what(&heard));
                    h.lost.insert(j, why.clone());
                    if !awake {
                        c.refused.get_or_insert(format!("CSealCtrlAi::EventTick (asleep): {why}"));
                    }
                    eprintln!("[sn5] {}: its hearing stops being computed: {why}", String::from_utf8_lossy(&f.seals[j].name));
                }
            }
            Ok(())
        })();
        // a frame not computed leaves the pool not the game's: every AI's hearing refused from here
        if let Err(e) = r
            && !h.lost.contains_key(&usize::MAX)
        {
            h.lost.insert(usize::MAX, e.clone());
            eprintln!("[sn5] hearing not computed: {e}");
        }
        self.hear = h;
    }
}

fn s_pos(ins: &[crate::tlist::SealIn], j: usize) -> [f32; 3] {
    ins[j].pos
}

impl Hearing {
    /// The AI at census `j`'s hearing this frame: Ok (computed: nothing met) or why not.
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
