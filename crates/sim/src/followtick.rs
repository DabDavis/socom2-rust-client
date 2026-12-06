//! Lane ai8: `CAiSFollow::Tick` (OVL2 0x5FB1C0, `ai/seal_aifollow.cpp`) record-free up to its steps -- the
//! master checked, the places and distances kept, the start (m_76: the follower creeps with no goal until the
//! master's snake path is 8 long), the goal (`func_005FD790`: a cell beside the master's snake path at the
//! formation's offset, else the offset turned by the formation's direction ahead of the master), close and near,
//! the snake-path bit (m_75). The steps after (HideCheck, StanceCheck, the route, the planner) are not written:
//! [`front`] stops there and says so. Held to the port's `[ai] <id> F` lines by `tests/follow_tick.rs`.

use crate::aimap::{AiMaps, Loc, Map};
use crate::snake::Snake;

/// The Tick's tunings (OVL2 .data, r0001).
#[derive(Clone, Debug)]
pub struct Consts {
    /// data_00650C88: the master's snake path long enough to leave the start (8.0)
    pub start_len: f32,
    /// data_00650C90 / data_00650C98: the point index's bounds (1, 100)
    pub index_lo: i32,
    pub index_hi: i32,
    /// data_00650CA0: close, in follow ranges (1.25)
    pub close_k: f32,
    /// data_00650CA8: near, for a free Navy SEAL (150)
    pub near: f32,
    /// data_00650C30: how far ahead of the master its velocity puts the goal (0.65 s)
    pub ahead_t: f32,
    /// data_0064FC60: a cell's offset in world units (the formation's spacing)
    pub cell: f32,
}

impl Consts {
    pub fn new(zsealetc: &overlay::Overlay) -> Option<Consts> {
        let w = |va: u32| -> Option<[u8; 4]> { zsealetc.at(va, 4)?.try_into().ok() };
        let f = |va: u32| Some(f32::from_le_bytes(w(va)?));
        let i = |va: u32| Some(i32::from_le_bytes(w(va)?));
        Some(Consts {
            start_len: f(0x0065_0C88)?,
            index_lo: i(0x0065_0C90)?,
            index_hi: i(0x0065_0C98)?,
            close_k: f(0x0065_0CA0)?,
            near: f(0x0065_0CA8)?,
            ahead_t: f(0x0065_0C30)?,
            cell: f(0x0064_FC60)?,
        })
    }
}

/// The follow state's words the front reads and writes (CAiSFollow; SIGNAL_0's values by [`State::pushed`]).
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub m75: bool,
    pub m76: bool,
    pub m78: bool,
    pub m7a: bool,
    /// m_5c: the formation's offset in cells (the point index, the side count)
    pub off: [i32; 2],
    /// m_68: the follow range (data_00650C28 on the push)
    pub m68: f32,
    /// m_104 / m_f8 / m_114: the goal's cell, point and distance
    pub goal_loc: u32,
    pub goal: [f32; 3],
    pub dist_goal: f32,
    /// m_f4: the distance to the master
    pub dist_master: f32,
    /// (lane n48) m_f4 written by a Tick: the constructor leaves it as CAiState::Create's new found the heap
    /// (its Z_PORT block clears the words beside it, not this one) -- read before the first Tick by Virtual3C
    pub f4_written: bool,
    /// the follower's path's flag 8 (m_75's): set by `SetFlags1c(8, 0)`, cleared with it
    pub path_flag8: bool,
    /// lane ai9: the step (m_phase: SIGNAL_0's 0), m_79, m_7c, m_7d, m_80, m_84, m_6c, m_c4, m_c8
    pub step: u32,
    pub m79: bool,
    pub m7c: bool,
    pub m7d: bool,
    pub m80: f32,
    pub m84: f32,
    pub m6c: u32,
    pub c4: i32,
    pub c8: u32,
}

impl State {
    /// CAiSFollow::OnSignal(SIGNAL_0) with SetFormation(1, 0)'s offset given (`off`) and the range `m68`.
    pub fn pushed(off: [i32; 2], m68: f32) -> State {
        State {
            m75: false,
            m76: true,
            m78: false,
            m7a: false,
            off,
            m68,
            goal_loc: 0,
            goal: [0.0; 3],
            dist_goal: 0.0,
            dist_master: 0.0,
            f4_written: false,
            path_flag8: false,
            step: 0,
            m79: false,
            m7c: false,
            m7d: false,
            m80: 0.0,
            m84: 0.0,
            // OnSignal(SIGNAL_0): the flag word 8
            m6c: 8,
            c4: 0,
            c8: 0,
        }
    }
}

