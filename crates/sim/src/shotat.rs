//! Lane ai15: the shot-at state -- `CAiSShotAt` (ai/seal_airesponse.cpp: OnSignal OVL2 0x6093F0, Tick 0x6089F0,
//! Virtual14 0x609340, the reaction func_00609190) and the stack's frame as it runs a state (CAiStateStack::Tick,
//! 0x5F8030: the state's own sub-stack first, its Tick once that is empty, else its sub-step; done popped, else
//! the stack's clock and the state's step clock run by dT) -- held to the cb-shoot records by
//! `tests/shotat_record.rs`.
//!
//! The push is CSealCtrlAi::Tick's (seal_ai.cpp 0x56FD00): `m_underfire` past data_0064FDE8 and not already shot
//! at, the point `m_724` (func_00572240: the shooter's GetTargetPosW) handed to `m_5c`. Signal 0 (the push:
//! Reset, the stack's clock zeroed) notes the stance, draws the wait `Random(0.05, 0.2)` and, under the general
//! alert, the order anim (func_00571010(ai, func_00609530(0), 2, 11)); signal 1 (the pop) sets the stance back
//! after `Random(0.25, 0.25)` (a draw: its range is not zero), ClearLook(6) and m_718 = 0.
//!
//! Tick, by step: an AI fleeing (m_aibit7) straight to 5; 0 -- with m_26c 4 (no writer of 4 offline: the
//! constructor's 0 and a Navy SEAL's 1/2/3 by name) the reaction, the general alert and 5, else once the stack's
//! clock reaches the wait 2, and SetAiMode(4) either way; 2 -- the reaction, the alert at the point
//! (SetAiAware(DIRECTION, m_5c, -1)), the look there (SetLookPosW(6): flag 1 and an endless timer when taken),
//! func_00570F90(1.0), ChangeStanceDelayed(0, 1, 0.15), and on the AI maps the hide plan pushed
//! (func_005F0B30(ai, m_5c, 5, 3, 4)), then 4; 3 -- the reaction, 5; 4 -- a step up to three cells away from
//! the shot along func_00559580's direction (mask 0x40000, n 10): the goal there and the facing back (step 6,
//! m_5c the SEAL's place, the clock 2.5 s on), else 5; 6 -- the goal gone or its time up: 5, or with
//! m_underfire at or under data_0064FF60 a move to m_5c (7); 7 -- 5 once the goal is gone. Step 5 is the end
//! (SetActive(false)). Virtual14 (a sub-state running): done after 15 s in the step, else with the alert record's
//! byte (m_stamp.m_8, the controller's 0x32C) set the sub-state ended and step 3.
//!
//! What the state asks of the world is [`Host`]'s: the AI's words, its draws, and the calls into the body, the
//! look, the goals and the maps.

/// The AI_RESULTs (Tick's answers).
pub const AI_RUNNING: i32 = 0;
pub const AI_DONE: i32 = 1;

/// the shot-at state's limit in a step under a sub-state (s_shotAtTime)
pub const SHOT_AT_TIME: f32 = 15.0;
const DIVE_CHANCE: f32 = 0.25;
const SPRAY_CHANCE: f32 = 0.15;
/// CAiTimer::infinite (the look's endless timer)
pub const INFINITE: f32 = -1.0;
/// AI_LOOK 6 (the shot's point)
pub const LOOK_SHOT: u8 = 6;
/// GOAL_MOVE (ai_states.h's GOAL_TYPE: NONE 0, SCAN 1, LOOK 2, MOVE 3, SHOOT 4, AVOID 5, RECOVER 6)
pub const GOAL_MOVE: u8 = 3;

/// `4.656613e-10f * rand()` (the chance's factor)
pub fn unit(r: i32) -> f32 {
    4.656613e-10f32 * r as f32
}

/// `Rfloat(min, range)` as a float: the minimum, plus the range times a draw when the range is not zero.
pub fn rfloat(min: f32, range: f32, site: Draw, h: &mut dyn Host) -> f32 {
    if range == 0.0 {
        min
    } else {
        let r = unit(h.rand(site));
        min + range * r
    }
}

