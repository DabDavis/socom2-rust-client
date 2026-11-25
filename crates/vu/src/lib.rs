//! VU1 (and VU0) and VIF1 as socom2-native-port runs them: the game's own microprograms as native Rust
//! ([`native`]), and the GIF packets they XGKICK, for the renderer to draw. The interpreter they are held to is
//! the oracle, compiled only with the `oracle` feature (lane vu1final): the product links none of it. Each module names the port's file it
//! ports; every launch is held to the port's interpreter bit for bit on streams recorded from
//! the port running the game (`PLAT_VU1_RECORD`, [`rec`]; `tests/replay.rs`).
//!
//! | module | the port's | what |
//! |---|---|---|
//! | [`float`] | `vu_core.inc`'s float helpers under its MXCSR | round toward zero, FTZ/DAZ, exponent 255 as FLT_MAX, in software |
//! | `tables` (oracle) | `vu_tables.h` (generated from EQOA's vudis.py) | the decode tables |
//! | [`core`] | `vu_core.inc`, `vu1.c` | the machine; XGKICK's packet length walk; `core::interp` (oracle) the interpreter, its timing model |
//! | [`vif`] | `vif.c` (VIF1) | MPG, UNPACK (masks, modes, the write cycle, TOPS), DIRECT, MSCAL/MSCNT |
//! | [`rec`] | `vu1.c`'s recorder | the recording format, read |
//! | [`native`] | -- | the disc's microprograms as hand-written Rust, held to the interpreter (the oracle) |
//!
//! ```no_run
//! use vu::{NoHost, Vif1, Vu1};
//! let (mut vu, mut vif) = (Vu1::new(), Vif1::new());
//! let stream: Vec<u32> = Vec::new(); // a VIF1 packet: MPG, UNPACKs, MSCAL...
//! vif.feed(&stream, &mut vu, &mut NoHost);
//! let r = vu.run(0).unwrap(); // or run a launch directly
//! for p in &r.kicks { let _ = (p.qw, &p.data); }
//! ```

pub mod core;
pub mod float;
pub mod native;
pub mod rec;
#[cfg(feature = "oracle")]
pub mod tables;
pub mod vif;

pub use crate::core::{GifPacket, RunResult, Vu1, VuError, VuState, kick_length};
#[cfg(feature = "oracle")]
pub use crate::core::{PlanInfo, Refusal, Snap, Snaps, TraceRow, Track};
pub use crate::vif::{NoHost, Vif1, VifHost};
