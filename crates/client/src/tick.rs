//! The mission's tick-decided render inputs, computed (lane M7): what the port's record fed the
//! viewer's mission fields (`[ms] N`'s `a0`, ...) made here from the simulation's state.
//!
//! **The shade** (`zdb::CNode::m_socom2_a0`, NodeSetup's light scale): CZSealBody::PostCheckDIDown
//! (seal_env.cpp) on a frame its ground probe found a polygon -- `data_003DF1B8` on,
//! `data_003DF1C0` < 0 -- takes `AiMaps.GetInterpolatedShadow(m_mapLoc, &m_posW,
//! data_0066B470)`, saturates it to [0, 1] and leaves `(int)(127 * (1 - light))` on the node;
//! [`interpolated_shadow`] is CAiMap::GetInterpolatedShadow (ai_maps.cpp) over `sim::aimap`.

use sim::aimap::{Loc, Map};

/// CAiCell's `m_shadow` (bits 22-23) and `m_inside` (bit 24).
fn cell_shadow(cell: u32, inside: bool) -> f32 {
    if inside && cell >> 24 & 1 != 0 {
        3.0
    } else {
        (cell >> 22 & 3) as f32
    }
}

/// `CAiMap::IsMapCell`: the row in the map and the column on its run.
fn is_map_cell(m: &Map, l: Loc) -> bool {
    m.on_run(l)
}

/// CAiMap::GetInterpolatedShadow: the cell's three neighbours toward the point (GetInterpolationCells:
/// the point's fraction of the cell, `m_idx`/`m_idy` times its offset from the cell's corner; past
/// half the neighbour after, else before), each tap's shadow weighed by the point's place between the
/// centres, renormalised when a tap is off the map (weight < 0.98), a third of it; 0 off the map's
/// rows/columns (IsCell). f32 throughout, in the decomp's order.
pub fn interpolated_shadow(m: &Map, loc: Loc, pos: [f32; 3], inside: bool) -> f32 {
    if !(loc.y < m.ny && loc.x < m.nx) {
        return 0.0;
    }
    let z = m.min[2] + loc.y as f32 * m.dy;
    let fx = m.idx * (pos[0] - (m.min[0] + loc.x as f32 * m.dx));
    let fy = m.idy * (pos[2] - z);
    let split = |f: f32| if f > 0.5 { (1i32, 1.5f32 - f) } else { (-1i32, 0.5f32 + f) };
    let ((dx, tx), (dy, ty)) = (split(fx), split(fy));
    let mut w = 0.0f32;
    let mut s = w;
    // the cell itself: GetCell(loc, 0) unguarded (the SEAL's own cell is on the map)
    let v = m.cell(loc).map_or(0.0, |c| cell_shadow(c, inside));
    let k = tx * ty;
    w += k;
    s += v * k;
    let at = |x: i32, y: i32| Loc {
        map: loc.map,
        x: (x as u32) & 0x1fff,
        y: (y as u32) & 0x1fff,
    };
    let taps = [
        (at(loc.x as i32 + dx, loc.y as i32), (1.0 - tx) * ty),
        (at(loc.x as i32, loc.y as i32 + dy), tx * (1.0 - ty)),
        (at(loc.x as i32 + dx, loc.y as i32 + dy), (1.0 - tx) * (1.0 - ty)),
    ];
    for (l, k) in taps {
        if is_map_cell(m, l)
            && let Some(c) = m.cell(l)
        {
            w += k;
            s += cell_shadow(c, inside) * k;
        }
    }
    if w < 0.98 {
        s /= w;
    }
    s * 0.33333334
}

/// The shade PostCheckDIDown leaves at a SEAL's place: its cell by `Map::location` (the SEAL's
/// m_mapLoc, kept by its tick as the cell under m_posW), `inside` data_0066B470. None off the map
/// (an invalid m_mapLoc: CAiMaps answers 1, the shade 0).
pub fn seal_shade(m: &Map, pos: [f32; 3], inside: bool) -> Option<i8> {
    let loc = m.location(pos)?;
    let light = interpolated_shadow(m, loc, pos, inside).clamp(0.0, 1.0);
    Some((127.0f32 * (1.0 - light)) as i32 as i8)
}
