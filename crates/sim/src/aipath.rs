//! Lane ai9: the AI's route planner -- `CAiPath` planned through the planner queue's A* search, written
//! from the decomp (`ai/ai_astar.cpp`: the four planners' fcost / is_traversable / dist / is_goal,
//! CAiStar::find_path over the open heap and the closed list, CreatePlanner, PathPlanBegin / AddLeg /
//! Execute, AbortPathPlan, TickPathPlanner; `ai/ai_path.cpp`: plan_setup, plan_addleg, plan_legcomplete,
//! plan_complete, PostProcess, SmoothPath / SmoothPathLeg and `_SmoothLineCallback`, UpdatePointFlags,
//! UpdatePathWidth, RebuildLegs, GetLegBoundary, GetLength, Clear, AppendPathLoc, PopPoint, SetPathType;
//! `ai/ai_maps.cpp`: RegisterPathPlan, ExtendPath) and held to the port's `[ai] <id> p` / `F` lines by
//! `tests/plan_record.rs`.
//!
//! What the port's host build computes is what is written: single precision as SSE rounds it (the port's
//! -mfpmath=sse), the node's costs shorts, the heap MSL's (include/algorithm: push_heap, pop_heap,
//! __insert_heap_down). The search is run to its end in one call: the game's tick budget (timerlimit's T0
//! counts) only splits a search over frames -- the lists and the cells' marks persist between ticks, so
//! the answer is the same unless it takes 200 ticks (ASTAR_FAILURE_MANYTICKS, not modelled: the records'
//! answers all arrive the next frame).
//!
//! The cells' dynamic bits are inputs: `occupied` (CAiMaps::SetOccupied's, the `[ai] o` lines); the
//! overlays (`ai::overlays`, CVehicle's) are taken as empty; cells a run-time call made soil 13
//! (func_00556EE0) are not known -- a cell's soil is the file's, its collision soil read as default
//! (`_reset_cell` at load). Every branch that needs what is not known refuses with `Err`.

use crate::aimap::{AiMaps, Loc, Map};
use crate::snake::{self, Point};
use std::collections::HashMap;

/// `CAiPath::PATH_STATE`.
pub const UNKNOWN: i32 = 0;
pub const INQUEUE: i32 = 1;
pub const PLANNING: i32 = 2;
pub const ABORT: i32 = 3;
pub const COMPLETE: i32 = 4;
pub const FAILED: i32 = 5;

/// `CAiPath::ASTAR_STATUS`.
pub const ASTAR_STATUS_UNKNOWN: i32 = -1;
pub const ASTAR_SUCCESS: i32 = 0;
pub const ASTAR_FAILURE_MANYTICKS: i32 = 2;
pub const ASTAR_FAILURE_TOOLONG: i32 = 3;
pub const ASTAR_FAILURE_NONEOPEN: i32 = 4;
pub const ASTAR_FAILURE_OUTOFTIME: i32 = 5;
pub const ASTAR_FAILURE_UNKNOWN: i32 = 6;

/// `CAiPath::PATH_TYPE`.
pub const PATH_DEFAULT: u32 = 0;
pub const PATH_BASIC: u32 = 1;
pub const PATH_STEALTH: u32 = 2;
pub const PATH_RESTRAINED: u32 = 3;

const SOIL_WATER: u32 = 2;
const SOIL_ROAD: u32 = 3;
const SOIL_CLIMB: u32 = 6;
const SOIL_STEEP: u32 = 11;
const SOIL_COLLISION: u32 = 13;

/// The open list's and the closed list's storage (CAiStar::Init's reserves: a full list fails the search).
const OPEN_CAP: usize = 1024;
const CLOSED_CAP: usize = 24576;

/// The planners' tunings (ai_astar.cpp's initialised variables, OVL2 .data, r0001).
#[derive(Clone, Debug, PartialEq)]
pub struct Consts {
    /// s_typeBias's initial value (0x64F8D0, 1.0f: the search sets it from the path before any read)
    pub type_bias0: f32,
    /// s_basicWetCost (0x64F8E0, 5.0) and s_basicOffRoadCost (0x64F8E8, 1.5)
    pub basic_wet: f32,
    pub basic_off_road: f32,
    /// s_allDirs (the eight directions a node is left by, in order)
    pub all_dirs: [u8; 8],
    /// the diagonal's factor (CAiPlanner::fcost's literal 1.3f: code, not data -- a field so a test's
    /// negative control can move it)
    pub diag: f32,
    /// (lane ai23) s_hideHeight (0x64F8C8, 8.0): CAiHidePlanner::is_goal's line, both ends raised by it
    pub hide_height: f32,
    /// (lane ai23) seal_aistate.cpp's: func_005F0CD0's search step (data_00650BD8), CAiSPlan's range margin
    /// (data_00650BC8) and its tolerance with none set (data_00650BD0, an int)
    pub cell_step: f32,
    pub plan_margin: f32,
    pub plan_tol: i32,
}

impl Consts {
    pub fn new(zsealetc: &overlay::Overlay) -> Option<Consts> {
        let f = |va: u32| Some(f32::from_le_bytes(zsealetc.at(va, 4)?.try_into().ok()?));
        let c = Consts {
            type_bias0: f(0x0064_F8D0)?,
            basic_wet: f(0x0064_F8E0)?,
            basic_off_road: f(0x0064_F8E8)?,
            all_dirs: [0, 1, 2, 3, 4, 5, 6, 7],
            diag: 1.3,
            hide_height: f(0x0064_F8C8)?,
            cell_step: f(0x0065_0BD8)?,
            plan_margin: f(0x0065_0BC8)?,
            plan_tol: i32::from_le_bytes(zsealetc.at(0x0065_0BD0, 4)?.try_into().ok()?),
        };
        Some(c)
    }
}

/// The cell's word as the planner reads it after the map's load: the collision soil reset to default
/// (`_reset_cell`), the occupied bit cleared (`[ai] o`'s set is the whole of it).
pub(crate) fn soil(cell: u32) -> u32 {
    let s = cell & 0x1f;
    if s == SOIL_COLLISION { 1 } else { s }
}
fn traversable_soil(s: u32) -> bool {
    !matches!(s, 0 | 8 | 9 | 10)
}
fn same(a: Loc, b: Loc) -> bool {
    a.x == b.x && a.y == b.y
}

/// `GetCellAction` (x and y compared, the map aside), only where the cell's action bit is set
/// (ValidateCells keeps the bit only where the table has the action).
pub(crate) fn cell_action<'m>(map: &'m Map, l: Loc, cell: u32) -> Option<&'m crate::aimap::Action> {
    if cell & 0x80 == 0 {
        return None;
    }
    map.actions.iter().find(|a| same(a.loc, l))
}

/// A path's template (`m_template`, a CAiPath: the master's snake path) as PointInPath reads it -- a
/// snapshot: the game holds a pointer, so the caller refreshes it before each use (the plan's tick, a
/// RebuildLegs, an ExtendPath).
#[derive(Clone, Debug, PartialEq)]
pub struct Template {
    pub points: Vec<Point>,
    pub flags: u32,
}