/// What the Tick reads of the master and the follower this frame.
#[derive(Clone, Debug)]
pub struct In {
    /// the master's m_posW, m_velW, its formation direction (UpdateFollowParams' m_formation_dir), m_mapLocValid
    pub mpos: [f32; 3],
    pub mvel: [f32; 3],
    pub fdir: [f32; 3],
    pub mloc: u32,
    /// the follower's m_posW and m_mapLocValid
    pub spos: [f32; 3],
    pub sloc: u32,
    /// IsNavySeal() and the follower's m_aware_counter 0 (CEntity::CountAwareness: no live enemy holds it aware)
    pub free_navy_seal: bool,
    /// the follower's m_team (the escort's bit 0x20000)
    pub team: u32,
    /// the squad's point-out flag (CSealUnit's byte 9: FollowPointMode)
    pub point_mode: bool,
}

/// Where the front stopped.
#[derive(Clone, Debug, PartialEq)]
pub enum Front {
    /// FollowPointMode: AI_RUNNING (the point-out's look and hand signal not written)
    PointMode,
    /// the start: GetDuckStance(master, the master's stance), SetStanceDelayed, CreepTick(dT, false) -- AI_RUNNING
    Start,
    /// the goal laid; `close`, `near`, whether the follower's cell is in the snake path. The rest (HideCheck on)
    /// not written.
    Goal { close: bool, near: bool, in_path: bool },
}

fn normalize(v: [f32; 3]) -> ([f32; 3], f32) {
    let l = crate::follow::length(v);
    if l == 0.0 {
        return (v, l);
    }
    // CPnt3D::Normalize: the reciprocal multiplied in
    let r = 1.0 / l;
    ([v[0] * r, v[1] * r, v[2] * r], l)
}

/// `func_005FC550`: the cell's kind (bits 0-4) 2, 4, 5 or 12.
pub fn kind_ok(cell: u32) -> bool {
    let t = (cell & 0x1f).wrapping_sub(2);
    t < 11 && (1u32 << t) & 0x40d != 0
}

fn cell_of(maps: &AiMaps, l: Loc) -> Option<(&Map, u32)> {
    let m = maps.map(l.map)?;
    Some((m, m.cell(l)?))
}

/// `func_005FD790(ai, path, index, n, &out, dir, kinds)`: from the snake's point `index`, up to `n` cells to the
/// direction's side (the other for a negative count), each in the snake's band, walkable and (asked) of a kind
/// func_005FC550 takes -- the last such cell; None without a snake, the point or its map.
pub fn side_cell(maps: &AiMaps, snake: &Snake, index: u32, n: i32, dir: [f32; 3], kinds: bool) -> Option<Loc> {
    if snake.snake_len == 0 {
        return None;
    }
    let pt = snake.points.get(index as usize)?;
    maps.map(pt.loc.map)?;
    let (mut dz, mut dx) = (-dir[2], dir[0]);
    let (mut sx, mut sz) = (0.5f32, 0.5f32);
    let mut last = pt.loc;
    let mut n = n;
    if n < 0 {
        n = -n;
        dz = -dz;
        dx = -dx;
    }
    while n > 0 {
        n -= 1;
        sx += dz;
        sz += dx;
        let cur = Loc {
            map: pt.loc.map,
            x: (pt.loc.x as i32).wrapping_add(sx as i32) as u32 & 0x1fff,
            y: (pt.loc.y as i32).wrapping_add(sz as i32) as u32 & 0x1fff,
        };
        if snake.point_in_path(cur).is_none() {
            break;
        }
        let Some((_, c)) = cell_of(maps, cur) else { break };
        if !Map::traversable(c) {
            break;
        }
        if kinds && !kind_ok(c) {
            break;
        }
        last = cur;
    }
    Some(last)
}

