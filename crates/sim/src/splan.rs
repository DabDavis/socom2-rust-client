//! Lane ai23: the plan state -- `CAiSPlan` (AI_STATE_PLAN, 24; ai/seal_aistate.cpp: Tick OVL2 0x5F1160, OnSignal
//! 0x5F1800, its route begun by func_005F15A0, its goal cells set by func_005F1760) -- and the pushes that hand it
//! the hide planner: func_005F0990 (the point seen from) and func_005F0B30 (hidden from), each after func_005F0CD0's
//! cell search. Held by `tests/splan_record.rs`.
//!
//! The pushes (ai, pos, mode, kind, step): a cell for the point -- its own on the SEAL's map, else the first
//! traversable one along the line from it toward the SEAL in steps of data_00650BD8 -- then, pushed on the current
//! state's own stack (no SIGNAL_2: that stack is empty; CAiState::Signal(SIGNAL_0) off the controller's stack: Reset,
//! OnSignal(4)'s words, SetActive, the stack's clock zeroed; OnSignal(0): func_00573110's mask), the goal cell
//! (func_005F1760: only in step 0, only a traversable cell), `new CAiHidePlanner(hide, 5, 0.5)` with m_110 = 2, the
//! flags `mode`, the state covered and the kind and step it takes on success / failure.
//!
//! Tick: step 0 func_005F15A0 -- the planner given to the path (SetPlanner), the route registered from the SEAL's
//! m_mapLocValid through the goal cells (step 1; 3 when RegisterPathPlan fails), 4 with no goals; step 1 once the
//! path left the queue: arrived (points, COMPLETE) and func_00562790 copied it into the controller's path (CopyPlan,
//! SetAiMode(3)) -- the covered state stepped to `kind`, 3; else to `step`, 4 --; flag 4 on success: SetAiMode(3),
//! func_00570F90(m_12c), SetAiBit2(flag 1), m_aibit3 = flag 2, func_005621F0(10 * m_130), running in step 2;
//! step 2 once func_005629B0 (the route run out): the SEAL within data_00650BC8 * 10 * tolerance of the route's
//! end -- 3, else 4 (the covered state stepped the same); step 3: 4.

use crate::aimap::{AiMaps, Loc};
use crate::aipath::{self, Consts, Hide, Path, World};

/// AI_RUNNING; a plan's end answers 3 (succeeded) or 4 (failed): anything not running pops it.
pub const RUNNING: i32 = 0;
pub const SUCCEEDED: i32 = 3;
pub const FAILED: i32 = 4;

/// What the plan's Tick asks of its AI (the controller's), in the game's order.
pub trait Host {
    /// func_00562790: CopyPlan(plan) into the controller's path, SetAiMode(3) when copied; whether copied
    fn copy_plan(&mut self, plan: &Path) -> Result<bool, String>;
    /// flag 4's hold: SetAiMode(3), func_00570F90(speed), SetAiBit2(bit2), m_aibit3 = bit3, func_005621F0(range)
    fn hold(&mut self, speed: f32, bit2: bool, bit3: bool, range: f32) -> Result<(), String>;
    /// func_005629B0: the controller's route run out
    fn route_free(&mut self) -> Result<bool, String>;
}

/// CAiSPlan's words (CAiState's it uses).
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub phase: u32,
    pub phase_time: f32,
    pub active: bool,
    /// m_done (the last Tick's answer)
    pub done: i32,
    pub flags: u32,
    /// m_goals (0x58)
    pub goals: Vec<Loc>,
    /// m_path (0x64)
    pub path: Path,
    /// m_10c: the planner it was handed, not yet given to its path
    pub planner: Option<Hide>,
    pub m110: u8,
    /// m_114 set (the state covered), m_124 / m_128 (its step on success / failure, -1 none)
    pub covers: bool,
    pub kind: i32,
    pub step: i32,
    pub m11c: u32,
    pub m120: u32,
    pub m12c: f32,
    pub m130: i32,
    /// the covered state's UpdatePhase asked by the last Tick (the caller's to apply)
    pub cover_step: Option<u32>,
}

