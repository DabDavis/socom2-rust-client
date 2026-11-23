//! Lane sense2: the parts of the ray's answer (ai_target.cpp's func_0060AA20, [`crate::vis`]) that
//! lane S11 fed from its records, computed:
//!
//! - **the line visibility** (factor 5): `CAiMaps::ComputeLineVisibility(&tail, &tip, 1)`
//!   (ai_mapwalk.cpp) -- `CAiMaps::WalkLine`'s walk between two points over the maps in fifths of
//!   the first map's cell, each new cell handed to `_VisLineCallback`: ground above the line's height
//!   there blocks it (unless the cell's altitude is bad or SOIL_NOALT); past 30 units, without flag 2,
//!   grass, brush and forest each take their cover while they stand above it. What the walk lost,
//!   held to 0..1, taken from 1; 0 when the walk stops (an end or a step off the maps, a missing cell).
//!   The eye's own callback (no flag 1: opaque cells and shut doors) is refused -- 0x60AA20 passes 1.
//! - **the light** (factor 3): `EntityLight` -- func_0060B470's shadow and indoor share about the
//!   entity's cell ([`shadow_inside`]), the world's light intensities of kinds 4 and 3
//!   (`CWorld::GetLightIntensity`: [`pkt::frame::LightGrid::intensity`]) and the mission's AI
//!   parameters ([`Vision`]: mission.rdr's `ai_params`).
//! - **the fog** (`CCamera::GetFogVisibility`, [`fog_visibility`]) and **the stance** (factor 4:
//!   `GetStance(false)` 2 -> 0, 1 -> 0.5, else 1).
//!
//! [`answer`] puts them together as 0x60AA20 does.

use crate::aimap::{AiMaps, Loc, Map};
use crate::vis::Perception;

/// The cell word's fields `_VisLineCallback` reads.
fn soil(cell: u32) -> u32 {
    cell & 0x1f
}
fn badalt(cell: u32) -> bool {
    cell >> 25 & 1 != 0
}
fn shadow_bits(cell: u32) -> u32 {
    cell >> 22 & 3
}
fn inside_bit(cell: u32) -> bool {
    cell >> 24 & 1 != 0
}

const SOIL_BRUSH: u32 = 4;
const SOIL_FOREST: u32 = 5;
const SOIL_NOALT: u32 = 10;
const SOIL_GRASS: u32 = 12;

/// The visibility walk's file statics (OVL2 0x64F9E0-0x64FA10): the cover range, then each cover's
/// height and share.
pub const COVER_RANGE: f32 = 30.0;
pub const GRASS: (f32, f32) = (15.0, 0.35);
pub const BRUSH: (f32, f32) = (18.0, 0.5);
pub const FOREST: (f32, f32) = (20.0, 0.85);

/// One step of `CAiMaps::WalkLine` as its callback sees it.
struct Step<'a> {
    map: &'a Map,
    loc: Loc,
    cell: u32,
    dist: f32,
    t: f32,
}

/// `CAiMaps::WalkLine(from, to, f, data, step)`.
fn walk_line(maps: &AiMaps, from: [f32; 3], to: [f32; 3], step: f32, f: &mut dyn FnMut(&Step) -> bool) -> bool {
    let map0 = &maps.first;
    if maps.location(from).is_none() {
        return false;
    }
    // the step's direction (m_dir) is not read by the visibility callbacks
    let h = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let len = (h[0] * h[0] + h[2] * h[2]).sqrt();
    let dt = 1.0 / (len / (step * map0.dx));
    let lerp = |t: f32| {
        let u = 1.0 - t;
        [from[0] * u + to[0] * t, from[1] * u + to[1] * t, from[2] * u + to[2] * t]
    };
    let mut cur: Option<Loc> = None;
    let mut visit = |l: Loc, t: f32, cur: &mut Option<Loc>| -> bool {
        let Some(map) = maps.map(l.map) else { return false };
        *cur = Some(l);
        match map.cell(l) {
            Some(cell) => f(&Step { map, loc: l, cell, dist: t * len, t }),
            None => false,
        }
    };
    let mut ok = true;
    let mut t = 0.0f32;
    while ok && t < 1.0 {
        match maps.location(lerp(t)) {
            Some(l) => {
                if cur != Some(l) {
                    ok = visit(l, t, &mut cur);
                }
                t += dt;
            }
            None => ok = false,
        }
    }
    if ok {
        let t = 1.0f32;
        if let Some(l) = maps.location(lerp(t))
            && cur != Some(l)
        {
            ok = visit(l, t, &mut cur);
        }
    }
    ok
}

