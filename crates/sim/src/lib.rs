//! The mission's simulation -- the game's per-frame tick after DEPLOY (`CCoreState::Tick`'s
//! scheduler: UnitTick, ai_pre_tick, entity_pre_tick, ... appCamera_tick) -- written from the decomp
//! and held to the port's `[sim]` record frame by frame (`record`, socom-port `tools/sim_record.sh`).
//!
//! Written so far, the player SEAL's input side: `pad` (CPad::Tick's sticks), `ctrl` (the controller
//! layout from controller.rdr, ThrottlesPreTick, TickAimPitch at rest). Everything past the
//! controller -- the stance machine, the blender's motion, ComputeNextPosition, the collision -- is
//! not written: `replay` compares only what is, and says which frames it could not take.

pub mod ctrl;
pub mod pad;
pub mod record;
pub mod replay;
