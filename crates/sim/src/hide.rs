//! Lane ai10: the follow's hide -- where a follower of the player goes and looks once it has arrived (the
//! follow's step 4), written from the decomp:
//! - [`count_travel`] / [`count_vis`]: `CAiMap::CountMapTravelDir` (OVL2 0x535A40) and `CountMapVisDir`
//!   (0x535DF0), ai_mapwalk.cpp -- each direction's cells out from one, up to the range;
//! - [`closest_dir`]: `CAiMap::GetClosestDir(const CPnt3D *)` (ai_map.cpp);
//! - [`best_dir`]: `func_00559580(loc, dir, mask, &out, n, &found)` (OVL2 0x559580, 0x3A8 bytes, no source:
//!   written from its disassembly -- below);
//! - [`my_look_dir`]: `CSealUnit::GetMyLookDir` (0x5EEF80, seal_unit.cpp).
//!
//! The overlays (`ai::overlays`: CVehicle's) are taken as empty, as `crate::aipath` takes them; the cells as
//! the planner reads them after the map's load (soil 13 reset to 1).

use crate::aimap::{AiMaps, Loc, Map};

const SOIL_ROAD: u32 = 3;
const SOIL_BRUSH: u32 = 4;
const SOIL_FOREST: u32 = 5;
const SOIL_TRANS: u32 = 9;
const SOIL_NOALT: u32 = 10;
const SOIL_GRASS: u32 = 12;

fn soil(cell: u32) -> u32 {
    let s = cell & 0x1f;
    if s == 13 { 1 } else { s }
}

/// `MAP_DIRCOUNT`'s answer: each direction's count and the last cell it reached.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DirCount {
    pub count: [i32; 8],
    pub loc: [Loc; 8],
}

/// `CAiMap::CountMapTravelDir`: each direction's cells over ground a step may end on, up to `range`; the flags
/// weigh the soils passed (1: grass, brush, forest for, else against; 2: a concealing soil for, else against;
/// 4: off the road for) and a direction stops once the weight reaches the slack (data_0064FA60).
pub fn count_travel(map: &Map, loc: Loc, flags: u32, range: i32, slack: i32) -> DirCount {
    let mut dc = DirCount { count: [0; 8], loc: [loc; 8] };
    for i in 0..8 {
        let mut weight = 0i32;
        for _ in 0..range {
            // travel_step: the neighbour on the rows and columns (GetCell: none off the runs), traversable
            let Some((next, cell)) = map.neighbor(dc.loc[i], i as u32) else { break };
            if !Map::traversable(soil(cell)) {
                break;
            }
            if weight >= slack {
                break;
            }
            let s = soil(cell);
            let mut w = 0;
            if flags & 1 != 0 {
                w = if s == SOIL_GRASS || s == SOIL_BRUSH || s == SOIL_FOREST { 1 } else { -1 };
            }
            if w == 0 && flags & 2 != 0 {
                w = if matches!(s, 2 | 4 | 5 | 12) { 1 } else { -1 };
            }
            if w == 0 && flags & 4 != 0 {
                w = if s != SOIL_ROAD { 1 } else { -1 };
            }
            weight += w;
            if weight < 0 {
                weight = 0;
            }
            dc.count[i] += 1;
            dc.loc[i] = next;
        }
    }
    dc
}

/// `CAiMap::CountMapVisDir`: each direction's cells the eye passes, up to `range` -- an opaque cell (soils 0, 8,
/// 10) stops it but for SOIL_NOALT, so does a climb above 15 from the start cell's altitude; flag 1 stops after
/// grass, brush or forest; off the map (or the runs) from a transition cell of a map other than the first the
/// direction counts whole. The last soil passed carries across the directions (the source's one local).
pub fn count_vis(map: &Map, loc: Loc, flags: u32, range: i32) -> DirCount {
    let mut dc = DirCount { count: [0; 8], loc: [loc; 8] };
    let start = map.cell(loc);
    let quant = 0.000976563f32 * (map.max[1] - map.min[1]);
    let mut last = 0u32;
    for i in 0..8 {
        let Some(start) = start else { continue };
        for _ in 0..range {
            match map.neighbor(dc.loc[i], i as u32) {
                Some((next, cell)) => {
                    let s = soil(cell);
                    let opaque = matches!(s, 0 | 8 | 10);
                    if opaque && s != SOIL_NOALT {
                        break;
                    }
                    let d = ((cell >> 9) & 0x3ff) as i32 - ((start >> 9) & 0x3ff) as i32;
                    if d > 0 && d as f32 * quant > 15.0 {
                        break;
                    }
                    dc.loc[i] = next;
                    dc.count[i] += 1;
                    last = s;
                    if flags & 1 != 0 && (s == SOIL_GRASS || s == SOIL_BRUSH || s == SOIL_FOREST) {
                        break;
                    }
                }
                None => {
                    if map.id != 0 && last == SOIL_TRANS {
                        dc.count[i] = range;
                    }
                    break;
                }
            }
        }
    }
    dc
}

