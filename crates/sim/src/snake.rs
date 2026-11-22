//! Lane ai8: a SEAL's snake path (`CZSealBody::m_snakePath`, a `CAiPath` at 0x434) -- the cells its
//! master walked, newest first, that the follow's goal is laid beside (`ai/ai_path.cpp`:
//! `SetSnakeLength`, `AddSnakePoint`, `GetLength`, `PointInPath`; `CAiMap::GetLocationWidth`,
//! `ai/ai_mapwalk.cpp`). Held to the port's `[ai] <id> F` lines' `snake` group (the master's path after
//! each follower's Tick: state, points, m_length, m_snake_len) by `tests/follow_tick.rs`.
//!
//! Only the snake's own words are kept: no plan, no legs (a snake path is never planned: SetSnakeLength
//! leaves it COMPLETE).

use crate::aimap::{AiMaps, Loc, Map};

/// `CAiPath::PATH_STATE`'s COMPLETE (the snake's state once a length is set).
pub const COMPLETE: i32 = 4;

/// A point of the path (`CAiPath::point`): its cell, its width (8 bits), its flags (8 bits).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    pub loc: Loc,
    pub width: u32,
    pub flags: u32,
}

/// The snake path's words.
#[derive(Clone, Debug, PartialEq)]
pub struct Snake {
    pub points: Vec<Point>,
    pub length: f32,
    pub snake_len: u32,
    pub state: i32,
    /// m_flags (the constructor's 3; bit 2 the snake's)
    pub flags: u32,
    pub path_id: u32,
}

impl Default for Snake {
    /// `CAiPath::CAiPath`: no points, state UNKNOWN (0), flags 3.
    fn default() -> Snake {
        Snake { points: vec![], length: 0.0, snake_len: 0, state: 0, flags: 3, path_id: 0 }
    }
}

/// `CAiMap::GetLocationWidth(loc, max)`: the square rings around the cell grown one at a time up to
/// `max`, the first that leaves the map or holds a cell no step may end on giving its width -- the
/// ring's x over its top and bottom rows from x0 to x1 EXCLUSIVE, its y over the sides from y0 + 1 to
/// y1 - 1 exclusive (as the game has it: the corners x1 and the rows next to them never tested).
pub fn location_width(map: &Map, l: Loc, max: i32) -> i32 {
    let trav = |x: i32, y: i32| -> bool {
        // CAiMapLoc(x, y, 0) as a word: x and y cut to their 13 bits
        let c = Loc { map: 0, x: (x as u32) & 0x1fff, y: (y as u32) & 0x1fff };
        map.cell(c).is_some_and(Map::traversable)
    };
    let (lx, ly) = (l.x as i32, l.y as i32);
    let mut w = 1;
    while w <= max {
        let (y0, x0, y1, x1) = (ly - w, lx - w, ly + w, lx + w);
        if x0 < 0 || y0 < 0 {
            return w;
        }
        if x1 >= map.nx as i32 || y1 >= map.ny as i32 {
            return w;
        }
        for x in x0..x1 {
            if !trav(x, y0) || !trav(x, y1) {
                return w;
            }
        }
        for y in y0 + 1..y1 - 1 {
            if !trav(x0, y) || !trav(x1, y) {
                return w;
            }
        }
        w += 1;
    }
    w
}

/// `GetCellDistance`: the cells' straight distance (sqrtf of the integer sum).
pub fn cell_distance(a: Loc, b: Loc) -> f32 {
    let dx = a.x as i32 - b.x as i32;
    let dy = a.y as i32 - b.y as i32;
    ((dx * dx + dy * dy) as f32).sqrt()
}

impl Snake {
    /// `CAiPath::Clear` on a path not planning (a snake never is): the points emptied.
    pub fn clear(&mut self) {
        self.points.clear();
    }

