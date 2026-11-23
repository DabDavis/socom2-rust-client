//! (lane ai31) CMission's fade to the mission's end, offline (fts_mission.cpp: `FadeToEndMission` and the
//! "MissionFadeToEnd" task's `FadeToEndMissionTick`): the death camera's state 6 asks it (`deathcam::Ev::
//! FadeToEndMission(deathEndFadeTime)`, counter 0) once its flashes are done. After the time a black flash (0.8 s
//! out, 5 s held, 0.8 s in: CHUD::Flash) and 1.1 s later `SetDelayEndMission(false)` and `EndMission()` -- the
//! exit screen (dlgExitState). With a counter above 0 a half-second flash first, every 5 s, counted down.

/// What a tick asks of the HUD and the mission.
#[derive(Clone, Debug, PartialEq)]
pub enum Ev {
    /// `CHUD::Flash(a, black, out, faded, in)`
    Flash { a: f32, out: f32, faded: f32, fade_in: f32 },
    /// `SetDelayEndMission(false); EndMission()`: the task done
    EndMission,
}

/// `m_FadingToEndMission`, `m_fade_counter`, `m_next_fade_time`; the task scheduled while `fading` and not done.
#[derive(Clone, Debug, Default)]
pub struct EndFade {
    pub fading: bool,
    pub counter: i32,
    pub next: f32,
    /// the task removed (its tick returned true)
    pub done: bool,
}

impl EndFade {
    /// `FadeToEndMission(time, counter)` offline: begun (the task added, `m_DelayEndMission` set), or brought nearer.
    pub fn start(&mut self, time: f32, counter: i32) {
        if !self.fading {
            self.fading = true;
            self.counter = counter;
            self.next = time;
        } else {
            if time < self.next {
                self.next = time;
            }
            if counter < self.counter {
                self.counter = counter;
            }
        }
    }

    /// The task's tick (`FadeToEndMissionTick`); nothing once done or before it is begun.
    pub fn tick(&mut self, dt: f32) -> Option<Ev> {
        if !self.fading || self.done || self.next <= 0.0 {
            return None;
        }
        self.next -= dt;
        if self.next > 0.0 {
            return None;
        }
        let ev = if self.counter > 0 {
            self.next = 5.0;
            Ev::Flash { a: 0.0, out: 0.5, faded: 0.5, fade_in: 0.5 }
        } else if self.counter == 0 {
            self.next = 1.1;
            Ev::Flash { a: 0.0, out: 0.8, faded: 5.0, fade_in: 0.8 }
        } else {
            self.done = true;
            return Some(Ev::EndMission);
        };
        self.counter -= 1;
        Some(ev)
    }
}
