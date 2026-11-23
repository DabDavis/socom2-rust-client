//! Lane aibody12: the reload state -- `CAiSReload` (ai/seal_airesponse.cpp: Tick OVL2 0x6085C0, Virtual14 0x608840,
//! OnSignal 0x6089E0 -- empty) -- and its push, CSealCtrlAi::AttackTick's (seal_ai.cpp 0x563E10): the magazine empty
//! with rounds left in the item, `PushAiState(AI_STATE_RELOAD, 0)` and SetActive(true) on the state pushed.
//!
//! Tick, step 0: the body's weapon down (SetWeaponState(2)), the AI's stance noted (m_stance), `Chance(0.1)` the shout
//! (flag 1, else cleared), `Chance(0.25)` a prone reload (flag 2, else cleared), then with the own target valid
//! func_005F0B30(ai, the target's m_posW, 5, -1, -1) -- the hide plan on its own stack -- and, pushed, flag 4; step 1.
//! Steps 1 and 2 are Virtual14's, which the stack also calls while the plan runs: step 1 the shout (PlayAiSound(68,
//! 1.0, AIE_NONE), flag 1 cleared), CZKit::Reload, the stance -- crouched from prone with flag 4
//! (ChangeStanceDelayed(PRONE, CROUCH, -1)), else from standing to crouched or (flag 2) prone -- and `m_time = 0.5`;
//! step 2 the wait run down by the stack's dT, then SetActive(false): popped.
//!
//! What the state asks of its AI is [`Host`]'s. Held by `tests/sreload_record.rs`.

pub use crate::shotat::{AI_DONE, AI_RUNNING, Sub};

/// The reload's wait (a function-local static, 0.5).
pub const RELOAD_WAIT: f32 = 0.5;

/// What the reload state reads of and does to its AI, in the game's order.
pub trait Host {
    /// CZSealBody::SetWeaponState(2) on the body
    fn weapon_down(&mut self) -> Result<(), String>;
    /// the controller's m_stance
    fn stance(&self) -> Result<i32, String>;
    /// Chance(odds): one draw on the game's stream, `0 + 1 * r <= odds`
    fn chance(&mut self, odds: f32) -> bool;
    /// func_0060A850(m_67c): the own target valid
    fn target_valid(&self) -> bool;
    /// the own target's entity's m_posW (None with no entity: the call passes a null point)
    fn target_pos(&self) -> Option<[f32; 3]>;
    /// func_005F0B30(ai, pos, 5, -1, -1): the hide plan on this state's own stack; whether pushed
    fn push_hide_plan(&mut self, pos: Option<[f32; 3]>) -> Result<bool, String>;
    /// PlayAiSound(68, 1.0, AIE_NONE)
    fn shout(&mut self) -> Result<(), String>;
    /// CZKit::Reload on the body's kit
    fn kit_reload(&mut self) -> Result<(), String>;
    /// ChangeStanceDelayed(from, to, -1): a draw for the delay when the AI stands (or was asked to stand) `from`
    fn change_stance_delayed(&mut self, from: i32, to: i32) -> Result<(), String>;
}

/// CAiSReload's words (CAiState's that it uses).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SReload {
    pub phase: u32,
    pub phase_time: f32,
    /// m_flags' bits 0-2 (the shout, prone, the plan pushed)
    pub flags: u32,
    /// m_stance (a signed byte widened)
    pub stance: i32,
    /// m_time: the wait's clock
    pub time: f32,
    pub active: bool,
}

impl SReload {
    /// The push's words after signal 0 (CAiState::Signal's Reset: phase 0, its clock 0, SetActive(true)); OnSignal(0)
    /// adds nothing; AttackTick's SetActive(true).
    pub fn begin() -> SReload {
        SReload { active: true, ..Default::default() }
    }

    fn update_phase(&mut self, p: u32) {
        if p != self.phase {
            self.phase_time = 0.0;
            self.phase = p;
        }
    }

    fn result(&self) -> i32 {
        if self.active { AI_RUNNING } else { AI_DONE }
    }

    fn set_flags(&mut self, set: u32, clear: u32) {
        self.flags &= !clear;
        self.flags |= set;
    }