/// `CAiSFollow::Tick` from CheckMaster (the master given: alive) to the snake-path bit. `snake` is the master's
/// (GetLength(true) while starting rewrites its m_length, as the game's). `Err` where a step is not written.
pub fn front(c: &Consts, maps: &AiMaps, s: &mut State, snake: &mut Snake, i: &In) -> Result<Front, &'static str> {
    // the Tick's own first writes (before CheckMaster): m_7d = m_7c = 0
    s.m7d = false;
    s.m7c = false;
    // (lane n48) CheckMaster's SetFlag(8, close): close is ClosingIn's only for a Navy SEAL behind an AI master (the
    // caller refuses that one) -- false here, the flag cleared
    s.m6c &= !8;
    if i.point_mode {
        return Ok(Front::PointMode);
    }
    let to_master = [i.mpos[0] - i.spos[0], i.mpos[1] - i.spos[1], i.mpos[2] - i.spos[2]];
    s.dist_master = normalize(to_master).1;
    s.f4_written = true;
    if s.m76 && !(snake.get_length(true) < c.start_len) {
        s.m76 = false;
    }
    if s.m76 {
        return Ok(Front::Start);
    }
    let mloc = Loc::from_word(i.mloc);
    let kinds = i.free_navy_seal && cell_of(maps, mloc).is_some_and(|(_, k)| kind_ok(k));
    let index = s.off[0].clamp(c.index_lo, c.index_hi);
    let mut got = false;
    if let Some(l) = side_cell(maps, snake, index as u32, s.off[1], i.fdir, kinds) {
        s.goal_loc = l.word();
        if let Some(p) = maps.cell_center(l) {
            s.goal = p;
            got = true;
        }
    }
    if !s.m78 && got {
        s.m78 = true;
    } else if s.m78 && !got {
        s.m78 = false;
    }
    if !got {
        let b = i.fdir;
        let mut g = [i.mpos[0] + i.mvel[0] * c.ahead_t, i.mpos[1] + i.mvel[1] * c.ahead_t, i.mpos[2] + i.mvel[2] * c.ahead_t];
        let x = s.off[1] as f32 * c.cell;
        let z = -(s.off[0] as f32) * c.cell;
        let off = [b[2] * x + b[0] * z, 0.0, -b[0] * x + b[2] * z];
        g = [g[0] + off[0], g[1] + off[1], g[2] + off[2]];
        s.goal = g;
        // GetLocation's answer kept only when found (the cell untouched otherwise)
        if let Some(l) = maps.location(g) {
            s.goal_loc = l.word();
        }
    }
    let d = [s.goal[0] - i.spos[0], s.goal[1] - i.spos[1], s.goal[2] - i.spos[2]];
    s.dist_goal = normalize(d).1;
    let (mut close, mut near) = (false, false);
    if s.dist_goal <= c.close_k * s.m68 {
        close = true;
        near = true;
    } else if i.free_navy_seal && s.dist_goal <= c.near {
        near = true;
    }
    if s.m7a && !close {
        s.m7a = false;
    } else if !s.m7a && close {
        s.m7a = true;
    }
    if i.team & 0x20000 != 0 {
        return Err("the escort's hint (PlayAiSound 49, the static countdown)");
    }
    let in_path = snake.point_in_path(Loc::from_word(i.sloc)).is_some();
    if in_path {
        if !s.m75 {
            s.path_flag8 = true;
            s.m75 = true;
        }
    } else if s.m75 {
        s.path_flag8 = false;
        s.m75 = false;
    }
    Ok(Front::Goal { close, near, in_path })
}

/// `func_005EB910(formation, slot, cells)` (seal_unit.cpp): a formation slot's cell offset -- formation 2 a single
/// file straight back from the first cell (s_fileStart 1), any other the staggered column. `None` past the 8 slots.
pub fn formation_cells(formation: i32, slot: usize) -> Option<[i32; 2]> {
    const STAGGER: [[i32; 2]; 8] = [[2, 2], [3, -2], [4, -3], [5, -2], [6, 3], [7, 5], [8, -4], [9, -5]];
    if slot >= 8 {
        return None;
    }
    Some(if formation == 2 { [1 + slot as i32, 0] } else { STAGGER[slot] })
}

/// A master's follow parameters (CZSealBody 0x4dc-0x51c) as `UpdateFollowParams` keeps them: the formation's
/// direction, the saved one, its clock.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Params {
    pub formation_dir: [f32; 3],
    pub saved_dir: [f32; 3],
    pub saved_valid: bool,
    pub clock: i32,
    /// m_follow_params_are_current (InvalidateFollowParams clears it each frame)
    pub current: bool,
}

