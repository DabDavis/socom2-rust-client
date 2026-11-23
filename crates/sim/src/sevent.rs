//! Lane aibody22: the event state -- `CAiSEvent` (ai/seal_airesponse.cpp: OnSignal OVL2 0x604C60's neighbour, Tick
//! 0x604CE0, Virtual14 0x605800, NextStep 0x605950, the first step's callout func_006055B0) -- its push by the corpse
//! arm of HandleEvent (func_00558AE0, seal_ai.cpp) and its goto into its own plan sub-stack (func_005F0830,
//! seal_aistate.cpp). Held by `tests/sevent_record.rs`.
//!
//! The push (func_00558AE0 past its gates): PushAiState(EVENT, 0) -- CAiState::Signal(SIGNAL_0)'s own part, OnSignal(4)'s
//! reset (the Rfloat 1 + 2, m_80 0.5, kind 0, both points zero, no name, m_88 = m_8c = m_8d = 0, m_time -1),
//! OnSignal(0) (SetAiMode(4) -- the caller's -- and flags 0x30) --, then flags 0x32, the event (kind 5: the corpse's
//! m_posW, the second point the killer's), flags 1; dead under 5 s with a live killer m_80 = 1 + 2 t / 5, else the
//! name "on_corpse" (the second point the killer's, or the corpse's with none); flags 4, active.
//!
//! Tick (the stack's frame with no sub-state running): a Navy SEAL drops flags 2-4; Virtual14 first (with flags 4 an
//! event in step 0 or never stepped waits; else a held target under 0x10, or m_718 past 1 under 0x20, drops the
//! sub-stack and takes step 8, the step left kept in m_8d); then the same tests make the local step 8, m_time (not
//! -1) runs down; by step: 0 NextStep(m_88) and the callout; 1 the look at m_pos (timer EventWait, scan 20 degrees,
//! look flag 1), NextStep(flags 2 ? m_80 : EventWait); 2 the look at m_pos2, NextStep(EventWait); 3 the goto to the
//! event's cell (kind 5: m_pos, m_cell invalid; else the flags' point, m_cell the SEAL's m_mapLocValid) -- pushed,
//! the plan's words (5 on success, 8 on failure, tolerance 0.15 / 1, limit 10000, tol 3) and step 5 --, else 8;
//! 5 the look held 5 s at the point (flags 6, scan 90 degrees, rates 1), m_8c 6 with a cell to go back to else 8, the
//! wait; 6 ClearLook(5), flags 8's order and weapon back, the goto back to m_cell (8 after) or a 1.5 s wait; 7 the
//! wait (m_84 by dT, then m_8c); 8 ClearLook(5) into 9; 9 once m_84 runs out (0: at once) a flags-8 SUSPICIOUS AI made
//! UNAWARE, PopAiState, and a name runs the AI's script (func_005F43B0(ai, name, 3)). The step changed: m_8d the old.
//!
//! What the state asks of its AI is [`Host`]'s, in the game's order; whatever it cannot give is a refusal.

use crate::aimap::{INVALID, Loc};
pub use crate::shotat::{AI_DONE, AI_RUNNING, Sub};

/// AI_LOOK 5 (AIL_EVENT)
pub const LOOK_EVENT: i32 = 5;
/// the scan angle of steps 1 and 2: 20 degrees
pub const SCAN_NEAR: f32 = 0.349_065_84;
/// step 5's: 90 degrees
pub const SCAN_HELD: f32 = 1.570_796_4;
/// step 5's hold
pub const HOLD: f32 = 5.0;
/// the plan's tolerances (flags 8 / not), limit and tol (function-local statics)
pub const TOL_NEAR: f32 = 0.15;
pub const TOL_FAR: f32 = 1.0;
pub const LIMIT: u32 = 10000;
pub const TOL: i32 = 3;
/// CHARACTER_SOUND callouts of step 0
pub const SOUND_CORPSE: i32 = 72;
pub const SOUND_ALERT: i32 = 70;
pub const SOUND_QUIET: i32 = 69;
/// SEAL_STATE stateStand
pub const STAND: i32 = 0;
/// AIA_SUSPICIOUS / AIA_UNAWARE (GetAiAware's bands)
pub const SUSPICIOUS: u8 = 1;

