//! Lane aistate: the AI's alertness (CSealCtrlAi's `m_aware`, a CAiDecay) and its run-down in
//! CSealCtrlAi::Tick (seal_ai.cpp 0x56FD00): `m_awareTimer` counted down, firing
//! `SetAiAware(m_awarePending, 0, 0)` when it runs out, then `DecayTick(&m_aware, m_aiParams.aware_decay,
//! dT)` and `Saturate01(&m_aware.m_value)`. The rate is the SEAL's AI params: the vehicles.rdr entry's
//! `ai_params` merged over the character type's (character.rdr, `ai_params { sensors { aware_decay } }`,
//! stored `-fabsf`) -- InitAiBrain's `m_aiParams.Merge(m_aiParams, type->m_aiParams)`; m51's Navy SEALs
//! -0.15, its terrorists -0.25, the informant -0.5.
//!
//! The decays are LINEAR (CAiDecay's constructor; nothing in the decomp makes one exponential):
//! `v + (-rate dT)(g - v)`, snapped to the goal within max(step, 0.005). The exponential arm (func_005551C0:
//! `g + (v - g) expf(rate dT)`, snapped within 0.005) is written for completeness.

/// The bands' tops (OVL2 data 0x65C700) and floors (0x65C6E0).
pub const TOPS: [f32; 5] = [0.05, 0.4, 0.6, 0.8, 1.0];
pub const FLOORS: [f32; 5] = [0.0, 0.05, 0.4, 0.6, 0.8];
/// AI_AWARE
pub const UNAWARE: u8 = 0;
pub const GENERAL: u8 = 2;
pub const DIRECTION: u8 = 3;
pub const SPECIFIC: u8 = 4;

/// The SEAL's m_aiParams: its vehicles.rdr entry's `ai_params` (LoadVehicle's copy) merged over its
/// character type's (InitAiBrain's Merge). `None`: the type is not in character.rdr. A Navy SEAL's custom type
/// (CreateCustomCharTypes) copies its base's params, so the entry's own `character` gives the same.
pub fn params(entry: &crate::mstart::Entry, chars: &gamez::chars::Characters) -> Option<gamez::chars::AiParams> {
    let t = chars.find(&entry.character)?;
    Some(gamez::chars::AiParams::merge(&entry.ai_params, &chars.types[t].ai_params))
}

/// [`params`]' aware_decay.
pub fn rate(entry: &crate::mstart::Entry, chars: &gamez::chars::Characters) -> Option<f32> {
    params(entry, chars).map(|p| p.aware_decay)
}

/// `_close_enough<f>`: `d >= -eps && d <= eps`.
fn close(a: f32, b: f32, eps: f32) -> bool {
    let d = a - b;
    d >= -eps && d <= eps
}

/// `_saturate`.
fn saturate(v: f32, lo: f32, hi: f32) -> f32 {
    if v > hi {
        hi
    } else if v < lo {
        lo
    } else {
        v
    }
}

/// func_00560AC0 / GetAiAware: the band a value lies in (the last for any above).
pub fn band(x: f32) -> u8 {
    (0..5).find(|&i| x < TOPS[i]).map_or(4, |i| i as u8)
}

/// CAiDecay: a value eased toward its goal.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Decay {
    pub value: f32,
    pub goal: f32,
    pub exponential: bool,
}

impl Decay {
    /// seal_ai.cpp's DecayTick (inline in Tick): nothing when at the goal.
    pub fn tick(&mut self, rate: f32, dt: f32) {
        const EPS: f32 = 0.005;
        if self.goal == self.value {
            return;
        }
        if self.exponential {
            let g = self.goal;
            self.value = g + (self.value - g) * (rate * dt).exp();
            if close(self.value, g, EPS) {
                self.value = self.goal;
            }
        } else {
            let step = -rate * dt;
            self.value += step * (self.goal - self.value);
            if close(self.value, self.goal, if step > EPS { step } else { EPS }) {
                self.value = self.goal;
            }
        }
    }
}

/// The controller's alertness words.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Aware {
    pub decay: Decay,
    /// m_awareTimer, m_awarePending
    pub timer: f32,
    pub pending: u8,
    /// m_5c4 (the band the value left at SetAiAware(float, 1)) and m_5c8 (cleared on a change of band)
    pub m_5c4: u8,
    pub m_5c8: f32,
}

/// What SetAiAware's guards read.
#[derive(Clone, Copy, Debug)]
pub struct Who {
    /// IsSleeping() && IsAiBit15(): the call does nothing
    pub asleep15: bool,
    pub alive: bool,
}

impl Aware {
    /// GetAiAware.
    pub fn band(&self) -> u8 {
        band(self.decay.value)
    }

