//! Lane ai27: the rush state -- `CAiSRush` (AI_STATE_RUSH, 29; ai/seal_airesponse.cpp: Tick OVL2 0x602E30, SetTarget
//! 0x603690, OnSignal 0x6036B0) -- and its push by ai::STATE (CTState::Tick, seal_tasks.cpp). Held by
//! `tests/srush_record.rs` (the records' RUSH pushes: the plan pushed on its own stack, its pops, the PURSUE over it,
//! the rush's own pop).
//!
//! The push: CAiState::Signal(SIGNAL_0) -- Reset and OnSignal(4) (no target, the timer's range 1..5), SetActive --,
//! then OnSignal(0): SetStance(STAND), m_time 10, flags 1 and 4, the timer's Period() drawn and run down by a second
//! draw `Rfloat(0.5, 2 * 3.0)` (nothing reads the timer after: two rand draws). CTState then writes m_time = the
//! task's timer (flag 1 with it non-zero, cleared at zero), m_range2 = range^2 (flag 2 likewise), ORs the task's flags
//! with 0x20, and SetTarget: the entity the task names (a SEAL), else the own target (func_0060A850) when valid, else
//! the player when it is an enemy of the SEAL.
//!
//! Tick: done once the target is gone (not a SEAL, dead), a friend, or flag 1 with the stack's clock past m_time; the
//! own target not the rush's -- TargetGone: func_005668F0 (the own target set to the rush's), else the rush takes the
//! own target's. A prone target first seen (flag 2 clear) sets m_range2 75^2 and flag 2; flag 2 within the range:
//! step 4; flag 4 with the target held: PlayAiSound(71, 0.25) and step 4. Step 0: a place in the rush (the count
//! data_0066B048 below data_0066B050's 4 + 1, or any with -1), flag 0x10, step 1. Step 1: m_60 = the target's cell,
//! a plan (CAiSPlan, its m_11c 10000) on the state's own stack: outdoors, a goal cell first by the travel counts out
//! of the target's cell (CountMapTravelDir range 64, flags 0) in the best direction around the target's heading --
//! its node's row 0, reversed every other rush (data_0066BBB0) --, then the target's cell; m_aibit3, SetAiBit2(true),
//! step 2. Step 2: the route failed (func_00562960) -- flag 0x28: step 1 and flag 8 cleared, else SetActive(false);
//! the route still walked (not func_005629B0): the target moved more than data_00651018 cells from m_60 -- a straight
//! line (CanTravelLine): the route given up and the target's cell appended, else step 1; within, under 2 cells of it:
//! the route given up; the route run out: far (> data_00651018) step 1, else step 4. Step 3: back to 1 once the
//! target left m_60 by 2 cells. Step 4: PushAiState(PURSUE, 2), its flags (2 on, 4 off), SetActive.
//!
//! OnSignal(1) (a sub-state or the pop): the count one less when flag 0x10; func_005628F0. OnSignal(3) (back on top):
//! SetActive(false) -- the rush ends when what covered it pops.

use crate::aimap::{AiMaps, Loc};

pub const AI_RUNNING: i32 = 0;
pub const AI_DONE: i32 = 3;

/// OnSignal(0)'s `static Rfloat s_delay(3.0f, 5.0f)`: its minimum doubled is the second draw's top
pub const DELAY_MIN: f32 = 3.0;
/// the prone target's range squared (75^2)
pub const PRONE_RANGE2: f32 = 5625.0;
/// the plan's search limit (m_11c)
pub const PLAN_LIMIT: u32 = 10000;
/// PlayAiSound's character sound and its chance
pub const SOUND: i32 = 71;

/// The rush's globals (OVL2 bss/data): data_0066B048 (the SEALs in a rush: InitAi zeroes it), data_0066B050 (the most
/// at once: InitAi's 4, -1 any), data_00651018 (the cells within which the rush walks straight in), data_0066BBB0 (the
/// side the next rush plans from: bss, flipped each time).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Globals {
    pub count: i32,
    pub limit: i32,
    pub cells: u32,
    pub flip: bool,
    /// data_0064FA60: CountMapTravelDir's slack (s_travelSlack)
    pub slack: i32,
}

impl Globals {
    /// InitAi's words (count 0, limit 4) and the overlay's (data_00651018, data_0064FA60); the flip bss false.
    pub fn new(zsealetc: &overlay::Overlay) -> Option<Globals> {
        let i = |va: u32| Some(i32::from_le_bytes(zsealetc.at(va, 4)?.try_into().ok()?));
        Some(Globals { count: 0, limit: 4, cells: i(0x0065_1018)? as u32, flip: false, slack: i(0x0064_FA60)? })
    }
}