/// `CAiMaps::ComputeLineVisibility(from, to, flags)` -- flag 1 (`_VisLineCallback`) only: the eye's
/// callback reads the doors' state (refused).
pub fn line_visibility(maps: &AiMaps, from: [f32; 3], to: [f32; 3], flags: u32) -> Result<f32, &'static str> {
    if flags & 1 == 0 {
        return Err("ComputeLineVisibility without flag 1 (_VisSeeLineCallback: the doors' state)");
    }
    Ok(line_visibility_file_doors(maps, from, to, flags))
}

/// (lane aibody23) `CAiMaps::ComputeLineVisibility(from, to, flags)` with either callback: without flag 1
/// `_VisSeeLineCallback` first makes an opaque cell (soil 0, 8, 10), or a door / type-7 action shut (state 0), take the
/// line whole -- the doors' state the FILE's (`_reset_cell`'s 0): a door opened at run time is the caller's to refuse.
pub fn line_visibility_file_doors(maps: &AiMaps, from: [f32; 3], to: [f32; 3], flags: u32) -> f32 {
    let (y0, y1) = (from[1], to[1]);
    let mut vis = 0.0f32;
    let ok = walk_line(maps, from, to, 0.2, &mut |s| {
        if flags & 1 == 0 {
            let sl = soil(s.cell);
            if matches!(sl, 0 | 8 | SOIL_NOALT) {
                vis = 1.0;
            } else if s.cell & 0x80 != 0
                && let Some(a) = s.map.action(s.loc)
                && (a.kind == 1 || a.kind == 7)
                && a.state == 0
            {
                vis = 1.0;
            }
        }
        let y = y0 * (1.0 - s.t) + y1 * s.t;
        let alt = s.map.altitude(s.cell);
        if alt > y && !badalt(s.cell) && soil(s.cell) != SOIL_NOALT {
            vis = 1.0;
        } else if s.dist > COVER_RANGE && flags & 2 == 0 {
            let (h, cover) = match soil(s.cell) {
                SOIL_GRASS => GRASS,
                SOIL_BRUSH => BRUSH,
                SOIL_FOREST => FOREST,
                _ => (0.0, 0.0),
            };
            if !(alt + h < y) {
                vis += cover;
            }
        }
        vis < 1.0
    });
    if !ok {
        return 0.0;
    }
    1.0 - vis.clamp(0.0, 1.0)
}

/// (lane aibody23) `CAiMaps::ComputeLineVisibility(from cell, to, flags, height)`: from the cell's centre raised by
/// `height` (GetCellCenter; a cell with none is fully visible, 1).
pub fn line_visibility_from_cell(maps: &AiMaps, from: Loc, to: [f32; 3], flags: u32, height: f32) -> f32 {
    match maps.cell_center(from) {
        Some(mut p) => {
            p[1] += height;
            line_visibility_file_doors(maps, p, to, flags)
        }
        None => 1.0,
    }
}

/// What `CAiMaps::CanSeePoint` leaves to its Chance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SeePoint {
    /// the visibility left is 1: seen, no draw
    Yes,
    /// 0 or less: not seen, no draw
    No,
    /// in between: `Chance(vis)` -- one rand() draw, `4.656613e-10 * r <= vis`
    Chance(f32),
}

