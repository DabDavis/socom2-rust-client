//! (lane vu1native) VU1's microcode ([`super::Image::Vu1R0001`]) natively: the command interpreter it is
//! (`docs/vu1-native-plan.md` §1.2). The game enters at three pcs: 0 (the object header, MSCAL), 873 (the
//! command loop, MSCNT after the E bit at 872) and 1656 (the skinned mesh's second half, MSCNT after the E
//! bit at 1655). The unit translated is the command HANDLER: the loop reads a tag per command from
//! quadword `340 + vi14` and jumps through the 61-entry `b` table at `884 + tag`.
//!
//! The cut-over (lane N0): a launch runs natively only when [`covers`] finds a native handler for every
//! command its list names, up to the end command (tag 66), so a launch's timing is never split between
//! the two engines. Native so far: the command loop (873-883) and the end command (tag 66: 950, `b 872`).
//! The header (pc 0), the continuation at 1656 and every other handler refuse ([`Refusal::Entry`],
//! [`Refusal::Handler`]) -- lanes N2-N4 add them. Held by `tests/native_fuzz.rs` (command lists of tag 66
//! on random registers and memory, against the interpreter) and `tests/native_replay.rs`.

use super::Refusal;
use crate::core::{GifPacket, MEMQ, VuState};

/// The command loop's entry (MSCNT after the E bit at 872).
pub const LOOP: u32 = 873;
/// The skinned mesh's continuation (MSCNT after the E bit at 1655).
pub const SKIN: u32 = 1656;
/// The command list's first quadword (`ilw.x vi05, 340(vi14)` at 876).
pub const LIST: i32 = 340;
/// The jump table's base (`iaddiu vi04, vi00, 884` at 877).
pub const TABLE: u32 = 884;
/// The end command's jump-table entry: tag 66's `b 872` at 950.
const END: u32 = TABLE + 66;

/// The most commands a launch's list is scanned or run for before refusing as a runaway (the list sits
/// in 1024 quadwords of memory; the interpreter stops a run at 2 M pairs).
const MAX_COMMANDS: u32 = MEMQ as u32;

/// What a handler leaves the loop to do.
enum Next {
    /// `b 876`: the next command.
    #[allow(dead_code)]
    Loop,
    /// The launch ended at this pc (an E bit's delay slot).
    End(u32),
}

type Handler = fn(&mut VuState, &mut [u32; MEMQ * 4], &mut Vec<GifPacket>) -> Result<Next, Refusal>;

/// The native handler for a jump-table target (`884 + tag`, as `jr vi03` at 882 reaches it, masked to
/// micro memory), if written.
fn handler(target: u32) -> Option<Handler> {
    match target {
        END => Some(end),
        _ => None,
    }
}

/// Tag 66: 950 `b 872`, its delay slot 951 (NOP/NOP), 872 the E bit (NOP/NOP) and its delay slot 873
/// (NOP/NOP): nothing written; the run ends at 873.
fn end(_st: &mut VuState, _mem: &mut [u32; MEMQ * 4], _k: &mut Vec<GifPacket>) -> Result<Next, Refusal> {
    Ok(Next::End(LOOP))
}

/// 876 `ilw.x vi05, 340(vi14)`: the command's tag, as the interpreter's ILW reads it (VI14 sign-extended,
/// the quadword masked to memory, the word's low 16 bits).
fn tag_at(mem: &[u32], vi14: u32) -> u32 {
    let q = ((vi14 as u16 as i16 as i32 + LIST) & (MEMQ as i32 - 1)) as usize;
    mem[q * 4] & 0xFFFF
}

/// 880 `iadd vi03, vi05, vi04` then 882 `jr vi03`: the pc the command jumps to.
fn target_of(tag: u32) -> u32 {
    ((tag + TABLE) & 0xFFFF) & 2047
}

/// Gate 2 for VU1: whether every routine a launch from `pc` needs is native. For the loop, the list from
/// quadword 340 is walked as 876-882 walk it, each command's handler looked up, to the end command. The
/// walk advances one quadword a command: exact while no native handler reads further quadwords of the
/// list (a lane adding one that does must make the walk follow it, or a handler's argument word would be
/// read as a tag -- never a wrong native run: an unknown target refuses here, and a mid-launch refusal
/// runs the interpreter from the start).
pub fn covers(_st: &VuState, mem: &[u32], pc: u32) -> Result<(), Refusal> {
    if pc != LOOP {
        return Err(Refusal::Entry { pc });
    }
    let mut vi14 = 0u32; // 875 iaddiu vi14, vi00, 0
    for _ in 0..MAX_COMMANDS {
        let target = target_of(tag_at(mem, vi14));
        vi14 = (vi14 + 1) & 0xFFFF;
        if handler(target).is_none() {
            return Err(Refusal::Handler { target });
        }
        if target == END {
            return Ok(());
        }
    }
    Err(Refusal::Runaway)
}

/// A launch from `pc`: the end pc (the E bit's delay slot), the kicks appended in program order.
pub fn launch(st: &mut VuState, mem: &mut [u32; MEMQ * 4], pc: u32, kicks: &mut Vec<GifPacket>) -> Result<u32, Refusal> {
    if pc != LOOP {
        return Err(Refusal::Entry { pc });
    }
    // 873 NOP/NOP (the delay slot an MSCNT resumes at); 874 xtop vi01; 875 iaddiu vi14, vi00, 0
    st.vi[1] = st.top & 0xFFFF;
    st.vi[14] = 0;
    for _ in 0..MAX_COMMANDS {
        // 876-883, the dispatch: no VI read here was written in the four pairs before a conditional
        // branch (jr is never delayed), so every value is the current one
        let tag = tag_at(&*mem, st.vi[14]);
        st.vi[5] = tag; // 876 ilw.x vi05, 340(vi14)
        st.vi[4] = TABLE; // 877 iaddiu vi04, vi00, 884
        st.vi[14] = (st.vi[14] + 1) & 0xFFFF; // 878 iaddiu vi14, vi14, 1
        st.vi[3] = (tag + TABLE) & 0xFFFF; // 880 iadd vi03, vi05, vi04
        let target = target_of(tag); // 882 jr vi03 (883 NOP/NOP its delay slot)
        let h = handler(target).ok_or(Refusal::Handler { target })?;
        match h(st, mem, kicks)? {
            Next::Loop => continue,
            Next::End(pc) => return Ok(pc),
        }
    }
    Err(Refusal::Runaway)
}