impl Params {
    /// `CZSealBody::UpdateFollowParams(dT)` (OVL2 0x5FC970) once a frame: the SEAL's flat heading (the node
    /// matrix's row 2 negated, y zeroed, normalised) -- or its flat velocity once that has pointed within the dot
    /// threshold (0.82) of the heading, above the speed threshold (800 squared), for 2000 ms -- or the saved one.
    /// The thresholds are the function's static initialisers (seal_aifollow.cpp). True when it ran (the caller
    /// then makes SetSnakePathUpdate(true, 75) on the master's snake).
    pub fn update(&mut self, vel_w: [f32; 3], row2: [f32; 3], dt: f32) -> bool {
        if self.current {
            return false;
        }
        let vel = [vel_w[0], 0.0, vel_w[2]];
        let (dir, _) = normalize([-row2[0], 0.0, -row2[2]]);
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let mut keep = true;
        if dot(vel, vel) > 800.0 {
            let (v, _) = normalize(vel);
            if dot(dir, v) > 0.82 {
                self.clock += (1000.0 * dt) as i32;
                if self.clock > 2000 {
                    let (v2, _) = normalize(v);
                    keep = false;
                    self.formation_dir = v2;
                    self.saved_dir = v2;
                }
            } else {
                self.clock = 0;
            }
        } else {
            self.clock = 0;
        }
        if keep {
            if self.saved_valid {
                self.formation_dir = self.saved_dir;
            } else {
                self.formation_dir = dir;
                self.saved_dir = dir;
            }
        }
        self.saved_valid = true;
        self.current = true;
        true
    }
}

/// Lane ai9: the Tick's tunings past the goal (OVL2 .data, r0001: data_00650CD0..0x650D30).
#[derive(Clone, Debug)]
pub struct StepConsts {
    /// 0.1: cells per world unit (`there`)
    pub cells_k: f32,
    /// 3: the path's slack in cells before a new route
    pub slack: i32,
    /// 10, 15: the route's first point far / the goal near it
    pub first_far: i32,
    pub goal_near: i32,
    /// 7: no extension and no nearer than this: a new route
    pub no_ext: i32,
    /// 4.5, 1.2, 0.25, 1.0: the throttle following the master's speed
    pub thr_k: f32,
    pub speed_k: f32,
    pub thr_lo: f32,
    pub thr_hi: f32,
    /// lane ai10: data_00650D28 (the hide cell's reach, 3), data_00650D30 (the hide look's period, 3.0)
    pub hide_reach: i32,
    pub hide_period: f32,
}

impl StepConsts {
    pub fn new(zsealetc: &overlay::Overlay) -> Option<StepConsts> {
        let w = |va: u32| -> Option<[u8; 4]> { zsealetc.at(va, 4)?.try_into().ok() };
        let f = |va: u32| Some(f32::from_le_bytes(w(va)?));
        let i = |va: u32| Some(i32::from_le_bytes(w(va)?));
        Some(StepConsts {
            cells_k: f(0x0065_0CD0)?,
            slack: i(0x0065_0CD8)?,
            first_far: i(0x0065_0CE0)?,
            goal_near: i(0x0065_0CE8)?,
            no_ext: i(0x0065_0CF0)?,
            thr_k: f(0x0065_0CF8)?,
            speed_k: f(0x0065_0D00)?,
            thr_lo: f(0x0065_0D08)?,
            thr_hi: f(0x0065_0D10)?,
            hide_reach: i(0x0065_0D28)?,
            hide_period: f(0x0065_0D30)?,
        })
    }
}

