//! (lane vu1native) VU1's microcode ([`super::Image::Vu1R0001`]) natively: the command interpreter it is
//! (`docs/vu1-native-plan.md` §1.2). The game enters at three pcs: 0 (the object header, MSCAL), 873 (the
//! command loop, MSCNT after the E bit at 872) and 1656 (the skinned mesh's second half, MSCNT after the E
//! bit at 1655). The unit translated is the command HANDLER: the loop reads a tag per command from
//! quadword `340 + vi14` and jumps through the 61-entry `b` table at `884 + tag`.
//!
//! The cut-over (lane N0): a launch runs natively only when [`covers`] finds a native handler for every
//! command its list names, up to the end command (tag 66), so a launch's timing is never split between
//! the two engines. Native so far: the command loop (873-883), the end command (tag 66: 950, `b 872`),
//! (lane vu1clip, N2) the clip path, [`clip`]: tags 2/76 (triangles) and 4/78 (line strips) with their
//! subroutines 1731/1874/1882 and 1684/1510, and (lane vu1pipe, N3) the object header at pc 0, [`head`],
//! and the common pipeline, [`pipe`]: tags 6, 8-14, 16-22, 24-30, 32-38, 40-46, 64, 84-88, 100, 104-112.
//! The continuation at 1656 and every other handler (the skinned mesh 82/102, the map passes, the decals,
//! the light tints) refuse ([`Refusal::Entry`], [`Refusal::Handler`]) -- lane N4 adds them. Held by
//! `tests/native_fuzz.rs`, `tests/native_plant.rs`, `tests/native_handlers.rs` (each handler on the
//! recorded launches, alone: [`super::check_handlers`]) and `tests/native_replay.rs` (whole launches).
//!
//! The pairs a launch runs are counted exactly (the interpreter's `steps`): a launch the interpreter would
//! stop at [`MAX_STEPS`] refuses natively ([`Refusal::Runaway`]), and the per-handler comparison holds the
//! count, so a handler that reaches the right state by another path still differs.

use super::Refusal;
use crate::core::{GifPacket, MAX_STEPS, MEMQ, VuState};
use crate::float as fl;

pub mod clip;
pub mod head;
pub mod pipe;

type V = [u32; 4];

/// The object header's entry (MSCAL 0).
pub const HEAD: u32 = 0;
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
    /// (lane vu1pipe) The newest FMAC's result and dest when it has not been folded into `s.mac` yet: the
    /// pipeline's handlers record each FMAC here ([`Cx::fm`], [`Cx::fa`]) and the dispatch folds it in
    /// after the handler ([`Cx::flush`]), so MAC is computed once a handler, not once an FMAC.
    pub last: Option<(V, u32)>,
}

/// MAC's bits for a result on a dest (zero bits 3..0, sign bits 7..4, x first), as the interpreter's.
#[inline(always)]
fn mac_of(v: V, d: u32) -> u32 {
    fl::mac4(v) & (d | d << 4)
}

#[inline(always)]
fn bc(v: V, c: usize) -> V {
    [v[c]; 4]
}

/// The lanes of `v` on dest `d` over `into`.
#[inline(always)]
fn put(into: &mut V, d: u32, v: V) {
    for c in 0..4 {
        if d & (8 >> c) != 0 {
            into[c] = v[c];
        }
    }
}

/// A quadword address as the interpreter forms it (masked to data memory), in words.
#[inline(always)]
fn qa(base: i32) -> usize {
    ((base & 1023) * 4) as usize
}

/// A VI as an address base (`sx16`).
#[inline(always)]
fn sx(v: u32) -> i32 {
    v as u16 as i16 as i32
}