impl Template {
    pub fn from_snake(s: &snake::Snake) -> Template {
        Template { points: s.points.clone(), flags: s.flags }
    }
    pub fn from_path(p: &Path) -> Template {
        Template { points: p.points.clone(), flags: p.flags }
    }
    /// `CAiPath::PointInPath(loc, &index)`: a point on the cell's map within its width (x and y distances
    /// summed), its index counted from the end; none without flag 4.
    pub fn point_in_path(&self, loc: Loc) -> Option<u32> {
        if self.points.is_empty() || self.flags & 4 == 0 {
            return None;
        }
        let n = self.points.len();
        for (i, p) in self.points.iter().enumerate() {
            if p.loc.map == loc.map && p.loc.x.abs_diff(loc.x) + p.loc.y.abs_diff(loc.y) <= p.width {
                return Some((n - i - 1) as u32);
            }
        }
        None
    }
}

/// `CAiPathStats`' counts the search reads and writes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub nodes_searched: i32,
    pub nodes_added: i32,
    pub nodes_removed: i32,
    pub nodes_visited: i32,
    pub nodes_left: i32,
    pub path_length: i32,
    pub path_cost: i32,
    pub ticks: i32,
}

/// `CAiPath`: the planned points in the game's order (`points[0]` the goal, the last the next point to
/// walk), the legs (two cells and a map each), the plan's state.
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    pub points: Vec<Point>,
    /// m_custom with its planner: an AI state's own (lane ai23: CAiHidePlanner, the only one the game makes --
    /// SetPlanner's; DeletePlanner(true) after the leg's search drops it)
    pub custom: Option<Hide>,
    /// m_type (PATH_TYPE), m_type_bias
    pub path_type: u32,
    pub type_bias: f32,
    pub template: Option<Template>,
    pub priority: f32,
    /// m_flags (0x1c): 1 smooth, 4 snake, 8 keep to the template, 0x10 off occupied cells, 0x20 the
    /// region detour, 0x40 print
    pub flags: u32,
    /// m_app_flags (0x20: the follow's FOLLOW_PATH::SetFlags word)
    pub app_flags: u32,
    /// m_unk24: the cross-map route's mask
    pub mask: u32,
    pub legcount: u32,
    pub planleg: u32,
    pub curleg: u32,
    /// m_waypts: two cells a leg
    pub waypts: Vec<Loc>,
    /// m_maps: a leg's map by id (None: AppendPathLoc's null map)
    pub maps: Vec<Option<u32>>,
    pub stats: Stats,
    pub state: i32,
    pub status: i32,
    pub length: f32,
    pub tolerance: u32,
    pub search_limit: u32,
    pub unk90: u32,
    pub snake_len: u32,
    pub path_id: u32,
    /// in the planner queue (`ai::path_queue`)
    pub queued: bool,
    /// (lane n50) queued since the planner's task last ran -- not a game word: "ai_route_planner" (st_core.cpp, priority
    /// 10.5) runs after every PreTick (entity_pre_tick, 1.0), so a route a state queues in its PreTick has no points until
    /// the next frame ([`tick_planner_task`]; the caller clears it at the frame's start)
    pub fresh: bool,
}

impl Default for Path {
    /// `CAiPath::CAiPath`: no plan, flags 3, bias 1 (m_status left unbuilt: the constructor never writes
    /// it -- 0 here).
    fn default() -> Path {
        Path {
            points: vec![],
            custom: None,
            path_type: PATH_DEFAULT,
            type_bias: 1.0,
            template: None,
            priority: 0.0,
            flags: 3,
            app_flags: 0,
            mask: 0,
            legcount: 0,
            planleg: 0,
            curleg: 0,
            waypts: vec![],
            maps: vec![],
            stats: Stats::default(),
            state: UNKNOWN,
            status: 0,
            length: 0.0,
            tolerance: 0,
            search_limit: 0,
            unk90: 0,
            snake_len: 0,
            path_id: 0,
            queued: false,
            fresh: false,
        }
    }
}

/// `CAiHidePlanner` (seal_aistate.cpp, table 0x6696B0: reset 0x5F8560, is_goal 0x5F8570, dist 0x5F86B0; fcost and
/// is_traversable CAiPlanner's): made by func_005F0B30 (`hide` true) and func_005F0990 (false), distance 5, threshold
/// 0.5. Its goal: a cell other than the search's start, at least `dist` cells (x + y) from it, from which the line to
/// the leg's goal cell -- both ends 8 up (s_hideHeight, 0x64F8C8) -- is seen through at most (`hide`) or at least the
/// threshold (`CAiMap::ComputeLineVisibility(a, b, 0, h, h)`: [`cell_line_visibility`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hide {
    pub hide: bool,
    pub dist: i32,
    pub thresh: f32,
    pub height: f32,
    /// m_start (reset's)
    pub start: Loc,
}

impl Hide {
    /// The pushes' `new CAiHidePlanner(hide, 5, 0.5f)`; `height` s_hideHeight.
    pub fn new(hide: bool, height: f32) -> Hide {
        Hide { hide, dist: 5, thresh: 0.5, height, start: crate::aimap::INVALID }
    }
    fn is_goal(&self, map: &Map, a: Loc, b: Loc, action_offset: f32) -> Result<bool, &'static str> {
        let hd = (a.x.abs_diff(self.start.x) + a.y.abs_diff(self.start.y)) as i32;
        if !(self.start.x == a.x && self.start.y == a.y) && (self.dist == 0 || hd >= self.dist) {
            let vis = cell_line_visibility(map, a, b, 0, self.height, self.height, action_offset)?;
            return Ok(if self.hide { vis <= self.thresh } else { vis >= self.thresh });
        }
        Ok(false)
    }
}

/// `CAiMap::ComputeLineVisibility(from, to, flags, hfrom, hto)` (ai_mapwalk.cpp): each end at its cell's altitude
/// raised by its height, the cell-to-cell WalkLine at 0.2 -- with flag 1 `_VisLineCallback`, else
/// `_VisSeeLineCallback` (an opaque cell, or a shut door / type-7 action, blocks the line whole, then the same) --
/// what the walk lost held in [0, 1] and taken from 1; 0 when an end has no altitude or the walk stops. The doors'
/// state is the file's (`_reset_cell`'s 0): a door opened at run time is the caller's to refuse.
pub fn cell_line_visibility(map: &Map, from: Loc, to: Loc, flags: u32, hfrom: f32, hto: f32, action_offset: f32) -> Result<f32, &'static str> {
    let (Some(c0), Some(c1)) = (map.cell(from), map.cell(to)) else { return Ok(0.0) };
    let y0 = map.altitude(c0) + hfrom;
    let y1 = map.altitude(c1) + hto;
    let mut vis = 0.0f32;
    let ok = map.walk_line(from, Ok(to), 0.2, action_offset, &mut |s| {
        let cell = s.cell;
        let sl = soil(cell);
        if flags & 1 == 0 {
            if matches!(sl, 0 | 8 | 10) {
                vis = 1.0;
            } else if cell & 0x80 != 0
                && let Some(a) = cell_action(map, s.loc, cell)
            {
                let ty = if a.type_invalid { 0 } else { a.kind };
                if (ty == 1 || ty == 7) && a.state == 0 {
                    vis = 1.0;
                }
            }
        }
        let y = y0 * (1.0 - s.t) + y1 * s.t;
        let alt = map.altitude(cell);
        if alt > y && cell >> 25 & 1 == 0 && sl != 10 {
            vis = 1.0;
        } else if s.dist > crate::sight::COVER_RANGE && flags & 2 == 0 {
            let (h, cover) = match sl {
                12 => crate::sight::GRASS,
                4 => crate::sight::BRUSH,
                5 => crate::sight::FOREST,
                _ => (0.0, 0.0),
            };
            if !(alt + h < y) {
                vis += cover;
            }
        }
        vis < 1.0
    });
    if !ok {
        return Ok(0.0);
    }
    Ok(1.0 - vis.clamp(0.0, 1.0))
}

