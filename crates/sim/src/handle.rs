//! Lane aibody5: `CSealCtrlAi::HandleEvent` (ai/seal_aievent.cpp, OVL2 0x5F95D0) -- the judge EventTick's walks hand
//! each event they meet, in order, until one answers true -- and the start of its voice arm (func_005F8D40).
//!
//! The prelude, as the game: the AI's own event (the owner's id: false), the event's seen bit for the AI (a footstep
//! has none), the order against the AI's own event while it lasts (`ev.type - own.type < 0`: false), the owner's
//! entity and whether it is a comrade (`!func_00572D30`: mode 4 takes anyone, else a shared team bit is a comrade),
//! `AiMaps.GetLocation(ev.pos)` (off the maps: marked unless a footstep, false), a VISIBLE event (a corpse's) only
//! through the AI's view cone and a Chance of the line's visibility x data_00650BF8, the event marked, the top
//! state's Virtual34 (the base's true; CAiSAction's and CAiSBreach's refused); then by kind:
//!
//! - ENTITY (a footstep): a comrade's false; an enemy's true -- its reaction (within 15 in height, the target gone
//!   past 1.5 s, the owner a SEAL: a Navy SEAL keeps it as its own event 2 s, any other pushes the EVENT state when
//!   CanSeePoint) computed up to the push (unwritten: CAiSEvent);
//! - VOICE: func_005F8D40 -- its CanSeePoint gate computed, the arms past it refused (the sound's kind);
//! - EXPLOSION: CanSeePoint, then SetAiAware(DIRECTION) and the EVENT state (refused);
//! - ALARM: SetAiAware(GENERAL), false; GENERIC / LIGHTSOFF / DOOR: a terrorist's EVENT state (refused), false;
//! - WEPHIT: an enemy's hit seen (CanSeePoint): func_00572240 (`shotat::take`), true;
//! - WEPFIRE: an enemy's shot: the target gone past 1 s or the band below DIRECTION -- SetAiAware(DIRECTION) and the
//!   AI's own event a copy of the shot's for RandBetween(1, 4) s --, the shooter's CTarget flagged 0x400, true; a
//!   comrade's: the target gone past 3 s -- SetAiAware(DIRECTION) and, a SEAL's, the own event for RandBetween(0.3, 0.5) s
//!   at the comrade's AI target (its m_67c valid) or its m_1458 (lane aibody15) --, true;
//! - CORPSE: func_00558AE0's gates ([`corpse_asks_push`]; its push of CAiSEvent unwritten here), SetAiAware(GENERAL),
//!   own event 1-2 s, true;
//! - HELPME (a pass-by's call): a comrade's -- not busy, the target gone past 3 s: the near-missed entity made the
//!   target and PURSUE pushed (refused) --, true; an enemy's false;
//! - any other kind: an enemy's, the target gone past 5 s: EVENT pushed (refused), true.
//!
//! Every arm's ANSWER is computed; an effect past the answer that is not written here (a state pushed, a comrade's
//! target read, the corpse's state) is [`Out::unwritten`] -- the answer stands, the AI's words after it are not the
//! game's. Every input the game reads from elsewhere comes through [`World`]; whatever it cannot give is a refusal
//! (`Err`), never a guess. The random draws are the game's stream, in the game's order (Chance, then RandBetween).

use crate::aievent::*;
use crate::sight::SeePoint;

/// The judging AI as HandleEvent reads it.
#[derive(Clone, Copy, Debug)]
pub struct Ai {
    pub id: u32,
    pub index: u32,
    pub team: u32,
    /// m_26c == 4 (func_00572D30 takes anyone)
    pub mode4: bool,
    /// IsNavySeal (team bit 2)
    pub navy: bool,
    pub pos: [f32; 3],
    /// the AI's own event after EventTick's Tick: (kind, duration)
    pub own: (u8, f32),
    /// the top state (`sim::stack` ids; None: an empty stack)
    pub top: Option<i32>,
    /// GetAiAware
    pub band: u8,
    /// m_aibit16, m_aibit17 (HELPME's busy test)
    pub bit16: bool,
    pub bit17: bool,
}

