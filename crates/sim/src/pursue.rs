//! Lane S15: the pursuit's tick -- `CAiSPursue::Tick` (gamez/zseal/seal_ai.cpp, OVL2 0x559930) -- held to
//! socom-port lane S15's `[ai] <id> U` lines (the state's members and what the tick reads on entry, its
//! members and answer on return) and the `[rand]` draws between them.
//!
//! Written: the step machine -- done once the target no longer counts or the pursuit's time is up; step 0
//! picks a look or a cover cell (flags 2 / 4, SetLook: by whether the target is held), 1 finds the cell and
//! routes there (2) or crouches and waits (4: 1.75 s), 2 walks there and takes a stance by chance (3), 3
//! watches from the cell, 4 waits, 5 routes to the target's last known place (6) or ends the state, 6 walks
//! there (5 s), 7 searches around it -- the clocks (`m_time` on the stack's clock, the step's clock), the
//! flags with their dirty bit, the answer, and the AI mode each step asks (SetAiMode 3 / 1).
//!
//! Taken from the record (refused as computed): whether step 1's cell search and route took (the map's
//! FindLookLoc / FindCoverLoc, CAiPath's planner) and the side it hands back (`m_5c`); step 5's the same
//! for the last known place; step 3's prone test (the SEAL's desired stance, the U line's); and step 7's
//! look (SetLookPosW's answer: whether the scan rate's draw follows). The draws are the record's values
//! in the record's order (rand is shared with the renderer), each consumed where the code draws.

use crate::record::hexf;

pub const AI_RUNNING: i32 = 0;
pub const AI_DONE: i32 = 1;
const PF_LOOK: u32 = 2;
const PF_COVER: u32 = 4;
const DIRTY: u32 = 0x8000_0000;
const STANCE_PRONE: i32 = 2;
/// the tick's statics (seal_ai.cpp's: s_cover_time, s_look_time, s_wait_time)
const COVER_TIME: f32 = 2.0;
const LOOK_TIME: f32 = 1.0;
const WAIT_TIME: f32 = 1.75;

/// The state's members (in and out of a tick).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Members {
    pub phase: u32,
    pub flags: u32,
    pub active: bool,
    pub time: f32,
    pub m5c: i32,
}

/// One `[ai] <id> U` line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ULine {
    pub before: Members,
    pub phase_time: f32,
    /// m_timer: the pursuit's end on the stack's clock (-1: none)
    pub timer: f32,
    /// the controller's stack's clock
    pub clock: f32,
    /// func_0060A850: the target counts
    pub target: bool,
    pub w6a8: u32,
    pub underfire: f32,
    /// func_005629B0 (the path free), func_00562960 (its status byte), m_path.m_state
    pub path_free: bool,
    pub path_status: i32,
    pub path_state: i32,
    pub desired_stance: i32,
    pub stance: i32,
    pub after: Members,
    pub r: i32,
}

pub fn parse_u(t: &[&str]) -> Option<ULine> {
    // U <phase> <flags> <active> <time> <phaseTime> <timer> <5c> st <clock> tv <tv> <6a8> <uf> pf <free> <status> <pstate>
    //   ds <desired> <stance> | <phase> <flags> <active> <time> <5c> r <r>
    let int = |s: &str| s.parse::<i64>().ok();
    let hex = |s: &str| u32::from_str_radix(s, 16).ok();
    let bar = t.iter().position(|x| *x == "|")?;
    let at = |k: &str| t.iter().position(|x| *x == k);
    let st = at("st")?;
    let tv = at("tv")?;
    let pf = at("pf")?;
    let ds = at("ds")?;
    let a = &t[bar + 1..];
    Some(ULine {
        before: Members {
            phase: int(t.first()?)? as u32,
            flags: hex(t.get(1)?)?,
            active: *t.get(2)? == "1",
            time: hexf(t.get(3)?)?,
            m5c: int(t.get(6)?)? as i32,
        },
        phase_time: hexf(t.get(4)?)?,
        timer: hexf(t.get(5)?)?,
        clock: hexf(t.get(st + 1)?)?,
        target: *t.get(tv + 1)? == "1",
        w6a8: hex(t.get(tv + 2)?)?,
        underfire: hexf(t.get(tv + 3)?)?,
        path_free: *t.get(pf + 1)? == "1",
        path_status: int(t.get(pf + 2)?)? as i32,
        path_state: int(t.get(pf + 3)?)? as i32,
        desired_stance: int(t.get(ds + 1)?)? as i32,
        stance: int(t.get(ds + 2)?)? as i32,
        after: Members {
            phase: int(a.first()?)? as u32,
            flags: hex(a.get(1)?)?,
            active: *a.get(2)? == "1",
            time: hexf(a.get(3)?)?,
            m5c: int(a.get(4)?)? as i32,
        },
        r: int(a.get(a.iter().position(|x| *x == "r")? + 1)?)? as i32,
    })
}

