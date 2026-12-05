//! Lane ai12: AI_STATE_AVOID -- `CAiSAvoid` (ai/seal_airesponse.cpp): `Begin` (OVL2 0x602270, called by the
//! alert record's tick, func_00556370, right after it pushed the state, then `SetActive(true)` whatever Begin
//! answered) and `Tick` (OVL2 0x601F80), with the state's step clock and its wait. Written from the decomp, every
//! branch; what reaches beyond this module is asked through [`Host`] and refused by name where not computed
//! (`CAiPath::FindDetour`: not written).
//!
//! Held by `tests/avoid_record.rs` to every AVOID push in the meets: the wait Begin draws (the one rand() right
//! after the push) and the frame the stack pops it.

use crate::aimap::Loc;

type V3 = [f32; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn mul(a: V3, s: f32) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
/// CPnt3D::Normalize: x * (1 / len) each, a zero vector left.
fn normalize(p: &mut V3) {
    let l = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
    if l != 0.0 {
        let inv = 1.0 / l;
        *p = [p[0] * inv, p[1] * inv, p[2] * inv];
    }
}

/// The avoidance's steps (`STEP`, m_phase).
pub const STEP_0: i32 = 0;
pub const STEP_1: i32 = 1;
pub const STEP_2: i32 = 2;
pub const STEP_3: i32 = 3;
pub const STEP_4: i32 = 4;
pub const STEP_5: i32 = 5;
/// GOAL_AVOID (ai_states.h's GOAL_TYPE: NONE 0, SCAN 1, LOOK 2, MOVE 3, SHOOT 4, AVOID 5, RECOVER 6). (lane n47) 5,
/// not 3 (GOAL_MOVE): Begin's SetGoalPos and Tick's ClearGoal name GOAL_AVOID -- unread until a follower's avoid ran.
pub const GOAL_AVOID: i32 = 5;

/// The state's own words: m_58 (the SEAL stepped away from, by id), m_phase, m_time, m_flags (bit 2: a goal
/// direction kept), m_78 / m_goal / m_84 (the goal it displaced), m_6c (step 3's direction: set by nothing on the
/// paths written -- the constructor's), m_active.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Avoid {
    pub other: u32,
    pub phase: i32,
    pub time: f32,
    pub flags: u32,
    pub m78: V3,
    pub goal: i32,
    pub m84: V3,
    pub m6c: V3,
    pub active: bool,
}

/// What Begin and Tick read and write beyond the state.
pub trait Host {
    /// rand() (the game's stream)
    fn rand(&mut self) -> i32;
    /// AiMaps.GetLocation
    fn location(&self, p: V3) -> Option<Loc>;
    /// AiMaps.CanTravelLine(from, to, 0)
    fn can_travel_line(&self, from: Loc, to: Loc) -> Result<bool, &'static str>;
    /// m_path.FindDetour(mine, &posW, theirs, 3) (not written: refused by the host)
    fn find_detour(&mut self, mine: Loc, pos: V3, theirs: Loc) -> Result<bool, &'static str>;
    /// ai->SetGoalPos(kind, p, tolerance)
    fn set_goal_pos(&mut self, kind: i32, p: V3, tol: f32);
    /// ai->SetGoalDir(kind, d, true)
    fn set_goal_dir(&mut self, kind: i32, d: V3);
    /// ai->SetAiMode(m)
    fn set_ai_mode(&mut self, m: i32);
    /// ai->ClearGoal(kind)
    fn clear_goal(&mut self, kind: i32);
    /// func_00559580(&m_mapLocValid, &m_6c, 0x10000, &cell, 5, &got): the cell, or None for DIR_COUNT
    fn free_cell(&mut self, dir: V3) -> Result<Option<Loc>, &'static str>;
    /// ai->SetGoalPos(kind, cell, tolerance) (the cell overload: its centre)
    fn set_goal_cell(&mut self, kind: i32, cell: Loc, tol: f32);
}

/// What Begin reads of the two SEALs and the AI.
#[derive(Clone, Debug, Default)]
pub struct BeginIn {
    pub other: u32,
    /// the SEAL's m_velW, m_posW, its node matrix's row 2
    pub sv: V3,
    pub pos: V3,
    pub row2: V3,
    /// the other's m_velW, m_posW, m_mapLoc
    pub ov: V3,
    pub opos: V3,
    pub theirs: Option<Loc>,
    /// the SEAL's m_mapLocValid
    pub mine: Option<Loc>,
    /// the AI's m_3f5 (its mode)
    pub mode: i32,
    /// FindAiState(AI_STATE_FOLLOW)'s m_7c / m_7d, when a follow state is on the stack
    pub follow: Option<(bool, bool)>,
    /// m_path.HasPoints()
    pub path_points: bool,
    /// m_goal_pos (when m_goal_pos_valid), m_goal_type, m_goal_dir (when m_goal_dir_valid)
    pub goal_pos: Option<V3>,
    pub goal_type: i32,
    pub goal_dir: Option<V3>,
}

/// RandBetween (inline): `4.656613e-10 * rand()`, the range, `lo + range * r`.
fn rand_between(h: &mut dyn Host, lo: f32, hi: f32) -> f32 {
    let r = 4.656613e-10f32 * h.rand() as f32;
    let range = hi - lo;
    lo + range * r
}

impl Avoid {
    /// UpdatePhase(p): the step and its clock (the clock is not read here).
    fn phase(&mut self, p: i32) {
        self.phase = p;
    }