/// What the event state reads of and does to its AI (the controller's), in the game's order.
pub trait Host {
    /// m_navyseal
    fn navy(&self) -> bool;
    /// TargetHeld: func_0060A850(m_67c) and m_6a8's bit 9
    fn target_held(&mut self) -> Result<bool, String>;
    /// the controller's m_718
    fn m718(&mut self) -> Result<f32, String>;
    /// the mission's rand() (EventWait's draw)
    fn rand(&mut self) -> i32;
    /// SetLookPosW(look, p)
    fn set_look_pos(&mut self, look: i32, p: [f32; 3]) -> Result<bool, String>;
    fn set_look_timer(&mut self, t: f32) -> Result<(), String>;
    fn set_scan_angle(&mut self, a: f32) -> Result<(), String>;
    fn modify_look_flags(&mut self, set: u32, clear: u32) -> Result<(), String>;
    fn set_look_flags(&mut self, f: u32) -> Result<(), String>;
    fn set_scan_rate(&mut self, r: f32) -> Result<(), String>;
    fn set_look_rate(&mut self, r: f32) -> Result<(), String>;
    /// ClearLook(look)
    fn clear_look(&mut self, look: i32) -> Result<(), String>;
    /// m_stateStack.SetFlags(set, clear) (step 1's, twice)
    fn stack_flags(&mut self, set: u32, clear: u32) -> Result<(), String>;
    /// PlayAiSound(sound, vol, AIE_NONE)
    fn play_sound(&mut self, sound: i32, vol: f32) -> Result<(), String>;
    /// GetStance(true) on the SEAL
    fn stance(&mut self) -> Result<i32, String>;
    /// func_00571010(ai, func_00609530(list), pri, kind)
    fn order(&mut self, list: usize, pri: u32, kind: i32) -> Result<(), String>;
    /// func_005F6100(state, ai, kind, keep): the weapon kind asked
    fn weapon_kind(&mut self, kind: i32, keep: bool) -> Result<(), String>;
    /// func_005F6190(state, ai): the weapon kind given back
    fn weapon_back(&mut self) -> Result<(), String>;
    /// AiMaps.GetLocation(p)
    fn location(&mut self, p: [f32; 3]) -> Result<Option<Loc>, String>;
    /// the SEAL's m_mapLocValid
    fn here(&mut self) -> Result<Loc, String>;
    /// func_005F0830(ai, loc, 4, -1, -1) and, pushed, the plan's words this state writes over its own: m_114 this,
    /// m_124 `kind`, m_128 `step`, m_12c `tol`, m_11c `limit`, m_130 `tol_n`. Whether pushed.
    fn goto(&mut self, loc: Loc, kind: i32, step: i32, tol: f32, limit: u32, tol_n: i32) -> Result<bool, String>;
    /// m_stack.PopAll on this state's own stack (CAiSEventInterrupt)
    fn pop_sub(&mut self) -> Result<(), String>;
    /// GetAiAware()
    fn aware(&mut self) -> Result<u8, String>;
    /// SetAiAware(AIA_UNAWARE, 0, -1)
    fn set_unaware(&mut self) -> Result<(), String>;
    /// PopAiState() (this state, from the controller's stack: its SIGNAL_1 is [`SEvent::leave`], the caller's)
    fn pop_self(&mut self) -> Result<(), String>;
    /// func_005F43B0(ai, name, 3): the AI's script told the event's name
    fn script(&mut self, name: &str) -> Result<(), String>;
}

/// CAiSEvent's words (and CAiState's it uses).
#[derive(Clone, Debug, PartialEq)]
pub struct SEvent {
    pub phase: u32,
    pub phase_time: f32,
    pub flags: u32,
    pub active: bool,
    /// m_time (-1: none)
    pub time: f32,
    /// m_58: the event's kind
    pub kind: u8,
    pub pos: [f32; 3],
    pub pos2: [f32; 3],
    /// the Rfloat m_rnd_min, m_rnd_range
    pub rnd: (f32, f32),
    /// m_cell: the cell to go back to
    pub cell: Loc,
    pub m80: f32,
    pub m84: f32,
    pub m88: f32,
    pub m8c: i8,
    pub m8d: u8,
    pub name: String,
}

impl SEvent {
    /// The push's words: CAiState::Signal(SIGNAL_0)'s Reset (phase 0, its clock 0, SetActive(true)), OnSignal(4)'s and
    /// OnSignal(0)'s flags 0x30 (its SetAiMode(4) the caller's).
    pub fn begin() -> SEvent {
        SEvent {
            phase: 0,
            phase_time: 0.0,
            flags: 0x30,
            active: true,
            time: -1.0,
            kind: 0,
            pos: [0.0; 3],
            pos2: [0.0; 3],
            rnd: (1.0, 2.0),
            cell: Loc { map: 0, x: 0, y: 0 },
            m80: 0.5,
            m84: 0.0,
            m88: 0.0,
            m8c: 0,
            m8d: 0,
            name: String::new(),
        }
    }