/// Lane ai9: the follower's route (`m_path`, a CAiPath) and the planner as the Tick's steps call them.
pub trait PathOps {
    /// SetTemplatePath(the master's snake path when `snake`, else 0)
    fn set_template(&mut self, snake: bool) -> Result<(), &'static str>;
    /// m_flags (0x1c): SetFlags1c(set, clear)
    fn flags1c(&mut self, set: u32, clear: u32);
    /// the word at 0x20: SetFlags(set, clear)
    fn flags20(&mut self, set: u32, clear: u32);
    /// ai::AbortPathPlan
    fn abort_plan(&mut self) -> Result<(), &'static str>;
    /// CSealCtrlAi::SetRoute(loc): the plan registered (its answer the next frame), mode 3
    fn set_route(&mut self, goal: Loc) -> Result<bool, &'static str>;
    fn is_idle(&self) -> bool;
    /// the points: the first (m_points[0]: the goal end) when any
    fn first(&self) -> Option<Loc>;
    fn rebuild_legs(&mut self) -> Result<(), &'static str>;
    /// GetLength(true), as an int (the Tick's cast)
    fn length(&mut self) -> f32;
    /// CAiMaps::CanTravelLine(at, goal, 0)
    fn can_travel_line(&self, from: Loc, to: Loc) -> Result<bool, &'static str>;
    /// CAiMaps::ExtendPath(path, at, goal)
    fn extend(&mut self, from: Loc, to: Loc) -> Result<bool, &'static str>;
    /// Lane ai10: `CAiSFollow::SetHideLook(ai)` (OVL2 0x5FDAD0): with m_6c bit 1 set already, true; else the look
    /// set where the mode allows (m_6c bit 1 then set by the caller on true). `fdir` the follow's m_b0.
    fn set_hide_look(&mut self, m6c: u32, fdir: [f32; 3]) -> Result<bool, &'static str>;
    /// Lane ai10: step 4's hide cell with the player as the master (func_00559580(&at, -m_b0, 0xd0003, &to,
    /// data_00650D18, &found) and its kind test), m_aware_counter 0 asked; `at` itself when none moves.
    fn hide_cell(&mut self, at: Loc, mloc: Loc, fdir: [f32; 3]) -> Result<Loc, &'static str>;
    /// SetAiBit2(true), SetGoalPos(GOAL 3, the cell, 5.0)
    fn set_hide_goal(&mut self, to: Loc) -> Result<(), &'static str>;
    /// Moving(ai): m_goal_type 3 with a goal point or direction valid
    fn moving(&self) -> bool;
    /// StampHas(m_stamp, ~0): the alert stamp's bits
    fn stamped(&self) -> Result<bool, &'static str>;
    /// ClearGoal(GOAL 3)
    fn clear_goal3(&mut self);
}

/// Lane ai9: what the steps read besides the follow's words.
pub struct StepIn {
    pub close: bool,
    pub near: bool,
    pub in_path: bool,
    /// the follower's m_mapLocValid, the master's (m_c0)
    pub at: Loc,
    pub mloc: Loc,
    /// m_bc: the master's speed (its m_velW's length), m_64 (the offset's length)
    pub master_speed: f32,
    pub m64: f32,
    /// the master's GetMaxZMotion forward speed for its state (GetThrottleFromSpeed's axis 0), None where not known
    pub master_max_fwd: Option<f32>,
    /// the master's controller m_speed (the throttle floor's other bound)
    pub master_ctl_speed: Option<f32>,
    pub master_is_player: bool,
    pub dt: f32,
    /// lane ai10: the follow's m_b0 (the master's formation direction), the state stack's m_timer (SIGNAL_0's
    /// 0, the Tick's dT added after each running Tick)
    pub fdir: [f32; 3],
    pub timer: f32,
}

/// What the steps leave for the controller: the speed factor asked (func_00570F90's `t`), and the
/// stance asked by StanceCheck (SetStanceDelayed(stance, delay); `None` none).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StepOut {
    pub speed: Option<f32>,
    /// m_aibit2 written (SetAiBit2) where GetAiAware() >= 2: the caller's alertness decides (the value asked)
    pub bit2: bool,
    /// lane ai10: step 4's own SetAiBit2(true) (not under the alertness's gate)
    pub bit2_direct: bool,
}

fn cell_dist(a: Loc, b: Loc) -> i32 {
    (a.x as i32 - b.x as i32).abs() + (a.y as i32 - b.y as i32).abs()
}

/// Lane ai9: `CAiSFollow::Tick` from HideCheck to its return (seal_aifollow.cpp), after [`front`]'s goal
/// (`Front::Goal`): HideCheck ([`hide_check`]) then the step machine ([`steps_after`]); StanceCheck is the
/// caller's ([`stance_check`], between the two). Lane ai10: steps 4 (the player master: the hide cell, the
/// hide look, the goal), 5 (the walk there) and 7/8 (the look's period on the stack's m_timer, m_80's wait).
pub fn steps(c: &StepConsts, s: &mut State, i: &StepIn, path: &mut dyn PathOps) -> Result<StepOut, &'static str> {
    let hide = hide_check(s, i, path)?;
    steps_after(c, s, i, hide, path)
}