/// What the tick did.
#[derive(Clone, Debug, PartialEq)]
pub struct Out {
    pub m: Members,
    pub r: i32,
    /// the AI modes the tick asked, in order (SetAiMode)
    pub modes: Vec<u8>,
    /// the draws it took
    pub draws: usize,
}

/// Rfloat(min, range): `min + range * (rand() * 2^-31)` -- none drawn for a zero range.
fn rfloat(min: f32, range: f32, draws: &mut std::slice::Iter<i32>, n: &mut usize) -> Result<f32, &'static str> {
    if range == 0.0 {
        return Ok(min);
    }
    let v = *draws.next().ok_or("a draw the record does not have")?;
    *n += 1;
    let r = 4.656_613e-10_f32 * v as f32;
    Ok(min + range * r)
}

/// `CAiSPursue::Tick` on a U line's inputs: `draws` the record's rand values inside the tick, in order (the
/// tick's own first: what its callees draw -- ClearLook, the look's -- comes after them and is not taken).
/// What is taken from the record is the U line's after-members where the tick hands them to a search
/// (see the module's doc).
pub fn tick(u: &ULine, draws: &[i32]) -> Result<Out, &'static str> {
    let mut m = u.before;
    let mut modes = Vec::new();
    let mut it = draws.iter();
    let mut n = 0usize;
    let done = |m: Members| Out {
        m,
        r: AI_DONE,
        modes: Vec::new(),
        draws: 0,
    };
    if !u.target {
        return Ok(done(m));
    }
    if u.timer != -1.0 && !(u.clock <= u.timer) {
        return Ok(done(m));
    }
    let set_flags = |m: &mut Members, set: u32, clear: u32| {
        m.flags |= DIRTY;
        m.flags &= !clear;
        m.flags |= set;
    };
    let set_look = |m: &mut Members, look: bool| {
        if look {
            set_flags(m, PF_LOOK, PF_COVER)
        } else {
            set_flags(m, PF_COVER, PF_LOOK)
        }
    };
    let held = u.target && u.w6a8 & 0x200 != 0;
    let mut step = m.phase;
    match step {
        0 => {
            if m.flags & 6 != 0 {
                step = 1;
            } else if u.underfire > 0.0 {
                step = 1;
                set_look(&mut m, !held);
            } else {
                set_look(&mut m, !held);
            }
        }
        1 => {
            // the cell's search and the route: the record's (step 2 when both took, else 4)
            let routed = u.after.phase == 2;
            if m.flags & 2 != 0 {
                m.m5c = u.after.m5c;
            } else if m.flags & 4 != 0 {
                m.m5c = u.after.m5c;
                // Chance(0.5): a spray timer then
                let c = rfloat(0.0, 1.0, &mut it, &mut n)?;
                if c <= 0.5 {
                    rfloat(0.25, 1.25, &mut it, &mut n)?;
                }
            }
            if routed {
                if m.flags & 6 == 0 {
                    return Err("a route with neither flag (no search ran)");
                }
                modes.push(3);
                step = 2;
            } else {
                step = 4;
                m.time = WAIT_TIME + u.clock;
            }
        }
        2 => {
            if !u.path_free {
                modes.push(3);
            } else {
                rfloat(0.0, 1.0, &mut it, &mut n)?;
                step = 3;
            }
        }
        3 => {
            modes.push(1);
            if held {
                set_look(&mut m, true);
                if (u.underfire > 0.0 && !(u.phase_time < 1.0)) || !(u.phase_time < COVER_TIME) {
                    step = 1;
                    set_look(&mut m, false);
                }
            } else if m.flags & 4 != 0 {
                if !(u.phase_time < LOOK_TIME) {
                    step = 1;
                    set_look(&mut m, true);
                }
            } else if m.flags & 2 != 0 {
                if u.desired_stance == STANCE_PRONE {
                    m.m5c = STANCE_PRONE;
                    if !(u.phase_time < COVER_TIME) {
                        step = 5;
                    }
                }
            } else {
                step = 0;
            }
        }
        4 => {
            if !(u.clock < m.time) {
                step = 5;
                set_look(&mut m, true);
            }
        }
        5 => {
            if !held {
                // the last known place's search and route: the record's (step 6 when they took)
                if u.after.phase == 6 {
                    m.m5c = u.after.m5c;
                    modes.push(3);
                    step = 6;
                    m.time = 5.0 + u.clock;
                } else {
                    m.m5c = u.after.m5c;
                }
            } else {
                step = 1;
            }
            if step != 6 {
                m.active = false;
            }
        }
        6 => {
            if !(u.clock < m.time) {
                step = 7;
                modes.push(1);
                let t = rfloat(1.5, 2.5, &mut it, &mut n)?;
                m.time = t + u.clock;
            } else if u.path_status != 0 {
                m.active = false;
            } else if held {
                step = 1;
            } else if u.path_free {
                step = 5;
            }
        }
        7 => {
            if held {
                step = 1;
            } else if !(u.clock < m.time) {
                let t = rfloat(1.0, 3.0, &mut it, &mut n)?;
                m.time = t + u.clock;
                // SetLookPosW's answer: the scan rate's draw follows when it took (the record's)
                if it.len() > 0 {
                    rfloat(0.25, 0.75, &mut it, &mut n)?;
                }
                modes.push(3);
                step = 6;
            }
        }
        _ => return Err("a step past 7"),
    }
    if step != m.phase {
        m.phase = step;
    }
    let r = if m.active { AI_RUNNING } else { AI_DONE };
    Ok(Out { m, r, modes, draws: n })
}

