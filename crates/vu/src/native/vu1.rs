//! (lane vu1native) VU1's microcode ([`super::Image::Vu1R0001`]) natively: the command interpreter it is
//! (`docs/vu1-native-plan.md` §1.2). The game enters at three pcs: 0 (the object header, MSCAL), 873 (the
//! command loop, MSCNT after the E bit at 872) and 1656 (the skinned mesh's second half, MSCNT after the E
//! bit at 1655). The unit translated is the command HANDLER: the loop reads a tag per command from
//! quadword `340 + vi14` and jumps through the 61-entry `b` table at `884 + tag`.
//!
//! The cut-over (lane N0): a launch runs natively only when [`covers`] finds a native handler for every
//! command its list names, up to the end command (tag 66), so a launch's timing is never split between
//! the two engines. Native so far: the command loop (873-883), the end command (tag 66: 950, `b 872`) and
//! (lane vu1clip, N2) the clip path, [`clip`]: tags 2/76 (triangles) and 4/78 (line strips) with their
//! subroutines 1731/1874/1882 and 1684/1510. The header (pc 0), the continuation at 1656 and every other
//! handler refuse ([`Refusal::Entry`], [`Refusal::Handler`]) -- lanes N3-N4 add them. Held by
//! `tests/native_fuzz.rs`, `tests/native_plant.rs`, `tests/native_handlers.rs` (each handler on the
//! recorded launches, alone: [`super::check_handlers`]) and `tests/native_replay.rs`.
//!
//! The pairs a launch runs are counted exactly (the interpreter's `steps`): a launch the interpreter would
//! stop at [`MAX_STEPS`] refuses natively ([`Refusal::Runaway`]), and the per-handler comparison holds the
//! count, so a handler that reaches the right state by another path still differs.

use super::Refusal;
use crate::core::{GifPacket, MAX_STEPS, MEMQ, VuState};

pub mod clip;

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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// `b 876`: the next command.
    Loop,
    /// The launch ended at this pc (an E bit's delay slot).
    End(u32),
}

/// A launch's machine as the handlers see it, and the pairs run so far: the interpreter's own count
/// (`RunResult::steps`), kept exactly so that a launch the interpreter would stop as a runaway
/// ([`MAX_STEPS`]) refuses here ([`Refusal::Runaway`]) and so the per-handler comparison can hold the
/// path taken, not only the end state.
pub struct Cx<'a> {
    pub s: &'a mut VuState,
    pub m: &'a mut [u32; MEMQ * 4],
    pub k: &'a mut Vec<GifPacket>,
    pub steps: u64,
}

type Handler = fn(&mut Cx) -> Result<Next, Refusal>;

/// The native handler for a jump-table target (`884 + tag`, as `jr vi03` at 882 reaches it, masked to
/// micro memory), if written.
fn handler(target: u32) -> Option<Handler> {
    // (lane vu1rest) the map passes, the skinned mesh, decals, tints and the never-built tags; and the
    // continuation at SKIN, the code an MSCNT (or a jump) resumes at
    if let Some(h) = rest::handler(target) {
        return Some(h);
    }
    match target {
        END => Some(end),
        clip::TAG2 => Some(clip::tag2),
        clip::TAG76 => Some(clip::tag76),
        clip::TAG4 => Some(clip::tag4),
        clip::TAG78 => Some(clip::tag78),
        _ => None,
    }
}

/// The jump-table targets with a native handler (the end command's included).
pub fn native_targets() -> Vec<u32> {
    (0..61)
        .map(|t| TABLE + 2 * t)
        .chain([SKIN])
        .filter(|&t| handler(t).is_some())
        .collect()
}

/// Whether the list at qw 340, walked as the dispatch walks it to the end command, names a command with a
/// native handler other than the end command (the per-handler check's filter).
pub fn names_native(mem: &[u32]) -> bool {
    let mut vi14 = 0u32;
    for _ in 0..MAX_COMMANDS {
        let target = target_of(tag_at(mem, vi14));
        vi14 = (vi14 + 1) & 0xFFFF;
        if target == END {
            return false;
        }
        if handler(target).is_some() {
            return true;
        }
    }
    false
}