/// Lane ai10: `CAiSFollow::HideCheck(ai, close, Hiding(step), &step)` (OVL2 0x5FC7D0): m_79 follows the hiding
/// (steps 4-7); a hiding follower not close whose master is more than m_c4 cells off m_c8 goes back to step 0;
/// still hiding, SetHideLook (m_6c bit 1 set when it answers true). Answers the hide (StanceCheck's third
/// argument, SetAiBit2's).
pub fn hide_check(s: &mut State, i: &StepIn, path: &mut dyn PathOps) -> Result<bool, &'static str> {
    let hiding = matches!(s.step, 4..=7);
    if s.m79 && !hiding {
        s.m79 = false;
    }
    if !s.m79 && hiding {
        s.m79 = true;
    }
    let mut hide = hiding;
    if hiding && !i.close && cell_dist(Loc::from_word(i.mloc.word()), Loc::from_word(s.c8)) > s.c4 {
        s.step = 0;
        hide = false;
    }
    if hide {
        set_hide_look(s, i, path)?;
    }
    Ok(hide)
}

fn set_hide_look(s: &mut State, i: &StepIn, path: &mut dyn PathOps) -> Result<bool, &'static str> {
    let done = path.set_hide_look(s.m6c, i.fdir)?;
    if done {
        s.m6c |= 2;
    }
    Ok(done)
}

/// The steps after HideCheck and StanceCheck (`hide` HideCheck's answer).
pub fn steps_after(c: &StepConsts, s: &mut State, i: &StepIn, hide: bool, path: &mut dyn PathOps) -> Result<StepOut, &'static str> {
    let mut out = StepOut::default();
    let mut step = s.step;
    out.bit2 = i.close || hide;
    match step {
        0 => {
            if i.close {
                path.set_template(false)?;
                s.m80 = 0.0;
                step = 4;
            } else {
                if i.in_path {
                    path.set_template(true)?;
                    path.flags1c(0x20, 0);
                } else {
                    path.set_template(false)?;
                    path.flags1c(0, 0x20);
                }
                path.abort_plan()?;
                path.set_route(Loc::from_word(s.goal_loc))?;
                step = 2;
            }
        }
        2 | 3 => {
            if step == 2 {
                if path.is_idle() {
                    if path.first().is_none() {
                        s.m80 = 2.5;
                        step = 8;
                    } else {
                        path.rebuild_legs()?;
                        step = 3;
                    }
                }
            }
            if step == 3 {
                let goal = Loc::from_word(s.goal_loc);
                if let Some(first) = path.first() {
                    let d_goal = cell_dist(first, goal);
                    let d_seal = cell_dist(goal, i.at);
                    let d_first = cell_dist(first, i.at);
                    let there = d_seal as f32 <= c.cells_k * (i.m64 + s.m68);
                    if i.at.map == goal.map {
                        let len = path.length() as i32;
                        let d = cell_dist(i.at, goal);
                        if path.can_travel_line(i.at, goal)? && d + c.slack < len {
                            step = 0;
                        }
                    }
                    let keep = (c.first_far < d_first && d_goal < c.goal_near) || d_goal == 0;
                    path.flags20((!there) as u32, there as u32);
                    if !i.close && !keep && !path.extend(i.at, goal)? && d_first <= c.no_ext {
                        step = 0;
                    }
                    if i.close && (d_first == 0 || i.master_speed < 10.0) {
                        step = 4;
                        s.m80 = 0.0;
                    }
                    let mut thr = 1.0f32;
                    if s.dist_goal <= c.thr_k * s.m68 {
                        let max = i.master_max_fwd.ok_or("GetThrottleFromSpeed: the master's GetMaxZMotion for its state")?;
                        thr = (i.master_speed * c.speed_k / max).abs();
                        let lo = i.master_ctl_speed.ok_or("the master's m_speed")?.min(c.thr_lo);
                        thr = if thr > c.thr_hi { c.thr_hi } else if thr < lo { lo } else { thr };
                    }
                    out.speed = Some(thr);
                    s.m7d = true;
                } else if i.close {
                    s.m80 = 0.0;
                    step = 4;
                } else {
                    step = 0;
                }
            }
        }
        4 => {
            s.c8 = i.mloc.word();
            s.c4 = 1;
            step = 7;
            // lane aigoto2: behind an AI master step 4 is the wait alone (the hide cell, look and goal are the player's)
            if !i.master_is_player {
                s.step = step;
                return Ok(out);
            }
            path.set_template(false)?;
            let to = path.hide_cell(i.at, i.mloc, i.fdir)?;
            set_hide_look(s, i, path)?;
            s.m7c = true;
            if to.x != i.at.x || to.y != i.at.y {
                path.set_hide_goal(to)?;
                out.bit2 = true;
                out.bit2_direct = true;
                step = 5;
                s.c4 = c.hide_reach;
            }
        }
        5 => {
            if path.moving() {
                if path.stamped()? {
                    path.clear_goal3();
                    s.m7c = false;
                } else {
                    s.m7c = true;
                }
            } else {
                s.m6c &= !2;
                s.m80 = 0.0;
                step = 7;
            }
        }
        7 | 8 => {
            s.m7c = true;
            if !(i.timer < s.m84) {
                s.m6c &= !2;
                s.m84 = c.hide_period + i.timer;
            }
            if !(s.m80 <= 0.0) {
                s.m80 -= i.dt;
                if s.m80 <= 0.0 {
                    s.m80 = 0.0;
                    step = 0;
                }
            }
        }
        _ => return Err("CAiSFollow::Tick: an unknown step"),
    }
    s.step = step;
    Ok(out)
}