/// Where the state draws (the host's stream is the mission's; a record names each draw's caller).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Draw {
    /// signal 0's Random(0.05, 0.2) (the Rfloat's out-of-line copy)
    Wait,
    /// func_00609190's chance
    React,
    /// signal 1's Random(0.25, 0.25) (the Rfloat's copy)
    StanceBack,
}

/// What the shot-at state reads of and does to its AI. Every call is the game's, in the game's order.
pub trait Host {
    /// newlib's rand() (the mission's one stream)
    fn rand(&mut self, site: Draw) -> i32;
    /// m_stateStack.m_timer (the controller's stack's clock: zeroed by the push, run by every running tick)
    fn stack_timer(&self) -> f32;
    /// m_stance (SEAL_STANCE)
    fn stance(&self) -> i32;
    /// GetAiAware()
    fn aware(&self) -> u8;
    /// m_26c
    fn m26c(&self) -> u8;
    /// m_aibit7 (fleeing)
    fn fleeing(&self) -> bool;
    /// m_underfire.m_value
    fn underfire(&self) -> f32;
    /// data_0064FF60 ([`Consts::moves`])
    fn underfire_move(&self) -> f32;
    /// m_goal_dir_valid || m_goal_pos_valid
    fn has_goal(&self) -> bool;
    /// the SEAL's m_posW
    fn seal_pos(&self) -> [f32; 3];
    /// func_00571010(ai, func_00609530(0), 2, (ORDER_KIND)11): the order anim
    fn order_anim(&mut self) -> Result<(), String>;
    /// PlayAiSound(sound, chance, event): its draws its own
    fn play_ai_sound(&mut self, sound: i32, chance: f32, event: i32) -> Result<(), String>;
    /// func_00584B00(seal) (seal_body.cpp): the SEAL may break into its dive -- not already in the 0x3DEF08 anim,
    /// carrying nobody, in water no deeper than 2, not changing weapons, m_velM at 30 or more, func_00589900
    fn dive_may(&mut self) -> Result<bool, String>;
    /// func_0057E540(seal): the dive (into the air, prone after)
    fn dive(&mut self) -> Result<(), String>;
    /// SetSprayTimer(t)
    fn set_spray_timer(&mut self, t: f32) -> Result<(), String>;
    /// SetAiAware(aware, point, time)
    fn set_ai_aware(&mut self, aware: u8, point: Option<[f32; 3]>, time: f32) -> Result<(), String>;
    /// SetLookPosW(mode, pos): taken
    fn set_look_pos(&mut self, mode: u8, pos: [f32; 3]) -> Result<bool, String>;
    /// ModifyLookFlags(set, mode); SetLookTimer(t)
    fn look_flags_timer(&mut self, set: u32, mode: u8, t: f32) -> Result<(), String>;
    /// ClearLook(mode)
    fn clear_look(&mut self, mode: u8) -> Result<(), String>;
    /// func_00570F90(ai, t): the speed factor
    fn speed(&mut self, t: f32) -> Result<(), String>;
    /// ChangeStanceDelayed(from, to, delay)
    fn change_stance_delayed(&mut self, from: i32, to: i32, delay: f32) -> Result<(), String>;
    /// SetStanceDelayed(stance, delay)
    fn set_stance_delayed(&mut self, stance: i32, delay: f32) -> Result<(), String>;
    /// AiMaps.GetLocation(pos, loc): the point on the AI maps
    fn on_maps(&mut self, pos: [f32; 3]) -> Result<bool, String>;
    /// func_005F0B30(ai, pos, 5, 3, 4): the hide plan pushed on the state's own stack (a sub-state)
    fn push_hide_plan(&mut self, pos: [f32; 3]) -> Result<(), String>;
    /// step 4's search: from the SEAL's cell, func_00559580(loc, dir, 0x40000, 0, 10, 0)'s direction (dir the
    /// SEAL's place less the shot's, normalised), up to three traversable cells along it; the last one's centre
    /// (GetCellCenter) when any was found and it answers
    fn step_away(&mut self, dir: [f32; 3]) -> Result<Option<[f32; 3]>, String>;
    /// SetGoalPos(type, pos, tolerance): taken
    fn set_goal_pos(&mut self, ty: u8, pos: [f32; 3], tol: f32) -> Result<bool, String>;
    /// SetGoalDir(type, dir, flag)
    fn set_goal_dir(&mut self, ty: u8, dir: [f32; 3], flag: bool) -> Result<(), String>;
    /// SetAiMode(mode)
    fn set_ai_mode(&mut self, mode: u8) -> Result<(), String>;
    /// SetAiBit2(on)
    fn set_ai_bit2(&mut self, on: bool) -> Result<(), String>;
    /// m_718 = 0 (the controller's word the pop clears)
    fn clear_718(&mut self) {}
}