// ---------------------------------------------------------------------------------------------------------------
// Lane ai24: the pursuit live -- its cell searches computed (FindLookLoc / FindCoverLoc on the AI map, func_0055FA90's
// side) and its Tick on a host's controller instead of a record's U line.

use crate::aimap::{AiMaps, Loc, Map};
use crate::aipath::{cell_action, soil};

/// The radius both searches are asked (CAiSPursue::Tick's 10).
pub const SEARCH_RADIUS: i32 = 10;


/// `CAiMap::GetDirDelta`: the turn from `a` to `b`, -4 to 4.
pub fn dir_delta(a: u32, b: u32) -> i32 {
    let mut d = b as i32 - a as i32;
    if d > 4 {
        d -= 8;
    } else if d < -4 {
        d += 8;
    }
    d
}

/// CPnt3D::Normalize: x * (1 / len) each, a zero vector left.
fn normalize(p: [f32; 3]) -> [f32; 3] {
    let l = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
    if l != 0.0 {
        let inv = 1.0 / l;
        [p[0] * inv, p[1] * inv, p[2] * inv]
    } else {
        p
    }
}

/// `CAiMap::GetClosestDir(const CAiMapLoc &, const CPnt3D *)`: from the cell's centre toward the point, level,
/// normalised; none (DIR_COUNT, 8) off the map.
pub fn closest_dir_to(map: &Map, from: Loc, to: [f32; 3], action_offset: f32) -> u32 {
    match map.cell_center(from, action_offset) {
        Some(c) => crate::hide::closest_dir(normalize([to[0] - c[0], 0.0, to[2] - c[2]])),
        None => 8,
    }
}

/// `_open_cell`: walkable, no action on it, no overlay over it (the overlays -- CVehicle's -- taken as empty, as
/// `aipath`'s planners take them).
fn open_cell(cell: u32) -> bool {
    !matches!(soil(cell), 0 | 8 | 9 | 10) && cell & 0x80 == 0
}

fn opaque(cell: u32) -> bool {
    matches!(soil(cell), 0 | 8 | 10)
}