impl SeePoint {
    /// The answer with the draw made where the walk leaves one (`rand` the game's stream).
    pub fn decide(self, rand: &mut dyn FnMut() -> i32) -> bool {
        match self {
            SeePoint::Yes => true,
            SeePoint::No => false,
            SeePoint::Chance(v) => 4.656_613e-10f32 * rand() as f32 <= v,
        }
    }
}

/// The sighting walk's file statics (ai_mapwalk.cpp, OVL2 0x64FA38-0x64FA50): another map's cell off its link,
/// cover (water, brush, forest, grass), going in or out of doors, and doing so through an opaque cell.
pub const SIGHT_OTHER_MAP: f32 = 0.2;
pub const SIGHT_COVER: f32 = 0.9;
pub const SIGHT_INSIDE: f32 = 0.75;
pub const SIGHT_OPAQUE: f32 = 0.25;

/// `CAiMaps::CanSeePoint(from, to, rangeSq)` (ai_mapwalk.cpp): `WalkLine(from, to, _SightLineCallback, 0.2)` --
/// the first cell's location kept; a cell past the range (its distance squared over `range_sq`) leaves nothing;
/// else another map's cell with no link x0.2, a door (action type 1) or type 7 shut (state 0) is opaque, cover
/// x0.9, a change of indoors past the start x0.75 (and x0.25 through an opaque cell). Fully visible: seen; none:
/// not; between: a Chance. A walk that stops (off the maps, a missing cell) keeps what it had.
/// The doors' state is the file's (0: `_reset_cell`); a door opened at run time is the caller's to refuse.
pub fn can_see_point(maps: &AiMaps, from: [f32; 3], to: [f32; 3], range_sq: f32) -> SeePoint {
    let mut vis = 1.0f32;
    let mut flag = false;
    let mut first: Option<Loc> = None;
    walk_line(maps, from, to, 0.2, &mut |s| {
        if s.t == 0.0 {
            first = Some(s.loc);
        }
        if s.dist * s.dist > range_sq {
            vis = 0.0;
        } else {
            let soil = soil(s.cell);
            let mut opaque = soil == 0 || soil == 8 || soil == SOIL_NOALT;
            if first.is_some_and(|f| f.map != s.loc.map) && s.cell >> 8 & 1 == 0 {
                vis *= SIGHT_OTHER_MAP;
            }
            if s.cell >> 7 & 1 != 0
                && let Some(a) = s.map.action(s.loc)
                && (a.kind == 1 || a.kind == 7)
                && a.state == 0
            {
                opaque = true;
            }
            if matches!(soil, 2 | SOIL_BRUSH | SOIL_FOREST | SOIL_GRASS) {
                vis *= SIGHT_COVER;
            }
            let inside = inside_bit(s.cell);
            if s.t > 0.0 && inside != flag {
                vis *= SIGHT_INSIDE;
                if opaque {
                    vis *= SIGHT_OPAQUE;
                }
            }
            flag = inside;
        }
        vis > 0.0
    });
    if !(vis < 1.0) {
        SeePoint::Yes
    } else if !(vis <= 0.0) {
        SeePoint::Chance(vis)
    } else {
        SeePoint::No
    }
}

/// func_0060B470: the shadow and the indoor share about a cell -- the cell's and each traversable
/// neighbour's, a shadow counted (bits + 1) / 4, an indoor cell 1, averaged; (1, 0) untouched without
/// the map or the cell.
pub fn shadow_inside(maps: &AiMaps, loc: Option<Loc>) -> (f32, f32) {
    let (mut shadow, mut inside) = (1.0f32, 0.0f32);
    let Some(loc) = loc else { return (shadow, inside) };
    let Some(map) = maps.map(loc.map) else { return (shadow, inside) };
    let Some(cell) = map.cell(loc) else { return (shadow, inside) };
    let mut s = 0.0f32;
    let mut i = 0.0f32;
    s += 0.25 * (shadow_bits(cell) + 1) as f32;
    i += if inside_bit(cell) { 1.0 } else { 0.0 };
    let mut n = 1.0f32;
    for d in 0..8 {
        if let Some((_, c)) = map.neighbor(loc, d)
            && Map::traversable(c)
        {
            s += 0.25 * (shadow_bits(c) + 1) as f32;
            i += if inside_bit(c) { 1.0 } else { 0.0 };
            n += 1.0;
        }
    }
    if n > 0.0 {
        let k = 1.0 / n;
        shadow = s * k;
        inside = i * k;
    }
    (shadow, inside)
}

