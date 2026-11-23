//! The PS2's Graphics Synthesizer as the game's GIF stream drives it, on the CPU: the GIF
//! parser (`gs::Gs::gif_feed`: PACKED with A+D, REGLIST, IMAGE), the registers, the 4 MiB local
//! memory with every format's swizzle (`mem`), host->local and local->local transfers, the CLUT
//! load (CSM1/CSM2, CSA, the 8-bit swizzle), texture decode to RGBA (`tex`), primitive assembly
//! into draws carrying their state (`gs::Draw`), and gs.c's software rasteriser as the reference
//! (`soft`). Held to socom2-native-port's gs.c on fields recorded from the port (`record`).

pub mod display;
pub mod fx;
pub mod gs;
pub mod mem;
pub mod record;
pub mod regs;
pub mod soft;
pub mod tex;

pub use gs::{Draw, DrawCtx, Gs, Kind, Vtx};

/// Fault injection for the negative controls (tests only; one test binary each, the value is
/// process-wide): 1 loads 8-bit CLUTs without their entries' swizzle (bits 3 and 4 swapped), 2
/// swaps the blend's A and B in the software rasteriser.
pub static PLANT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub(crate) fn planted(n: u32) -> bool {
    PLANT.load(std::sync::atomic::Ordering::Relaxed) == n
}