/// `CAiMap::CanSeeLine(from, const CPnt3D *)` (`_SeeLineCallback`): the walk from the cell's centre to the point at
/// 0.2 stops at an opaque cell or a shut door / type-7 action (the file's state, as `cell_line_visibility`'s).
pub fn can_see_line(map: &Map, from: Loc, to: [f32; 3], action_offset: f32) -> bool {
    map.walk_line(from, Err(to), 0.2, action_offset, &mut |s| {
        if opaque(s.cell) {
            return false;
        }
        if let Some(a) = cell_action(map, s.loc, s.cell) {
            let ty = if a.type_invalid { 0 } else { a.kind };
            if (ty == 1 || ty == 7) && a.state == 0 {
                return false;
            }
        }
        true
    })
}

/// What a flood's callback sees (`MAP_FLOODFILL_STRUCT`): mode 1 a cell taken off the queue (`loc`), mode 0 a
/// neighbour of it (`start`, its word `cell`, the direction `dir` it was stepped in); the callback sets mode 2 to end.
struct Flood {
    mode: u8,
    loc: Loc,
    start: Loc,
    cell: u32,
    dir: u32,
}

/// `CAiMap::FloodFill`: breadth first from `loc` over up to (2 radius)^2 cells -- each taken off the queue handed
/// over (mode 1: false ends it), then its eight neighbours N..NW not yet marked (mode 0: one taken is marked and,
/// unless the callback set mode 2 -- the end --, queued). The start is not marked. The direction's order the game
/// builds is never read. Whether it ended.
fn flood_fill(map: &Map, loc: Loc, radius: i32, f: &mut dyn FnMut(&mut Flood) -> bool) -> bool {
    let stale_on = std::env::var_os("N80_RTFLAG_CLEAN").is_none();
    let mut marked: std::collections::HashSet<(u32, u32)> =
        if stale_on { map.rtflags.0.lock().unwrap().clone() } else { Default::default() };
    // the region the reset walks: Union's left/top edges are inclusive, its right/bottom the largest x/y seen
    // (exclusive for ForEachCell)
    let (mut x0, mut x1, mut y0, mut y1) = (loc.x, loc.x, loc.y, loc.y);
    let mut set: Vec<(u32, u32)> = Vec::new();
    let mut open = std::collections::VecDeque::from([loc]);
    let max = radius * 2 * (radius * 2);
    let mut count = 0;
    let mut done = false;
    let mut s = Flood { mode: 1, loc, start: loc, cell: 0, dir: 0 };
    while !done && !open.is_empty() && count < max {
        s.loc = open.pop_front().unwrap();
        count += 1;
        s.mode = 1;
        if !f(&mut s) {
            done = true;
        } else {
            s.mode = 0;
            for i in 0..8u32 {
                if done {
                    break;
                }
                if let Some((n, c)) = map.neighbor(s.loc, i)
                    && !marked.contains(&(n.x, n.y))
                {
                    s.start = n;
                    s.cell = c;
                    s.dir = i;
                    if f(&mut s) {
                        marked.insert((n.x, n.y));
                        set.push((n.x, n.y));
                        x0 = x0.min(n.x);
                        x1 = x1.max(n.x);
                        y0 = y0.min(n.y);
                        y1 = y1.max(n.y);
                        if s.mode == 2 {
                            done = true;
                        } else {
                            open.push_back(n);
                        }
                    }
                }
            }
        }
    }
    if stale_on {
        let mut st = map.rtflags.0.lock().unwrap();
        for c in set {
            st.insert(c);
        }
        // ForEachCell(&r, _reset_rtflag): x in [x0, x1), y in [y0, y1), and only within the rows' runs (every
        // marked cell is in one)
        st.retain(|&(x, y)| !(x >= x0 && x < x1 && y >= y0 && y < y1));
    }
    done
}