/// The event's owner as GetEntityById finds it: `None` no entity (an owner of -1).
#[derive(Clone, Copy, Debug)]
pub struct Owner {
    pub team: u32,
    /// a SEAL (m_type 2)
    pub seal: bool,
    pub player: bool,
}

/// What HandleEvent asks of the world. Each answer `Err` refuses the call.
pub trait World {
    /// `AiMaps.GetLocation(pos)` found a cell
    fn known(&self, pos: [f32; 3]) -> bool;
    /// `CSensorCone::Contains` on the AI's cone fields (a visible event's)
    fn in_cone(&self, pos: [f32; 3]) -> Result<bool, String>;
    /// `AiMaps.ComputeLineVisibility(myLoc, pos, 0, 15)` (a visible event's) times data_00650BF8
    fn line_chance(&self, pos: [f32; 3]) -> Result<f32, String>;
    /// `AiMaps.CanSeePoint(m_posW, pos, rangeSq x theMission+0x174)`
    fn see_point(&self, pos: [f32; 3], range_sq: f32) -> Result<SeePoint, String>;
    /// HandleEvent's TargetGone(limit): no valid target, or not held and not seen for `limit` s
    fn target_gone(&self, limit: f32) -> Result<bool, String>;
    /// the game's rand()
    fn rand(&mut self) -> i32;
    /// (lane aibody15) a comrade's shot's owner (HandleEvent's AIE_WEPFIRE, seal_aievent.cpp): not a SEAL; a SEAL whose AI
    /// holds a valid target (func_0060A850(m_67c)) -- that target entity's m_posW; else the SEAL's m_1458 (its aim point)
    fn comrade(&self, owner: u32) -> Result<Comrade, String> {
        let _ = owner;
        Err("HandleEvent's comrade's shot: the comrade's target and aim point not given".into())
    }
    /// (lane aibody23) what func_00558AE0 reads of the AI and the corpse (the event's owner, a SEAL)
    fn corpse(&mut self, owner: u32) -> Result<Corpse, String> {
        let _ = owner;
        Err("HandleEvent's corpse: func_00558AE0's inputs not given".into())
    }
}

/// (lane aibody23) func_00558AE0's (seal_ai.cpp 0x558AE0) inputs past the AI's [`Ai`] words and [`World::target_gone`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Corpse {
    /// the corpse's m_team
    pub team: u32,
    /// m_aibit12 ("docorpse": the constructor's true, ai::PARAM 13 over it)
    pub docorpse: bool,
    /// func_00607830: the current state a HOLD with flags 0x20 or 0x80 (each `None`: not computable, refused where read)
    pub hold_broken: Option<bool>,
    /// m_kit.HasSniperRifle()
    pub sniper: Option<bool>,
    /// AiMaps.GetRegionTypeContainer(6, m_mapLocValid) (asked of a non-Navy AI only)
    pub region6: Option<bool>,
}

/// (lane aibody23) func_00558AE0's gates up to its PushAiState(AI_STATE_EVENT, 0): the corpse a SEAL sharing a team bit
/// with the AI, the target lost (TargetLost(3): none valid, or not held and unseen past 3 s), "docorpse", a Navy SEAL
/// only for the player's body; then staying -- a broken hold, a sniper rifle, or (not a Navy SEAL) a region of kind 6 --
/// keeps it from the push. `region6` is read only where the game asks it.
pub fn corpse_asks_push(ai: &Ai, owner: Option<Owner>, target_lost: bool, c: &Corpse) -> Result<bool, String> {
    let Some(o) = owner.filter(|o| o.seal) else { return Ok(false) };
    if !(ai.team & c.team != 0 && target_lost && c.docorpse && (!ai.navy || o.player)) {
        return Ok(false);
    }
    let need = |v: Option<bool>, what: &str| v.ok_or_else(|| format!("func_00558AE0: {what} not computed"));
    let far = need(c.hold_broken, "func_00607830 (the current hold's flags)")? || need(c.sniper, "HasSniperRifle (the AI's kit)")?;
    let stay = if far { true } else { !ai.navy && need(c.region6, "GetRegionTypeContainer(6, m_mapLocValid)")? };
    Ok(!stay)
}

