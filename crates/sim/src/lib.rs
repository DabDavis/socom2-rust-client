//! The mission's simulation -- the game's per-frame tick after DEPLOY (`CCoreState::Tick`'s
//! scheduler: UnitTick, ai_pre_tick, entity_pre_tick, ... appCamera_tick) -- written from the decomp
//! and held to the port's `[sim]` record frame by frame (`record`, socom-port `tools/sim_record.sh`).
//!
//! Written so far, the player SEAL's input side (lane S1): `pad` (CPad::Tick's sticks), `ctrl` (the
//! controller layout from controller.rdr, ThrottlesPreTick, TickAimPitch at rest); and the body past
//! it (lane S2): `body` (PreTick's throttle cuts, Tick's turn cut, `CQuat` and ComputeNextPosition's
//! turn, GetVelocity over the top blend's anims with Tick_0's quadrant hold and the crawl's dpos,
//! `CQuat::Apply` as the game's own VU0 program), `stance` (the stance button into m_desiredState),
//! `mreplay` (all of it against the record). Not written: the blend machine that picks the anims
//! (SealAnim, UpdateStance, InState*: the record's anims are taken), the step and wall probes
//! (Hit1100/Hit1120, func_005483D0: collision with the map's _GEO), the altitude. `replay` and
//! `mreplay` compare only what is, and say which frames they could not take.

pub mod body;
pub mod collide;
pub mod ctrl;
pub mod material;
pub mod mreplay;
pub mod pad;
pub mod record;
pub mod replay;
pub mod stance;
pub mod step;