    /// func_00558AE0 past the push: the corpse at `corpse`, its killer's place and liveness, `dead` func_00548050's
    /// time since the death (0 for a live body).
    pub fn corpse(corpse: [f32; 3], killer: Option<([f32; 3], bool)>, dead: f32) -> SEvent {
        let mut s = SEvent::begin();
        s.flags |= 0x32;
        match killer {
            Some((at, true)) if dead < 5.0 => {
                s.set_event(5, corpse, Some(at));
                s.flags |= 1;
                s.m80 = 1.0 + 2.0 * (dead / 5.0);
            }
            _ => {
                let at = killer.map_or(corpse, |k| k.0);
                s.set_event(5, corpse, Some(at));
                s.flags |= 1;
                s.name = "on_corpse".into();
            }
        }
        s.flags |= 4;
        s.active = true;
        s
    }

    /// SetEvent (inline): the kind and both points (the second zero with none)
    pub fn set_event(&mut self, kind: u8, pos: [f32; 3], pos2: Option<[f32; 3]>) {
        self.kind = kind;
        self.pos = pos;
        self.pos2 = pos2.unwrap_or([0.0; 3]);
    }

    fn result(&self) -> i32 {
        if self.active { AI_RUNNING } else { AI_DONE }
    }

    /// CAiState::UpdatePhase
    pub fn update_phase(&mut self, p: u32) {
        if p != self.phase {
            self.phase_time = 0.0;
            self.phase = p;
        }
    }

    /// EventWait: the Rfloat drawn
    fn wait(&self, h: &mut dyn Host) -> f32 {
        let (min, range) = self.rnd;
        if range == 0.0 { min } else { min + range * (4.656_613e-10f32 * h.rand() as f32) }
    }

    /// NextStep(&step, delay): the step after `step` kept in m_8c, the delay in m_84; the step taken, or 7 (the wait).
    fn next_step(&mut self, step: &mut u32, delay: f32) {
        let next = match *step {
            0 => 1,
            1 if self.flags & 1 != 0 => 2,
            1 if self.flags & 2 != 0 => 3,
            2 if self.flags & 2 != 0 => 3,
            _ => 8,
        };
        self.m84 = delay;
        self.m8c = next as i8;
        *step = if delay == 0.0 { next } else { 7 };
    }

    /// whether a step-0 or never-stepped event waits (flags 4)
    fn waiting(&self) -> bool {
        self.flags & 4 != 0 && (self.phase == 0 || self.m8d == 0)
    }

    fn interrupt(&mut self, h: &mut dyn Host) -> Result<(), String> {
        h.pop_sub()?;
        if self.phase != 8 {
            self.m8d = self.phase as u8;
            self.update_phase(8);
        }
        Ok(())
    }

    /// CAiSEvent::Virtual14: the sub-step (a sub-state on its own stack, or Tick's first call).
    pub fn sub_step(&mut self, h: &mut dyn Host) -> Result<i32, String> {
        if !self.waiting() {
            if self.flags & 0x10 != 0 && h.target_held()? {
                self.interrupt(h)?;
            } else if self.flags & 0x20 != 0 && h.m718()? > 1.0 {
                self.interrupt(h)?;
            }
        }
        Ok(self.result())
    }

    /// func_006055B0: step 0's callout.
    fn callout(&mut self, h: &mut dyn Host) -> Result<(), String> {
        if self.kind == 5 {
            h.play_sound(SOUND_CORPSE, 0.75)?;
            let r = h.stance()?;
            if r == STAND {
                h.order(0, 2, r)?;
            }
        } else {
            if self.flags & 4 != 0 {
                h.play_sound(SOUND_ALERT, 1.0)?;
                let r = h.stance()?;
                if r == STAND {
                    h.order(0, 2, r)?;
                }
            } else if self.flags & 8 != 0 {
                h.play_sound(SOUND_QUIET, 0.25)?;
                if self.flags & 2 != 0 {
                    h.weapon_kind(4, true)?;
                }
                h.order(1, 258, 11)?;
            }
            self.flags = (self.flags | 0x10) & !0xc;
        }
        Ok(())
    }

    fn tol(&self) -> f32 {
        if self.flags & 8 != 0 { TOL_NEAR } else { TOL_FAR }
    }