/// `CAiMap::GetDirVec`'s dot with a vector (`Dot`: x*x' + y*y' + z*z').
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `CAiMap::GetClosestDir(const CPnt3D *v)`: the five directions on v's side of the east-west line (W..E through
/// N when v has a northward part or none, E..W through S else), the first least `1 - v.d` below 1 kept.
pub fn closest_dir(v: [f32; 3]) -> u32 {
    let n = crate::aimap::dir_vec(0).unwrap();
    let (mut best, first) = if dot(v, n) >= 0.0 { (6u32, 6u32) } else { (2, 2) };
    let mut least = 1.0f32;
    for i in first..=first + 4 {
        let d = (i + 8) % 8;
        let t = crate::aimap::dir_vec(d).unwrap();
        let e = 1.0 - dot(v, t);
        if e < least {
            best = d;
            least = e;
        }
    }
    best
}

/// `func_00559580(loc, dir, mask, &out, n, &found)` (OVL2 0x559580), from its disassembly: on the cell's map
/// (none: direction 0, nothing written), a count out to `n` cells -- mask bit 16 the travel count (its flags the
/// mask's low half, its counts as they are), else the sight count (each direction's count summed with its two
/// neighbours'); the directions tried: with `dir` given (normalised, `CPnt3D::Normalize(out)`), its closest and
/// then -1, +1, -2, +2, -3, +3, +4 from it, the first 3 (mask bit 17) or 5 (bit 18) or all 8; without, the
/// eight in data_00650498's order starting from direction 0. The most counted kept (bit 19: the least), the
/// first of equals. Answers the direction, the cell its count reached (`out`) and its own count (`found`, not
/// the sum). A zero `dir` normalises to nothing (the stack's words read): refused.
pub fn best_dir(
    maps: &AiMaps,
    loc: Loc,
    dir: Option<[f32; 3]>,
    mask: u32,
    n: i32,
    order: [u8; 8],
    slack: i32,
) -> Result<Option<(u32, Loc, i32)>, &'static str> {
    let Some(map) = maps.map(loc.map) else { return Ok(None) };
    let flags = mask & 0xffff;
    let (score, dc) = if mask & 0x10000 != 0 {
        let dc = count_travel(map, loc, flags, n, slack);
        (dc.count, dc)
    } else {
        let dc = count_vis(map, loc, flags, n);
        let c = dc.count;
        let mut s = [0i32; 8];
        for i in 0..8 {
            s[i] = c[(i + 7) % 8].wrapping_add(c[i].wrapping_add(c[(i + 1) % 8]));
        }
        (s, dc)
    };
    let mut list = order;
    let mut k = 8usize;
    let mut best = 0u32;
    if let Some(v) = dir {
        let l = crate::follow::length(v);
        if l == 0.0 {
            return Err("func_00559580: a zero direction (Normalize writes nothing: the stack's words)");
        }
        let r = 1.0 / l;
        let d = closest_dir([v[0] * r, v[1] * r, v[2] * r]);
        best = d;
        for (j, add) in [0u32, 7, 9, 6, 10, 5, 11, 12].iter().enumerate() {
            list[j] = ((d + add) % 8) as u8;
        }
        if mask & 0x20000 != 0 {
            k = 3;
        } else if mask & 0x40000 != 0 {
            k = 5;
        }
    }
    for &c in &list[..k] {
        let c = c as u32;
        let better = if mask & 0x80000 == 0 {
            score[best as usize] < score[c as usize]
        } else {
            score[c as usize] < score[best as usize]
        };
        if better {
            best = c;
        }
    }
    Ok(Some((best, dc.loc[best as usize], dc.count[best as usize])))
}

