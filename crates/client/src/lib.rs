//! The frame pipeline as a library: what the engine does to draw a frame of a loaded world,
//! end to end on this side, no oracle at run time.
//!
//! | module | the decomp's | what |
//! |---|---|---|
//! | [`vu1init`] | `zrender/zrndr_init.cpp` (zRndrInit) | VU1's data memory marked, the microcode's two DMA chains walked out of the overlay image into VIF1 |

pub mod vu1init;
