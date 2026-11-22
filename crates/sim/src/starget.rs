//! Lane ai22: the target state -- `CAiSTarget` (ai/seal_airesponse.cpp: Tick OVL2 0x604880, Virtual14 0x604BF0,
//! OnSignal 0x604C60) -- and its push, CSealCtrlAi::AttackTick's (seal_ai.cpp 0x563E10): `PushAiState(TARGET, 0)`,
//! then `m_time = 2.5` and SetActive(true) on the state pushed. Held by `tests/starget_record.rs`.
//!
//! OnSignal: 0 (the push, after CAiState::Signal's own part -- SetAiMode(1), func_00570F90(1.0), SetAiBit2(false),
//! ClearGoal) SetAiMode(4); 3 (back on top) ClearGoal(GOAL_NONE); 1, 2, 4 nothing of its own.
//!
//! Tick: once the stack's clock (`m_stateStack.m_timer`, zeroed by the push) reaches `m_time` or the target is
//! gone (TargetGone: not valid, or not held and unseen for over 3 s) step 3 -- the end (SetActive(false)). Step 0:
//! unless the AI stays put (StayPut: a HOLD with flag 0x20/0x80 on top -- never, the target is the top --, a
//! sniper rifle, or, not a Navy SEAL, a region of kind 6 at its cell) and the target's place is on the AI maps,
//! a plan on its own stack -- func_005F0B30 (hidden from) while the target is held with an alert gathered
//! (`m_718 > 0`), else func_005F0990 (seen from), both (ai, pos, 5, 2, 2) -- and func_00572310 (m_718, m_71C
//! zeroed, m_730 invalid); then step 2. Step 2: back to 0 once `m_718 > 0` and 1.5 s in the step. Step 1 (a plan's
//! return): 2 once func_005629B0. Virtual14 (a sub-state on its own stack): over once the target is not valid.
//!
//! What the state asks of its AI is [`Host`]'s.

pub use crate::shotat::{AI_DONE, AI_RUNNING, Sub};

/// AttackTick's `s->m_time = 2.5f`
pub const TARGET_TIME: f32 = 2.5;
/// SightLost's 3 s
pub const SIGHT_LOST: f32 = 3.0;
/// step 2's wait before going for the target again
pub const AGAIN: f32 = 1.5;

/// What the target state reads of and does to its AI, in the game's order.
pub trait Host {
    /// m_stateStack.m_timer (the controller's stack's clock)
    fn stack_timer(&self) -> f32;
    /// func_0060A850(m_67c): the own target valid
    fn target_valid(&self) -> bool;
    /// TargetHeld: valid and its flags' 0x200 (m_6a8)
    fn target_held(&self) -> bool;
    /// CAiTarget::GetTimeSinceLastSighting (theMission's clock less m_time_lost_sight)
    fn since_sighting(&self) -> f32;
    /// the target's entity's m_posW (TargetPos: None with no entity)
    fn target_pos(&self) -> Option<[f32; 3]>;
    /// StayPut past HoldBrokenOf (the top is this state): func_00558F80 (the kit's sniper rifle), or not a Navy
    /// SEAL and func_00558FB0 (a region of kind 6 at its cell)
    fn stay_put(&mut self) -> Result<bool, String>;
    /// AiMaps.GetLocation(pos, loc)
    fn on_maps(&mut self, pos: [f32; 3]) -> Result<bool, String>;
    /// the controller's m_718 (the alert gathered by func_00572240)
    fn m718(&self) -> Result<f32, String>;
    /// func_005F0B30 (`hide`) or func_005F0990 (ai, pos, 5, 2, 2): the plan on this state's own stack; whether pushed
    fn push_plan(&mut self, hide: bool, pos: [f32; 3]) -> Result<bool, String>;
    /// func_00572310: m_718 = m_71C = 0, m_730 = CEntity::invalidId
    fn drop_alert(&mut self) -> Result<(), String>;
    /// func_005629B0 (the route free)
    fn path_free(&mut self) -> Result<bool, String>;
}

/// CAiSTarget's words (CAiState's that it uses).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct STarget {
    pub phase: u32,
    pub phase_time: f32,
    pub time: f32,
    pub active: bool,
}

impl STarget {
    /// The push's words after signal 0 (CAiState::Signal's Reset: phase 0, its clock 0; SetActive(true)), then
    /// AttackTick's `m_time = 2.5` and SetActive(true). OnSignal(0)'s SetAiMode(4) is the caller's (the controller's).
    pub fn begin() -> STarget {
        STarget { phase: 0, phase_time: 0.0, time: TARGET_TIME, active: true }
    }

    /// CAiState::UpdatePhase (also the plan's step for the state it covers)
    pub fn update_phase(&mut self, p: u32) {
        if p != self.phase {
            self.phase_time = 0.0;
            self.phase = p;
        }
    }

    fn result(&self) -> i32 {
        if self.active { AI_RUNNING } else { AI_DONE }
    }

    /// TargetGone: not valid, or neither held nor seen for 3 s.
    fn gone(h: &dyn Host) -> bool {
        if h.target_valid() { if h.target_held() { false } else { h.since_sighting() > SIGHT_LOST } } else { true }
    }

    /// CAiSTarget::Tick.
    pub fn tick(&mut self, h: &mut dyn Host) -> Result<i32, String> {
        let mut step = self.phase;
        if !(h.stack_timer() < self.time) || Self::gone(h) {
            step = 3;
        }
        match step {
            0 => {
                if !h.stay_put()? {
                    // TargetPos re-read at each use; GetLocation's of a null point is not met (a valid target has one)
                    let pos = h.target_pos().ok_or("CAiSTarget::Tick: the target's entity (TargetPos null)")?;
                    if h.on_maps(pos)? {
                        let alerted = h.target_held() && h.m718()? > 0.0;
                        h.push_plan(alerted, pos)?;
                        h.drop_alert()?;
                    }
                }
                step = 2;
            }
            2 => {
                if h.m718()? > 0.0 && self.phase_time >= AGAIN {
                    step = 0;
                }
            }
            1 => {
                if h.path_free()? {
                    step = 2;
                }
            }
            _ => {}
        }
        self.update_phase(step);
        if step == 3 {
            self.active = false;
        }
        Ok(self.result())
    }

    /// CAiSTarget::Virtual14 (a sub-state on its own stack): over once the target is not valid.
    pub fn sub_step(&mut self, valid: bool) -> i32 {
        if !valid {
            self.active = false;
        }
        self.result()
    }

    /// The stack's frame with this state on top (CAiStateStack::Tick): `sub` what its own stack did first. Answers
    /// whether it is to be popped (the caller pops: signal 1, nothing of its own, then signal 3 to the state under it);
    /// else its step clock has run by dT and the stack's clock is the host's to run.
    pub fn stack_tick(&mut self, sub: Sub, dt: f32, h: &mut dyn Host) -> Result<bool, String> {
        let r = if !self.active {
            AI_DONE
        } else if sub == Sub::Running {
            self.sub_step(h.target_valid())
        } else {
            self.tick(h)?
        };
        if r != AI_RUNNING {
            return Ok(true);
        }
        self.phase_time += dt;
        Ok(false)
    }
}
