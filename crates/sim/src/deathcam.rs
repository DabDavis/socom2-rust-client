//! The death camera's state machine offline (lane combat5): `CAppCamera::UpdateDeathCamState` (Apps/FTS/camera.cpp,
//! OVL1; SOCOM 1's with SOCOM II's flashes, pipe blends and heartbeats) and `GetDeadCamPoints`' turn of the look
//! (the static `DeltaRot` / `DeltaAim`, data_00416208 / 10). The tether asks it once the followed player's top
//! blend or the SEAL is in state 8 (`GetTetherCamPoints`: SetDeathState(1), the time cleared); state 1 then takes
//! the killer (the killed SEAL's `m_lastHitBy`, a SEAL) and, offline, goes to 2 with 2.5 s on its timer and the
//! mission's frame counter held (`m_fcHold`). State 2 with a killer: a black flash and pipe blend 1, then blend
//! 0 and the camera follows the killer (4) for 3 s plus the fade-in; then a flash, blend 3, the camera back on
//! the killed SEAL's `spinelo` (6) and the fast heartbeat; state 6's four flashes (the med and slow heartbeats,
//! blends 5 and 7) and FadeToEndMission(deathEndFadeTime). Without a killer: 5 s at 6 and blend 3.
//!
//! What it changes outside itself comes back as [`Ev`] (the HUD's Flash, the pipe's blend, Follow, the sounds,
//! the rumble, the end of the mission, the head turned); the caller does each. (lane n36) Online (`theNetwork.m_9`,
//! [`DcIn::online`]): state 1 goes to 3 (another SEAL killed it: the killer watched -- [`DeathCam::look_watch`], the
//! point raised and pushed out and the aim eased onto the killer in the camera's tick) or 6, with no timer, flash, pipe
//! blend, end fade or head turn; a camera following a SEAL not a player's is 7. Refused (never guessed): online state
//! 7's ease (`m_44`, the camera's tick) and the button that ends the mission early (func_002C64E0). The player's stick taking the camera over (state 7:
//! the turn and pitch throttles of the camera's own player controller, [`DcIn::stick`]) is offline's (lane pplayer16).

/// The camera's statics (camera.cpp's externs, OVL1 data).
#[derive(Clone, Copy, Debug)]
pub struct DeathK {
    pub flash_out1: f32,
    pub flash_held1: f32,
    pub flash_in1: f32,
    pub flash_out2: f32,
    pub flash_held2: f32,
    pub flash_in2: f32,
    pub end_fade: f32,
}

impl DeathK {
    /// From the decrypted OVL1 image (deathFlashOut1 .. deathEndFadeTime at 0x3DE290, 8 apart).
    pub fn read(ftscore: &impl Fn(u32) -> Option<f32>) -> Option<DeathK> {
        let f = |i: u32| ftscore(0x3DE290 + 8 * i);
        Some(DeathK {
            flash_out1: f(0)?,
            flash_held1: f(1)?,
            flash_in1: f(2)?,
            flash_out2: f(3)?,
            flash_held2: f(4)?,
            flash_in2: f(5)?,
            end_fade: f(6)?,
        })
    }
}

/// CAppCamera's death fields (0x142-0x184), the SEALs by id.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeathCam {
    pub state: u8,
    pub time: f32,
    pub timer: f32,
    pub flashcounter: i32,
    pub fade_out: f32,
    pub faded: f32,
    pub fade_in: f32,
    pub next_rumble_time: f32,
    pub next_rumble_time_scaler: f32,
    pub rumble_counter: i32,
    pub rumble_timer: f32,
    pub rumble_time: f32,
    pub rumble_time_scaler: f32,
    pub rumble_power: f32,
    pub rumble_power_scaler: f32,
    pub allow_control: bool,
    pub auto: bool,
    pub killed: Option<u32>,
    pub killer: Option<u32>,
    /// DeltaRot / DeltaAim (data_00416208 / 10): ResetDeathCam's 0.
    pub delta_rot: f32,
    pub delta_aim: f32,
}

