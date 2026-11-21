//! Lane pworld2: the world around the player run on its own -- what a mission needs each frame with no port record
//! for the SEALs the player does not drive.
//!
//! - [`ground_pin`]: the height the first tick leaves a SEAL LoadVehicle placed at its AI-map cell's centre (the
//!   world's ground under it: `CGrid::GetAltitude` through the place, the highest hit no more than the rise over
//!   it): lane pworld2's first guess, 17 of rec25a's 37 -- kept as `tests/firsttick_record.rs`' negative control.
//! - [`first_tick_y`]: the game's rule -- the first tick's ground probe off the root part's node as made
//!   ([`root_of`] a SEAL `gamez::chars::Cast::make` made, before any OrientParts) and its answer: all 37 of rec25a's
//!   first `[ms] N` heights bit for bit (`tests/firsttick_record.rs`).

use crate::body::Vu0;
use crate::collide::{Collide, Set};

/// How far over the place the ground may be found (the step's height, dynamics.rdr's `step` 6.5).
pub const PIN_RISE: f32 = 6.5;

/// The ground under `p` the first tick pins a SEAL to: the highest of the world's hits on the vertical through it
/// no more than [`PIN_RISE`] over it; `None` with no ground there.
pub fn ground_pin(col: &mut Collide, vu0: &mut Vu0, p: [f32; 3]) -> Option<f32> {
    let mut s = Set { word0: 2, tail: p, tip: p, buf: 256, mask: u32::MAX, ignore: None, hits: vec![] };
    col.altitude(vu0, &mut s, std::ptr::null());
    if std::env::var_os("PW_PINDBG").is_some() {
        eprintln!("[pin] {p:?}: {:?}", s.hits.iter().map(|h| h.pos[1]).collect::<Vec<_>>());
    }
    s.highest(p, PIN_RISE).map(|h| h.pos[1])
}

/// The first tick's ground probe and its answer (OVL2 0x5B0840 queued in PrePostTick, 0x5B0420 in PostTick):
/// the probe's tail the gunner's place (`pos`: the node's x and z, its y the altitude TeleportTo reset --
/// the cell's centre) plus the root part's place rotated into the world (`TransformVectors` by the node's
/// rotation: rows `rot`, x*r0 + y*r1 + z*r2 as the port's Z_PORT `_TransformVectorXYZ`) -- only its height
/// when the state is 3; the ground `SealProcessAltitude` takes from the hits under it (the highest no more
/// than 1 over the tail, else the lowest; none over 20 above the node); landed (func_0059AFD0's: on the
/// ground, the first tick's), the node's height the hit's plus its material's FOOT_STEP_OFFSET.
/// The region mask is every region (TeleportTo's last altitude has no polygon: `GetRegion` -1). Airborne
/// (func_0059AD30: the altitude at or over the hit by the touch distance) is not written: `Err`. The other
/// SEALs underfoot (`m_altitude_characters`) are not in `col` unless the caller put them there.
pub fn first_tick_y(
    col: &mut Collide,
    vu0: &mut Vu0,
    mats: &crate::material::Materials,
    touch: f32,
    pos: [f32; 3],
    rot: [[f32; 3]; 3],
    root: [f32; 3],
    state: i32,
) -> Result<Option<f32>, &'static str> {
    let d: [f32; 3] = std::array::from_fn(|i| rot[0][i] * root[0] + rot[1][i] * root[1] + rot[2][i] * root[2]);
    let mut tail = pos;
    if state == 3 {
        tail[1] += d[1];
    } else {
        tail = [pos[0] + d[0], pos[1] + d[1], pos[2] + d[2]];
    }
    let mut s = Set { word0: 2, tail, tip: tail, buf: 256, mask: u32::MAX, ignore: None, hits: vec![] };
    col.altitude(vu0, &mut s, std::ptr::null());
    if std::env::var_os("PW_PINDBG").is_some() {
        eprintln!("[pin1] tail {tail:?} d {d:?}: {:?}", s.hits.iter().map(|h| (h.pos, mats.ex(mats.of_poly(h.material())).foot_step_offset)).collect::<Vec<_>>());
    }
    let Some(h) = crate::step::process_altitude(&s.hits, &tail, 1.0, pos[1], mats)? else { return Ok(None) };
    // func_0059AD30: the altitude (pos.y) at or over the hit by the touch distance puts the SEAL in the air
    if !(pos[1] < h.pos[1] + touch) {
        return Err("the first tick in the air (func_0059AD30's airborne, the fall): not written");
    }
    Ok(Some(h.pos[1] + mats.ex(mats.of_poly(h.material())).foot_step_offset))
}


/// The SEAL's root part's node translation (`skel_root`, the first met): the root [`first_tick_y`] takes.
pub fn root_of(node: &gamez::node::Node) -> Option<[f32; 3]> {
    let mut root = None;
    node.walk(&mut |n| {
        if n.name == b"skel_root" && root.is_none() {
            let m = n.matrix();
            root = Some([m[12], m[13], m[14]]);
        }
    });
    root
}