    /// `CAiSAvoid::Begin(seal, other, 20.0)`: the state made fresh (the constructor's words), then Begin. Answers
    /// m_active (the caller sets it true after, whatever it answered).
    pub fn begin(i: &BeginIn, h: &mut dyn Host) -> Result<Avoid, &'static str> {
        const SIDE: f32 = 10.0;
        let mut s = Avoid { other: i.other, active: true, ..Default::default() };
        let look = [-i.row2[0], -i.row2[1], -i.row2[2]];
        let mut d = sub(i.opos, i.pos);
        normalize(&mut d);
        let (sv, ov) = (i.sv, i.ov);
        let vv = sv[0] * ov[0] + sv[2] * ov[2];
        let ld = look[0] * d[0] + look[2] * d[2];
        let ahead = sv[0] * look[0] + sv[1] * look[1] + sv[2] * look[2] > 0.0;
        if !(ld < 0.0 && ahead && vv > 0.0) {
            if vv > 0.5 {
                s.time = rand_between(h, 0.0, 1.0);
                s.phase(STEP_4);
            } else {
                let mut mode = i.mode;
                if mode == 6
                    && let Some((m7c, m7d)) = i.follow
                {
                    if m7c {
                        mode = 4;
                    } else if m7d {
                        mode = 3;
                    }
                }
                match mode {
                    3 => {
                        if i.path_points {
                            let (Some(mine), Some(theirs)) = (i.mine, i.theirs) else {
                                return Err("CAiSAvoid::Begin: FindDetour from or to a cell not known");
                            };
                            if h.find_detour(mine, i.pos, theirs)? {
                                s.time = 0.5;
                            } else {
                                s.time = rand_between(h, 0.5, 2.0);
                            }
                            s.phase(STEP_4);
                        }
                    }
                    4 => {
                        if let Some(gp) = i.goal_pos {
                            let mut a = sub(i.opos, i.pos);
                            normalize(&mut a);
                            let mut b = sub(gp, i.pos);
                            normalize(&mut b);
                            let dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
                            let mut taken = false;
                            if dot > 0.0
                                && let Some(goal) = h.location(gp)
                            {
                                // (the x of the way, twice: the target's)
                                let perp = [-b[0], 0.0, b[0]];
                                for sd in [SIDE, -SIDE] {
                                    let p = add(i.pos, mul(perp, sd));
                                    let ok = match h.location(p) {
                                        Some(loc) => h.can_travel_line(i.mine.ok_or("CAiSAvoid::Begin: m_mapLocValid not known")?, loc)? && h.can_travel_line(loc, goal)?,
                                        None => false,
                                    };
                                    if ok {
                                        s.m78 = gp;
                                        s.goal = i.goal_type;
                                        match i.goal_dir {
                                            Some(gd) => {
                                                s.flags |= 2;
                                                s.m84 = gd;
                                            }
                                            None => s.flags &= !2,
                                        }
                                        h.set_goal_pos(GOAL_AVOID, p, 3.0);
                                        s.phase(STEP_1);
                                        taken = true;
                                        break;
                                    }
                                }
                            }
                            if !taken {
                                s.time = if dot < 0.0 { 0.25 } else { 2.0 };
                                s.phase(STEP_4);
                            }
                        }
                    }
                    1 | 2 => {
                        if s.flags & 1 == 0 {
                            s.time = 0.5;
                            s.phase(STEP_4);
                        }
                    }
                    _ => {}
                }
            }
        }
        if s.phase == STEP_0 {
            s.active = false;
        }
        Ok(s)
    }

    /// `CAiSAvoid::Tick`: `other_alive` whether the SEAL avoided is there and alive; `other_avoiding` whether its AI
    /// (None: no AI) is in AI_STATE_AVOID; `goal_valid` (m_goal_dir_valid || m_goal_pos_valid); `stamp8` CAiStamp's
    /// m_8; `dt` the stack's m_dT. Answers done (AI_DONE: the stack pops it).
    #[allow(clippy::too_many_arguments)]
    pub fn tick(&mut self, h: &mut dyn Host, other_alive: bool, other_avoiding: Option<bool>, goal_valid: bool, stamp8: u32, dt: f32) -> Result<bool, &'static str> {
        if !other_alive {
            return Ok(true);
        }
        match self.phase {
            STEP_0 => {
                // a function-local static nothing sets
                self.time = 0.0;
                self.phase(STEP_4);
            }
            STEP_1 => {
                h.set_ai_mode(4);
                if !goal_valid {
                    h.set_goal_pos(self.goal, self.m78, 3.0);
                    if self.flags & 2 != 0 {
                        h.set_goal_dir(self.goal, self.m84);
                    }
                    self.time = 0.25;
                    self.phase(STEP_4);
                }
            }
            STEP_3 => {
                if let Some(cell) = h.free_cell(self.m6c)? {
                    h.set_goal_cell(GOAL_AVOID, cell, 5.0);
                    h.set_ai_mode(4);
                    self.time = 2.0;
                    self.phase(STEP_4);
                }
            }
            STEP_4 => self.time -= dt,
            STEP_5 => {
                if other_avoiding != Some(true) {
                    self.time = 0.25;
                    self.phase(STEP_4);
                }
            }
            _ => {}
        }
        if self.phase == STEP_4 && self.time <= 0.0 {
            self.active = false;
            if stamp8 & 6 != 0 {
                h.clear_goal(GOAL_AVOID);
            }
        }
        // Result(): done once inactive
        Ok(!self.active)
    }
}