/// The mission's AI parameters 0x60AA20 reads (theMission's m_ai_params at 0x144: CMission::AI_PARAMS,
/// Reset's defaults, mission.rdr's `ai_params` over them).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vision {
    /// weather_factor (0x0): the fog's weight in the far bands
    pub fog: f32,
    /// light_scale (0x1c): the lights of kind 4
    pub spot: f32,
    /// light_inside (0x20): their share indoors
    pub indoor: f32,
    /// shadow_scale (0x24)
    pub shadow: f32,
    /// shadow_inside (0x28): again where lights of kind 3 reach
    pub lit_shadow: f32,
}

impl Default for Vision {
    fn default() -> Vision {
        Vision { fog: 0.0, spot: 0.85, indoor: 0.65, shadow: 1.0, lit_shadow: 0.5 }
    }
}

impl Vision {
    /// CMission's read of mission.rdr's `ai_params` over Reset's defaults.
    pub fn read(mission: &gamez::rdr::Value) -> Vision {
        let mut v = Vision::default();
        if let Some(ai) = gamez::rdr::findtag(mission, b"ai_params").and_then(|f| f.value()) {
            let get = |t: &[u8], out: &mut f32| {
                let mut x = [*out];
                if gamez::rdr::find_real(ai, t, &mut x) {
                    *out = x[0];
                }
            };
            get(b"weather_factor", &mut v.fog);
            get(b"light_scale", &mut v.spot);
            get(b"light_inside", &mut v.indoor);
            get(b"shadow_scale", &mut v.shadow);
            get(b"shadow_inside", &mut v.lit_shadow);
        }
        v
    }

    /// From the `[ai] V` line's twelve `fg` words (theMission + 0x144).
    pub fn from_words(w: &[f32]) -> Option<Vision> {
        Some(Vision { fog: *w.first()?, spot: *w.get(7)?, indoor: *w.get(8)?, shadow: *w.get(9)?, lit_shadow: *w.get(10)? })
    }
}

/// EntityLight's radius and limits (8-byte-spaced statics before 0x60B120's).
pub const LIGHT_RADIUS: f32 = 75.0;
pub const LIGHT_LIMITS: (f32, f32) = (0.0, 2.0);

/// EntityLight from its inputs: the shadow and indoor share (func_0060B470), the intensities of kinds
/// 4 (`spot`) and 3 (`ambient`).
pub fn entity_light(v: &Vision, shadow: f32, inside: f32, spot: f32, ambient: f32) -> f32 {
    let mut shadow = shadow;
    let mix = v.indoor * inside + 1.0 * (1.0 - inside);
    if ambient > 0.0 {
        shadow *= v.lit_shadow;
    }
    shadow *= v.shadow;
    let spot = spot * v.spot;
    let light = (1.0 - shadow) * (ambient + spot * mix);
    light.max(LIGHT_LIMITS.0).min(LIGHT_LIMITS.1)
}

/// EntityLight whole: its inputs at the entity's place and cell.
pub fn entity_light_at(
    v: &Vision,
    maps: &AiMaps,
    lights: &pkt::frame::LightGrid,
    global: &[f32; 28],
    pos: [f32; 3],
    loc: Option<Loc>,
) -> Result<f32, &'static str> {
    let (shadow, inside) = shadow_inside(maps, loc);
    let spot = lights.intensity(global, pos, LIGHT_RADIUS, 4)?;
    let ambient = lights.intensity(global, pos, LIGHT_RADIUS, 3)?;
    Ok(entity_light(v, shadow, inside, spot, ambient))
}