impl Cx<'_> {
    #[inline(always)]
    fn vi(&self, r: usize) -> u32 {
        self.s.vi[r]
    }
    #[inline(always)]
    fn set_vi(&mut self, r: usize, v: u32) {
        debug_assert!(r != 0);
        self.s.vi[r] = v & 0xFFFF;
    }
    #[inline(always)]
    fn vf(&self, r: usize) -> V {
        self.s.vf[r]
    }
    /// `ilw.c vit, imm(vis)`.
    #[inline(always)]
    fn ilw(&self, base: usize, imm: i32, c: usize) -> u32 {
        self.m[qa(sx(self.s.vi[base]) + imm) + c] & 0xFFFF
    }
    /// `isw.c vit, imm(vis)` (one lane).
    #[inline(always)]
    fn isw(&mut self, base: usize, imm: i32, c: usize, v: u32) {
        let a = qa(sx(self.s.vi[base]) + imm);
        self.m[a + c] = v & 0xFFFF;
    }
    /// `lq.xyzw` from a quadword.
    #[inline(always)]
    fn lq(&self, base: usize, imm: i32) -> V {
        let a = qa(sx(self.s.vi[base]) + imm);
        [self.m[a], self.m[a + 1], self.m[a + 2], self.m[a + 3]]
    }
    /// `sq.dest` to a quadword.
    #[inline(always)]
    #[allow(clippy::needless_range_loop)]
    fn sq(&mut self, base: usize, imm: i32, d: u32, v: V) {
        let a = qa(sx(self.s.vi[base]) + imm);
        for c in 0..4 {
            if d & (8 >> c) != 0 {
                self.m[a + c] = v[c];
            }
        }
    }
    /// `lqi.xyzw vf, (vi++)`: the load, the VI stepped.
    #[inline(always)]
    fn lqi(&mut self, r: usize) -> V {
        let a = qa(self.s.vi[r] as i32);
        self.set_vi(r, self.s.vi[r] + 1);
        [self.m[a], self.m[a + 1], self.m[a + 2], self.m[a + 3]]
    }
    /// `sqi.xyzw vf, (vi++)`.
    #[inline(always)]
    fn sqi(&mut self, r: usize, v: V) {
        let a = qa(self.s.vi[r] as i32);
        self.m[a..a + 4].copy_from_slice(&v);
        self.set_vi(r, self.s.vi[r] + 1);
    }
    fn runaway(&self) -> Result<(), Refusal> {
        if self.steps > MAX_STEPS as u64 {
            Err(Refusal::Runaway)
        } else {
            Ok(())
        }
    }
}

// (lane vu1pipe) the FMAC side: results into VFs and ACC by dest, the newest FMAC kept for MAC
impl Cx<'_> {
    /// The lanes of `v` on dest `d` into VF `r` with no flags (lower ops, MAX/MINI, ITOF/FTOI).
    #[inline(always)]
    fn put(&mut self, r: usize, d: u32, v: V) {
        debug_assert!(r != 0);
        put(&mut self.s.vf[r], d, v);
    }
    /// An FMAC's result into VF `r` on dest `d`: the newest MAC.
    #[inline(always)]
    fn fm(&mut self, r: usize, d: u32, v: V) {
        self.put(r, d, v);
        self.last = Some((v, d));
    }
    /// An FMAC's result into ACC on dest `d`: the newest MAC.
    #[inline(always)]
    fn fa(&mut self, d: u32, v: V) {
        put(&mut self.s.acc, d, v);
        self.last = Some((v, d));
    }
    /// MAC as the newest FMAC left it, folded in (the dispatch's, after each handler).
    #[inline(always)]
    pub fn flush(&mut self) {
        if let Some((v, d)) = self.last.take() {
            self.s.mac = mac_of(v, d);
        }
    }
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
        pipe::TAG6 => Some(pipe::tag6),
        pipe::TAG8 => Some(pipe::tag8),
        pipe::TAG10 => Some(pipe::tag10),
        pipe::TAG12 => Some(pipe::tag12),
        pipe::TAG14 => Some(pipe::tag14),
        pipe::TAG16 => Some(pipe::tag16),
        pipe::TAG18 => Some(pipe::tag18),
        pipe::TAG20 => Some(pipe::tag20),
        pipe::TAG22 => Some(pipe::tag22),
        pipe::TAG24 => Some(pipe::tag24),
        pipe::TAG26 => Some(pipe::tag26),
        pipe::TAG28 => Some(pipe::tag28),
        pipe::TAG30 => Some(pipe::tag30),
        pipe::TAG32 => Some(pipe::tag32),
        pipe::TAG34 => Some(pipe::tag34),
        pipe::TAG36 => Some(pipe::tag36),
        pipe::TAG38 => Some(pipe::tag38),
        pipe::TAG40 => Some(pipe::tag40),
        pipe::TAG42 => Some(pipe::tag42),
        pipe::TAG44 => Some(pipe::tag44),
        pipe::TAG46 => Some(pipe::tag46),
        pipe::TAG64 => Some(pipe::tag64),
        pipe::TAG84 => Some(pipe::tag84),
        pipe::TAG86 => Some(pipe::tag86),
        pipe::TAG88 => Some(pipe::tag88),
        pipe::TAG100 => Some(pipe::tag100),
        pipe::TAG104 => Some(pipe::tag104),
        pipe::TAG106 => Some(pipe::tag106),
        pipe::TAG108 => Some(pipe::tag108),
        pipe::TAG110 => Some(pipe::tag110),
        pipe::TAG112 => Some(pipe::tag112),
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
        last: None,
    };
    let r = h(&mut cx);
    cx.flush();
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
    if pc == HEAD {
        // (lane vu1pipe) the header runs no command
        return Ok(());
    }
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
        // (lane vu1pipe) tag 82 always ends the launch at its E bit (1655): what follows in the list is the
        // continuation's at 1656, walked by that launch's own gate. The map passes step the cursor past their
        // own layer quadwords (`vi14 += 8 / 11 / 6 + 3 / 12 / 14` per layer, by the command's `.z`) and tag 68
        // sends it back to 0, so the walk cannot follow them by one quadword a command: from there the run
        // itself is the check (a command not native refuses mid-launch, and the interpreter reruns the launch
        // from its start).
        if target == END || target == skin::TAG82 || moves_cursor(target) {
            return Ok(());
        }
    }
    Err(Refusal::Runaway)
}