/// `CAiMap::FindLookLoc` (`look`) / `FindCoverLoc`: from the cell's centre toward the point (its direction handed
/// back), the flood with `_find_look` (an open cell taken; a taken one from which the point is seen ends it) or
/// `_find_cover` (an open cell taken; an opaque one squarely between -- its own closest direction to the point the
/// step's -- ends it, the cell being tested found). The cell found and the direction; None when the centre is off the
/// map or nothing is found.
pub fn find_loc(map: &Map, loc: Loc, pos: [f32; 3], radius: i32, look: bool, action_offset: f32) -> Option<(Loc, u32)> {
    let c = map.cell_center(loc, action_offset)?;
    let d = [pos[0] - c[0], 0.0, pos[2] - c[2]];
    let len = (d[0] * d[0] + d[2] * d[2]).sqrt();
    let d = if len != 0.0 {
        let inv = 1.0 / len;
        [d[0] * inv, 0.0, d[2] * inv]
    } else {
        d
    };
    let dir = crate::hide::closest_dir(d);
    let mut found = loc;
    let ok = flood_fill(map, loc, radius, &mut |s| {
        if look {
            match s.mode {
                0 => open_cell(s.cell),
                1 => {
                    if can_see_line(map, s.loc, pos, action_offset) {
                        s.mode = 2;
                        found = s.loc;
                        false
                    } else {
                        true
                    }
                }
                _ => false,
            }
        } else {
            match s.mode {
                0 => {
                    if open_cell(s.cell) {
                        true
                    } else if opaque(s.cell) {
                        if dir_delta(closest_dir_to(map, s.start, pos, action_offset), s.dir) == 0 {
                            s.mode = 2;
                            found = s.loc;
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                }
                1 => true,
                _ => false,
            }
        }
    });
    ok.then_some((found, dir))
}

/// func_0055FA90: the side a found cell faces from its direction -- 2 when the cell ahead may be stepped on; else 1
/// when the cell to the right (dir + 1) does not stop the eye, -1 when the one to the left (dir - 1) does not (the left
/// tested last).
pub fn side(map: &Map, loc: Loc, dir: u32) -> i32 {
    let ahead = if dir < 8 { map.neighbor(loc, dir) } else { None };
    if ahead.is_some_and(|(_, c)| crate::aimap::Map::traversable(c)) {
        return 2;
    }
    let mut side = 2;
    if let Some((_, c)) = map.neighbor(loc, (dir + 9) % 8)
        && !opaque(c)
    {
        side = 1;
    }
    if let Some((_, c)) = map.neighbor(loc, (dir + 7) % 8)
        && !opaque(c)
    {
        side = -1;
    }
    side
}

/// func_0055F7F0 (`look`) / func_0055F940: on the map of the SEAL's m_mapLocValid, the search and its side; `side`
/// 2 when nothing is found (or no map). The cell found.
pub fn search(maps: &AiMaps, here: Loc, pos: [f32; 3], radius: i32, look: bool) -> (Option<Loc>, i32) {
    let Some(map) = maps.map(here.map) else { return (None, 2) };
    match find_loc(map, here, pos, radius, look, maps.action_offset) {
        Some((cell, dir)) => (Some(cell), side(map, cell, dir)),
        None => (None, 2),
    }
}

/// What the live Tick asks of its AI (the controller and its SEAL).
pub trait Host {
    /// the controller's stack's clock (m_stateStack.m_timer)
    fn stack_timer(&self) -> f32;
    /// func_0060A850: the target counts
    fn target_valid(&self) -> bool;
    /// m_6a8 & 0x200 (TargetHeld's bit)
    fn held(&self) -> bool;
    /// m_underfire.m_value
    fn underfire(&self) -> Result<f32, String>;
    /// the target's entity's m_posW
    fn target_pos(&self) -> Result<[f32; 3], String>;
    /// func_0055F7F0 (`look`) / func_0055F940 toward a point (radius 10): the cell and the side
    fn search(&mut self, pos: [f32; 3], look: bool) -> Result<(Option<Loc>, i32), String>;
    /// SetRoute(cell) (its SetAiMode(3) included on success)
    fn set_route(&mut self, cell: Loc) -> Result<bool, String>;
    fn set_ai_mode(&mut self, mode: u8) -> Result<(), String>;
    /// SetDesiredStance(stance, delay, false): the body's m_desiredStance and the stance timer, only for prone or a held
    /// target (the test is the host's, as the game's is inside the call)
    fn set_desired_stance(&mut self, stance: i32, delay: f32) -> Result<(), String>;
    /// the controller's m_stance
    fn stance(&self) -> Result<i32, String>;
    /// SetStance(stance)
    fn set_stance(&mut self, stance: i32) -> Result<(), String>;
    /// func_00570F90(speed)
    fn speed(&mut self, speed: f32) -> Result<(), String>;
    fn set_bit2(&mut self, b: bool) -> Result<(), String>;
    /// SetSprayTimer(t)
    fn spray(&mut self, t: f32) -> Result<(), String>;
    /// func_005629B0: the path free
    fn path_free(&mut self) -> Result<bool, String>;
    /// the SEAL's m_desiredStance
    fn desired_stance(&self) -> Result<i32, String>;
    /// rand() on the game's stream
    fn rand(&mut self) -> i32;
    /// (lane ai25) the controller's look (CSealCtrl's m_look_*: seal_look.cpp): one call, its answer (SetLookPosW's and
    /// SetLookDirR's; the setters answer true). Its draws (SetDefaultLookParams' Rfloats) are the host's, on the game's
    /// stream at the call's place.
    fn look(&mut self, _call: LookCall) -> Result<bool, String> {
        Err("the AI's look (CSealCtrl's m_look_*) not carried".into())
    }
    /// (lane ai25) m_look_mode
    fn look_mode(&self) -> Result<i32, String> {
        Err("the AI's look mode not carried".into())
    }
    /// (lane ai25) the own target's m_last_pos (CAiTarget at 0x58)
    fn last_pos(&self) -> Result<[f32; 3], String> {
        Err("the own target's last known place not carried".into())
    }
    /// (lane ai25) func_0060A5B0: m_last_pos taken from the target's entity's m_posW
    fn update_last_pos(&mut self) -> Result<(), String> {
        Err("func_0060A5B0 (the last known place's update) not carried".into())
    }
    /// (lane ai25) SameCell(cell, the SEAL's m_mapLocValid)
    fn same_cell(&self, _cell: Loc) -> Result<bool, String> {
        Err("the SEAL's m_mapLocValid not carried".into())
    }
    /// (lane ai25) AiMaps.GetLocation(pos): the cell, or None (the call's false)
    fn location(&self, _pos: [f32; 3]) -> Result<Option<Loc>, String> {
        Err("AiMaps.GetLocation not given".into())
    }
    /// (lane ai25) m_path.m_search_limit = v
    fn set_search_limit(&mut self, _v: u32) -> Result<(), String> {
        Err("the path's m_search_limit not carried".into())
    }
    /// (lane ai25) func_00562960: m_path.m_status, or 0 in path states 1-3 or a held 4
    fn path_status(&self) -> Result<i8, String> {
        Err("func_00562960 (the path's status) not carried".into())
    }
}

/// (lane ai25) The look calls CAiSPursue::Tick makes (seal_look.cpp's CSealCtrl members).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LookCall {
    /// SetLookPosW(look, pos)
    PosW(i32, [f32; 3]),
    /// SetLookDirR(look, dir, exact)
    DirR(i32, [f32; 3], bool),
    /// ClearLook(look) (-1 AIL_ALL)
    Clear(i32),
    ScanAngle(f32),
    ScanRate(f32),
    Flags(u32),
    /// ModifyLookFlags(set, clear)
    Modify(u32, u32),
    Timer(f32),
}

/// AI_LOOK (zseal.h): AIL_ALL -1, AIL_FRANTIC 6 -- CAiSPursue's s_look
pub const AIL_ALL: i32 = -1;
pub const AIL_FRANTIC: i32 = 6;
/// data_0064FDB8: the search limit a pursuit's route takes
pub const PURSUE_SEARCH_LIMIT: u32 = 25000;

/// CAiSPursue's words live: CAiState's it uses and its own (m_timer, m_5c).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Live {
    pub m: Members,
    pub phase_time: f32,
    pub timer: f32,
}