    /// CAiSEvent::Tick.
    pub fn tick(&mut self, dt: f32, h: &mut dyn Host) -> Result<i32, String> {
        if h.navy() {
            self.flags &= !0xe;
        }
        let mut step = self.phase;
        self.sub_step(h)?;
        if !self.waiting() {
            if self.flags & 0x10 != 0 && h.target_held()? {
                step = 8;
            } else if self.flags & 0x20 != 0 && !(h.m718()? <= 1.0) {
                step = 8;
            }
        }
        if self.time != -1.0 {
            self.time -= dt;
            if self.time <= 0.0 {
                step = 8;
            }
        }
        match step {
            0 => {
                let d = self.m88;
                self.next_step(&mut step, d);
                self.callout(h)?;
            }
            1 => {
                h.stack_flags(1, 0)?;
                if h.set_look_pos(LOOK_EVENT, self.pos)? {
                    let t = self.wait(h);
                    h.set_look_timer(t)?;
                    h.set_scan_angle(SCAN_NEAR)?;
                    h.modify_look_flags(1, 0)?;
                }
                let d = if self.flags & 2 != 0 { self.m80 } else { self.wait(h) };
                self.next_step(&mut step, d);
                h.stack_flags(1, 0)?;
            }
            2 => {
                if h.set_look_pos(LOOK_EVENT, self.pos2)? {
                    h.modify_look_flags(1, 0)?;
                    let t = self.wait(h);
                    h.set_look_timer(t)?;
                    h.set_scan_angle(SCAN_NEAR)?;
                }
                let d = self.wait(h);
                self.next_step(&mut step, d);
            }
            3 => {
                step = 8;
                let loc = if self.kind == 5 {
                    let l = h.location(self.pos)?;
                    self.cell = INVALID;
                    l
                } else {
                    let p = if self.flags & 1 != 0 { self.pos2 } else { self.pos };
                    let l = h.location(p)?;
                    self.cell = h.here()?;
                    l
                };
                if let Some(loc) = loc
                    && h.goto(loc, 5, 8, self.tol(), LIMIT, TOL)?
                {
                    step = 5;
                    self.m8c = 5;
                }
            }
            5 => {
                self.m84 = HOLD;
                let p = if self.flags & 1 != 0 { self.pos2 } else { self.pos };
                if h.set_look_pos(LOOK_EVENT, p)? {
                    h.set_look_timer(self.m84)?;
                    h.set_look_flags(6)?;
                    h.set_scan_angle(SCAN_HELD)?;
                    h.set_scan_rate(1.0)?;
                    h.set_look_rate(1.0)?;
                }
                self.m8c = if self.cell.x != INVALID.x || self.cell.y != INVALID.y { 6 } else { 8 };
                step = 7;
            }
            6 => {
                h.clear_look(LOOK_EVENT)?;
                if self.flags & 8 != 0 {
                    h.order(2, 258, 11)?;
                    h.weapon_back()?;
                }
                if h.goto(self.cell, 8, 8, self.tol(), LIMIT, TOL)? {
                    step = 8;
                    self.m8c = 8;
                } else {
                    self.m84 = 1.5;
                    self.m8c = 8;
                    step = 7;
                }
            }
            7 => {
                self.m84 -= dt;
                if self.m84 <= 0.0 {
                    self.m84 = 0.0;
                    step = self.m8c as u32;
                }
            }
            8 | 9 => {
                if step == 8 {
                    h.clear_look(LOOK_EVENT)?;
                    step = 9;
                    self.m84 = 0.0;
                }
                self.m84 -= dt;
                if self.m84 <= 0.0 {
                    if self.flags & 8 != 0 && h.aware()? == SUSPICIOUS {
                        h.set_unaware()?;
                    }
                    h.pop_self()?;
                    if !self.name.is_empty() {
                        let n = self.name.clone();
                        h.script(&n)?;
                        return Ok(AI_RUNNING);
                    }
                }
            }
            s => return Err(format!("CAiSEvent::Tick: step {s} (no case: 4)")),
        }
        if step != self.phase {
            self.m8d = self.phase as u8;
            self.update_phase(step);
        }
        Ok(self.result())
    }

    /// OnSignal(SIGNAL_1) (the pop): flags 0x100 SetAiAware(DIRECTION) at the flags' point, 0x80 SetAiAware(GENERAL) --
    /// neither met by the corpse's push: refused -- then ClearLook(5) (the caller's).
    pub fn leave(&self) -> Result<(), String> {
        if self.flags & 0x180 != 0 {
            return Err(format!("CAiSEvent::OnSignal(1): flags {:#x}'s SetAiAware not written", self.flags));
        }
        Ok(())
    }

    /// OnSignal(SIGNAL_3) (back on top): m_active = flags 0x40, the bit cleared.
    pub fn back_on_top(&mut self) {
        self.active = self.flags & 0x40 != 0;
        self.flags &= !0x40;
    }

    /// The stack's frame with this state on top (CAiStateStack::Tick): `sub` what its own stack did first. Answers
    /// whether it is to be popped by the stack (a state Tick popped itself through [`Host::pop_self`] is not); else its
    /// step clock has run by dT.
    pub fn stack_tick(&mut self, sub: Sub, dt: f32, h: &mut dyn Host) -> Result<bool, String> {
        let r = if !self.active {
            AI_DONE
        } else if sub == Sub::Running {
            self.sub_step(h)?
        } else {
            self.tick(dt, h)?
        };
        if r != AI_RUNNING {
            return Ok(true);
        }
        self.phase_time += dt;
        Ok(false)
    }
}
