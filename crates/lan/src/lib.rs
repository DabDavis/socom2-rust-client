//! The LAN game on the receiving side (lane n3, milestone N3 of docs/lan-lane-scope.md): what the game makes of
//! the objects and messages [`net::recv`] takes in.
//!
//! - [`quat`]: the `CQuat` operations the remote SEAL needs (zmath_main.cpp), single precision as the port's.
//! - [`remote`]: the remote SEAL -- `IncrementalUpdateRemoteSeal`'s targets and `CRemoteCtrl::PreTick`'s ease.

pub mod quat;
pub mod remote;