/// Whether a command moves the list's cursor by its own data (the map passes, tag 68's restart).
fn moves_cursor(target: u32) -> bool {
    use maps::*;
    matches!(
        target,
        TAG48 | TAG50 | TAG52 | TAG54 | TAG56 | TAG58 | TAG60 | TAG62 | TAG118 | TAG120 | rest::TAG68
    )
}

/// A launch from `pc`: the end pc (the E bit's delay slot), the kicks appended in program order.
pub fn launch(st: &mut VuState, mem: &mut [u32; MEMQ * 4], pc: u32, kicks: &mut Vec<GifPacket>) -> Result<u32, Refusal> {
    if pc != LOOP && pc != SKIN && pc != HEAD {
        return Err(Refusal::Entry { pc });
    }
    let _rtz = crate::float::hw::Rtz::new();
    let mut cx = Cx {
        s: st,
        m: mem,
        k: kicks,
        steps: 0,
        last: None,
    };
    if pc == HEAD {
        let end = head::header(&mut cx);
        cx.flush();
        return Ok(end);
    }
    if pc == SKIN {
        // (lane vu1rest) the skinned mesh's continuation (`skin::resume`): another bone ends the launch at
        // 1655 again; the last goes on to the next command, the cursor as the launch before left it
        let h = handler(SKIN).ok_or(Refusal::Entry { pc })?;
        let next = h(&mut cx);
        cx.flush();
        if let Next::End(end) = next? {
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
        if census_on() {
            CENSUS[(tag & 127) as usize].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        let h = handler(target).ok_or(Refusal::Handler { target })?;
        let next = h(&mut cx);
        cx.flush();
        let next = next?;
        if cx.steps > MAX_STEPS as u64 {
            return Err(Refusal::Runaway);
        }
        match next {
            Next::Loop => continue,
            Next::End(pc) => return Ok(pc),
        }
    }
}

/// (lane r0) `VU1_TAGS=1`: every command the dispatch runs, counted by tag (`tag_census`).
static CENSUS: [std::sync::atomic::AtomicU64; 128] = [const { std::sync::atomic::AtomicU64::new(0) }; 128];
fn census_on() -> bool {
    static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *V.get_or_init(|| std::env::var_os("VU1_TAGS").is_some_and(|v| v != "0"))
}
/// The commands counted by tag since the last call (`VU1_TAGS=1`; all zero otherwise), and cleared.
pub fn tag_census() -> [u64; 128] {
    std::array::from_fn(|k| CENSUS[k].swap(0, std::sync::atomic::Ordering::Relaxed))
}

// (lane vu1rest, N4) the rest of the table: the map passes, the skinned mesh, and the small handlers with the
// registry and helpers they share (`rest`'s table accounts for every jump-table entry)
pub mod maps;
pub mod rest;
pub mod skin;
