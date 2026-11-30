//! Sound: 989SND.IRX's server and the SPU2 under it, as socom2-native-port's own (lanes snd2/snd3,
//! `platform/snd989.c` over EQOA's MIT `spu2.c`) -- held to the port's `PLAT_SND_WAV` sample for
//! sample on the port's `PLAT_SND_TRACE` of the same run (`tests/port.rs`).
//!
//! - [`spu2`]: the SPU2 voice model (ADPCM, Gaussian interpolation, ADSR, volumes, the mix).
//! - [`server`]: the 989SND server (banks by sector, SFX grains, voices, handles, group volumes, the
//!   240 Hz tick, VAG/VPK streams through SPU RAM rings) answering the game's commands.
//! - [`trace`]: the port's `[snd]` trace; [`replay`] drives a server from it.
//! - `output` (feature `output`, cpal): the mix to the host's audio device; `examples/play.rs`
//!   plays (or writes) a port run's sound made by this crate.
//!
//! No game data lives here: the banks, the streams and the IRX's own tables (the pan table, the
//! random generator's state) are read off the player's disc at run time.

pub mod game;
mod gauss;
#[cfg(feature = "output")]
pub mod output;
pub mod server;
pub mod spu2;
pub mod trace;

pub use server::{Disc, NoTables, Server};

/// Where a replay's results first disagreed with the port's (a handle, a bank, an answer).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mismatch {
    pub index: usize,
    pub field: u32,
    pub rec: trace::Rec,
    pub got: i64,
}

/// A replay's output: the mix from the run's sample 0 (L R pairs) and the first result that
/// differed from the trace's, if any.
pub struct Replay {
    pub samples: Vec<i16>,
    pub mismatch: Option<Mismatch>,
    pub commands: usize,
}

/// Drives `server` with a parsed trace: each record in order, the mix advanced at each `V`.
pub fn replay<D: Disc>(server: &mut Server<D>, recs: &[trace::Rec]) -> Result<Replay, NoTables> {
    use trace::Rec;
    let mut samples = Vec::new();
    let mut mismatch = None;
    let mut commands = 0;
    for (index, r) in recs.iter().enumerate() {
        let (field, want, got) = match r {
            Rec::Mix { field } => {
                server.mix_to(trace::field_sample(*field), &mut samples);
                continue;
            }
            Rec::Cmd { field, no, words, result } => (*field, *result as i64, server.command(*no, words)? as i64),
            Rec::LoadLoc { field, lsn, offset, bank } => (*field, *bank as i64, server.load_by_loc(*lsn, *offset)? as i64),
            Rec::LoadName { field, name, offset, bank } => {
                (*field, *bank as i64, server.load_by_name(name, *offset)? as i64)
            }
        };
        commands += 1;
        if want != got && mismatch.is_none() {
            mismatch = Some(Mismatch { index, field, rec: r.clone(), got });
        }
    }
    Ok(Replay { samples, mismatch, commands })
}