/// The rush's target as the Tick reads it (a SEAL entity: GetEntityById, type 2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TargetSeal {
    pub alive: bool,
    pub team: u32,
    /// m_mapLocValid
    pub loc: Loc,
    pub pos: [f32; 3],
    /// GetStance(false) == 2
    pub prone: bool,
    /// m_inside
    pub inside: bool,
    /// its node's matrix row 0
    pub heading: [f32; 3],
}

/// What the rush asks of its AI, in the game's order.
pub trait Host {
    /// GetEntityById(id) as a SEAL (None: no entity or not a SEAL)
    fn seal(&self, id: u32) -> Result<Option<TargetSeal>, String>;
    /// the own target's (m_67c) entity id; None: no entity
    fn own_target(&self) -> Result<Option<u32>, String>;
    /// TargetGone
    fn target_gone(&self) -> Result<bool, String>;
    /// TargetHeld
    fn target_held(&self) -> Result<bool, String>;
    /// func_005668F0(ai, seal): the own target set
    fn set_own_target(&mut self, id: u32) -> Result<(), String>;
    /// the SEAL's team, m_mapLocValid and m_posW
    fn me(&self) -> Result<(u32, Loc, [f32; 3]), String>;
    /// m_stateStack.m_timer
    fn stack_timer(&self) -> f32;
    /// PlayAiSound(71, 0.25, AIE_NONE)
    fn shout(&mut self) -> Result<(), String>;
    /// m_stack.Push(ai, AI_STATE_PLAN, 0), m_11c 10000, the goal cells (func_005F1760 each); whether pushed
    fn push_plan(&mut self, goals: &[Loc]) -> Result<bool, String>;
    /// m_aibit3 = true, SetAiBit2(true)
    fn bits(&mut self) -> Result<(), String>;
    /// func_00562960 non-zero
    fn route_failed(&mut self) -> Result<bool, String>;
    /// func_005629B0
    fn path_free(&mut self) -> Result<bool, String>;
    /// AiMaps.CanTravelLine(a, b, 0)
    fn can_travel_line(&self, a: Loc, b: Loc) -> Result<bool, String>;
    /// func_005628F0
    fn route_end(&mut self) -> Result<(), String>;
    /// m_path.AppendPathLoc(loc, the loc's map)
    fn append(&mut self, loc: Loc) -> Result<(), String>;
    /// PushAiState(PURSUE, 2) and the pursuit's SetFlags(2, 4) / SetActive(true); whether pushed
    fn push_pursue(&mut self) -> Result<bool, String>;
    fn maps(&self) -> &AiMaps;
    fn rand(&mut self) -> i32;
}

/// CAiSRush's words (CAiState's it uses).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rush {
    pub phase: u32,
    pub phase_time: f32,
    pub active: bool,
    pub flags: u32,
    pub time: f32,
    pub range2: f32,
    /// m_target: the entity id, None the invalid id
    pub target: Option<u32>,
    pub m60: Option<Loc>,
    /// the timer's (m_min, m_range, m_timer)
    pub timer: [f32; 3],
}

fn period(min: f32, range: f32, rand: &mut dyn FnMut() -> i32) -> f32 {
    if range == 0.0 { min } else { min + range * (4.656_612_9e-10_f32 * rand() as f32) }
}

fn cell_dist(a: Loc, b: Loc) -> u32 {
    a.x.abs_diff(b.x) + a.y.abs_diff(b.y)
}

impl Rush {
    /// The push: CAiState::Signal(SIGNAL_0)'s Reset (phase 0, its clock 0, flags clean) and OnSignal(4), SetActive,
    /// then OnSignal(0)'s words and its two draws. Its SetStance(STAND) is the caller's (before the draws).
    pub fn begin(rand: &mut dyn FnMut() -> i32) -> Rush {
        let mut r = Rush {
            phase: 0,
            phase_time: 0.0,
            active: true,
            flags: 0,
            time: 0.0,
            range2: 0.0,
            target: None,
            m60: None,
            timer: [1.0, 4.0, 0.0],
        };
        r.time = 10.0;
        r.set_flags(1, 0);
        r.set_flags(4, 0);
        r.timer[2] = period(r.timer[0], r.timer[1], rand);
        // RushTimerTick(m_timer, Rfloat(0.5, 2 * s_delay.m_min)): the draw, the countdown run by it
        let d = period(0.5, 2.0 * DELAY_MIN - 0.5, rand);
        r.timer[2] -= d;
        r
    }

    /// CAiState::SetFlags(set, clear) (the dirty bit 0x80000000 first)
    pub fn set_flags(&mut self, set: u32, clear: u32) {
        self.flags |= 0x8000_0000;
        self.flags &= !clear;
        self.flags |= set;
    }