/// The world the planner reads: the maps and the occupied cells.
pub struct World<'a> {
    pub maps: &'a AiMaps,
    pub occupied: &'a dyn Fn(Loc) -> bool,
}

impl Path {
    /// `IsPlanning`: queued, planning or aborting.
    pub fn is_planning(&self) -> bool {
        ((self.state - 1) as u32) < 3
    }
    /// `IsIdle`: none of the three.
    pub fn is_idle(&self) -> bool {
        (self.state - 1) as u32 > 2
    }
    /// `HasPoints`: points made and the plan complete.
    pub fn has_points(&self) -> bool {
        !self.points.is_empty() && self.state == COMPLETE
    }
    /// `SetFlags(set, clear)` on m_flags (0x1c).
    pub fn set_flags(&mut self, set: u32, clear: u32) {
        self.flags &= !clear;
        self.flags |= set;
    }
    /// FOLLOW_PATH::SetFlags1c: the same word.
    pub fn set_flags1c(&mut self, set: u32, clear: u32) {
        self.set_flags(set, clear);
    }
    /// FOLLOW_PATH::SetFlags: the word at 0x20 (m_app_flags).
    pub fn set_flags20(&mut self, set: u32, clear: u32) {
        self.app_flags &= !clear;
        self.app_flags |= set;
    }
    /// `SetTemplatePath`.
    pub fn set_template(&mut self, t: Option<Template>) {
        self.template = t;
    }
    /// `SetPathType`: set unless planning; whether the path has it now.
    pub fn set_path_type(&mut self, t: u32) -> bool {
        if self.state != PLANNING {
            self.path_type = t;
        }
        t == self.path_type
    }
    /// `PopPoint`: the last point off, its cell handed back.
    pub fn pop_point(&mut self) -> Option<Loc> {
        self.points.pop().map(|p| p.loc)
    }
    /// (lane ai14) `CAiPath::InsertPathLoc(loc, map)` (0x526C10's place, FindDetour's last call; the map unread):
    /// idle -- an empty path made of the cell and complete, a finished one given the cell as its last point unless
    /// it is last already; the id moved on after.
    pub fn insert_path_loc(&mut self, loc: Loc) -> bool {
        let mut ok = false;
        if self.is_idle() {
            if self.points.is_empty() {
                self.points.push(Point { loc, width: 0, flags: 0 });
                self.state = COMPLETE;
                ok = true;
            } else if self.has_points() && self.points.last().map(|p| p.loc) != Some(loc) {
                self.points.push(Point { loc, width: 0, flags: 0 });
                ok = true;
            }
        }
        if ok {
            self.increment_path_id();
        }
        ok
    }