    /// `CAiPath::SetSnakeLength`: none (when one was set) clears flag 2 and empties the path; a new
    /// one cuts the points to it, sets flag 4 and completes the plan.
    pub fn set_snake_length(&mut self, len: u32) {
        if len == 0 && self.snake_len != 0 {
            self.flags &= !4;
            self.clear();
        } else if len != self.snake_len {
            self.points.truncate(len as usize);
            self.snake_len = len;
            self.flags |= 4;
            self.state = COMPLETE;
        }
    }

    /// `CZSealBody::SetSnakePathUpdate(on, length)` (seal.cpp): already on, left alone. `on` is the body's
    /// m_snake_path, passed and updated.
    pub fn set_update(&mut self, on_now: &mut bool, on: bool, length: u32) {
        if on && *on_now {
            return;
        }
        *on_now = on;
        self.set_snake_length(if on { length } else { 0 });
    }

    /// `CAiPath::AddSnakePoint(loc, search, flags)`: the head moved to a cell. The first point is pushed; else
    /// the cell looked for among the first `search` + 1 points (the head only takes the flags, a later one
    /// cuts the points before it off), and otherwise the longest step from the TAIL kept as the length, the
    /// snake grown by one up to its length and the cell put first. The head's width 0 under flag 8, else
    /// GetLocationWidth(loc, 5) on its map (none: the width kept). `Err` where the vector would hold more
    /// points than the snake's length (memmove's stale tail: not modelled).
    pub fn add_point(&mut self, maps: &AiMaps, loc: Loc, search: u32, flags: u32) -> Result<(), &'static str> {
        if self.snake_len == 0 {
            return Ok(());
        }
        let n = self.points.len();
        let fresh = Point { loc, width: 0, flags };
        if n == 0 {
            self.points.push(fresh);
        } else {
            let mut found: i64 = -1;
            if search != 0 {
                for (i, p) in self.points.iter().enumerate() {
                    if i as u32 > search {
                        break;
                    }
                    if p.loc == loc {
                        found = i as i64;
                        break;
                    }
                }
            }
            if found == 0 {
                self.points[0].flags = flags;
            } else if found > 0 {
                self.points.drain(..found as usize);
                self.points[0].flags = flags;
            } else {
                if n > self.snake_len as usize {
                    return Err("AddSnakePoint over a path longer than its snake");
                }
                let last = self.points[n - 1].loc;
                if last.map == loc.map {
                    let d = (last.x.abs_diff(loc.x) + last.y.abs_diff(loc.y)) as f32;
                    if !(d <= self.length) {
                        self.length = d;
                    }
                }
                self.points.insert(0, fresh);
                if n >= self.snake_len as usize {
                    self.points.truncate(n);
                }
            }
        }
        if flags & 8 != 0 {
            self.points[0].width = 0;
        } else if let Some(map) = maps.map(loc.map) {
            self.points[0].width = location_width(map, loc, 5) as u32 & 0xff;
        }
        self.path_id = self.path_id.wrapping_add(1);
        Ok(())
    }

    /// `CAiPath::GetLength(force)`: summed afresh when none is kept or when forced -- each step between two
    /// points on one map its straight distance; 0 without points.
    pub fn get_length(&mut self, force: bool) -> f32 {
        if !self.points.is_empty() && (self.length == 0.0 || force) {
            self.length = 0.0;
            for w in self.points.windows(2) {
                if w[0].loc.map == w[1].loc.map {
                    self.length += cell_distance(w[0].loc, w[1].loc);
                }
            }
        } else if self.points.is_empty() {
            self.length = 0.0;
        }
        self.length
    }

    /// `CAiPath::PointInPath(loc, &index)`: whether a snake point on the cell's map lies within its width
    /// (the x and y distances summed), the point's index counted from the END.
    pub fn point_in_path(&self, loc: Loc) -> Option<usize> {
        if self.points.is_empty() || self.flags & 4 == 0 {
            return None;
        }
        let n = self.points.len();
        for (i, p) in self.points.iter().enumerate() {
            if p.loc.map == loc.map && p.loc.x.abs_diff(loc.x) + p.loc.y.abs_diff(loc.y) <= p.width {
                return Some(n - i - 1);
            }
        }
        None
    }
}