    /// CTState::Tick's words on the rush pushed: the task's timer, range and flags; the target is
    /// [`Rush::set_target`]'s.
    pub fn task(&mut self, timer: f32, range: f32, flags: u32) {
        self.time = timer;
        self.set_flags((timer != 0.0) as u32, (timer == 0.0) as u32);
        self.range2 = range * range;
        self.set_flags(if range != 0.0 { 2 } else { 0 }, if range != 0.0 { 0 } else { 2 });
        self.set_flags(flags | 0x20, 0);
    }

    pub fn set_target(&mut self, id: Option<u32>) {
        self.target = id;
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

    /// OnSignal(1): whether the count is to drop (flag 0x10); func_005628F0 is the caller's.
    pub fn on_leave(&self) -> bool {
        self.flags & 0x10 != 0
    }

    /// OnSignal(3)
    pub fn on_uncover(&mut self) {
        self.active = false;
    }

    /// `CAiSRush::Tick`.
    pub fn tick(&mut self, g: &mut Globals, h: &mut dyn Host) -> Result<i32, String> {
        let mut step = self.phase;
        let target = match self.target {
            Some(id) => h.seal(id)?,
            None => None,
        };
        let Some(t) = target.filter(|t| t.alive) else { return Ok(AI_DONE) };
        let own = h.own_target()?;
        if own != self.target {
            if h.target_gone()? {
                h.set_own_target(self.target.unwrap())?;
            } else {
                // m_target = the own target's entity's id (the own target valid: its entity is there)
                let id = own.ok_or("CAiSRush::Tick: the own target not gone with no entity")?;
                self.target = Some(id);
                // the Tick goes on with the SEAL it read at the top (`target` is a local)
            }
        }
        let (team, mine, pos) = h.me()?;
        if t.team & team != 0 {
            return Ok(AI_DONE);
        }
        if self.flags & 1 != 0 && !(h.stack_timer() <= self.time) {
            return Ok(AI_DONE);
        }
        if self.flags & 2 == 0 && t.prone {
            self.range2 = PRONE_RANGE2;
            self.set_flags(2, 0);
        }
        if self.flags & 2 != 0 {
            let d = [pos[0] - t.pos[0], pos[1] - t.pos[1], pos[2] - t.pos[2]];
            if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] <= self.range2 {
                step = 4;
            }
        }
        if self.flags & 4 != 0 && h.target_held()? {
            h.shout()?;
            step = 4;
        }
        let his = t.loc;
        match step {
            0 => {
                if g.count <= g.limit || g.limit == -1 {
                    g.count += 1;
                    step = 1;
                    self.set_flags(0x10, 0);
                }
            }
            1 => {
                self.m60 = Some(his);
                let mut goals = vec![];
                if !t.inside
                    && let Some(map) = h.maps().map(his.map)
                {
                    let dc = crate::hide::count_travel(map, his, 0, 64, g.slack);
                    let mut heading = t.heading;
                    if g.flip {
                        heading = [-heading[0], -heading[1], -heading[2]];
                    }
                    g.flip = !g.flip;
                    let d = crate::hide::best_of(&dc, Some(heading))?;
                    goals.push(dc.loc[d as usize]);
                }
                goals.push(his);
                // the flip is taken only when the push succeeds (inside the push's branch)
                if !h.push_plan(&goals)? {
                    if !t.inside && h.maps().map(his.map).is_some() {
                        g.flip = !g.flip;
                    }
                } else {
                    h.bits()?;
                    step = 2;
                }
            }
            2 => {
                let m60 = self.m60.ok_or("CAiSRush::Tick: step 2 before m_60 was written")?;
                if h.route_failed()? {
                    if self.flags & 0x28 != 0 {
                        step = 1;
                        self.set_flags(0, 8);
                    } else {
                        self.active = false;
                    }
                } else if !h.path_free()? {
                    if cell_dist(his, m60) > g.cells {
                        if h.can_travel_line(mine, his)? {
                            h.route_end()?;
                            h.append(his)?;
                        } else {
                            step = 1;
                        }
                    } else if cell_dist(mine, his) < 2 {
                        h.route_end()?;
                    }
                } else if cell_dist(mine, his) > g.cells {
                    step = 1;
                } else {
                    step = 4;
                }
            }
            3 => {
                let m60 = self.m60.ok_or("CAiSRush::Tick: step 3 before m_60 was written")?;
                if cell_dist(his, m60) >= 2 {
                    step = 1;
                }
            }
            4 => {
                h.push_pursue()?;
            }
            _ => {}
        }
        self.update_phase(step);
        Ok(self.result())
    }
}