    /// (lane aibody11) `CAiPath::InsertPathLoc(loc, map, 0, true)` (OVL2 0x526810, the routes' 0x5556A0 and
    /// 0x555420 call it): idle -- an empty path made of the cell (one leg: the cell twice, the map) and complete; a
    /// finished one given the cell at index `size - 0` (the end: the next point to walk), with no test of the last
    /// point and no id moved on (the leg search's answer unused, PrintPath a debug dump). `map` GetMapByIndex's.
    pub fn insert_path_loc_end(&mut self, loc: Loc, map: Option<u32>) -> bool {
        if !self.is_idle() {
            return false;
        }
        if self.points.is_empty() {
            self.points.push(Point { loc, width: 0, flags: 0 });
            self.waypts.push(loc);
            self.waypts.push(loc);
            self.maps.push(map);
            self.state = COMPLETE;
            self.legcount = 1;
            true
        } else if self.has_points() {
            self.points.push(Point { loc, width: 0, flags: 0 });
            true
        } else {
            false
        }
    }
    /// (lane aibody11) `SmoothPath(force)` for the routes' give-back (0x555420's `SmoothPath(false)`).
    pub fn smooth(&mut self, w: &World, force: bool) -> Result<bool, &'static str> {
        self.smooth_path(w, force)
    }

    /// (lane ai14) `CAiPath::FindDetour(from, pos, goal, cells)` (OVL2 0x524170, ai_path.cpp; CAiSAvoid::Begin's in
    /// mode 3, `cells` 3): a cell to step aside to put at the path's end. From the path's last point (the one before
    /// when the last is `goal`: PopPoint), the way from `from` to it (GetClosestDir(from, to)'s GetDirVec), lines
    /// walked from `from`'s cell to `pos` + the square of that way x 10 x cells -- one side, then the other --
    /// (`_DetourLineCallback`, 0x524660: `from` itself passed over; a cell both CanTravelLine(from, cell) and
    /// CanTravelLine(cell, to) taken; past the range the walk stops), the cell found inserted (InsertPathLoc).
    /// Err where the game reads past the points (the one point popped: m_points[-1]).
    pub fn find_detour(&mut self, maps: &AiMaps, from: Loc, pos: [f32; 3], goal: Loc, cells: i32) -> Result<bool, &'static str> {
        if !self.has_points() {
            return Ok(false);
        }
        let mut to = self.points.last().unwrap().loc;
        if to == goal && !self.points.is_empty() {
            self.pop_point();
            to = self.points.last().ok_or("CAiPath::FindDetour: its one point popped (m_points[-1] read)")?.loc;
        }
        if from.map != to.map {
            return Ok(false);
        }
        let map = maps.map(from.map).ok_or("CAiPath::FindDetour: GetMapByIndex(from) none")?;
        // GetClosestDir(from, to): the cells' difference (unsigned, read as int), normalised
        let mut v = [(to.x.wrapping_sub(from.x) as i32) as f32, 0.0f32, (to.y.wrapping_sub(from.y) as i32) as f32];
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        if l != 0.0 {
            let inv = 1.0 / l;
            v = [v[0] * inv, v[1] * inv, v[2] * inv];
        }
        let v = crate::aimap::dir_vec(crate::hide::closest_dir(v)).ok_or("GetDirVec")?;
        let range = 10.0f32 * cells as f32;
        let mut side = [-v[2], 0.0f32, v[0]];
        let off = maps.action_offset;
        let mut found: Option<Loc> = None;
        for pass in 0..2 {
            if pass == 1 {
                side = [-side[0], -side[1], -side[2]];
            }
            let m = [side[0] * range, side[1] * range, side[2] * range];
            let end = [pos[0] + m[0], pos[1] + m[1], pos[2] + m[2]];
            map.walk_line(from, Err(end), 0.2, off, &mut |s| {
                if s.loc == from {
                    return true;
                }
                if map.can_travel_line(from, s.loc, off) && map.can_travel_line(s.loc, to, off) {
                    found = Some(s.loc);
                    return false;
                }
                s.dist <= range
            });
            if found.is_some() {
                break;
            }
        }
        Ok(match found {
            Some(l) => self.insert_path_loc(Loc { map: map.id, ..l }),
            None => false,
        })
    }

    /// `IncrementPathId` (PrintPath's flag 0x40 draws nothing).
    pub fn increment_path_id(&mut self) {
        self.path_id = self.path_id.wrapping_add(1);
    }
    /// `CAiPathStats::reset`.
    fn stats_reset(&mut self) {
        self.stats = Stats::default();
    }

    /// `GetLength(force)`: summed afresh when none is kept or forced, a step between points on one map its
    /// straight distance; 0 without points.
    pub fn get_length(&mut self, force: bool) -> f32 {
        if !self.points.is_empty() && (self.length == 0.0 || force) {
            self.length = 0.0;
            for w in self.points.windows(2) {
                if w[0].loc.map == w[1].loc.map {
                    self.length += snake::cell_distance(w[0].loc, w[1].loc);
                }
            }
        } else if self.points.is_empty() {
            self.length = 0.0;
        }
        self.length
    }

    /// `ai::AbortPathPlan`: a search under way dropped (UNKNOWN), a queued path failed, either out of the queue.
    pub fn abort_plan(&mut self, w: &World) -> Result<(), &'static str> {
        if self.state == PLANNING {
            self.plan_complete(w, UNKNOWN)?;
            self.queued = false;
        } else if self.state == INQUEUE || self.queued {
            self.plan_complete(w, FAILED)?;
            self.queued = false;
        }
        Ok(())
    }

    /// `Clear`: the plan aborted when planning; idle, the path emptied (true).
    pub fn clear(&mut self, w: &World) -> Result<bool, &'static str> {
        if self.is_planning() {
            self.abort_plan(w)?;
        }
        if self.is_idle() {
            self.points.clear();
            self.waypts.clear();
            self.maps.clear();
            self.stats_reset();
            self.legcount = 0;
            self.planleg = 0;
            return Ok(true);
        }
        Ok(false)
    }

    /// `plan_setup`.
    fn plan_setup(&mut self) {
        self.points.clear();
        self.maps.clear();
        self.waypts.clear();
        self.stats_reset();
        self.state = UNKNOWN;
        self.legcount = 0;
        self.planleg = 0;
    }

    /// `plan_complete`: the state, the leg counters back to 0, PostProcess, the id moved on.
    fn plan_complete(&mut self, w: &World, state: i32) -> Result<(), &'static str> {
        self.state = state;
        self.planleg = 0;
        self.curleg = 0;
        self.post_process(w)?;
        self.increment_path_id();
        Ok(())
    }

    /// `plan_legcomplete`: legs left, the next one queued (true); else the plan completes.
    fn plan_legcomplete(&mut self, w: &World, state: i32) -> Result<bool, &'static str> {
        if state == COMPLETE && self.planleg != 0 {
            self.planleg -= 1;
            self.state = INQUEUE;
            self.stats.path_length = 0;
            self.stats.path_cost = 0;
            self.stats.ticks = 0;
            return Ok(true);
        }
        self.plan_complete(w, state)?;
        Ok(false)
    }

    /// `plan_addleg`: both cells walkable; under flag 0x20 the map's region graph's detour (refused where it
    /// would be taken); else the leg pushed.
    fn plan_addleg(&mut self, map: &Map, start: Loc, goal: Loc) -> Result<bool, &'static str> {
        let trav = |l: Loc| map.cell(l).is_some_and(|c| traversable_soil(soil(c)));
        if !(trav(start) && trav(goal)) {
            return Ok(false);
        }
        if self.flags & 0x20 != 0 {
            self.flags &= !0x20;
            if map.has_graph {
                let region = |l: Loc| map.regions.iter().position(|r| r.kind == 4 && r.loc.map == map.id && region_contains(r, l));
                let (r0, r1) = (region(start), region(goal));
                if r0.is_some() && r1.is_some() && r0 != r1 {
                    return Err("plan_addleg's detour through the map's region graph (BuildRoute: the graph not read)");
                }
            }
            self.set_flags(0x20, 0);
        }
        self.waypts.push(start);
        self.waypts.push(goal);
        self.maps.push(Some(map.id));
        self.legcount += 1;
        Ok(true)
    }

    fn leg_map<'m>(&self, maps: &'m AiMaps, leg: i64) -> Option<&'m Map> {
        let leg = if leg == -1 { self.planleg as i64 } else { leg };
        if leg < self.legcount as i64 { self.maps.get(leg as usize).copied().flatten().and_then(|id| maps.map(id)) } else { None }
    }
    /// `GetLegPoints`: the leg's two cells, left as they were past the last leg.
    fn leg_points(&self, start: &mut Loc, goal: &mut Loc, leg: i64) {
        let leg = if leg == -1 { self.planleg as i64 } else { leg };
        if leg < self.legcount as i64 {
            *start = self.waypts[leg as usize * 2];
            *goal = self.waypts[leg as usize * 2 + 1];
        }
    }

    /// `GetLegBoundary`: the indices of a leg's first and last points, walking the points from the back.
    fn leg_boundary(&self, leg: i64) -> Option<(i32, i32)> {
        let leg = if leg == -1 { self.planleg as i64 } else { leg };
        if leg >= self.legcount as i64 {
            return None;
        }
        let (mut first, mut last) = (-1i32, -1i32);
        if self.legcount == 1 {
            return Some((self.points.len() as i32 - 1, 0));
        }
        let mut i = self.points.len() as i32 - 1;
        let mut n = 0i64;
        let (mut start, mut goal) = (crate::aimap::INVALID, crate::aimap::INVALID);
        self.leg_points(&mut start, &mut goal, n);
        for p in self.points.iter().rev() {
            if same(p.loc, start) && n == leg {
                first = i;
            }
            if same(p.loc, goal) {
                if n == leg {
                    last = i;
                    return Some((first, last));
                }
                n += 1;
                self.leg_points(&mut start, &mut goal, n);
            }
            i -= 1;
        }
        Some((first, last))
    }

    /// `PostProcess`: smoothed (flag 1), the flags, the widths (flag 4).
    fn post_process(&mut self, w: &World) -> Result<(), &'static str> {
        self.smooth_path(w, false)?;
        self.update_point_flags(w.maps);
        if self.flags & 4 != 0 {
            self.update_path_width(w.maps, 5)?;
        }
        Ok(())
    }

    /// `SmoothPath(force)`: each leg smoothed, the invalid points dropped.
    fn smooth_path(&mut self, w: &World, force: bool) -> Result<bool, &'static str> {
        if self.has_points() && (force || self.flags & 1 != 0) {
            for i in 0..self.legcount {
                self.smooth_path_leg(w, i as i64)?;
            }
            self.points.retain(|p| !same(p.loc, crate::aimap::INVALID));
            return Ok(true);
        }
        Ok(false)
    }

    /// `IsPreferredCell`.
    fn preferred(&self, cell: u32) -> bool {
        match self.path_type {
            PATH_STEALTH => matches!(cell & 0x1f, 2 | 4 | 5 | 12),
            PATH_BASIC => cell & 0x1f == 3,
            _ => true,
        }
    }

    /// `smooth_cell`: no action of kind 1 or 4 (nor 7 for the point dropped); without one, no climb.
    fn smooth_cell(map: &Map, l: Loc, mid: bool) -> bool {
        let Some(cell) = map.cell(l) else { return true };
        if cell & 0x80 != 0 {
            match cell_action(map, l, cell).map(|a| a.kind) {
                Some(1 | 4) => false,
                Some(7) => !mid,
                Some(_) => true,
                None => true,
            }
        } else {
            soil(cell) != SOIL_CLIMB
        }
    }

    /// `SmoothPathLeg`: from the leg's first point, each point dropped where the line from the last point kept
    /// to the one after it is clear (`_SmoothLineCallback`) and the cells allow it.
    fn smooth_path_leg(&mut self, w: &World, leg: i64) -> Result<bool, &'static str> {
        let Some(map) = self.leg_map(w.maps, leg) else { return Ok(false) };
        let Some((first, last)) = self.leg_boundary(leg) else { return Ok(false) };
        let mut anchor = first;
        let mut changed = false;
        if anchor - last > 2 {
            let mut i = anchor - 1;
            while i > last {
                if anchor < 0 || i < 1 {
                    return Err("SmoothPathLeg over a leg boundary not found");
                }
                let start = self.points[anchor as usize].loc;
                let mid = self.points[i as usize].loc;
                let next = self.points[i as usize - 1].loc;
                let mut smooth = Self::smooth_cell(map, start, false)
                    && Self::smooth_cell(map, mid, true)
                    && Self::smooth_cell(map, next, false);
                if smooth {
                    smooth = self.smooth_line(w, map, start, next)?;
                }
                if smooth {
                    self.points[i as usize].loc = crate::aimap::INVALID;
                    changed = true;
                } else {
                    anchor = i;
                }
                i -= 1;
            }
        }
        Ok(changed)
    }

    /// `map->WalkLine(start, next, _SmoothLineCallback, &d, 0.2f)`.
    fn smooth_line(&self, w: &World, map: &Map, start: Loc, end: Loc) -> Result<bool, &'static str> {
        let mut state = 0i32;
        let mut err = None;
        let ok = map.walk_line(start, Ok(end), 0.2, w.maps.action_offset, &mut |s| {
            let cell = s.cell;
            let sl = soil(cell);
            let mut ok = traversable_soil(sl) && sl != SOIL_COLLISION && !(w.occupied)(s.loc);
            if ok && sl == SOIL_STEEP {
                if let Some((pi, pc)) = s.prev
                    && pi != s.index
                    && map.altitude(cell) > map.altitude(pc)
                {
                    ok = false;
                }
            }
            if ok {
                if self.flags & 8 != 0
                    && let Some(t) = &self.template
                {
                    ok = t.point_in_path(s.loc).is_some();
                }
                if ok {
                    if s.t == 0.0 {
                        let end_pref = |l: Loc| map.cell(l).is_some_and(|c| self.preferred(c));
                        if end_pref(s.start) {
                            state |= 1;
                        }
                        if end_pref(s.end) {
                            state |= 2;
                        }
                    } else {
                        let pref = self.preferred(cell);
                        ok = match state {
                            3 => pref,
                            2 => same(s.loc, s.end) || !pref,
                            0 | 1 => !pref,
                            _ => {
                                err = Some("the smoothing walk's state past 3");
                                false
                            }
                        };
                    }
                }
            }
            ok
        });
        match err {
            Some(e) => Err(e),
            None => Ok(ok),
        }
    }

    /// `UpdatePointFlags`: last to first, 2 at a leg's goal that crosses maps, 1 before an action's cell,
    /// 4 before cover.
    fn update_point_flags(&mut self, maps: &AiMaps) {
        let n = self.points.len();
        if n <= 2 {
            return;
        }
        let mut leg = 0i64;
        let (mut start, mut goal) = (crate::aimap::INVALID, crate::aimap::INVALID);
        let mut map = self.leg_map(maps, leg).map(|m| m.id);
        self.leg_points(&mut start, &mut goal, leg);
        let mut prev = n - 1;
        for i in (0..n - 1).rev() {
            if same(self.points[prev].loc, goal) {
                leg += 1;
                if self.points[prev].loc.map != goal.map {
                    self.points[prev].flags |= 2;
                    self.points[i].flags |= 2;
                }
                map = self.leg_map(maps, leg).map(|m| m.id);
                self.leg_points(&mut start, &mut goal, leg);
            } else if let Some(m) = map.and_then(|id| maps.map(id)) {
                let l = self.points[i].loc;
                if let Some(cell) = m.cell(l) {
                    if cell & 0x80 != 0 && cell_action(m, l, cell).is_some() {
                        self.points[prev].flags |= 1;
                    }
                    if matches!(cell & 0x1f, 2 | 4 | 5 | 12) {
                        self.points[prev].flags |= 4;
                    }
                }
            }
            prev = i;
        }
    }

    /// `UpdatePathWidth(width)`: each point's width on its leg's map, last to first.
    fn update_path_width(&mut self, maps: &AiMaps, width: i32) -> Result<(), &'static str> {
        let mut leg = 0i64;
        let mut map = self.leg_map(maps, leg).map(|m| m.id);
        let (mut start, mut goal) = (crate::aimap::INVALID, crate::aimap::INVALID);
        self.leg_points(&mut start, &mut goal, leg);
        for i in (0..self.points.len()).rev() {
            let m = map.and_then(|id| maps.map(id)).ok_or("UpdatePathWidth past the legs' maps (a null map)")?;
            self.points[i].width = snake::location_width(m, self.points[i].loc, width) as u32 & 0xff;
            if same(self.points[i].loc, goal) {
                leg += 1;
                map = self.leg_map(maps, leg).map(|m| m.id);
                self.leg_points(&mut start, &mut goal, leg);
            }
        }
        Ok(())
    }

    /// `RebuildLegs(maps, smooth)`: the legs remade from a finished path's points, a new leg wherever they
    /// cross maps; smoothed (forced) when asked.
    pub fn rebuild_legs(&mut self, w: &World, smooth: bool) -> Result<(), &'static str> {
        if !self.has_points() {
            return Ok(());
        }
        self.waypts.clear();
        self.maps.clear();
        self.legcount = 1;
        let n = self.points.len();
        let mut prev = n - 1;
        self.waypts.push(self.points[prev].loc);
        let m0 = self.points[prev].loc.map;
        self.maps.push(w.maps.map(m0).map(|_| m0));
        for i in (0..n - 1).rev() {
            let l = self.points[i].loc;
            if l.map != self.waypts.last().unwrap().map {
                self.waypts.push(self.points[prev].loc);
                self.waypts.push(l);
                self.maps.push(w.maps.map(l.map).map(|_| l.map));
                self.legcount += 1;
            }
            prev = i;
        }
        self.waypts.push(self.points[prev].loc);
        if smooth {
            self.smooth_path(w, true)?;
        }
        Ok(())
    }

    /// `CopyPlan(path)` (ai_path.cpp, lane ai23): into a path neither queued nor planning (states 1-3) from one with
    /// points -- the flags, the app flags, the leg counters, the cells and maps, the stats, the state and status, the
    /// length, the tolerance and limits, the snake length and the points; the id moved on. Not copied: the planner,
    /// the type and bias, the template, the priority, the mask, the queue. Whether copied (no print: flag 0x40's
    /// PrintPath is a debug dump).
    pub fn copy_plan(&mut self, p: &Path) -> bool {
        if self.state == INQUEUE || (1..=3).contains(&self.state) || p.points.is_empty() {
            return false;
        }
        self.flags = p.flags;
        self.app_flags = p.app_flags;
        self.legcount = p.legcount;
        self.planleg = p.planleg;
        self.curleg = p.curleg;
        self.waypts = p.waypts.clone();
        self.maps = p.maps.clone();
        self.stats = p.stats.clone();
        self.state = p.state;
        self.status = p.status;
        self.length = p.length;
        self.tolerance = p.tolerance;
        self.search_limit = p.search_limit;
        self.unk90 = p.unk90;
        self.snake_len = p.snake_len;
        self.points = p.points.clone();
        self.path_id = self.path_id.wrapping_add(1);
        true
    }

    /// `AppendPathLoc(loc, map)`: a cell put at the head of an idle path.
    pub fn append_loc(&mut self, loc: Loc, map: Option<u32>) -> bool {
        let mut ok = false;
        if self.is_idle() {
            if self.points.is_empty() {
                self.points.push(Point { loc, width: 0, flags: 0 });
                self.state = COMPLETE;
                ok = true;
            } else if self.has_points() {
                if same(self.points[0].loc, loc) {
                    ok = true;
                } else {
                    self.points.insert(0, Point { loc, width: 0, flags: 0 });
                    match self.waypts.last_mut() {
                        Some(last) if last.map == loc.map => *last = loc,
                        _ => {
                            self.waypts.push(loc);
                            self.waypts.push(loc);
                            self.maps.push(map);
                            self.legcount += 1;
                        }
                    }
                    ok = true;
                }
            }
        }
        if ok {
            self.increment_path_id();
        }
        ok
    }
}