/// What a tick reads.
#[derive(Clone, Copy, Debug, Default)]
pub struct DcIn {
    /// m_bc: the SEAL the camera follows (id) and its m_state.
    pub bc: Option<u32>,
    pub bc_state: i32,
    /// state 1: the followed SEAL's m_lastHitBy, when that entity is a SEAL.
    pub last_hit_by: Option<u32>,
    /// whether the killed SEAL has a controller (the rumble's).
    pub controller: bool,
    /// the camera's controller's turn and pitch throttles when it is a player's (else zero).
    pub stick: [f32; 2],
    /// the killed SEAL's m_fwdlook.vec.x (the head turned while the camera watches it).
    pub fwdlook_x: f32,
    /// (lane n36) `theNetwork.m_9`: a network game (state 1 goes to 3 or 6, no timer, flash, blend, end fade or head turn).
    pub online: bool,
    /// (lane n36) whether m_bc is a player's SEAL (online, a camera following another SEAL is state 7).
    pub bc_is_player: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ev {
    /// theHUD->Flash(a, black, out, faded, in)
    Flash { a: f32, out: f32, faded: f32, fade_in: f32 },
    /// DeathPipeBlend(kind): the pipe's overlay blend
    PipeBlend(i32),
    /// Follow(seal, part)
    Follow { id: u32, part: Option<&'static str> },
    /// the heartbeat (0 fast, 1 medium, 2 slow): the last one stopped first
    Heart(u8),
    /// theMission.FadeToEndMission(time, 0)
    FadeToEndMission(f32),
    /// theMission.m_fcHold
    FcHold(bool),
    /// SetLowRumbleTime(time, power) on the killed SEAL's controller
    Rumble { time: f32, power: f32 },
    /// func_00594600(controller, dT, dir): the killed SEAL's head turned
    HeadTurn(f32),
}

impl DeathCam {
    /// (lane pplayer16) `CAppCamera::ResetDeathCam` (camera.cpp: the constructor's and the mission's): no death state,
    /// the automatic death camera on (`m_auto_death_cam` 1: cb-die-1's / p12-lift-1's `[cb] Dc` lines' `au 1`), the
    /// time and the turns nothing; the other fields as the camera's other writers leave them (unread until written).
    pub fn reset() -> DeathCam {
        let mut c = DeathCam::default();
        c.reset_death_cam();
        c
    }

    /// (lane pplayer16) `ResetDeathCam` on a camera that ran (EndMission's): the state, the automatic camera, the time
    /// and the turns; the flash's, the timer's and the rumble's words kept as they were (`[cb] Dc`'s after EndMission).
    pub fn reset_death_cam(&mut self) {
        self.state = 0;
        self.auto = true;
        self.time = 0.0;
        self.delta_rot = 0.0;
        self.delta_aim = 0.0;
    }

    /// SetDeathState(1) offline: the state and the time.
    pub fn start(&mut self) {
        self.state = 1;
        self.time = 0.0;
    }

    fn flash(&mut self, ev: &mut Vec<Ev>, out: f32, faded: f32, fade_in: f32, rumble: f32) {
        self.flashcounter += 1;
        self.fade_out = out;
        self.faded = faded;
        self.fade_in = fade_in;
        self.timer = self.fade_out + 0.5 * self.faded;
        ev.push(Ev::Flash { a: 0.0, out: self.fade_out, faded: self.faded, fade_in: self.fade_in });
        self.rumble_timer = rumble * self.fade_out;
    }

    /// Follow's last two stores (camera.cpp): the death camera's turns put back (DeltaRot, DeltaAim).
    fn followed(&mut self) {
        self.delta_rot = 0.0;
        self.delta_aim = 0.0;
    }

    /// UpdateDeathCamState offline.
    pub fn update(&mut self, k: &DeathK, i: &DcIn, dt: f32) -> Result<Vec<Ev>, &'static str> {
        let mut ev = vec![];
        self.time += dt;
        if self.state == 1 {
            self.rumble_counter = 0;
            self.rumble_timer = -1.0;
            self.next_rumble_time = -1.0;
            self.next_rumble_time_scaler = 1.15;
            self.rumble_time = 0.2;
            self.rumble_time_scaler = 1.075;
            self.rumble_power = 180.0;
            self.rumble_power_scaler = 0.9;
            self.allow_control = true;
            self.flashcounter = 0;
            self.killed = i.bc;
            if i.bc.is_some() {
                self.killer = i.last_hit_by;
            }
            if i.online {
                // (lane n36) the killer watched (3) when another SEAL killed it, else the slow spin (6); no timer
                self.state = if self.killer.is_some() && self.killer != self.killed { 3 } else { 6 };
            } else {
                self.flashcounter = 0;
                self.next_rumble_time = 1.0;
                self.state = 2;
                self.timer = 2.5;
                ev.push(Ev::FcHold(true));
            }
        }
        if i.online && i.bc.is_some() && !i.bc_is_player {
            self.state = 7;
        }
        if self.timer > 0.0 {
            self.timer -= dt;
            if self.timer <= 0.0 {
                match self.state {
                    2 => {
                        if let Some(killer) = self.killer {
                            match self.flashcounter {
                                0 => {
                                    if !i.online {
                                        ev.push(Ev::PipeBlend(1));
                                    }
                                    self.flash(&mut ev, 0.2, 0.1, 0.2, 0.5);
                                }
                                1 => {
                                    if !i.online {
                                        ev.push(Ev::PipeBlend(0));
                                    }
                                    self.flashcounter = 0;
                                    self.timer = 3.0 + self.fade_in;
                                    self.state = 4;
                                    ev.push(Ev::Follow { id: killer, part: None });
                                    self.followed();
                                }
                                _ => {}
                            }
                        } else {
                            self.timer = 5.0;
                            self.state = 6;
                            if !i.online {
                                ev.push(Ev::PipeBlend(3));
                            }
                        }
                    }
                    4 => match self.flashcounter {
                        0 => self.flash(&mut ev, 0.2, 0.1, 0.2, 0.5),
                        1 => {
                            if !i.online {
                                ev.push(Ev::PipeBlend(3));
                            }
                            self.flashcounter = 0;
                            self.timer = 2.5 + (0.5 * self.faded + self.fade_in);
                            self.state = 6;
                            if let Some(id) = self.killed {
                                ev.push(Ev::Follow { id, part: Some("spinelo") });
                                self.followed();
                            } else {
                                return Err("the death camera: Follow of no killed SEAL");
                            }
                            ev.push(Ev::Heart(0));
                        }
                        _ => {}
                    },
                    // online the slow spin's timer runs out with nothing done
                    6 if i.online => {}
                    6 => match self.flashcounter {
                        0 => self.flash(&mut ev, k.flash_out1, k.flash_held1, k.flash_in1, 0.5),
                        1 => {
                            ev.push(Ev::PipeBlend(5));
                            self.flashcounter += 1;
                            self.timer = 1.0 + (0.5 * self.faded + self.fade_in);
                            ev.push(Ev::Flash { a: 1.0, out: 0.01, faded: 0.2, fade_in: -0.1 });
                            ev.push(Ev::Heart(1));
                        }
                        2 => self.flash(&mut ev, k.flash_out2, k.flash_held2, k.flash_in2, 0.7),
                        3 => {
                            ev.push(Ev::PipeBlend(7));
                            self.flashcounter += 1;
                            self.timer = 0.5 + (0.5 * self.faded + self.fade_in);
                            ev.push(Ev::Flash { a: 1.0, out: 0.01, faded: 0.2, fade_in: -0.1 });
                            self.rumble_timer = self.timer;
                            ev.push(Ev::Heart(2));
                        }
                        4 => {
                            ev.push(Ev::FadeToEndMission(k.end_fade));
                            self.allow_control = false;
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
        }
        // (lane pplayer16) state 7 (the stick's) has no timer arm: the rumble and the head turn below as any state's
        // the controller: the killed SEAL's (the button ending the mission after 5 s: refused, none pressed)
        // (lane n36) online: the camera's own controller when a player's (the viewer's always is), else the killed SEAL's
        let controller = if i.online { i.controller } else { self.killed.is_some() && i.controller };
        if controller && self.rumble_timer > 0.0 {
            self.rumble_timer -= dt;
            if self.rumble_timer <= 0.0 {
                ev.push(Ev::Rumble { time: self.rumble_time, power: self.rumble_power });
                match self.rumble_counter {
                    0 => {
                        self.rumble_timer = 2.0 * self.rumble_time;
                        self.rumble_counter = 1;
                    }
                    1 => {
                        self.rumble_counter = 0;
                        self.rumble_power *= self.rumble_power_scaler;
                    }
                    _ => {}
                }
            }
        }
        if self.allow_control
            && self.state != 7
            && (!(i.stick[0].abs() < 0.01) || !(i.stick[1].abs() < 0.01))
            && i.bc.is_some()
            && i.bc_state == 8
        {
            // (lane pplayer16) the stick takes the camera over (camera.cpp, offline): back on the killed SEAL from the
            // killer's view, the automatic camera off, the frame counter let go, the mission's end in 5 s, the timers off
            if self.state == 4 {
                match self.killed {
                    Some(id) => ev.push(Ev::Follow { id, part: None }),
                    None => return Err("the death camera: Follow of no killed SEAL"),
                }
                self.followed();
            }
            self.auto = false;
            self.state = 7;
            ev.push(Ev::FcHold(false));
            if !i.online {
                ev.push(Ev::FadeToEndMission(5.0));
            }
            self.timer = -1.0;
            self.next_rumble_time = -1.0;
            self.rumble_timer = -1.0;
        }
        if !i.online && self.killed.is_some() && i.bc == self.killed && controller && (self.state == 6 || self.state == 2) {
            let x = i.fwdlook_x;
            if x > -0.2 {
                ev.push(Ev::HeadTurn(-0.5));
            } else if x < -0.3 {
                ev.push(Ev::HeadTurn(0.5));
            }
        }
        Ok(ev)
    }

    /// GetDeadCamPoints offline (after `update`, whose Follow put the turns back): the turn of the look by state (6 a
    /// slow spin; 2 and 4 none; 3 and 7 refused), wrapped, the pitch held to -1..1 (-1..-0.2 when the SEAL now
    /// followed is not at net life 1 -- `pitch_low`: OnDeath sets NETLIFE_DOWN, PostMortemPreTick DEAD), and the
    /// euler SetRotate takes (DeltaAim about x, DeltaRot about y). Held by `deathview_record` (cb-die-1's `[cb] Dp`).
    /// `turn`: the camera's player controller's turn and pitch throttles (`m_throttle[2]`, `[3]`: the killed SEAL's
    /// controller's when the camera's is not a player's) -- state 7's turn.
    pub fn look(&mut self, dt: f32, pitch_low: bool, turn: [f32; 2]) -> Result<[f32; 3], &'static str> {
        match self.state {
            // (lane pplayer16) the stick's turn at twice the throttles
            7 => {
                self.delta_rot += 2.0 * turn[0] * dt;
                self.delta_aim += 2.0 * turn[1] * dt;
            }
            6 => self.delta_rot += 0.8725 * dt,
            3 => return Err("the death camera's look in state 3: the camera's tick turns it (`Watch`)"),
            _ => {}
        }
        Ok(self.held(pitch_low))
    }

    /// (lane n36) GetDeadCamPoints' state 3 (online: the killer watched), from the camera's own point: `cam_dir` the
    /// point turned by DeltaRot and carried into the killed SEAL's space, less the SEAL's m_posW, flattened and
    /// normalized; `shooter_dir` the SEAL's m_posW less the killer's, the same. DeltaRot turns at 1.5 x 0.8725 by the
    /// right vector's part of the point's direction (the point carried about the SEAL to face the killer); then as
    /// [`DeathCam::look`]'s end.
    pub fn look_watch(&mut self, dt: f32, pitch_low: bool, cam_dir: [f32; 3], shooter_dir: [f32; 3]) -> [f32; 3] {
        let speed_multiplier = 1.5f32;
        let rate = 0.8725f32 * speed_multiplier;
        let right = [shooter_dir[2], 0.0, -shooter_dir[0]];
        let turn_x = -(cam_dir[0] * right[0] + cam_dir[2] * right[2]);
        self.delta_rot += dt * (rate * turn_x);
        self.held(pitch_low)
    }

    /// GetDeadCamPoints' end: DeltaRot wrapped, DeltaAim wrapped and held, the euler SetRotate takes.
    fn held(&mut self, pitch_low: bool) -> [f32; 3] {
        self.delta_rot = wrap_pi(self.delta_rot);
        let aim = wrap_pi(self.delta_aim);
        self.delta_aim = if pitch_low { aim.clamp(-1.0, -0.2) } else { aim.clamp(-1.0, 1.0) };
        [self.delta_aim, self.delta_rot, 0.0]
    }
}

/// camera.cpp's WrapPi: a turn added or taken while out of -pi..pi (3.1415927, 6.2831855 as singles).
pub fn wrap_pi(mut a: f32) -> f32 {
    while a < -3.141_592_7_f32 {
        a += 6.283_185_5_f32;
    }
    while a > 3.141_592_7_f32 {
        a -= 6.283_185_5_f32;
    }
    a
}