impl Live {
    /// The push's words: CAiState::Signal(SIGNAL_0)'s reset (phase 0, its clock 0, the flags clean), then AttackTick's
    /// `m_timer = IsNavySeal() ? 5 : -1`, Bit16OnlyT's SetFlags(4, 2) and SetActive(true). CAiSPursue::OnSignal(0)
    /// does nothing.
    pub fn begin(navy: bool, bit16_only: bool) -> Live {
        let mut l = Live { m: Members { active: true, ..Default::default() }, phase_time: 0.0, timer: if navy { 5.0 } else { -1.0 } };
        if bit16_only {
            l.m.flags = (l.m.flags | DIRTY) & !2 | 4;
        }
        l
    }

    fn set_look(&mut self, look: bool) {
        let (set, clear) = if look { (PF_LOOK, PF_COVER) } else { (PF_COVER, PF_LOOK) };
        self.m.flags |= DIRTY;
        self.m.flags &= !clear;
        self.m.flags |= set;
    }

    fn rfloat(h: &mut dyn Host, min: f32, range: f32) -> f32 {
        let r = 4.656_613e-10_f32 * h.rand() as f32;
        min + range * r
    }

    fn chance(h: &mut dyn Host, p: f32) -> bool {
        Self::rfloat(h, 0.0, 1.0) <= p
    }