fn region_contains(r: &crate::aimap::Region, l: Loc) -> bool {
    let dx = l.x as i32 - r.loc.x as i32;
    let dy = l.y as i32 - r.loc.y as i32;
    dx >= 0 && dx < r.dx as i32 && dy >= 0 && dy < r.dy as i32
}

/// A node of the search (`node`: the cell, g and h as shorts; f their int sum).
#[derive(Clone, Copy, Debug)]
struct Node {
    loc: Loc,
    g: i16,
    h: i16,
}
impl Node {
    fn f(&self) -> i32 {
        self.g as i32 + self.h as i32
    }
}
/// `greater<node>`: a > b.
fn gt(a: &Node, b: &Node) -> bool {
    b.f() < a.f()
}
/// MSL's push_heap over [0, len).
fn push_heap(v: &mut [Node]) {
    let len = v.len();
    if len >= 2 {
        let mut parent = (len - 2) / 2;
        let mut i = len - 1;
        if gt(&v[parent], &v[i]) {
            let tmp = v[i];
            loop {
                v[i] = v[parent];
                i = parent;
                if i == 0 {
                    break;
                }
                parent -= 1;
                parent /= 2;
                if !gt(&v[parent], &tmp) {
                    break;
                }
            }
            v[i] = tmp;
        }
    }
}
fn insert_heap_down(v: &mut [Node], len: usize, hole: usize, value: Node) {
    let mut ip = hole;
    let mut child = 2 * (hole + 1);
    while child <= len {
        let mut cp = child;
        if child == len || gt(&v[cp], &v[cp - 1]) {
            child -= 1;
            cp -= 1;
        }
        if !gt(&value, &v[cp]) {
            break;
        }
        v[ip] = v[cp];
        ip = cp;
        child += 1;
        child *= 2;
    }
    v[ip] = value;
}
/// MSL's pop_heap over the vector, then pop_back.
fn pop(v: &mut Vec<Node>) {
    let len = v.len();
    if len >= 2 {
        let last = len - 1;
        if len == 2 {
            v.swap(0, last);
        } else {
            let tmp = v[last];
            v[last] = v[0];
            insert_heap_down(v, len - 1, 0, tmp);
        }
    }
    v.pop();
}