    /// CAiSReload::Virtual14 (the sub-step; `dt` CAiState::m_dT, the stack's).
    pub fn virtual14(&mut self, dt: f32, h: &mut dyn Host) -> Result<i32, String> {
        let mut phase = self.phase;
        match phase {
            1 => {
                if self.flags & 1 != 0 {
                    h.shout()?;
                    self.set_flags(0, 1);
                }
                h.kit_reload()?;
                if self.flags & 4 != 0 {
                    h.change_stance_delayed(2, 1)?;
                } else {
                    h.change_stance_delayed(0, if self.flags & 2 != 0 { 2 } else { 1 })?;
                }
                self.time = RELOAD_WAIT;
                phase = 2;
            }
            2 => {
                self.time -= dt;
                if self.time <= 0.0 {
                    self.active = false;
                }
            }
            _ => {}
        }
        self.update_phase(phase);
        Ok(self.result())
    }

    /// CAiSReload::Tick.
    pub fn tick(&mut self, dt: f32, h: &mut dyn Host) -> Result<i32, String> {
        let mut phase = self.phase;
        match phase {
            0 => {
                h.weapon_down()?;
                self.stance = h.stance()?;
                if h.chance(0.1) {
                    self.set_flags(1, 0);
                } else {
                    self.set_flags(0, 1);
                }
                if h.chance(0.25) {
                    self.set_flags(2, 0);
                } else {
                    self.set_flags(0, 2);
                }
                if h.target_valid() && h.push_hide_plan(h.target_pos())? {
                    self.set_flags(4, 0);
                }
                phase = 1;
            }
            1 | 2 => {
                self.virtual14(dt, h)?;
                phase = self.phase;
            }
            _ => {}
        }
        self.update_phase(phase);
        Ok(self.result())
    }