/// (lane aibody15) What HandleEvent's comrade's shot reads of the shooter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Comrade {
    NotSeal,
    /// its AI's own target valid: the target's m_posW
    Target([f32; 3]),
    /// a SEAL otherwise (the player, or an AI with no valid target): its m_1458
    Aim([f32; 3]),
}

/// What a call did besides its answer, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Fx {
    /// the AI's seen bit set on the event (MarkEvent) / cleared (UnmarkEvent)
    Mark,
    Unmark,
    /// the event queue's Create(ev.id) (a visible event)
    Queue,
    /// SetAiAware(band, 0 or the point, -1): the -1 time's delay is the caller's
    Aware(u8),
    /// SetOwnEvent: the AI's own event becomes this kind at this place for this long
    Own { ty: u8, pos: [f32; 3], duration: f32 },
    /// FindTarget(owner) -> m_flags |= 0x400 (no target: nothing)
    Flag400(u32),
    /// func_00572240(this, owner, 0): `shotat::take`
    Take(u32),
}

/// The answer and its effects.
#[derive(Clone, Debug, PartialEq)]
pub struct Out {
    pub taken: bool,
    /// the effects computed, in order, up to `unwritten`
    pub fx: Vec<Fx>,
    /// an effect past `fx` that is not written here (a state pushed, a comrade's target read): the answer is the
    /// game's, but the AI's words after the call are not -- the caller refuses the controller with this
    pub unwritten: Option<String>,
}

/// data_00650BF8 / theMission+0x174 are the caller's (in [`World`]). The two random helpers, zkit.h's Rfloat.
fn rfloat(min: f32, range: f32, w: &mut dyn World) -> f32 {
    if range == 0.0 {
        min
    } else {
        let r = 4.656_613e-10f32 * w.rand() as f32;
        min + range * r
    }
}

fn rand_between(lo: f32, hi: f32, w: &mut dyn World) -> f32 {
    rfloat(lo, hi - lo, w)
}

const STATE_ACTION: i32 = crate::stack::ACTION;
const STATE_BREACH: i32 = crate::stack::BREACH;