impl Plan {
    /// CAiState::Signal(SIGNAL_0) off the controller's stack: Reset (phase 0, its clock 0), OnSignal(4) (m_10c, m_110,
    /// m_114 0, m_128 = m_124 = -1, m_12c 1, m_130 -1, m_11c = m_120 = 0), SetActive(true); OnSignal(0):
    /// func_00573110 -- the path's m_unk24 the SEAL's word 0xC8 when its bit 1 is set (`seal_c8`; `None`: not known,
    /// left 0 -- the word is the cross-map route's mask, read only by a plan across maps, which `aipath::register`
    /// refuses).
    pub fn begin(seal_c8: Option<u32>) -> Result<Plan, String> {
        let mut path = Path::default();
        if let Some(w) = seal_c8
            && w & 2 != 0
        {
            path.mask = w;
        }
        Ok(Plan {
            phase: 0,
            phase_time: 0.0,
            active: true,
            done: RUNNING,
            flags: 0,
            goals: vec![],
            path,
            planner: None,
            m110: 0,
            covers: false,
            kind: -1,
            step: -1,
            m11c: 0,
            m120: 0,
            m12c: 1.0,
            m130: -1,
            cover_step: None,
        })
    }

    fn update_phase(&mut self, p: u32) {
        if p != self.phase {
            self.phase_time = 0.0;
            self.phase = p;
        }
    }

    /// func_005F1760: the goal cell added -- in step 0, a cell its map holds and IsTraversable; whether added.
    pub fn add_goal(&mut self, maps: &AiMaps, loc: Loc) -> bool {
        if self.phase & 0xff != 0 {
            return false;
        }
        let ok = maps.map(loc.map).and_then(|m| m.cell(loc)).is_some_and(|c| !matches!(cell_soil(c), 0 | 8 | 9 | 10));
        if ok {
            self.goals.push(loc);
        }
        ok
    }

    /// func_005F15A0: the route begun. `here` the SEAL's m_mapLocValid.
    fn begin_route(&mut self, c: &Consts, w: &World, here: Loc) -> Result<i32, String> {
        let mut r = FAILED;
        let n = self.goals.len();
        if n != 0 {
            if let Some(h) = self.planner.take() {
                self.path.custom = Some(h);
                self.m110 = 0;
            }
            if self.flags & 8 != 0 {
                r = RUNNING;
                for i in 0..n {
                    let g = self.goals[i];
                    let map = w.maps.map(g.map).map(|_| g.map);
                    if !self.path.append_loc(g, map) {
                        self.update_phase(3);
                        r = FAILED;
                        break;
                    }
                }
                self.update_phase(1);
            } else if aipath::register(c, w, here, &self.goals, &mut self.path).map_err(|e| format!("RegisterPathPlan: {e}"))? {
                if self.m11c != 0 {
                    self.path.search_limit = self.m11c;
                }
                if self.m120 != 0 {
                    self.path.unk90 = self.m120;
                }
                if self.m130 > 0 {
                    self.path.tolerance = self.m130 as u32;
                }
                self.update_phase(1);
                r = RUNNING;
            } else {
                self.update_phase(3);
            }
        }
        Ok(r)
    }

    fn arrived(&self) -> bool {
        !self.path.points.is_empty() && self.path.state == aipath::COMPLETE
    }

    fn succeeded(&mut self) {
        if self.covers && self.kind != -1 {
            self.cover_step = Some(self.kind as u32);
        }
    }
    fn failed(&mut self) {
        if self.covers && self.step != -1 {
            self.cover_step = Some(self.step as u32);
        }
    }

    /// PlanEnd: the planner block freed, 3 when arrived and copied into the controller's path, else 4.
    fn end(&mut self, h: &mut dyn Host) -> Result<i32, String> {
        self.planner = None;
        let ok = self.arrived() && h.copy_plan(&self.path)?;
        Ok(if ok {
            self.succeeded();
            SUCCEEDED
        } else {
            self.failed();
            FAILED
        })
    }

    /// CAiSPlan::Tick. `here` the SEAL's m_mapLocValid.
    pub fn tick(&mut self, c: &Consts, w: &World, here: Loc, h: &mut dyn Host) -> Result<i32, String> {
        self.cover_step = None;
        let mut step = self.phase;
        let mut r = RUNNING;
        match step {
            0 => {
                r = self.begin_route(c, w, here)?;
                if r == RUNNING {
                    step = self.phase;
                }
            }
            1 => {
                let st = self.path.state;
                if !(1..=3).contains(&st) {
                    r = self.end(h)?;
                    if self.arrived() && r == SUCCEEDED && self.flags & 4 != 0 {
                        h.hold(self.m12c, self.flags & 1 != 0, self.flags & 2 != 0, 10.0 * self.m130 as f32)?;
                        r = RUNNING;
                        step = 2;
                    }
                }
            }
            2 => {
                if h.route_free()? {
                    // PlanInRange: from the SEAL's cell to the route's end (points[0]; the invalid cell when not arrived)
                    let to = if self.arrived() { self.path.points[0].loc } else { crate::aimap::INVALID };
                    let d = distance(w.maps, here, to);
                    let tol = if self.m130 < 0 { c.plan_tol } else { self.m130 };
                    r = if d <= c.plan_margin * (10.0 * tol as f32) {
                        self.succeeded();
                        SUCCEEDED
                    } else {
                        self.failed();
                        FAILED
                    };
                }
            }
            3 => r = FAILED,
            _ => {}
        }
        self.update_phase(step);
        self.done = r;
        Ok(r)
    }