    /// The stack's frame with this state on top (CAiStateStack::Tick): `sub` what its own stack did first -- running,
    /// Virtual14; else (none, or one finished this frame) the Tick. Whether it is to be popped (the caller pops); else
    /// its step clock has run by dT and the stack's clock is the host's to run.
    pub fn stack_tick(&mut self, sub: Sub, dt: f32, h: &mut dyn Host) -> Result<bool, String> {
        let r = if !self.active {
            AI_DONE
        } else if sub == Sub::Running {
            self.virtual14(dt, h)?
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

/// The AttackTick hint's choice -- CSealCtrlAi::ChooseWeapon (seal_ai.cpp, OVL2 0x563470) over the hint AttackTick
/// builds (mode 0, m_2 2, auto 1, burst 1, the range given: bit 8): of the items with a magazine holding rounds and not
/// a charge (151-153), thrown (121-128) or a launcher's round (142, 143, 171-179), the best score -- the accuracy at
/// the range (`GetWeaponAccuracy(w, range, false)`), docked 0.2 without full auto (m_maxfiremode under 3) and 0.2
/// without a burst (under 2), held to [0, 1] -- over -1, the walk stopping once a score reaches 1; the first of equal
/// scores kept. `items` each index's (id, max fire mode, the accuracy at the range, ItemHasAmmo); None a slot with no
/// weapon. The index chosen, or None (ChooseWeapon's false).
pub fn choose_weapon(items: &[Option<(u8, i32, f32, bool)>]) -> Option<usize> {
    let v: Vec<_> = items.iter().map(|x| x.map(|(a, b, c, d)| (a, b, c, d, 0.0))).collect();
    choose_weapon_hint(&v, 0)
}

/// (lane aibody16) ChooseWeapon over a range hint (`CAiWepHint(float range)`: m_2 2, auto 1, burst 1, bit 8) with its
/// m_mode -- AttackTick's 0, a Navy SEAL's SetTarget 1 under m_aibit16 without 17 (seal_ai.cpp 0x566540). HintScore in
/// ChooseWeapon's order, each only while the score is above 0: m_mode (mode 1: 0.2 off a weapon whose sound radius,
/// func_00563BC0's m_soundradius, is not under 100), m_auto (0.2 off without full auto), m_burst (0.2 off without a
/// burst), then m_2 (non-zero) docking by m_mode again with `good` false (mode 1: 0.2 off every weapon). `items` each
/// index's (id, max fire mode, the accuracy at the range, ItemHasAmmo, m_soundradius).
pub fn choose_weapon_hint(items: &[Option<(u8, i32, f32, bool, f32)>], mode: u32) -> Option<usize> {
    let hint = |score: &mut f32, mode: u32, good: bool| match mode {
        1 => *score -= if good { 0.0 } else { 0.2 },
        2 => *score -= if good { 1.0 } else { 0.0 },
        3 => *score -= if good { 0.0 } else { 1.0 },
        _ => {}
    };
    let mut top = -1.0f32;
    let mut best = None;
    for (i, it) in items.iter().enumerate() {
        if !(top < 1.0) {
            break;
        }
        let Some((id, max_mode, acc, ammo, sound)) = *it else { continue };
        if !ammo || matches!(id, 151..=153 | 121..=128 | 142 | 143 | 171..=179) {
            continue;
        }
        let mut score = acc;
        if !(score <= 0.0) && mode != 0 {
            hint(&mut score, mode, sound < 100.0);
        }
        // m_auto 1
        if !(score <= 0.0) {
            hint(&mut score, 1, max_mode >= 3);
        }
        // m_burst 1
        if !(score <= 0.0) {
            hint(&mut score, 1, max_mode >= 2);
        }
        // m_2 2: HintScore(score, m_mode, false)
        if !(score <= 0.0) {
            hint(&mut score, mode, false);
        }
        score = score.clamp(0.0, 1.0);
        if !(score <= top) {
            top = score;
            best = Some(i);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (lane aibody16) the Navy hint's mode 1 against AttackTick's mode 0 (the control): a quiet weapon (sound radius
    /// under 100) loses only the m_2 dock (0.2), a loud one 0.4 -- so at equal accuracy the quiet one wins under mode 1
    /// and the first under mode 0.
    #[test]
    fn hint_mode_1() {
        let items = [Some((62u8, 3, 1.0f32, true, 400.0f32)), Some((16u8, 3, 1.0f32, true, 50.0f32))];
        assert_eq!(choose_weapon_hint(&items, 0), Some(0));
        assert_eq!(choose_weapon_hint(&items, 1), Some(1));
        // a thrown item and an empty one never taken
        let items = [Some((121u8, 3, 1.0f32, true, 0.0f32)), Some((16u8, 1, 0.5f32, false, 0.0f32)), Some((62u8, 1, 0.5f32, true, 400.0f32))];
        // 62: 0.5 - 0.2 (loud) - 0.2 (no auto) - 0.2 (no burst: the score under 0, m_2 skipped) held to 0, still over -1
        assert_eq!(choose_weapon_hint(&items, 1), Some(2));
        assert_eq!(choose_weapon(&[Some((62, 3, 0.7, true))]), Some(0));
    }

    struct H {
        draws: Vec<i32>,
        log: Vec<String>,
        valid: bool,
    }
    impl Host for H {
        fn weapon_down(&mut self) -> Result<(), String> {
            self.log.push("ws2".into());
            Ok(())
        }
        fn stance(&self) -> Result<i32, String> {
            Ok(1)
        }
        fn chance(&mut self, odds: f32) -> bool {
            let r = self.draws.remove(0);
            4.656_613e-10f32 * r as f32 <= odds
        }
        fn target_valid(&self) -> bool {
            self.valid
        }
        fn target_pos(&self) -> Option<[f32; 3]> {
            Some([0.0; 3])
        }
        fn push_hide_plan(&mut self, _: Option<[f32; 3]>) -> Result<bool, String> {
            self.log.push("plan".into());
            Ok(true)
        }
        fn shout(&mut self) -> Result<(), String> {
            self.log.push("shout".into());
            Ok(())
        }
        fn kit_reload(&mut self) -> Result<(), String> {
            self.log.push("reload".into());
            Ok(())
        }
        fn change_stance_delayed(&mut self, from: i32, to: i32) -> Result<(), String> {
            self.log.push(format!("csd {from} {to}"));
            Ok(())
        }
    }

    #[test]
    fn reload_runs_its_wait() {
        let mut h = H { draws: vec![0, i32::MAX], log: vec![], valid: true };
        let mut s = SReload::begin();
        assert!(!s.stack_tick(Sub::None, 0.03, &mut h).unwrap());
        assert_eq!(s.flags, 1 | 4);
        assert!(!s.stack_tick(Sub::Running, 0.03, &mut h).unwrap());
        assert_eq!(h.log, ["ws2", "plan", "shout", "reload", "csd 2 1"]);
        let mut n = 0;
        while !s.stack_tick(Sub::Running, 0.025, &mut h).unwrap() {
            n += 1;
        }
        assert_eq!(n, 19, "0.5 s at 0.025: the 20th run ends it");
    }

    #[test]
    fn choose_skips_thrown_and_prefers_auto() {
        let items = [Some((121, 0, 1.0, true)), Some((11, 1, 0.9, true)), Some((1, 3, 0.9, true))];
        assert_eq!(choose_weapon(&items), Some(2));
        assert_eq!(choose_weapon(&[Some((1, 3, 0.5, false))]), None);
    }
}
