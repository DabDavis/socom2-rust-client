//! The engine's per-visual VU packets, written from the matching decomp and held byte
//! for byte to socom2-native-port's oracle op 15: what the game builds in the scratchpad
//! and kicks to VIF1 (through the MFIFO) to draw a frame of a loaded world.
//!
//! | module | the decomp's | what |
//! |---|---|---|
//! | [`vu0`] | `zmath_matrix.cpp`, `fov.cpp`, the port's `platform/vu0.c` | the VU0 macro helpers, op by op |
//! | [`camera`] | `zcamera/zcam_main.cpp`, `zcam_update.cpp` | CCamera's defaults, Load, Update, its tests |
//! | [`spr`] | `zsys/zsys_fifo.cpp` | the scratchpad's packet ring, CSPR::Kick / Copy, zSysFifoKick |
//! | [`frame`] | `zrender/zrndr_pipe.cpp`, `znode/vis_vu.cpp` | the pipe's walk and the visuals' packet builders |
//! | [`vif`] | (the DMAC's source chain, `platform/dmac.c`) | the kicks walked into the VIF1 stream |

// The game's comparisons are written as it writes them (`!(d < far)` is true for a NaN).
#![allow(clippy::neg_cmp_op_on_partial_ord)]

pub mod camera;
pub mod frame;
pub mod spr;
pub mod vif;
pub mod vu0;
