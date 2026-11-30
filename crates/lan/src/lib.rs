//! The LAN game on the receiving side (lane n3, milestone N3 of docs/lan-lane-scope.md): what the game makes of
//! the objects and messages [`net::recv`] takes in.
//!
//! - [`quat`]: the `CQuat` operations the remote SEAL needs (zmath_main.cpp), single precision as the port's.
//! - [`remote`]: the remote SEAL -- `IncrementalUpdateRemoteSeal`'s targets and `CRemoteCtrl::PreTick`'s ease.
//! - [`hit`]: the Hit message on the local victim -- its damage, health and death.
//! - [`seal`] (lane n4): the remote SEAL's body -- made as CreateRemoteSeal makes it and ticked as the receiving game
//!   ticks it (`sim::play::Player` under the network's controller): its anims, velocity, height and walls computed.
//! - [`local`] (lane n6): the LOCAL SEAL's outgoing state -- UpdateLocalSeal's fields and DME's choice of what an
//!   update sends.

pub mod hit;
pub mod local;
pub mod quat;
pub mod remote;
pub mod seal;
