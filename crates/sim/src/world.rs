//! Lane pworld2: the world around the player run on its own -- what a mission needs each frame with no port record
//! for the SEALs the player does not drive.
//!
//! - [`ground_pin`]: the height the first tick leaves a SEAL LoadVehicle placed at its AI-map cell's centre (the
//!   world's ground under it: `CGrid::GetAltitude` through the place, the highest hit no more than the rise over
//!   it -- `GetHighestAltitude`), held to the record's first `[ms] N` (`tests/firsttick_record.rs`).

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