/// One handler run from a mid-launch state at its jump-table entry (`884 + tag`, as the dispatch reaches
/// it after 882's `jr vi03` and its delay slot) to where it leaves: `Next::Loop` at 876 (the pair not
/// run), or the launch's end. The pairs it ran are returned beside. `None` for a target with no native
/// handler. The per-handler comparison's entry (`native::check_handlers`).
pub fn run_handler(
    target: u32,
    st: &mut VuState,
    mem: &mut [u32; MEMQ * 4],
    kicks: &mut Vec<GifPacket>,
) -> Option<(Result<Next, Refusal>, u64)> {
    let h = handler(target)?;
    let _rtz = crate::float::hw::Rtz::new();
    let mut cx = Cx {
        s: st,
        m: mem,
        k: kicks,
        steps: 0,
    };
    let r = h(&mut cx);
    if let Ok(Next::End(pc)) = r {
        cx.s.tpc = pc;
    }
    Some((r, cx.steps))
}

/// Tag 66: 950 `b 872`, its delay slot 951 (NOP/NOP), 872 the E bit (NOP/NOP) and its delay slot 873
/// (NOP/NOP): nothing written; the run ends at 873.
fn end(cx: &mut Cx) -> Result<Next, Refusal> {
    cx.steps += 4;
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
/// walk advances one quadword a command; the clip path's handlers move the cursor themselves (1053 and 1096
/// reset it from a list word's `.y`, 1056 and 1099 end the launch before the end command), so the walk is a
/// conservative filter, not the run's path: a list the game builds (`VuBatchProgram`: the reset word is the
/// index after tag 2 or 4, inside the walked list) passes exactly when its commands are native; anything
/// else the run meets that is not native refuses mid-launch, and a mid-launch refusal runs the interpreter
/// from the start -- never a wrong native run.
pub fn covers(st: &VuState, mem: &[u32], pc: u32) -> Result<(), Refusal> {
    let mut vi14 = 0u32; // 875 iaddiu vi14, vi00, 0
    if pc == SKIN {
        // (lane vu1rest) the continuation: another bone (vi05 bit 2 clear) ends at 1655 again; the last
        // goes on with the list from the cursor as it stands
        if handler(SKIN).is_none() {
            return Err(Refusal::Entry { pc });
        }
        if st.vi[5] & 4 == 0 {
            return Ok(());
        }
        vi14 = st.vi[14];
    } else if pc != LOOP {
        return Err(Refusal::Entry { pc });
    }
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
    if pc != LOOP && pc != SKIN {
        return Err(Refusal::Entry { pc });
    }
    let _rtz = crate::float::hw::Rtz::new();
    let mut cx = Cx {
        s: st,
        m: mem,
        k: kicks,
        steps: 0,
    };
    if pc == SKIN {
        // (lane vu1rest) the skinned mesh's continuation (`skin::resume`): another bone ends the launch at
        // 1655 again; the last goes on to the next command, the cursor as the launch before left it
        let h = handler(SKIN).ok_or(Refusal::Entry { pc })?;
        if let Next::End(end) = h(&mut cx)? {
            return Ok(end);
        }
    } else {
        // 873 NOP/NOP (the delay slot an MSCNT resumes at); 874 xtop vi01; 875 iaddiu vi14, vi00, 0
        cx.s.vi[1] = cx.s.top & 0xFFFF;
        cx.s.vi[14] = 0;
        cx.steps += 3;
    }
    // no count of commands bounds the loop (a clipped triangle's commands run once per triangle): the
    // pairs do, every command costing at least ten
    loop {
        // 876-883, the dispatch: no VI read here was written in the four pairs before a conditional
        // branch (jr is never delayed), so every value is the current one
        let tag = tag_at(&*cx.m, cx.s.vi[14]);
        cx.s.vi[5] = tag; // 876 ilw.x vi05, 340(vi14)
        cx.s.vi[4] = TABLE; // 877 iaddiu vi04, vi00, 884
        cx.s.vi[14] = (cx.s.vi[14] + 1) & 0xFFFF; // 878 iaddiu vi14, vi14, 1
        cx.s.vi[3] = (tag + TABLE) & 0xFFFF; // 880 iadd vi03, vi05, vi04
        let target = target_of(tag); // 882 jr vi03 (883 NOP/NOP its delay slot)
        cx.steps += 8;
        let h = handler(target).ok_or(Refusal::Handler { target })?;
        let next = h(&mut cx)?;
        if cx.steps > MAX_STEPS as u64 {
            return Err(Refusal::Runaway);
        }
        match next {
            Next::Loop => continue,
            Next::End(pc) => return Ok(pc),
        }
    }
}

// (lane vu1rest, N4) the rest of the table: the map passes, the skinned mesh, and the small handlers with the
// registry and helpers they share (`rest`'s table accounts for every jump-table entry)
pub mod maps;
pub mod rest;
pub mod skin;