    /// CAiSPlan::OnSignal(SIGNAL_1) (the pop): a path still queued or planning given back to the maps
    /// (func_0052C310: AbortPathPlan) and 4, else 4 unless arrived; the block freed. m_done the answer.
    pub fn leave(&mut self, w: &World) -> Result<i32, String> {
        let st = self.path.state;
        let mut result = SUCCEEDED;
        if (1..=3).contains(&st) {
            self.path.abort_plan(w).map_err(|e| format!("func_0052C310: {e}"))?;
            result = FAILED;
        } else if !self.arrived() {
            result = FAILED;
        }
        self.planner = None;
        self.done = result;
        Ok(result)
    }
}

fn cell_soil(cell: u32) -> u32 {
    let s = cell & 0x1f;
    if s == 13 { 1 } else { s }
}

/// `CAiMaps::GetDistance(a, b)`: 0 for the same cell, the centres' distance, 1e6 (sqrt 1e12) with a centre missing.
pub fn distance(maps: &AiMaps, a: Loc, b: Loc) -> f32 {
    let d2 = if a != b {
        match (maps.cell_center(a), maps.cell_center(b)) {
            (Some(pa), Some(pb)) => {
                let v = [pa[0] - pb[0], pa[1] - pb[1], pa[2] - pb[2]];
                v[0] * v[0] + v[1] * v[1] + v[2] * v[2]
            }
            _ => 1e12,
        }
    } else {
        0.0
    };
    d2.sqrt()
}

/// func_005F0CD0: a cell for a point on the SEAL's map (`here`'s): the point's own (GetLocation: over the map's box,
/// on its grid -- traversable or not), else the first cell along the line from the point toward the SEAL's m_posW
/// (`seal_pos`), every `c.cell_step` (the point itself first), that is on the map and traversable. None: no cell.
pub fn cell_for(c: &Consts, maps: &AiMaps, here: Loc, seal_pos: [f32; 3], pos: [f32; 3]) -> Result<Option<Loc>, String> {
    let map = maps.map(here.map).ok_or("func_005F0CD0: the SEAL's map (its m_mapLocValid invalid: GetMapByIndex null)")?;
    if let Some(l) = map.location(pos) {
        return Ok(Some(l));
    }
    let mut dir = [seal_pos[0] - pos[0], seal_pos[1] - pos[1], seal_pos[2] - pos[2]];
    let mut p = pos;
    let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
    if len != 0.0 {
        let inv = 1.0f32 / len;
        dir = [dir[0] * inv, dir[1] * inv, dir[2] * inv];
    }
    let s = c.cell_step;
    dir = [dir[0] * s, dir[1] * s, dir[2] * s];
    let mut t = s;
    while t < len {
        if let Some(l) = map.location(p)
            && map.cell(l).is_some_and(|cell| !matches!(cell_soil(cell), 0 | 8 | 9 | 10))
        {
            return Ok(Some(l));
        }
        p = [p[0] + dir[0], p[1] + dir[1], p[2] + dir[2]];
        t += s;
    }
    Ok(None)
}

/// func_005F0B30 (`hide`) / func_005F0990 (ai, pos, mode, kind, step) past the cell search and the push (the caller's:
/// whether its state's own stack took the plan): the plan's words -- the goal cell, the hide planner (m_110 2), the
/// flags, the covered state's kind and step.
pub fn hide_plan(c: &Consts, maps: &AiMaps, plan: &mut Plan, loc: Loc, hide: bool, mode: u32, kind: i32, step: i32) {
    plan.add_goal(maps, loc);
    plan.planner = Some(Hide::new(hide, c.hide_height));
    plan.m110 = 2;
    plan.flags |= mode;
    plan.covers = true;
    plan.kind = kind;
    plan.step = step;
}