/// Lane ai9: what StanceCheck reads: the follower's m_stance and m_stance_asked, its place, its top state the
/// follow (AiStateIs(9): GetDuckStance's CQB reach), the master's stance (GetStance(false): 0 stand, 1 crouch,
/// 2 prone, else none of them), place and node row 2, a player or not; the follower a Navy SEAL.
pub struct StanceIn {
    pub stance: i32,
    pub asked: i32,
    pub pos: [f32; 3],
    pub master_stance: i32,
    pub master_pos: [f32; 3],
    pub master_row2: [f32; 3],
    pub master_is_player: bool,
    pub navy: bool,
    pub team: u32,
}

/// `CSealCtrlAi::GetDuckStance(leader, stance)` (OVL2 0x5632A0) for a Navy SEAL in the follow (reach 100: its
/// state 9), the switches data_0066B040 / data_0066B038 clear (bss, written by no offline path: every record's
/// `fg` line has B038 0): the leader within reach and the SEAL in front of its facing (cos 0.9) -- a crouch when
/// the leader stands, else prone.
pub fn duck_stance(i: &StanceIn) -> Option<i32> {
    if !i.navy {
        return None;
    }
    let d = [i.pos[0] - i.master_pos[0], i.pos[1] - i.master_pos[1], i.pos[2] - i.master_pos[2]];
    let (d, dist) = normalize(d);
    if !(dist < 100.0) {
        return None;
    }
    let m = i.master_row2;
    if -m[0] * d[0] + -m[1] * d[1] + -m[2] * d[2] > 0.9 {
        Some(if i.master_stance == 0 { 1 } else { 2 })
    } else {
        None
    }
}

/// `CAiSFollow::StanceCheck(ai, match, moving)` (OVL2 0x5FCD30) with SetStanceDelayed: the stance asked and its
/// delay (the asked stance changed: m_stance_asked, m_280), drawing from `rand` (FollowRand's and
/// SetStanceDelayed's -1 draw: the game's one stream). None: nothing asked.
pub fn stance_check(i: &StanceIn, matched: bool, moving: bool, rand: &mut dyn FnMut() -> i32) -> Option<(i32, f32)> {
    let cur = i.stance;
    let mut delay = -1.0f32;
    let mut stance = cur;
    if i.team & 0x20000 != 0 {
        stance = 0;
    } else {
        let want = if (0..=2).contains(&i.master_stance) { i.master_stance } else { cur };
        if matched || moving {
            if moving && cur == 0 {
                stance = if i.master_is_player { 1 } else { want };
            }
            if let Some(s) = duck_stance(i) {
                stance = s;
                delay = 2.0 + 1.0 * (4.656_613e-10f32 * rand() as f32);
            } else if want != 0 {
                stance = want;
            }
        } else if i.master_is_player || i.navy {
            stance = 1;
        } else {
            stance = 0;
        }
    }
    if stance == cur {
        return None;
    }
    // SetStanceDelayed
    if stance == i.asked {
        return None;
    }
    if delay == -1.0 {
        let r = 4.656_613e-10f32 * rand() as f32;
        delay = 0.25 + (1.2 - 0.25) * r;
    }
    Some((stance, delay))
}