/// A cell's search marks (`m_astar_dir`, `m_astar_f`, `m_astar_g`), ValidateCells' 8 / -1 / -1 until written.
#[derive(Clone, Copy)]
struct Mark {
    dir: u8,
    f: i16,
    g: i16,
}
const UNMARKED: Mark = Mark { dir: 8, f: -1, g: -1 };

struct Star<'a> {
    c: &'a Consts,
    w: &'a World<'a>,
    map: &'a Map,
    start: Loc,
    goal: Loc,
    path_type: u32,
    type_bias: f32,
    /// the path's own planner (CAiHidePlanner): fcost and is_traversable the base's, its own dist / is_goal / reset
    hide: Option<Hide>,
    marks: HashMap<usize, Mark>,
}

impl Star<'_> {
    fn mark(&self, i: usize) -> Mark {
        self.marks.get(&i).copied().unwrap_or(UNMARKED)
    }
    fn mark_mut(&mut self, i: usize) -> &mut Mark {
        self.marks.entry(i).or_insert(UNMARKED)
    }
    /// the planner's dist to the goal: the hide planner's 0 (every step alike), else CAiPlanner::dist
    fn h(&self, a: Loc) -> i32 {
        if self.hide.is_some() { 0 } else { Self::dist(a, self.goal) }
    }
    /// the planner's is_goal: the hide planner's line test, else CAiPlanner's (x and y the goal's)
    fn is_goal(&self, a: Loc) -> Result<bool, &'static str> {
        match &self.hide {
            None => Ok(same(a, self.goal)),
            Some(h) => h.is_goal(self.map, a, self.goal, self.w.maps.action_offset),
        }
    }
    fn dist(a: Loc, b: Loc) -> i32 {
        (a.x.abs_diff(b.x) as i32 + (a.y as i32 - b.y as i32).abs()) * 10
    }
    /// CAiPlanner::fcost.
    fn base_fcost(&self, from: Loc, dir: u32, to: Loc) -> Result<f32, &'static str> {
        let a = self.map.cell(from).ok_or("fcost from no cell")?;
        let b = self.map.cell(to).ok_or("fcost to no cell")?;
        let mut cost = 1.0f32;
        if soil(a) == SOIL_STEEP || soil(b) == SOIL_STEEP {
            if self.map.altitude(b) > self.map.altitude(a) {
                return Ok(10.0);
            }
        } else {
            let sb = soil(b);
            if sb == SOIL_COLLISION {
                return Ok(25.0);
            }
            if sb == SOIL_CLIMB || (self.w.occupied)(to) {
                cost = 2.5;
            }
        }
        Ok(if dir & 1 != 0 { self.c.diag * cost } else { cost })
    }
    fn fcost(&self, from: Loc, dir: u32, to: Loc) -> Result<f32, &'static str> {
        let a = self.map.cell(from).ok_or("fcost from no cell")?;
        let b = self.map.cell(to).ok_or("fcost to no cell")?;
        let mut cost = self.base_fcost(from, dir, to)?;
        if self.hide.is_some() {
            return Ok(cost);
        }
        match self.path_type {
            PATH_BASIC => {
                let (sa, sb) = (soil(a), soil(b));
                if sb != SOIL_ROAD {
                    let k = if sa == SOIL_ROAD { 2.0f32 } else { 1.0 };
                    if sb == SOIL_WATER || sb == SOIL_CLIMB {
                        cost += self.c.basic_wet * k;
                    } else {
                        cost += self.type_bias * (self.c.basic_off_road * k);
                    }
                }
            }
            PATH_STEALTH => {
                let concealing = |cell: u32, l: Loc| -> Result<bool, &'static str> {
                    if cell & 0x100 != 0 {
                        return Err("the stealth planner's cover test on a linked cell (the links table not read)");
                    }
                    Ok(matches!(cell & 0x1f, 2 | 4 | 5 | 12) && cell_action(self.map, l, cell).is_none())
                };
                if concealing(b, to)? {
                    if concealing(a, from)? {
                        cost -= 0.5f32 * self.type_bias * cost;
                        if cost < 0.0 {
                            cost = 0.0;
                        }
                    }
                } else {
                    cost += self.type_bias * cost;
                }
            }
            _ => {}
        }
        Ok(cost)
    }
    /// the planner's is_traversable (CRestrainedPlanner's door test refused: the doors' states are not known).
    fn traversable(&self, path: &mut Path, to: Loc, cell: u32) -> Result<bool, &'static str> {
        if self.path_type == PATH_RESTRAINED && self.hide.is_none() {
            if path.search_limit > 5000 {
                path.search_limit = 5000;
            }
            let s = soil(cell);
            if !traversable_soil(s) || s == SOIL_CLIMB {
                return Ok(false);
            }
            if cell & 0x80 != 0 && cell_action(self.map, to, cell).is_some() {
                return Err("the restrained planner's door test (an action's run-time state)");
            }
            return Ok(true);
        }
        Ok(traversable_soil(soil(cell)))
    }

    /// `CAiStar::find_path`, run to its end.
    fn find_path(&mut self, path: &mut Path) -> Result<(), &'static str> {
        let mut open: Vec<Node> = Vec::with_capacity(OPEN_CAP);
        let mut closed: usize = 0;
        path.stats.ticks += 1;
        let mut cur = Node { loc: self.start, g: 0, h: 0 };
        if path.state == INQUEUE {
            // the planner's reset (the hide planner keeps the start), then its dist
            if let Some(h) = self.hide.as_mut() {
                h.start = self.start;
            }
            cur.h = self.h(self.start) as i16;
            open.push(cur);
            let si = self.map.cell_index(self.start).ok_or("the search's start off the map")?;
            let f = cur.g as i32 + cur.h as i32;
            let m = self.mark_mut(si);
            m.f = f as i16;
            m.g = cur.g;
            path.stats.nodes_added += 1;
            path.state = PLANNING;
        } else {
            return Err("find_path resumed (a search split over ticks)");
        }
        let mut status = ASTAR_SUCCESS;
        let mut found = false;
        while !open.is_empty() {
            cur = open[0];
            pop(&mut open);
            let ci = self.map.cell_index(cur.loc).ok_or("a popped node off the map")?;
            self.mark_mut(ci).f = -1;
            if closed >= CLOSED_CAP {
                status = ASTAR_FAILURE_UNKNOWN;
                break;
            }
            closed += 1;
            path.stats.nodes_removed += 1;
            found = self.is_goal(cur.loc)?;
            if found {
                break;
            }
            if path.stats.ticks >= 200 {
                status = ASTAR_FAILURE_MANYTICKS;
            } else if path.search_limit != 0 && path.search_limit < path.stats.nodes_searched as u32 {
                status = ASTAR_FAILURE_TOOLONG;
            } else if path.unk90 != 0 && path.unk90 < path.stats.ticks as u32 {
                status = ASTAR_FAILURE_TOOLONG;
            }
            if status != ASTAR_SUCCESS {
                break;
            }
            let ccell = self.map.cell(cur.loc).ok_or("a popped node off the map")?;
            let mut dirs: Vec<u8> = self.c.all_dirs.to_vec();
            if let Some(a) = cell_action(self.map, cur.loc, ccell) {
                let ty = if a.type_invalid { 0 } else { a.kind };
                if ty == 6 {
                    dirs = vec![a.direction as u8];
                } else if a.direction != 8 {
                    let d0 = a.direction as u8;
                    let d1 = (d0 + 4) % 8;
                    dirs = vec![d0, d1];
                    if !(a.kind == 1 || a.kind == 4) {
                        dirs.extend([(d0 + 9) % 8, (d0 + 7) % 8, (d1 + 9) % 8, (d1 + 7) % 8, (d0 + 10) % 8, (d0 + 6) % 8]);
                    }
                }
            }
            for &d in &dirs {
                let d = d as u32;
                // step: GetNeighbor, the planner's test, the occupied test under flag 0x10
                let Some((to, ncell)) = self.map.neighbor(cur.loc, d) else { continue };
                if !self.traversable(path, to, ncell)? {
                    continue;
                }
                if (self.w.occupied)(to) && path.flags & 0x10 != 0 {
                    continue;
                }
                if let Some(a) = cell_action(self.map, to, ncell)
                    && (a.kind == 1 || a.kind == 4)
                {
                    let ad = a.direction;
                    if ad != 8 && d != ad && (d + 4) % 8 != ad {
                        continue;
                    }
                }
                let c = self.fcost(cur.loc, d, to)?;
                let n = Node {
                    loc: to,
                    g: (cur.g as i32 + (10.0f32 * c) as i32) as i16,
                    h: self.h(to) as i16,
                };
                let ni = self.map.cell_index(to).ok_or("a neighbour off the map")?;
                let m = self.mark(ni);
                if m.dir == 8 {
                    let nm = self.mark_mut(ni);
                    nm.dir = ((d + 4) % 8) as u8;
                    nm.f = n.f() as i16;
                    nm.g = n.g;
                    if open.len() < OPEN_CAP {
                        open.push(n);
                        push_heap(&mut open);
                        path.stats.nodes_added += 1;
                    } else {
                        status = ASTAR_FAILURE_UNKNOWN;
                        break;
                    }
                } else if m.f != -1 && n.g < m.g {
                    // find_open: the node on the cell, each tried counted
                    let mut it = None;
                    for (k, o) in open.iter().enumerate() {
                        path.stats.nodes_searched += 1;
                        if same(o.loc, to) {
                            it = Some(k);
                            break;
                        }
                    }
                    let Some(k) = it else {
                        status = ASTAR_FAILURE_UNKNOWN;
                        break;
                    };
                    let nm = self.mark_mut(ni);
                    nm.dir = ((d + 4) % 8) as u8;
                    nm.g = n.g;
                    nm.f = n.f() as i16;
                    open[k].g = n.g;
                    push_heap(&mut open[..k + 1]);
                }
            }
            if status != ASTAR_SUCCESS {
                break;
            }
        }
        if !found && open.is_empty() {
            status = ASTAR_FAILURE_NONEOPEN;
        }
        if status == ASTAR_SUCCESS {
            path.state = COMPLETE;
            path.status = status;
            let mut loc = cur.loc;
            path.stats.path_cost = cur.g as i32;
            let mut ci = self.map.cell_index(loc).ok_or("the goal off the map")?;
            let mut dir = 8u32;
            while !same(loc, self.start) {
                let last = dir;
                dir = self.mark(ci).dir as u32;
                if last != 8 && dir == (last + 4) % 8 {
                    break;
                }
                if dir == 8 {
                    return Err("the trace back reached a cell with no direction");
                }
                path.points.push(Point { loc: Loc { map: self.map.id, ..loc }, width: 0, flags: 0 });
                let x = loc.x as i32 + crate::aimap::NEIGHBOR[dir as usize][0];
                let y = loc.y as i32 + crate::aimap::NEIGHBOR[dir as usize][1];
                if !(x >= 0 && (x as u32) < self.map.nx && y >= 0 && (y as u32) < self.map.ny) {
                    return Err("the trace back stepped off the map");
                }
                loc = Loc { map: self.map.id, x: x as u32, y: y as u32 };
                ci = self.map.cell_index(loc).ok_or("the trace back stepped off the runs")?;
                path.stats.path_length += 1;
            }
            path.points.push(Point { loc: self.start, width: 0, flags: 0 });
            path.stats.nodes_left = open.len() as i32;
            path.stats.nodes_visited = closed as i32;
        } else {
            path.state = FAILED;
            path.status = status;
        }
        Ok(())
    }
}

