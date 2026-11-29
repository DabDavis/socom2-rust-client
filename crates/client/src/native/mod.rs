//! (lane r1) The native renderer's pieces (claude-socom docs/native-render-scope.md, option C): the world drawn
//! from decoded meshes rather than through VIF1/VU1 and the GS model, the game's own walk still deciding what is
//! drawn. Each piece is held against the exact path before the next is built on it.
//!
//! - [`mesh`] (R1a): a VU1 geometry batch as VIF1 leaves it in VU memory, decoded into vertices and triangles
//!   exactly as the microprogram's unpack (tags 104/112) converts them; `NATIVE_MESH_CHECK=1` holds every
//!   batch a run launches against VU memory after the native launch converted it.

pub mod mesh;