/// `CSealCtrlAi::HandleEvent(ev, distSq)`. `seen` the AI's bit on the event now (the caller keeps the bits).
pub fn handle_event(ai: &Ai, ev: &Event, seen: bool, owner: Option<Owner>, _dist: f32, w: &mut dyn World) -> Result<Out, String> {
    let no = |fx: Vec<Fx>| Ok(Out { taken: false, fx, unwritten: None });
    if ev.owner == ai.id {
        return no(vec![]);
    }
    let seen = ev.ty != AIE_ENTITY && seen;
    if seen {
        return no(vec![]);
    }
    // LiveEvent: the own event unless it ran out
    let (oty, odur) = ai.own;
    let live = !(odur != NO_EXPIRE && odur <= 0.0);
    let order = if live { ev.ty as i8 as i32 - oty as i8 as i32 } else { 1 };
    if order < 0 {
        return no(vec![]);
    }
    let seal = owner.filter(|o| o.seal);
    let comrade = match owner {
        Some(o) => !(ai.mode4 || o.team & ai.team == 0),
        None => false,
    };
    let mut fx = vec![];
    let known = w.known(ev.pos);
    if !known {
        if ev.ty != AIE_ENTITY {
            fx.push(Fx::Mark);
        }
        return no(fx);
    }
    if ev.visible {
        fx.push(Fx::Queue);
        let mut seen_it = false;
        if w.in_cone(ev.pos)? {
            let c = w.line_chance(ev.pos)?;
            if rfloat(0.0, 1.0, w) <= c {
                seen_it = true;
            }
        }
        if !seen_it {
            return no(fx);
        }
    }
    if ev.ty != AIE_ENTITY {
        fx.push(Fx::Mark);
    }
    // the top state's Virtual34: the base's true
    match ai.top {
        Some(STATE_ACTION) | Some(STATE_BREACH) => {
            return Err(format!("HandleEvent: the top state {}'s Virtual34 (CAiSAction / CAiSBreach) not written", ai.top.unwrap()));
        }
        _ => {}
    }
    let push = |what: &str| Some(format!("HandleEvent kind {}: {what} -- PushAiState(AI_STATE_EVENT / PURSUE) and the state's set-up not written", ev.ty));
    let mut unwritten: Option<String> = None;
    let mut taken = false;
    match ev.ty {
        AIE_ENTITY => {
            if !comrade {
                let near = (ai.pos[1] - ev.pos[1]).abs() < 15.0;
                if near && w.target_gone(1.5)? && seal.is_some() {
                    if ai.navy {
                        fx.push(Fx::Own { ty: ev.ty, pos: ev.pos, duration: 2.0 });
                    } else {
                        let range = match ev.range_sq {
                            Range::Exact(r) => r,
                            Range::AtMost(_) => return Err("HandleEvent's footstep: CanSeePoint over its range, only bounded here".into()),
                        };
                        if w.see_point(ev.pos, range)?.decide(&mut || w.rand()) {
                            unwritten = push("an enemy's footstep heard");
                        }
                    }
                }
                taken = true;
            }
        }
        AIE_VOICE => {
            // func_005F8D40(this, ev, seal, comrade, dist): GetLocation, then CanSeePoint(m_posW, pos, m_radius) -- the
            // view's m_radius is the event's word at 0xC, m_rangeSq -- false: not taken; then by the sound's kind (m_kind:
            // m_userdata's low byte). (lane aibody8) Kind 0 (AIE_UNKNOWN: EnemyCallout's sighting): a comrade's -- the
            // own event's kind 2, 1.5 s, the voice's place, written in place -- taken; an enemy's nothing. Kind 1 (a
            // call for help) not written; kinds 2-4 below.
            let Some(u) = ev.userdata else {
                return Err("HandleEvent's voice (func_005F8D40): the sound's kind (the event's m_userdata) not known".into());
            };
            let kind = u as u8 as i8;
            let range = match ev.range_sq {
                Range::Exact(r) => r,
                Range::AtMost(_) => return Err("HandleEvent's voice: its range only bounded".into()),
            };
            if !w.see_point(ev.pos, range)?.decide(&mut || w.rand()) {
                return no(fx);
            }
            match kind {
                0 => {
                    if comrade {
                        fx.push(Fx::Own { ty: AIE_POINT, pos: ev.pos, duration: 1.5 });
                        taken = true;
                    }
                }
                // (lane n50) Kinds 2-4 (OnWeaponHit's enemy arm makes 2): only a SEAL's, and only with the AI's own
                // target gone (TargetGone's default 3 s) and the caller a comrade -- then AcquireAiAware(other, true) and
                // func_00572240 or the EVENT push (`m_time = 2 + 2 rand()`), taken when the comrade's AI holds a target
                // (m_730): not written, refused. Otherwise nothing, not taken -- the persistent walk goes on (cb-shoot-3
                // 1563: AI 7, its target held, passes SEAL 6's hit voice and meets SEAL 6's corpse: RandBetween(1, 2)).
                2..=4 => {
                    if seal.is_some() && w.target_gone(3.0)? && comrade {
                        return Err(format!(
                            "HandleEvent's voice (func_005F8D40): sound kind {kind} from a comrade with the AI's target gone -- the \
                             comrade's m_730, AcquireAiAware(other, true) and the EVENT push not written"
                        ));
                    }
                }
                1 => return Err(format!("HandleEvent's voice (func_005F8D40): sound kind {kind}'s arm not written")),
                _ => {}
            }
        }
        AIE_EXPLOSION => {
            if !comrade {
                let range = match ev.range_sq {
                    Range::Exact(r) => r,
                    Range::AtMost(_) => return Err("HandleEvent's explosion: its range only bounded".into()),
                };
                // GetCell(myLoc): the AI's own cell (always on the maps here: it stands on them)
                if w.see_point(ev.pos, range)?.decide(&mut || w.rand()) {
                    fx.push(Fx::Aware(crate::aware::DIRECTION));
                    if w.target_gone(5.0)? {
                        unwritten = push("an explosion seen");
                    }
                    taken = true;
                }
            }
        }
        AIE_ALARM => fx.push(Fx::Aware(crate::aware::GENERAL)),
        AIE_GENERIC | AIE_LIGHTSOFF | AIE_DOOR => {
            if !ai.navy && w.target_gone(3.0)? {
                unwritten = push("a door / generic event heard");
            }
        }
        AIE_WEPHIT => {
            if !comrade {
                let range = match ev.range_sq {
                    Range::Exact(r) => r,
                    Range::AtMost(_) => return Err("HandleEvent's impact: its range only bounded".into()),
                };
                if w.see_point(ev.pos, range)?.decide(&mut || w.rand()) {
                    fx.push(Fx::Take(ev.owner));
                    taken = true;
                }
            }
        }
        AIE_WEPFIRE => {
            if !comrade {
                let gone = w.target_gone(1.0)?;
                if gone || ai.band < crate::aware::DIRECTION {
                    fx.push(Fx::Aware(crate::aware::DIRECTION));
                    let d = rand_between(1.0, 4.0, w);
                    fx.push(Fx::Own { ty: ev.ty, pos: ev.pos, duration: d });
                }
                fx.push(Fx::Flag400(ev.owner));
                taken = true;
            } else {
                // (lane aibody15) the target gone past 3 s: SetAiAware(DIRECTION), and for a SEAL's shot the own event a copy
                // of the shot's for RandBetween(0.3, 0.5) s at the comrade's AI target's m_posW (its m_67c valid), else at the
                // SEAL's m_1458
                if w.target_gone(3.0)? {
                    let at = w.comrade(ev.owner)?;
                    fx.push(Fx::Aware(crate::aware::DIRECTION));
                    if let Comrade::Target(p) | Comrade::Aim(p) = at {
                        let d = rand_between(0.3, 0.5, w);
                        fx.push(Fx::Own { ty: ev.ty, pos: p, duration: d });
                    }
                }
                taken = true;
            }
        }
        AIE_CORPSE => {
            // (lane aibody23) func_00558AE0's gates; past them its push (CAiSEvent: `sim::sevent`) is the caller's
            let pushes = match owner.filter(|o| o.seal) {
                Some(_) => {
                    let lost = w.target_gone(3.0)?;
                    let c = w.corpse(ev.owner)?;
                    corpse_asks_push(ai, owner, lost, &c)?
                }
                None => false,
            };
            if pushes {
                unwritten = Some(
                    "HandleEvent's corpse: func_00558AE0's PushAiState(AI_STATE_EVENT) (CanPushAiState, OnSignal(4)'s draws) and the \
                     event state's live tick not written"
                        .into(),
                );
            } else {
                fx.push(Fx::Aware(crate::aware::GENERAL));
                let d = rand_between(1.0, 2.0, w);
                fx.push(Fx::Own { ty: ev.ty, pos: ev.pos, duration: d });
            }
            taken = true;
        }
        AIE_HELPME => {
            if comrade {
                let busy = ai.bit16 && !ai.bit17;
                if !busy && w.target_gone(3.0)? {
                    unwritten = Some(
                        "HandleEvent's call for help: FindTarget(the near-missed entity), IsEnemy, SetTarget and PURSUE -- not written".into(),
                    );
                }
                taken = true;
            }
        }
        _ => {
            if !comrade && w.target_gone(5.0)? {
                unwritten = push("an event of no kind of its own");
                taken = true;
            }
        }
    }
    Ok(Out { taken, fx, unwritten })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct W {
        gone: bool,
        draws: Vec<i32>,
    }
    impl World for W {
        fn known(&self, _: [f32; 3]) -> bool {
            true
        }
        fn in_cone(&self, _: [f32; 3]) -> Result<bool, String> {
            Err("cone".into())
        }
        fn line_chance(&self, _: [f32; 3]) -> Result<f32, String> {
            Err("line".into())
        }
        fn see_point(&self, _: [f32; 3], _: f32) -> Result<SeePoint, String> {
            Ok(SeePoint::Yes)
        }
        fn target_gone(&self, _: f32) -> Result<bool, String> {
            Ok(self.gone)
        }
        fn rand(&mut self) -> i32 {
            self.draws.remove(0)
        }
    }

    fn ai() -> Ai {
        Ai { id: 9, index: 3, team: 4, mode4: false, navy: false, pos: [0.0; 3], own: (0, 0.0), top: None, band: 0, bit16: false, bit17: false }
    }

    fn ev(ty: u8, owner: u32) -> Event {
        Event { id: 1, ty, duration: 0.1, pos: [10.0, 0.0, 0.0], range_sq: Range::Exact(1e6), owner, visible: false, userdata: Some(0) }
    }

    #[test]
    fn enemy_shot_raises_and_keeps_the_event() {
        let player = Some(Owner { team: 2, seal: true, player: true });
        let mut w = W { gone: true, draws: vec![0x4000_0000] };
        let o = handle_event(&ai(), &ev(AIE_WEPFIRE, 2), false, player, 100.0, &mut w).unwrap();
        assert!(o.taken);
        assert_eq!(o.fx[0], Fx::Mark);
        assert_eq!(o.fx[1], Fx::Aware(crate::aware::DIRECTION));
        assert!(matches!(o.fx[2], Fx::Own { ty: AIE_WEPFIRE, duration, .. } if (duration - 2.5).abs() < 1e-3));
        // the band already DIRECTION and a target held: the flag alone, no draw
        let mut a = ai();
        a.band = crate::aware::DIRECTION;
        let mut w = W { gone: false, draws: vec![] };
        let o = handle_event(&a, &ev(AIE_WEPFIRE, 2), false, player, 100.0, &mut w).unwrap();
        assert_eq!(o.fx, vec![Fx::Mark, Fx::Flag400(2)]);
        // the own event still a shot's: a hit (6 < 7) answered false, nothing done
        a.own = (AIE_WEPFIRE, 1.0);
        let o = handle_event(&a, &ev(AIE_WEPHIT, 2), false, player, 100.0, &mut w).unwrap();
        assert_eq!(o, Out { taken: false, fx: vec![], unwritten: None });
    }

    #[test]
    fn corpse_gates() {
        let mate = Some(Owner { team: 4, seal: true, player: false });
        let c = Corpse { team: 4, docorpse: true, hold_broken: Some(false), sniper: Some(false), region6: Some(false) };
        assert_eq!(corpse_asks_push(&ai(), mate, true, &c), Ok(true));
        // a target seen lately, no docorpse, an enemy's body, a sniper rifle, a region of kind 6: no push
        assert_eq!(corpse_asks_push(&ai(), mate, false, &c), Ok(false));
        assert_eq!(corpse_asks_push(&ai(), mate, true, &Corpse { docorpse: false, ..c }), Ok(false));
        assert_eq!(corpse_asks_push(&ai(), mate, true, &Corpse { team: 2, ..c }), Ok(false));
        assert_eq!(corpse_asks_push(&ai(), mate, true, &Corpse { sniper: Some(true), region6: None, ..c }), Ok(false));
        assert_eq!(corpse_asks_push(&ai(), mate, true, &Corpse { region6: Some(true), ..c }), Ok(false));
        assert!(corpse_asks_push(&ai(), mate, true, &Corpse { region6: None, ..c }).is_err());
        // a Navy SEAL: only the player's body, and no region read
        let mut n = ai();
        n.navy = true;
        assert_eq!(corpse_asks_push(&n, mate, true, &Corpse { region6: None, ..c }), Ok(false));
        let pl = Some(Owner { team: 4, seal: true, player: true });
        assert_eq!(corpse_asks_push(&n, pl, true, &Corpse { region6: None, ..c }), Ok(true));
        // no push: GENERAL and the own event for RandBetween(1, 2)
        struct C(W);
        impl World for C {
            fn known(&self, p: [f32; 3]) -> bool {
                self.0.known(p)
            }
            fn in_cone(&self, _: [f32; 3]) -> Result<bool, String> {
                Ok(true)
            }
            fn line_chance(&self, _: [f32; 3]) -> Result<f32, String> {
                Ok(1.0)
            }
            fn see_point(&self, p: [f32; 3], r: f32) -> Result<SeePoint, String> {
                self.0.see_point(p, r)
            }
            fn target_gone(&self, l: f32) -> Result<bool, String> {
                self.0.target_gone(l)
            }
            fn rand(&mut self) -> i32 {
                self.0.rand()
            }
            fn corpse(&mut self, _: u32) -> Result<Corpse, String> {
                Ok(Corpse { team: 4, docorpse: false, hold_broken: None, sniper: None, region6: None })
            }
        }
        let mut e = ev(AIE_CORPSE, 5);
        e.visible = true;
        let mut w = C(W { gone: true, draws: vec![0, 0x4000_0000] });
        let o = handle_event(&ai(), &e, false, mate, 1.0, &mut w).unwrap();
        assert!(o.taken && o.unwritten.is_none());
        assert_eq!(o.fx[..3], [Fx::Queue, Fx::Mark, Fx::Aware(crate::aware::GENERAL)]);
        assert!(matches!(o.fx[3], Fx::Own { ty: AIE_CORPSE, duration, .. } if (duration - 1.5).abs() < 1e-3));
    }

    #[test]
    fn helpme_and_footsteps() {
        let player = Some(Owner { team: 2, seal: true, player: true });
        let mut w = W { gone: true, draws: vec![] };
        // an enemy's call for help: false, marked
        let o = handle_event(&ai(), &ev(AIE_HELPME, 2), false, player, 1.0, &mut w).unwrap();
        assert_eq!(o, Out { taken: false, fx: vec![Fx::Mark], unwritten: None });
        // a comrade's footstep: false, nothing
        let mate = Some(Owner { team: 4, seal: true, player: false });
        let o = handle_event(&ai(), &ev(AIE_ENTITY, 5), false, mate, 1.0, &mut w).unwrap();
        assert_eq!(o, Out { taken: false, fx: vec![], unwritten: None });
        // mode 4: the same teammate is no comrade
        let mut a = ai();
        a.mode4 = true;
        a.pos[1] = 100.0;
        assert!(handle_event(&a, &ev(AIE_ENTITY, 5), false, mate, 1.0, &mut w).unwrap().taken);
    }
}