/// `CAiMaps::RegisterPathPlan(start, goals, count, path)`: every cell walkable, PathPlanBegin, a leg per
/// goal (one map: PathPlanAddLeg, its answer unread; across maps refused), PathPlanExecute.
pub fn register(_c: &Consts, w: &World, start: Loc, goals: &[Loc], path: &mut Path) -> Result<bool, &'static str> {
    let trav = |l: Loc| w.maps.map(l.map).and_then(|m| m.cell(l)).is_some_and(|c| traversable_soil(soil(c)));
    if !trav(start) || !goals.iter().all(|&g| trav(g)) {
        return Ok(false);
    }
    // PathPlanBegin
    path.abort_plan(w)?;
    path.plan_setup();
    let mut from = start;
    for &g in goals {
        if from.map != g.map {
            return Err("RegisterPathPlan across maps (the map set's graph not read)");
        }
        let map = w.maps.map(from.map).ok_or("RegisterPathPlan on no map (PathPlanAbort's setter not written)")?;
        path.plan_addleg(map, from, g)?;
        from = g;
    }
    // PathPlanExecute
    if path.legcount == 0 {
        path.abort_plan(w)?;
        return Ok(true);
    }
    if path.state != INQUEUE {
        path.state = INQUEUE;
        path.queued = true;
    }
    path.fresh = true;
    path.planleg = path.legcount - 1;
    Ok(true)
}

