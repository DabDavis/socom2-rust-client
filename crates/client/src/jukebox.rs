//! The music's jukebox (lane M11): `CSndJukebox::Tick` (gamez/zsnd/zsnd_jukebox.cpp) as far as its
//! rand draws go -- `PlayRandom` draws once each call, whether or not a playlist answers, so the
//! stream's count depends on how often Tick, PlayQueued and Play reach it. Modelled with nothing
//! playing (no `m_sequence`, no `m_instance`): a branch that would start a sound or a sequence is
//! refused, and so is a pick: PlayRandom's `sum > r` reads the playlist's weights and the draw's
//! value, whose place among the frame's other draws (the AI's, before the wind) is not known here.
//! The weights' sum is fed ([`Jukebox::weight_sum`]): every record so far was made by a port whose
//! vector<float> push_back stored 0 (decomp ef48ecbd8 fixed it: a const-reference cast bound to a
//! converted temporary), so its weights were all zero and no pick ever happened -- two draws a tick.

/// The jukebox's statics (`CSndJukebox`): stopped, the intensity's mode, the current mode, the
/// queued mode and sound, the mode-changed flag, what plays, the playlists' weights' sizes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Jukebox {
    pub stopped: bool,
    pub mode: i8,
    pub current: i8,
    pub queued_mode: i8,
    pub queued: i32,
    pub changed: bool,
    pub sequence: u32,
    pub instance: u32,
    pub weights: [u32; 4],
    /// The playlists' weights summed (fed: 0.0 for the records made before decomp ef48ecbd8).
    pub weight_sum: [f32; 4],
}

impl Jukebox {
    /// `PlayRandom(mode)`: one draw, then the mode's weights walked for the pick.
    fn play_random(&mut self, mode: i8, draws: &mut u32) -> Result<(), String> {
        *draws += 1;
        let m = mode as usize;
        // `sum > r` for some weight: r is in [0, 1), so weights summing to 0 never pick
        if self.weights.get(m).copied().unwrap_or(0) != 0 && self.weight_sum.get(m).copied().unwrap_or(0.0) > 0.0 {
            return Err(format!("PlayRandom({mode}) over weights summing to {} (the pick reads the draw's value)", self.weight_sum[m]));
        }
        Ok(())
    }

    /// `FadeOut`: what plays faded (nothing here).
    fn fade_out(&mut self) {}

    fn clear_queue(&mut self) {
        self.queued = 0;
        self.queued_mode = -1;
    }

    /// `Play(mode, sound)`.
    fn play(&mut self, m: i8, draws: &mut u32) -> Result<(), String> {
        if self.current < m {
            self.fade_out();
        }
        if self.sequence != 0 || self.instance != 0 {
            return Err("Play while music plays".into());
        }
        match m {
            0 => {
                if self.current < 0 {
                    self.play_random(0, draws)?;
                }
            }
            1 => {
                if self.current <= 0 {
                    return Err("Play(1): a sound would play".into());
                }
            }
            2 => {
                if self.current < 2 {
                    self.play_random(self.mode, draws)?;
                }
            }
            3 => return Err("Play(3): a sound would play".into()),
            _ => {}
        }
        Ok(())
    }

    /// `PlayQueued`.
    fn play_queued(&mut self, draws: &mut u32) -> Result<(), String> {
        if self.queued_mode > 2 {
            self.play(self.queued_mode, draws)?;
            self.clear_queue();
        } else if self.mode > 0 {
            self.play(2, draws)?;
        } else if self.queued_mode > 0 {
            if self.queued_mode != 2 {
                self.fade_out();
                self.play(self.queued_mode, draws)?;
                self.clear_queue();
            } else {
                self.clear_queue();
            }
        } else if self.mode == 0 {
            self.fade_out();
            self.play(0, draws)?;
        }
        Ok(())
    }

    /// `Tick(dT)`: the draws it made.
    pub fn tick(&mut self) -> Result<u32, String> {
        let mut draws = 0;
        if self.stopped {
            return Ok(0);
        }
        if self.sequence != 0 {
            return Err("a sequence plays (its Tick not modelled)".into());
        } else if self.instance != 0 {
            return Err("an instance plays (IsPlaying not modelled)".into());
        } else {
            self.current = -1;
            self.play_queued(&mut draws)?;
        }
        if self.current == 1 && self.mode != 0 {
            self.play_queued(&mut draws)?;
        }
        if (self.current == -1 || self.current == 0 || (self.current == 2 && self.changed)) && self.mode != 0 {
            self.play_queued(&mut draws)?;
            self.changed = false;
        } else if (self.current == 2 || self.current == -1) && self.mode == 0 {
            self.fade_out();
            self.play_queued(&mut draws)?;
        }
        Ok(draws)
    }
}