/// The squad's look as `CSealUnit::GetMyLookDir(out, dir, seal)` reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnitLook {
    /// m_a4 set: the squad's own look m_a8 for every SEAL (a command's)
    pub set: Option<[f32; 3]>,
    /// m_follow_source the player
    pub source_player: bool,
    pub unit_num: u32,
    /// the SEAL is m_seals.front()
    pub front: bool,
    /// m_seals.size()
    pub size: usize,
}

/// `CSealUnit::GetMyLookDir(out, dir, seal)` (OVL2 0x5EEF80).
pub fn my_look_dir(u: &UnitLook, d: [f32; 3]) -> [f32; 3] {
    if let Some(a8) = u.set {
        return a8;
    }
    let k = 0.7071f32;
    if u.source_player {
        if u.unit_num == 3 {
            if u.front {
                [k * d[0] - k * d[2], 0.0, k * d[0] + k * d[2]]
            } else {
                [-d[2], 0.0, d[0]]
            }
        } else if !u.front {
            [k * d[0] + k * d[2], 0.0, -k * d[0] + k * d[2]]
        } else {
            d
        }
    } else if u.size == 2 {
        if u.front {
            [0.5 * d[0] - 0.866 * d[2], 0.0, 0.866 * d[0] + 0.5 * d[2]]
        } else {
            [0.5 * d[0] + 0.866 * d[2], 0.0, -0.866 * d[0] + 0.5 * d[2]]
        }
    } else {
        [d[0], 0.0, d[2]]
    }
}

/// The OVL2 words the hide reads (r0001).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Consts {
    /// data_00650498: the eight directions' order when none is given
    pub order: [u8; 8],
    /// data_0064FA60: the travel count's slack
    pub slack: i32,
    /// data_00650D18: the hide cell's search (8)
    pub search: i32,
    /// data_00650D20: the count below which a cell of another kind is kept (5)
    pub few: u32,
    /// data_00650D28: the hide cell's reach (3)
    pub reach: i32,
    /// data_00650D30: the hide look's period (3.0)
    pub period: f32,
}

impl Consts {
    pub fn new(zsealetc: &overlay::Overlay) -> Option<Consts> {
        let w = |va: u32| -> Option<[u8; 4]> { zsealetc.at(va, 4)?.try_into().ok() };
        let i = |va: u32| Some(i32::from_le_bytes(w(va)?));
        Some(Consts {
            order: zsealetc.at(0x0065_0498, 8)?.try_into().ok()?,
            slack: i(0x0064_FA60)?,
            search: i(0x0065_0D18)?,
            few: i(0x0065_0D20)? as u32,
            reach: i(0x0065_0D28)?,
            period: f32::from_le_bytes(w(0x0065_0D30)?),
        })
    }
}

/// Lane ai27: `MAP_DIRCOUNT::GetBestDir(false, heading)` (OVL2 0x5350C0) -- the counts as they are; with a heading
/// (normalised: `CPnt3D::Normalize(&h)`) its closest direction first, then -1, +1, -2, +2 from it, a later one taken
/// only with more; without, the eight from N. A zero heading refuses (Normalize writes nothing: the stack's words).
pub fn best_of(dc: &DirCount, heading: Option<[f32; 3]>) -> Result<u32, &'static str> {
    let c = dc.count;
    let mut dirs = [0u32, 1, 2, 3, 4, 5, 6, 7];
    let mut n = 8;
    let mut best = 0u32;
    if let Some(v) = heading {
        let l = crate::follow::length(v);
        if l == 0.0 {
            return Err("GetBestDir: a zero heading (Normalize writes nothing: the stack's words)");
        }
        let r = 1.0 / l;
        best = closest_dir([v[0] * r, v[1] * r, v[2] * r]);
        dirs[0] = best;
        dirs[1] = (best + 7) % 8;
        dirs[2] = (best + 9) % 8;
        dirs[3] = (best + 6) % 8;
        dirs[4] = (best + 10) % 8;
        n = 5;
    }
    for &d in &dirs[..n] {
        if c[d as usize] > c[best as usize] {
            best = d;
        }
    }
    Ok(best)
}