/// `ai::TickPathPlanner` for this path: its legs' searches run (last leg first), each completed leg queuing
/// the next, the plan completed (PostProcess) after the first leg.
/// (lane n50) The planner's task as an AI's PreTick meets it: a route queued this frame (`fresh`) waits for the task at the
/// frame's end (sn5-meet6B 1732: SEAL 4's PURSUE routes in StateTick, `g ... path 0` and CreepTick's turn on ScanTick's
/// goal; the eight points at 1733's `p`). Control N69_PLAN_SAME_FRAME=1 (delete at merge): planned at once
pub fn tick_planner_task(c: &Consts, w: &World, path: &mut Path) -> Result<(), &'static str> {
    if path.fresh && std::env::var_os("N69_PLAN_SAME_FRAME").is_none() {
        return Ok(());
    }
    tick_planner(c, w, path)
}

pub fn tick_planner(c: &Consts, w: &World, path: &mut Path) -> Result<(), &'static str> {
    if !path.queued {
        return Ok(());
    }
    loop {
        match path.state {
            INQUEUE => {
                let map = path.leg_map(w.maps, -1).ok_or("CreatePlanner: the planned leg has no map")?;
                let (mut start, mut goal) = (crate::aimap::INVALID, crate::aimap::INVALID);
                path.leg_points(&mut start, &mut goal, -1);
                let mut star = Star {
                    c,
                    w,
                    map,
                    start,
                    goal,
                    path_type: path.path_type,
                    type_bias: path.type_bias,
                    hide: path.custom,
                    marks: HashMap::new(),
                };
                star.find_path(path)?;
                // DeletePlanner(true): a planner of the path's own deleted, m_custom cleared
                path.custom = None;
                if path.state != PLANNING {
                    let st = path.state;
                    if !path.plan_legcomplete(w, st)? {
                        path.queued = false;
                        return Ok(());
                    }
                } else {
                    return Err("find_path left the path planning");
                }
            }
            PLANNING => return Err("TickPathPlanner on a path mid-search"),
            _ => {
                path.queued = false;
                return Ok(());
            }
        }
    }
}

/// `CAiMaps::ExtendPath(path, from, to)`.
pub fn extend_path(_c: &Consts, w: &World, path: &mut Path, from: Loc, to: Loc) -> Result<bool, &'static str> {
    let travel = |a: Loc, b: Loc| a.map == b.map && w.maps.map(a.map).is_some_and(|m| m.can_travel_line(a, b, w.maps.action_offset));
    let (mut smooth, mut ok, mut post) = (false, false, false);
    if path.points.is_empty() {
        if travel(from, to) {
            ok = true;
            path.append_loc(to, None);
        }
        return Ok(ok);
    }
    let first = path.points[0].loc;
    if same(first, to) {
        ok = true;
    } else if path.points.len() == 1 && travel(from, to) {
        let n = path.points.len();
        path.points[n - 1].loc = to;
        path.increment_path_id();
    } else if travel(first, to) {
        path.append_loc(to, None);
        ok = true;
        smooth = true;
        post = true;
    } else if path.flags & 8 != 0 {
        let t = path.template.clone();
        if let Some(t) = t
            && let (Some(i0), Some(i1)) = (t.point_in_path(first), t.point_in_path(to))
        {
            ok = true;
            let step: i32 = if i0 <= i1 { 1 } else { -1 };
            let mut i = i0;
            while i != i1 {
                let k = t.points.len() as i64 - i as i64 - 1;
                let p = *t.points.get(usize::try_from(k).map_err(|_| "ExtendPath's template index past its points")?).ok_or("ExtendPath's template index past its points")?;
                let m = w.maps.map(p.loc.map).map(|_| p.loc.map);
                if !path.append_loc(p.loc, m) {
                    ok = false;
                    break;
                }
                i = (i as i32 + step) as u32;
            }
            if ok {
                ok = path.append_loc(to, w.maps.map(to.map).map(|_| to.map));
            }
            smooth = true;
            post = true;
        }
    }
    if post {
        path.rebuild_legs(w, smooth)?;
    }
    Ok(ok)
}
