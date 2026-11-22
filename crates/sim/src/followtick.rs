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
    /// the follower's path's flag 8 (m_75's): set by `SetFlags1c(8, 0)`, cleared with it
    pub path_flag8: bool,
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
            path_flag8: false,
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
    if i.point_mode {
        return Ok(Front::PointMode);
    }
    let to_master = [i.mpos[0] - i.spos[0], i.mpos[1] - i.spos[1], i.mpos[2] - i.spos[2]];
    s.dist_master = normalize(to_master).1;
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
