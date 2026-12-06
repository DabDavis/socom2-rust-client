//! The mission's simulation -- the game's per-frame tick after DEPLOY (`CCoreState::Tick`'s
//! scheduler: UnitTick, ai_pre_tick, entity_pre_tick, ... appCamera_tick) -- written from the decomp
//! and held to the port's `[sim]` record frame by frame (`record`, socom-port `tools/sim_record.sh`).
//!
//! Written so far, the player SEAL's input side (lane S1): `pad` (CPad::Tick's sticks), `ctrl` (the
//! controller layout from controller.rdr, ThrottlesPreTick, TickAimPitch at rest); and the body past
//! it (lane S2): `body` (PreTick's throttle cuts, Tick's turn cut, `CQuat` and ComputeNextPosition's
//! turn, GetVelocity over the top blend's anims with Tick_0's quadrant hold and the crawl's dpos,
//! `CQuat::Apply` as the game's own VU0 program), `stance` (the stance button into m_desiredState),
//! `mreplay` (all of it against the record); and the collision (lane S3): `collide` (the world's grid
//! queries on the game's VU0 polygon programs), `material` (the mission's materials), `step`
//! (ComputeNextPosition's tail, PrePostTick's step against the delayed probes' walls, the height and
//! PostTick's ground answer, Tick's gate). Not written: the blend machine that picks the anims
//! (SealAnim, UpdateStance, InState*: the record's anims are taken), PostPreTick's probe rays (the
//! record's), the player's wall step. `replay`, `mreplay` and `step` compare only what is, and say
//! which frames they could not take. Lane S6: `pose` (the posed skeleton per frame: CSealAnim's
//! blend of the top blend's anims, Tick_0's tail, the smoothing, PrePostTick's save, orient and tilt,
//! PartInSpace, the foot pin) and `ppt` (PostPreTick's probe rays off the posed parts), run with the
//! machine by `mrun::run_posed`.

pub mod ai;
pub mod aievent;
pub mod aipose;
pub mod airand;
pub mod aitask;
pub mod aware;
pub mod aim;
pub mod accuracy;
pub mod aifire;
pub mod damage;
pub mod deathcam;
pub mod endfade;
pub mod sealstats;
pub mod aimap;
pub mod aipath;
pub mod alert;
pub mod avoid;
pub mod blend;
pub mod body;
pub mod camera;
pub mod camera_rec;
pub mod collide;
pub mod ctrl;
pub mod follow;
pub mod followtick;
pub mod followai;
pub mod glance;
pub mod gotoai;
pub mod goal;
pub mod handle;
pub mod hide;
pub mod hookups;
pub mod hold;
pub mod kit;
pub mod machine;
pub mod material;
pub mod mreplay;
pub mod mstart;
pub mod mrun;
pub mod pad;
pub mod play;
pub mod shake;
pub mod players;
pub mod overlay;
pub mod pause;
pub mod pickup;
pub mod peek;
pub mod pose;
pub mod ppt;
pub mod proj;
pub mod pursue;
pub mod rayframe;
pub mod record;
pub mod replay;
pub mod round;
pub mod rush;
pub mod scan;
pub mod shoot;
pub mod shotat;
pub mod splan;
pub mod sreload;
pub mod sevent;
pub mod starget;
pub mod snake;
pub mod script;
pub mod sense;
pub mod stack;
pub mod stance;
pub mod step;
pub mod stun;
pub mod target;
pub mod throw;
pub mod dipool;
pub mod seen;
pub mod sight;
pub mod snooze;
pub mod tlist;
pub mod tick;
pub mod vis;
pub mod world;
pub mod wsel;
pub mod zoom;