    /// `CAiSPursue::Tick` (OVL2 0x559930) on a host. Steps 5-7 (lane ai25: the search around the last known place --
    /// SetLookPosW's frantic look, the scan, ClearLook, func_0060A5B0) through the host's look ([`Host::look`]): a host
    /// that does not carry the AI's look refuses there.
    pub fn tick(&mut self, h: &mut dyn Host) -> Result<i32, String> {
        // `return m_done = AI_DONE`: m_active left (the stack pops on the answer)
        if !h.target_valid() {
            return Ok(AI_DONE);
        }
        if self.timer != -1.0 && !(h.stack_timer() <= self.timer) {
            return Ok(AI_DONE);
        }
        let mut step = self.m.phase;
        let held = h.target_valid() && h.held();
        match step {
            0 => {
                if self.m.flags & 6 != 0 {
                    step = 1;
                } else if h.underfire()? > 0.0 {
                    step = 1;
                    if self.m.flags & 6 == 0 {
                        self.set_look(!held);
                    }
                } else {
                    self.set_look(!held);
                }
            }
            1 => {
                h.set_desired_stance(STANCE_PRONE, 0.0)?;
                let mut stance = h.stance()?;
                if std::env::var_os("N66P").is_some() {
                    eprintln!("[n66p] pursue step1 entry m_stance {}", stance);
                }
                let mut found = None;
                if self.m.flags & 2 != 0 {
                    let (c, s) = h.search(h.target_pos()?, true)?;
                    found = c;
                    self.m.m5c = s;
                    h.set_bit2(true)?;
                } else if self.m.flags & 4 != 0 {
                    let (c, s) = h.search(h.target_pos()?, false)?;
                    found = c;
                    self.m.m5c = s;
                    h.set_bit2(true)?;
                    stance = 0;
                    if Self::chance(h, 0.5) {
                        // (lane n48) seal_ai.cpp's Rfloat is (min, RANGE) -- not zkit.h's (min, max), as lane ai25 read it:
                        // cb-shoot-3 1472's spray, SEAL 6's 1473 m_spraytimer, is 0.25 + 1.25 r to the bit
                        let t = Self::rfloat(h, 0.25, 1.25);
                        h.spray(t)?;
                    }
                }
                let routed_n66 = match found { Some(cell) => Some(h.set_route(cell)?), None => None };
                if std::env::var_os("N66P").is_some() {
                    eprintln!("[n66p] pursue step1 flags {:x} stance {} found {:?} routed {:?}", self.m.flags, stance, found, routed_n66);
                }
                if let Some(_cell) = found
                    && routed_n66 == Some(true)
                {
                    h.set_ai_mode(3)?;
                    h.set_stance(stance)?;
                    h.speed(1.0)?;
                    step = 2;
                }
                if step != 2 {
                    step = 4;
                    self.m.time = WAIT_TIME + h.stack_timer();
                    h.set_stance(1)?;
                }
            }
            2 => {
                if !h.path_free()? {
                    h.set_ai_mode(3)?;
                } else {
                    h.spray(0.0)?;
                    let s = if Self::chance(h, 0.5) { 1 } else { 0 };
                    h.set_stance(s)?;
                    step = 3;
                }
            }
            3 => {
                h.set_ai_mode(1)?;
                if held {
                    self.set_look(true);
                    if (h.underfire()? > 0.0 && !(self.phase_time < 1.0)) || !(self.phase_time < COVER_TIME) {
                        step = 1;
                        self.set_look(false);
                    }
                } else if self.m.flags & 4 != 0 {
                    if !(self.phase_time < LOOK_TIME) {
                        step = 1;
                        self.set_look(true);
                    }
                } else if self.m.flags & 2 != 0 {
                    if h.desired_stance()? == STANCE_PRONE {
                        h.set_desired_stance(self.m.m5c, 1.5)?;
                        self.m.m5c = STANCE_PRONE;
                        if !(self.phase_time < COVER_TIME) {
                            step = 5;
                        }
                    }
                } else {
                    step = 0;
                }
            }
            4 => {
                h.set_desired_stance(STANCE_PRONE, 0.0)?;
                if !(h.stack_timer() < self.m.time) {
                    step = 5;
                    self.set_look(true);
                }
            }
            // (lane ai25) the search around the last known place (seal_ai.cpp CAiSPursue::Tick's STEP_5..7)
            5 => {
                if !held {
                    let mut ok = false;
                    let last = h.last_pos()?;
                    let (mut cell, side) = h.search(last, true)?;
                    self.m.m5c = side;
                    if let Some(c) = cell {
                        ok = true;
                        if h.same_cell(c)? {
                            cell = h.location(last)?;
                            ok = cell.is_some();
                        }
                    }
                    if ok && h.set_route(cell.unwrap())? {
                        h.set_search_limit(PURSUE_SEARCH_LIMIT)?;
                        h.set_stance(1)?;
                        h.set_ai_mode(3)?;
                        h.speed(0.35)?;
                        if h.look(LookCall::PosW(AIL_FRANTIC, last))? {
                            h.look(LookCall::ScanAngle(0.523_598_8))?;
                            h.look(LookCall::Flags(4))?;
                        }
                        step = 6;
                        self.m.time = 5.0 + h.stack_timer();
                    }
                } else {
                    step = 1;
                }
                if step != 6 {
                    self.m.active = false;
                    h.look(LookCall::Clear(AIL_ALL))?;
                }
            }
            6 => {
                if !(h.stack_timer() < self.m.time) {
                    step = 7;
                    h.set_ai_mode(1)?;
                    let last = h.last_pos()?;
                    if h.look(LookCall::PosW(AIL_FRANTIC, last))? {
                        h.look(LookCall::ScanAngle(0.523_598_8))?;
                        h.look(LookCall::Modify(4, 0))?;
                    }
                    let t = Self::rfloat(h, 1.5, 2.5);
                    self.m.time = t + h.stack_timer();
                } else if h.path_status()? != 0 {
                    self.m.active = false;
                } else if held {
                    step = 1;
                } else if h.path_free()? {
                    h.update_last_pos()?;
                    let last = h.last_pos()?;
                    h.look(LookCall::PosW(AIL_FRANTIC, last))?;
                    step = 5;
                }
            }
            7 => {
                if held {
                    step = 1;
                } else if !(h.stack_timer() < self.m.time) {
                    let t = Self::rfloat(h, 1.0, 3.0);
                    self.m.time = t + h.stack_timer();
                    let last = h.last_pos()?;
                    if h.look(LookCall::PosW(AIL_FRANTIC, last))? {
                        h.look(LookCall::ScanAngle(1.483_529_8))?;
                        let r = Self::rfloat(h, 0.25, 0.75);
                        h.look(LookCall::ScanRate(r))?;
                        h.look(LookCall::Flags(5))?;
                    }
                    h.set_ai_mode(3)?;
                    step = 6;
                } else if h.look_mode()? != AIL_FRANTIC && h.look(LookCall::DirR(AIL_FRANTIC, [0.0, 0.0, -1.0], true))? {
                    h.look(LookCall::Modify(1, 0))?;
                    h.look(LookCall::ScanAngle(1.570_796_4))?;
                    h.look(LookCall::Timer(2.5))?;
                }
            }
            _ => return Err("CAiSPursue::Tick: a step past 7".into()),
        }
        // CAiState::UpdatePhase
        if step != self.m.phase {
            self.phase_time = 0.0;
            self.m.phase = step;
        }
        Ok(if self.m.active { AI_RUNNING } else { AI_DONE })
    }

    /// The stack's frame with the pursuit on top (CAiStateStack::Tick: its own stack is never pushed, so its Tick):
    /// whether it is to be popped; else its step clock has run by dT (the stack's clock is the host's to run).
    pub fn stack_tick(&mut self, dt: f32, h: &mut dyn Host) -> Result<bool, String> {
        let r = if !self.m.active { AI_DONE } else { self.tick(h)? };
        if r != AI_RUNNING {
            return Ok(true);
        }
        self.phase_time += dt;
        Ok(false)
    }
}