/// theMission's `ai_params.ambient_noise` (CMission::AI_PARAMS at 0x144, +0x30: theMission+0x174, Reset's 1.0,
/// mission.rdr's `ai_params { ambient_noise }` over it) -- the CanSeePoint range's factor in HandleEvent.
/// (lane n50) theMission's `ai_params.recycle_time` (CMission::AI_PARAMS at 0x144, +0xC: theMission+0x150, the
/// `times[3]` CSealCtrlAi::PostMortemPreTick holds a corpse's m_6f0 to): Read sets it to `respawn_time` (Reset's
/// data_003DE5F0, 10, and never below it), so mission.rdr's `respawn_time` decides it; Reset's own 60 is overwritten.
pub fn recycle_time(mission: &gamez::rdr::Value) -> f32 {
    const MIN: f32 = 10.0;
    let mut x = [MIN];
    if let Some(ai) = gamez::rdr::findtag(mission, b"ai_params").and_then(|f| f.value()) {
        gamez::rdr::find_real(ai, b"respawn_time", &mut x);
    }
    if x[0] < MIN { MIN } else { x[0] }
}

pub fn ambient_noise(mission: &gamez::rdr::Value) -> f32 {
    let mut x = [1.0f32];
    if let Some(ai) = gamez::rdr::findtag(mission, b"ai_params").and_then(|f| f.value()) {
        gamez::rdr::find_real(ai, b"ambient_noise", &mut x);
    }
    x[0]
}
