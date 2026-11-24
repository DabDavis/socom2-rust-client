//! (lane vu1native) VU0's microcode ([`super::Image::Vu0R0001`]) natively: no entry is written yet (lane N1).

use super::Refusal;
use crate::core::VuState;

/// Gate 2 for VU0: whether a launch at `pc` has a native routine.
pub fn covers(pc: u32) -> Result<(), Refusal> {
    Err(Refusal::Entry { pc })
}

/// A launch at `pc`: the end pc.
pub fn launch(_st: &mut VuState, pc: u32) -> Result<u32, Refusal> {
    Err(Refusal::Entry { pc })
}
