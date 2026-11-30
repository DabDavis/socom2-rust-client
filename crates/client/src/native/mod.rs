//! (lane r1) The native renderer's pieces (claude-socom docs/native-render-scope.md, option C): the world drawn
//! from decoded meshes rather than through VIF1/VU1 and the GS model, the game's own walk still deciding what is
//! drawn. Each piece is held against the exact path before the next is built on it.
//!
//! - [`mesh`] (R1a): a VU1 geometry batch as VIF1 leaves it in VU memory, decoded into vertices and triangles
//!   exactly as the microprogram's unpack (tags 104/112) converts them; `NATIVE_MESH_CHECK=1` holds every
//!   batch a run launches against VU memory after the native launch converted it; [`mesh::decode_view`] decodes
//!   a visual's view at load (its chain replayed through VIF1 with no VU1 runs), and the same check finds every
//!   live batch among the load-time ones.
//! - [`state`] (R1b): the GS state a batch draws with, from a register-only GS fed the frame's non-VU1 GS
//!   traffic and the texture selects' kicks; `NATIVE_STATE_CHECK=1` compares it with the exact GS's registers
//!   at every batch's launch.
//! - [`vertex`] (R1d): a batch's vertices and triangle kicks on the CPU in VU1's own arithmetic;
//!   `NATIVE_VERTEX_CHECK=1` compares them with VU1's kicks word for word.

pub mod mesh;
pub mod state;
pub mod vertex;