/// `func_005FE4C0`: a segment against a wedge's edge in the XZ plane (0 outside, 1 inside, 3 crossing).
fn edge_test(e0: [f32; 3], e1: [f32; 3], s0: [f32; 3], s1: [f32; 3]) -> i32 {
    let eps = 0.0f32;
    let mut nz = e0[0] - e1[0];
    let mut nx = e1[2] - e0[2];
    let d1 = [s1[0] - e1[0], s1[2] - e1[2]];
    let d0 = [s0[0] - e1[0], s0[2] - e1[2]];
    let mut a = nx * d1[0] + nz * d1[1];
    let mut b = nx * d0[0] + nz * d0[1];
    if a < -eps && b < -eps {
        return 0;
    }
    if !(a <= eps) && !(b <= eps) {
        return 1;
    }
    nz = s0[0] - s1[0];
    nx = s1[2] - s0[2];
    let d2 = [e1[0] - s1[0], e1[2] - s1[2]];
    let d3 = [e0[0] - s1[0], e0[2] - s1[2]];
    a = nx * d2[0] + nz * d2[1];
    b = nx * d3[0] + nz * d3[1];
    if a < -eps && b < -eps {
        return 0;
    }
    if !(a <= eps) && !(b <= eps) {
        return 0;
    }
    3
}

/// `func_005FE1F0`: whether the segment a-b crosses the wedge from `origin` along `dir`.
pub fn wedge_crossed(origin: [f32; 3], dir: [f32; 3], a: [f32; 3], b: [f32; 3], len: f32, back: f32, spread: f32) -> bool {
    let side = [-dir[2], 0.0, dir[0]];
    let mul = |v: [f32; 3], k: f32| [v[0] * k, v[1] * k, v[2] * k];
    let t0 = mul(dir, -back);
    let w = len * spread;
    let dl = mul(dir, len);
    let sw = mul(side, w);
    let t1 = [dl[0] + sw[0], dl[1] + sw[1], dl[2] + sw[2]];
    let t2 = [dl[0] - sw[0], dl[1] - sw[1], dl[2] - sw[2]];
    let s0 = [a[0] - origin[0], a[1] - origin[1], a[2] - origin[2]];
    let s1 = [b[0] - origin[0], b[1] - origin[1], b[2] - origin[2]];
    let mut n = edge_test(t0, t1, s0, s1);
    if n < 3 {
        n += edge_test(t1, t2, s0, s1);
        if n < 3 {
            n += edge_test(t2, t0, s0, s1);
        }
    }
    n >= 3
}

/// Lane ai9: what MasterSees (func_005FAE70's inline over func_005FD150) reads.
pub struct SeeIn {
    pub team: u32,
    /// the master's weapon state (GetWeaponState), m_posW, node row 2, its cell inside (func_005561C0: None not
    /// known)
    pub master_weapon_state: i32,
    pub master_pos: [f32; 3],
    pub master_row2: [f32; 3],
    pub master_inside: Option<bool>,
    /// the follower's m_posW, its body m_state (func_00569530: 4), and the point its follow mode sends it to
    /// (func_005FD460: None when it finds none)
    pub pos: [f32; 3],
    pub body_state: i32,
    pub point: Option<[f32; 3]>,
}

/// `MasterSees(f, ai, mark)` for a player master, offline, the duck switch clear: Ok(sees); flag 4 of m_6c set
/// when it does not, if `mark`. Refused where the master's cell inside (40 or 100 deep) decides and is not known.
pub fn master_sees(s: &mut State, i: &SeeIn, mark: bool) -> Result<bool, &'static str> {
    if i.team & 0x20000 != 0 && i.master_weapon_state != 1 {
        return Ok(true);
    }
    let b = s.m6c & 4 == 0;
    let dist = s.dist_master;
    let r = if i.body_state == 4 {
        true
    } else {
        let spread = (0.698_131_7f32 as f64).tan() as f32;
        let dir = [-i.master_row2[0], -i.master_row2[1], -i.master_row2[2]];
        let one = |inside: bool| -> bool {
            let mut range = if inside { 40.0f32 } else { 100.0 };
            if i.master_weapon_state == 2 {
                range *= 0.5;
            }
            if !(dist <= range * 1.25) && b {
                return true;
            }
            match i.point {
                None => false,
                Some(pt) => !wedge_crossed(i.master_pos, dir, i.pos, pt, range, 20.0, spread),
            }
        };
        match i.master_inside {
            Some(k) => one(k),
            None => {
                let (x, y) = (one(true), one(false));
                if x != y {
                    return Err("MasterSees: the master's cell inside (func_005561C0) decides the range");
                }
                x
            }
        }
    };
    if mark {
        if r {
            s.m6c &= !4;
        } else {
            s.m6c |= 4;
        }
    }
    Ok(r)
}
