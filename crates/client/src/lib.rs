//! The frame pipeline as a library: what the engine does to draw a frame of a loaded world,
//! end to end on this side, no oracle at run time.
//!
//! | module | the decomp's | what |
//! |---|---|---|
//! | [`vu1init`] | `zrender/zrndr_init.cpp` (zRndrInit) | VU1's data memory marked, the microcode's two DMA chains walked out of the overlay image into VIF1 |
//! | [`zvid`] | `znode/zvid_init.cpp`, RenderWorld (`zrender/zrndr_pipe.cpp`) | the GS environment: initcode, the frame restore and its clear, FOGCOL, zVid_Swap's display registers |
//! | [`seals`] | `fts_mission.cpp` (LoadVehicle), node_world.cpp | SEALs made, posed and put into the world and the texture manager for the frame |
//! | [`pipeline`] | (op 15's walk, the DMAC, VIF1, VU1, the GIF) | a world's frame: pkt, the VIF1 stream, VU1's XGKICKs, `gs::Gs` |

pub mod aidraws;
pub mod camera;
pub mod vocal;
pub mod camparams;
pub mod front;
pub mod hud;
pub mod hudcompass;
pub mod huddeath;
pub mod hudpopup;
pub mod hudmsg;
pub mod hudpause;
pub mod hudret;
pub mod hudteam;
pub mod gsdiff;
pub mod jukebox;
pub mod mzanim;
pub mod mzfree;
pub mod particles;
pub mod native;
pub mod pipeline;
pub mod popup;
pub mod seals;
pub mod textures;
pub mod tick;
pub mod vu1init;
pub mod vu0fog;
pub mod zvid;
pub use vu::native::vu1::tag_census as vu1_tag_census;
