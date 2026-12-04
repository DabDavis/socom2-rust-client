//! (lane n37) The app camera's shake (camera.cpp: `CAppCamera::BeginShake`, `TickCameraWiggle`, `StopShake`): a fire
//! of the player's primary or secondary (CZKit::Fire, its weapon's TargetMods for the stance: `m_socom2_4c..68`)
//! begins or strengthens it, the camera's tick (appCamera_tick, 12.0) decays it a step a frame, and its end puts the
//! angles back to a random quarter -- two draws on the game's one stream at each begin that restarts it and two at
//! each end. The screen offsets it writes (SetScreenOffsetX/Y) are not modelled: only its state and its draws.
//!
//! The statics (`data_003DE220..260`, `data_00416018..28`) start as StopShake leaves them: CAppCamera's constructor
//! and CHUD::ReInit_Init call it before a mission's first frame.

/// The shake's statics.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shake {
    /// `data_003DE228`, `data_003DE230`: the rates (degrees a second).
    pub rate: [f32; 2],
    /// `data_003DE238`, `data_003DE250`: the base amplitudes; `data_003DE240`, `data_003DE258`: their random parts.
    pub base: [f32; 2],
    pub rand: [f32; 2],
    /// `data_003DE248`, `data_003DE260`: each amplitude's decrease a tick.
    pub decay: [f32; 2],
    /// `data_003DE220`, `data_00416018`: the angles.
    pub angle: [f32; 2],
    /// `data_00416020`, `data_00416028`: the running amplitudes.
    pub amp: [f32; 2],
    /// `m_wiggle_echo`.
    pub echo: bool,
}

impl Shake {
    /// The state StopShake leaves, its two draws already taken (`angle` as they set it).
    pub fn stopped(angle: [f32; 2]) -> Shake {
        Shake { rate: [-1.0; 2], base: [-1.0; 2], rand: [-1.0; 2], decay: [-1.0; 2], angle, amp: [0.0; 2], echo: false }
    }

    /// `CAppCamera::StopShake`: the parameters forgotten, the angles a random quarter (two draws), no amplitude.
    pub fn stop(&mut self, rand: &mut dyn FnMut() -> i32) {
        let x = if rand() % 2 != 0 { 90.0 } else { 270.0 };
        let y = if rand() % 2 != 0 { 0.0 } else { 180.0 };
        *self = Shake::stopped([x, y]);
    }

    /// `CAppCamera::BeginShake(xAmp, xAmpRand, xDecay, xRate, yAmp, yAmpRand, yDecay, yRate)` -- `m` as the TargetMods
    /// hold them (`ui::equip::TargetMods::shake`).
    pub fn begin(&mut self, m: [f32; 8], rand: &mut dyn FnMut() -> i32) {
        let [x_amp, x_rand, x_decay, x_rate, y_amp, y_rand, y_decay, y_rate] = m;
        self.rate[0] = if x_rate > self.rate[0] { x_rate } else { self.rate[0] };
        self.rate[1] = if y_rate > self.rate[1] { y_rate } else { self.rate[1] };
        let restart = x_amp > self.amp[0] && y_amp > self.amp[1];
        if x_amp > self.amp[0] {
            self.base[0] = x_amp;
        }
        self.rand[0] = x_rand;
        self.decay[0] = if x_decay > self.decay[0] { x_decay } else { self.decay[0] };
        if y_amp > self.amp[1] {
            self.base[1] = y_amp;
        }
        self.rand[1] = y_rand;
        self.decay[1] = if y_decay > self.decay[1] { y_decay } else { self.decay[1] };
        if restart {
            for k in 0..2 {
                let mut amp = self.base[k];
                amp += self.rand[k] * (0.01 * (rand() % 100) as f32);
                if amp > self.amp[k] {
                    self.amp[k] = amp;
                }
            }
            self.echo = true;
        }
    }

    /// `CAppCamera::TickCameraWiggle(dT)` (the camera's tick, while the wiggle echoes): the angles on, each amplitude
    /// down by its decrease (not by dT), StopShake once both are 0. Answers whether it ran.
    pub fn tick(&mut self, dt: f32, rand: &mut dyn FnMut() -> i32) -> bool {
        if !self.echo {
            return false;
        }
        for k in 0..2 {
            self.angle[k] += dt * self.rate[k];
            if self.angle[k] > 360.0 {
                self.angle[k] -= 360.0;
            }
        }
        for k in 0..2 {
            self.amp[k] -= self.decay[k];
            if self.amp[k] < 0.0 {
                self.amp[k] = 0.0;
            }
        }
        if self.amp[0] == 0.0 && self.amp[1] == 0.0 {
            self.stop(rand);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shake begun from rest restarts (two draws), decays a step a tick and stops after ceil(amp / decay) ticks
    /// (two draws more); a second begin while it runs below the running amplitude draws nothing.
    #[test]
    fn begin_decay_stop() {
        let mut n = 0;
        let mut r = || {
            n += 1;
            50
        };
        let mut s = Shake::stopped([90.0, 0.0]);
        s.begin([2.0, 1.0, 2.0, 2000.0, 1.0, 1.0, 2.0, 250.0], &mut r);
        assert!(s.echo);
        assert_eq!(s.amp, [2.5, 1.5]);
        s.begin([2.0, 1.0, 2.0, 2000.0, 1.0, 1.0, 2.0, 250.0], &mut r);
        assert!(s.tick(1.0 / 60.0, &mut r));
        assert_eq!(s.amp, [0.5, 0.0]);
        assert!(s.tick(1.0 / 60.0, &mut r));
        assert!(!s.echo);
        assert!(!s.tick(1.0 / 60.0, &mut r));
        drop(r);
        assert_eq!(n, 4);
    }
}