/// (lane aibody14) CSealCtrl::Chance(c) on the host's stream (`Rfloat(0, 1) <= c`, as `airand::chance`): PlayAiSound's
/// chance below 1 -- the push's order sound 13 at 0.15.
pub fn rfloat_chance(c: f32, h: &mut dyn Host) -> bool {
    let r = 4.656_613e-10f32 * h.rand(Draw::React) as f32;
    0.0f32 + 1.0f32 * r <= c
}

/// The state's words (CAiState's that it uses, and its own).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShotAt {
    /// m_phase
    pub phase: u32,
    /// m_phaseTime
    pub phase_time: f32,
    /// m_time (the wait, then step 6's end on the stack's clock)
    pub time: f32,
    /// m_active
    pub active: bool,
    /// m_stance (the AI's stance when shot at)
    pub stance: i32,
    /// m_5c: the shot's point (then the SEAL's place it stepped from)
    pub p5c: [f32; 3],
}

/// What a sub-state does in the frame, as the stack's tick sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sub {
    /// none on the state's own stack
    None,
    /// one running (its own tick answered running)
    Running,
    /// it was popped this frame (done) and the state's stack is empty
    Finished,
}

/// AlertBand's AIA_GENERAL
const GENERAL: u8 = crate::aware::GENERAL;
const DIRECTION: u8 = crate::aware::DIRECTION;

impl ShotAt {
    /// The push's words (CSealCtrlAi::Tick: `s->m_5c = m_724; s->m_active = 1`) and signal 0.
    pub fn begin(p5c: [f32; 3], h: &mut dyn Host) -> Result<ShotAt, String> {
        let mut s = ShotAt { active: true, p5c, ..Default::default() };
        s.stance = h.stance();
        s.time = rfloat(0.05, 0.2, Draw::Wait, h);
        if h.aware() < GENERAL {
            h.order_anim()?;
        }
        Ok(s)
    }

    /// Signal 1 (the pop): the stance back after a quarter second's draw, the look cleared, m_718.
    pub fn end(&mut self, h: &mut dyn Host) -> Result<(), String> {
        let d = rfloat(0.25, 0.25, Draw::StanceBack, h);
        h.set_stance_delayed(self.stance, d)?;
        h.clear_look(LOOK_SHOT)?;
        h.clear_718();
        Ok(())
    }

    pub fn update_phase(&mut self, p: u32) {
        if p != self.phase {
            self.phase_time = 0.0;
            self.phase = p;
        }
    }

    fn result(&self) -> i32 {
        if self.active { AI_RUNNING } else { AI_DONE }
    }