/// The camera's fog terms GetFogVisibility reads: m_fogA, m_fogB, and with the altitude fog on its
/// bottom and 1 / depth (m_fog_alt[1].y).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fog {
    pub a: f32,
    pub b: f32,
    pub alt: Option<(f32, f32)>,
}

impl Fog {
    pub fn of(cam: &pkt::camera::Camera) -> Fog {
        use pkt::camera::p;
        let on = cam.p[p::FLAGS].to_bits() >> 31 & 1 != 0;
        Fog { a: cam.p[p::FOG_A], b: cam.p[p::FOG_B], alt: on.then(|| (cam.p[p::FOG_BOTTOM], cam.fog_alt[1][1])) }
    }
}

/// `CCamera::GetFogVisibility(p1, p2)`.
pub fn fog_visibility(f: &Fog, p1: [f32; 3], p2: [f32; 3]) -> f32 {
    let v = [p2[0] - p1[0], p2[1] - p1[1], p2[2] - p1[2]];
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let mut vis = f.a + f.b * len;
    vis = if 0.0 > vis { 0.0 } else { vis };
    vis = if 255.0 < vis { 255.0 } else { vis };
    if let Some((bottom, inv)) = f.alt {
        let mut wy = if p2[1] < p1[1] { p2[1] } else { p1[1] };
        wy -= bottom;
        wy *= inv;
        wy = if 0.0 > wy { 0.0 } else { wy };
        wy = if 1.0 < wy { 1.0 } else { wy };
        vis *= wy;
    }
    (1.0 / 255.0) * vis
}

/// Factor 4 from the target SEAL's `GetStance(false)`.
pub fn stance_factor(stance: u32) -> f32 {
    match stance {
        2 => 0.0,
        1 => 0.5,
        _ => 1.0,
    }
}

/// What func_0060AA20 reads besides the ray.
#[derive(Clone, Copy, Debug)]
pub struct Inputs {
    /// func_0060B120's line left (vis::line_left)
    pub left: f32,
    /// the target's range (CTarget::GetRange), the viewer using item 190
    pub range: f32,
    pub item190: bool,
    /// the perception's s_maxRange / s_invMaxRange
    pub max: f32,
    pub inv: f32,
    /// the target's speed (|m_velW|), its visibility, its stance (None: not a SEAL)
    pub speed: f32,
    pub vis: f32,
    pub stance: Option<u32>,
    /// EntityLight (a SEAL's once a frame)
    pub light: f32,
    /// ComputeLineVisibility(tail, tip, 1)
    pub line: f32,
    /// the mission's fog weight; GetFogVisibility(tail, tip) asked only in the far bands
    pub fog: f32,
    pub fog_vis: f32,
    /// the target's flags (0x100 doubles), the viewer's visual_sens
    pub flags: u32,
    pub sens: f32,
}

/// func_0060AA20: (the answer, the perception when computed).
pub fn answer(i: &Inputs, w: &[[f32; 7]; 4]) -> (f32, Option<(Perception, f32)>) {
    let mut r = -1.0f32;
    let mut perc = None;
    if i.left > 0.0 {
        let mut p = Perception::new();
        let range = if i.item190 { i.range * 0.1 } else { i.range };
        p.set_range(range, i.max, i.inv);
        p.set_factor(1, i.speed);
        p.set_factor(2, i.vis);
        if let Some(s) = i.stance {
            p.set_factor(4, stance_factor(s));
        }
        p.set_factor(3, i.light);
        p.set_factor(5, i.line);
        r = p.compute(w);
        let comp = r;
        if i.fog != 0.0 && p.band >= 2 {
            r *= i.fog_vis * i.fog;
        }
        if i.flags & 0x100 != 0 && r > 0.0 {
            r *= 2.0;
        }
        perc = Some((p, comp));
    }
    r *= i.sens;
    r *= 1.0;
    (r, perc)
}