    /// SetAiAware(float value, flags) (OVL2 0x5612F0): 1 the value, 2 the goal, 4 the goal added first;
    /// each saturated to [0, 1]; a change of band clears m_5c8; at GENERAL or above the goal is kept at
    /// least GENERAL's floor.
    pub fn set_value(&mut self, who: Who, value: f32, flags: u32) {
        if who.asleep15 {
            return;
        }
        let old = self.band();
        let value = if who.alive { value } else { 0.0 };
        if flags & 1 != 0 {
            let v = saturate(if flags & 4 != 0 { value + self.decay.goal } else { value }, 0.0, 1.0);
            self.m_5c4 = self.band();
            self.decay.value = v;
        }
        if flags & 2 != 0 {
            let v = saturate(if flags & 4 != 0 { value + self.decay.goal } else { value }, 0.0, 1.0);
            self.decay.goal = v;
        }
        let now = self.band();
        if old != now {
            self.m_5c8 = 0.0;
        }
        if now >= GENERAL && self.decay.goal < TOPS[GENERAL as usize] {
            self.decay.goal = FLOORS[GENERAL as usize];
        }
    }

    /// SetAiAware(AI_AWARE, pos, time) (OVL2 0x561110) for the calls with no point (the timer's own:
    /// `(pending, 0, 0.0)`): a positive time (not a Navy SEAL) waits; otherwise the value raised to the band's top
    /// less a thousandth and nothing waits. Lane aistate2: a -1 time for GENERAL or above returns at once when that
    /// band is already pending, else takes `delay` -- data_0064FE60[data_0066AFD8][5], the difficulty's
    /// (`Consts::aware_delay`; `None`: not read -- refused). The point's event (SetAiEvent) is the caller's.
    pub fn set_band(&mut self, who: Who, aware: u8, mut time: f32, navyseal: bool, delay: Option<f32>) -> Result<(), &'static str> {
        if who.asleep15 {
            return Ok(());
        }
        let aware = if who.alive { aware } else { UNAWARE };
        if time == -1.0 && aware >= GENERAL {
            if self.pending == aware {
                return Ok(());
            }
            time = delay.ok_or("SetAiAware: the -1 time's delay (data_0064FE60) not read")?;
        }
        let level = TOPS[aware as usize] - 0.001;
        if time > 0.0 && !navyseal {
            self.timer = time;
            self.pending = aware;
            return Ok(());
        }
        if level > self.decay.value {
            self.set_value(who, level, 1);
        }
        self.timer = 0.0;
        self.pending = UNAWARE;
        Ok(())
    }

    /// Tick's part: the timer, the decay at `rate` (m_aiParams.aware_decay), Saturate01.
    pub fn tick(&mut self, who: Who, rate: f32, dt: f32, navyseal: bool) {
        if !(self.timer <= 0.0) {
            self.timer -= dt;
            if self.timer <= 0.0 {
                // time 0: never the refused arm
                let _ = self.set_band(who, self.pending, 0.0, navyseal, None);
            }
        }
        self.decay.tick(rate, dt);
        self.decay.value = saturate(self.decay.value, 0.0, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linear_snaps_within_step() {
        let mut d = Decay { value: 0.6, goal: 0.4, exponential: false };
        let dt = 1.0 / 60.0;
        let mut n = 0;
        while d.value != d.goal {
            d.tick(-0.25, dt);
            n += 1;
            assert!(n < 100_000);
        }
        assert!(n > 100);
    }

    #[test]
    fn timer_fires_band() {
        let who = Who { asleep15: false, alive: true };
        let mut a = Aware::default();
        a.set_band(who, SPECIFIC, 0.5, false, None).unwrap();
        assert_eq!(a.decay.value, 0.0);
        a.tick(who, -0.25, 0.3, false);
        assert_eq!(a.decay.value, 0.0);
        a.tick(who, -0.25, 0.3, false);
        // raised to 0.999 at once, then the decay toward the goal (GENERAL's floor kept)
        assert_eq!(a.decay.goal, FLOORS[2]);
        assert!(a.decay.value < 0.999 && a.decay.value > 0.9);
        assert_eq!(a.pending, UNAWARE);
    }

    #[test]
    fn minus_one_takes_the_difficulty_delay() {
        let who = Who { asleep15: false, alive: true };
        let mut a = Aware::default();
        // no table: refused
        assert!(a.set_band(who, SPECIFIC, -1.0, false, None).is_err());
        a.set_band(who, SPECIFIC, -1.0, false, Some(0.75)).unwrap();
        assert_eq!((a.timer, a.pending), (0.75, SPECIFIC));
        // the same band pending: returns at once (the timer kept)
        a.timer = 0.5;
        a.set_band(who, SPECIFIC, -1.0, false, Some(0.75)).unwrap();
        assert_eq!(a.timer, 0.5);
        // below GENERAL the -1 is a time not above 0: raised at once
        let mut b = Aware::default();
        b.set_band(who, 1, -1.0, false, None).unwrap();
        assert_eq!(b.timer, 0.0);
        // a Navy SEAL never waits
        let mut n = Aware::default();
        n.set_band(who, SPECIFIC, -1.0, true, Some(0.75)).unwrap();
        assert_eq!(n.timer, 0.0);
        assert_eq!(n.decay.value, TOPS[SPECIFIC as usize] - 0.001);
    }
}