    /// func_00609190: the reaction at the state's step (m_phase, not the Tick's local step).
    fn react(&self, h: &mut dyn Host) -> Result<(), String> {
        let chance = unit(h.rand(Draw::React));
        match self.phase {
            2 => {
                h.play_ai_sound(72, 0.25, 0)?;
                if chance < DIVE_CHANCE && h.dive_may()? {
                    h.dive()?;
                } else if chance < SPRAY_CHANCE && h.aware() > GENERAL {
                    h.set_spray_timer(0.15)?;
                }
            }
            3 => {
                if chance < DIVE_CHANCE && h.dive_may()? {
                    h.dive()?;
                }
            }
            4 => {
                if chance < SPRAY_CHANCE && h.aware() > GENERAL {
                    h.set_spray_timer(0.75)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// CAiSShotAt::Tick.
    pub fn tick(&mut self, h: &mut dyn Host) -> Result<i32, String> {
        let mut step = self.phase;
        if h.fleeing() {
            step = 5;
        }
        match step {
            0 => {
                if h.m26c() == 4 {
                    self.react(h)?;
                    h.set_ai_aware(GENERAL, None, 0.0)?;
                    step = 5;
                } else {
                    if !(h.stack_timer() < self.time) {
                        step = 2;
                    }
                    h.set_ai_mode(4)?;
                }
            }
            2 => {
                self.react(h)?;
                h.set_ai_aware(DIRECTION, Some(self.p5c), -1.0)?;
                if h.set_look_pos(LOOK_SHOT, self.p5c)? {
                    h.look_flags_timer(1, LOOK_SHOT, INFINITE)?;
                }
                h.speed(1.0)?;
                h.change_stance_delayed(0, 1, 0.15)?;
                if h.on_maps(self.p5c)? {
                    h.push_hide_plan(self.p5c)?;
                }
                step = 4;
            }
            3 => {
                self.react(h)?;
                step = 5;
            }
            4 => {
                let sp = h.seal_pos();
                let mut dir = [sp[0] - self.p5c[0], sp[1] - self.p5c[1], sp[2] - self.p5c[2]];
                // CPnt3D::Normalize (a zero length leaves it)
                let l = crate::follow::length(dir);
                if l != 0.0 {
                    let r = 1.0 / l;
                    dir = [dir[0] * r, dir[1] * r, dir[2] * r];
                }
                if let Some(c) = h.step_away(dir)?
                    && h.set_goal_pos(GOAL_MOVE, c, 3.0)?
                {
                    h.set_goal_dir(GOAL_MOVE, [-dir[0], -dir[1], -dir[2]], true)?;
                    self.p5c = sp;
                    h.set_ai_mode(4)?;
                    h.set_ai_bit2(true)?;
                    self.time = h.stack_timer() + 2.5;
                    step = 6;
                    self.react(h)?;
                }
                if step != 6 {
                    step = 5;
                }
            }
            6 => {
                if !h.has_goal() || !(h.stack_timer() < self.time) {
                    step = 5;
                    if h.underfire() <= h.underfire_move() && h.set_goal_pos(GOAL_MOVE, self.p5c, 5.0)? {
                        h.set_ai_mode(4)?;
                        step = 7;
                    }
                }
            }
            7 => {
                if !h.has_goal() {
                    step = 5;
                }
            }
            _ => {}
        }
        self.update_phase(step);
        if step == 5 {
            self.active = false;
        }
        Ok(self.result())
    }

    /// CAiSShotAt::Virtual14 (a sub-state on its stack): `stamp8` the controller's byte at 0x32C. Answers the
    /// result and whether the sub-state was told to end (SetActive(false) on it).
    pub fn sub_step(&mut self, stamp8: u8) -> (i32, bool) {
        let mut ended = false;
        if !(self.phase_time < SHOT_AT_TIME) {
            self.active = false;
        } else if stamp8 != 0 {
            ended = true;
            self.update_phase(3);
        }
        (self.result(), ended)
    }

    /// The stack's frame for this state on top (CAiStateStack::Tick): `sub` what its own stack did first, `stamp8`
    /// for the sub-step. Answers (popped, the sub-state told to end). When popped, signal 1 has run; else the
    /// stack's clock is the host's to run by dT ([`Host::stack_timer`] the next frame) and the step clock is ours.
    pub fn stack_tick(&mut self, sub: Sub, stamp8: u8, dt: f32, h: &mut dyn Host) -> Result<(bool, bool), String> {
        let mut ended = false;
        let r = if !self.active {
            AI_DONE
        } else if sub == Sub::Running {
            let (r, e) = self.sub_step(stamp8);
            ended = e;
            r
        } else {
            self.tick(h)?
        };
        if r != AI_RUNNING {
            self.end(h)?;
            return Ok((true, ended));
        }
        self.phase_time += dt;
        Ok((false, ended))
    }
}

/// The state's OVL2 data: data_0064FDE8 (CSealCtrlAi::Tick's push: m_underfire past it) and data_0064FF60 (step 6's
/// move: m_underfire at or under it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Consts {
    pub push: f32,
    pub moves: f32,
}

impl Consts {
    pub fn new(zsealetc: &overlay::Overlay) -> Option<Consts> {
        let f = |a: u32| zsealetc.at(a, 4).and_then(|b| b.try_into().ok()).map(f32::from_le_bytes);
        Some(Consts { push: f(0x0064_FDE8)?, moves: f(0x0064_FF60)? })
    }
}

/// Lane ai16: the under-fire words (CSealCtrlAi: `m_underfire` a CAiDecay at 0x4c8, `m_724` the shooter's spot, `m_730`
/// its id) and the courage func_00572240 narrows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UnderFire {
    pub underfire: crate::aware::Decay,
    pub pos: [f32; 3],
    pub shooter: Option<u32>,
    pub courage: f32,
}

/// Lane ai16: func_00572240's and Tick's OVL2 data -- data_0064FDD8 (the default amount), data_0064FDF0 (the courage's
/// factor), data_0064FE48 (the fixed courage, left alone), data_00650058 (m_underfire's decay rate).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnderK {
    pub amount: f32,
    pub courage_k: f32,
    pub courage_fixed: f32,
    pub rate: f32,
}

impl UnderK {
    pub fn new(zsealetc: &overlay::Overlay) -> Option<UnderK> {
        let f = |a: u32| zsealetc.at(a, 4).and_then(|b| b.try_into().ok()).map(f32::from_le_bytes);
        Some(UnderK { amount: f(0x0064_FDD8)?, courage_k: f(0x0064_FDF0)?, courage_fixed: f(0x0064_FE48)?, rate: f(0x0065_0058)? })
    }
}

/// HandleEvent's AIE_WEPHIT arm (ai/seal_aievent.cpp, OVL2 0x5F95D0): a hit by anyone not a comrade, its point seen
/// (`AiMaps.CanSeePoint(m_posW, ev.m_pos, ev.m_rangeSq * theMission+0x174)`), taken by func_00572240 with the event's
/// owner -- the answer `taken`. The arms before the switch (the event's order, the maps, a visible one's cone and chance,
/// Virtual34) are the caller's.
pub fn wephit(u: &mut UnderFire, k: &UnderK, comrade: bool, can_see: bool, owner: Option<(u32, [f32; 3])>) -> bool {
    if comrade || !can_see {
        return false;
    }
    take(u, k, owner, 0.0);
    true
}

/// func_00572240 (OVL2 0x572240): an alert taken in -- no entity, nothing; the amount (0: data_0064FDD8) added to
/// m_underfire's value, m_724 the alert's GetTargetPosW, m_730 its id, the courage narrowed unless it is the fixed one.
/// The group's Abort (GetGroup) is the caller's.
pub fn take(u: &mut UnderFire, k: &UnderK, alert: Option<(u32, [f32; 3])>, amount: f32) {
    let Some((id, pos)) = alert else { return };
    let amount = if amount == 0.0 { k.amount } else { amount };
    u.underfire.value += amount;
    u.pos = pos;
    u.shooter = Some(id);
    if k.courage_fixed != u.courage {
        u.courage *= k.courage_k;
    }
}

/// What CSealCtrlAi::Tick does with m_underfire after func_00561B90 (seal_ai.cpp): past data_0064FDE8 and not already
/// shot at, SHOTAT pushed (its m_5c the shooter's spot, the order sound 13 at 0.15) -- or, refused, SetAiAware(DIRECTION,
/// m_724) and the words cleared; later in the tick DecayTick(&m_underfire, data_00650058, dT).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UnderTick {
    None,
    Push([f32; 3]),
}

pub fn under_tick(u: &UnderFire, push_at: f32, shot_at_on_top: bool) -> UnderTick {
    if !(u.underfire.value <= push_at) && !shot_at_on_top { UnderTick::Push(u.pos) } else { UnderTick::None }
}

/// The push refused (PushAiState answered false): the words cleared (the awareness the caller's).
pub fn under_refused(u: &mut UnderFire) {
    u.underfire.value = 0.0;
    u.underfire.goal = 0.0;
    u.shooter = None;
}
