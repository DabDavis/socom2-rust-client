//! The 989SND server: what 989SND.IRX (Sony's 989snd v3.0.0) does on the console's IOP, answering the
//! game's two RPC servers (0x123456 the commands, 0x123457 the bank loader) and playing through the
//! SPU2 model ([`crate::spu2`]).
//!
//! socom-port's `platform/snd989.c` (lanes snd2/snd3, read from the IRX's disassembly and held to
//! PCSX2's SPU2 register writes; claude-socom `docs/sound-lane-scope.md` S1/S2) in Rust, call for
//! call: the same handles, the same voices, the same SPU RAM layout, so the mix is the port's sample
//! for sample. What is the IRX's (addresses its .text, base 0):
//!   - the voice volume (0x19254 then 0x19B7C): `258*127*toneVol/127*sndVol/127` through the pan
//!     table (/16383), then per group `v*(master*duck>>16)>>10` squared over **32766** (the magic
//!     0x80020009), signed, `>>1` into VOLL/VOLR; group 16 is core 1's MVOL.
//!   - the pan table and the random generator's 250-word state come off the disc's IRX at start-up.
//!   - the allocator (0x178B8), the grain machine (0x5E58: a grain's delay waits before it, the
//!     first's is not waited), SFX flag 2 = one at a time, cmd 78 a group's voice range, cmd 103 a
//!     global register; the tick 240 a second (every 200 samples), key-ons at the tick, stopped voices
//!     freed every fourth tick.
//!   - streams (42/44/52/53): the rings after the banks, half 0 of every channel then half 1; each
//!     chunk's loop flags (0x15A54); a `.VAG` streamed whole, its voice past the header; a looping
//!     stream keyed on again 21 ticks after it ends (fitted to PCSX2's drive timing).
//!
//! What snd989.c takes from OpenGOAL's 989snd as a prediction (the register grains, PB's scale, the
//! pitch bend arithmetic, AutoVol's ramp, SetSoundParams' mask, the handle's form) is taken here as
//! it is there: the reference is the port.
//!
//! Not modelled (as in the port): reverb (14/16/80), LFOs, child sounds, the films' PCM (59-64), the
//! stream's pause/volume changes. cmd 56 (the game's disc reads into EE memory) answers 1 and reads
//! nothing: on the port it fills EE memory, which is the game's, not the mix's.

use crate::spu2::{Addr, Param, Spu2};

/// The disc, by sector (the IRX is told locations, never names, but for the tables and BankLoad).
pub trait Disc {
    /// A file's first sector and size.
    fn find(&mut self, path: &str) -> Option<(u32, u32)>;
    /// `buf.len() / 2048` sectors from `lsn`; false on a failed read.
    fn read(&mut self, lsn: u32, buf: &mut [u8]) -> bool;
}

impl<S: iso::Source> Disc for iso::Iso<S> {
    fn find(&mut self, path: &str) -> Option<(u32, u32)> {
        let p = path.split(';').next().unwrap_or(path);
        iso::Iso::find(self, p).map(|e| (e.lba, e.size))
    }

    fn read(&mut self, lsn: u32, buf: &mut [u8]) -> bool {
        self.read_sectors(lsn, buf).is_ok()
    }
}

fn le32(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map_or(0, |s| u32::from_le_bytes(s.try_into().unwrap()))
}
fn le16(b: &[u8], at: usize) -> u16 {
    b.get(at..at + 2).map_or(0, |s| u16::from_le_bytes(s.try_into().unwrap()))
}
fn byte(b: &[u8], at: usize) -> u8 {
    b.get(at).copied().unwrap_or(0)
}

const NBANK: usize = 64;
const NVOICE: usize = 48;
const NHANDLER: usize = 128;
const TICK_SAMPLES: i32 = 200;
/// SPU RAM from 0x5040 as PCSX2's 989SND put HUDUI, first fit, 64-byte aligned, below the reverb
/// work area kept at the top.
const SPU_BASE: u32 = 0x5040;
const SPU_TOP: u32 = 0x1F_0000;
/// The SBlk block's place in a `.bnk`.
const SBLK: usize = 0x18;

#[derive(Default, Clone)]
struct Bank {
    used: bool,
    handle: u32,
    spu: u32,
    spu_size: u32,
    file: Vec<u8>,
    hs: u32,
}

#[derive(Default, Clone, Copy)]
struct Voice {
    busy: bool,
    h: Option<usize>,
    prio: i32,
    serial: u32,
    group: i32,
    /// The tone: its bank and its offset in the bank's file.
    tone: (usize, usize),
    tvol: i32,
    tpan: i32,
    vl: i16,
    vr: i16,
    note: i32,
    fine: i32,
    pb: i32,
    pm: i32,
}

/// lane snd9: an LFO, snd989.c's `struct lfo` (the IRX's 48-byte slot, four a sound: LFO_SETTINGS 0x4B50,
/// started 0x2174, stepped 0x2370 on every other tick by 0x27D0, at most 10 running).
#[derive(Default, Clone, Copy)]
struct Lfo {
    /// The shape: 0 none, 1 the cosine table, 2 square, 3 triangle, 4 saw, 5 random.
    ty: i32,
    /// 1 volume, 2 pan, 3 pitch mod, 4 bend, 5 another slot's rate, 6 its depth.
    target: i32,
    other: i32,
    flags: i32,
    running: bool,
    depth: u32,
    orig_depth: u32,
    phase: i32,
    step: u32,
    orig_step: u32,
    s18: i32,
    s1c: i32,
    range: i32,
}

#[derive(Default, Clone, Copy)]
struct Handler {
    used: bool,
    handle: u32,
    bank: usize,
    rec: usize,    // the 12-byte SFX record's offset in the bank's file
    grains: usize, // its grains' offset (in the bank's copy: RAND_PLAY writes its state back)
    ngrains: i32,
    next: i32,
    countdown: i32,
    skip: bool,
    to_play: i32,
    to_skip: i32,
    app_vol: i32,
    orig_vol: i32,
    lfo_vol: i32,
    cur_vol: i32,
    app_pan: i32,
    lfo_pan: i32,
    cur_pan: i32,
    /// The voices' pitch mod and bend (0x6500: app + LFO, the bend clamped); the app's and the LFOs'.
    pm: i32,
    pb: i32,
    app_pm: i32,
    app_pb: i32,
    lfo_pm: i32,
    lfo_pb: i32,
    lfo: [Lfo; 4],
    /// lane snd9: the child chain (STARTCHILDSOUND): the next after this one (+0x28; a root's first child) and
    /// the one before (+0x24; a root's is none).
    cnext: Option<usize>,
    cprev: Option<usize>,
    group: i32,
    paused: bool,
    regs: [i8; 4],
    vmask: u64,
    /// lane snd8: AutoVol (34) and SetSoundParams' pan glide (33's mask 4); the glide's unwrapped place.
    vol_ramp: Ramp,
    pan_ramp: Ramp,
    pan_u: i32,
}

/// lane snd8: the IRX's ramps (0x38B4 AutoVol, 0x29E0 AutoPan; callbacks 0x3B90 / 0x2D14), snd989.c's
/// `struct ramp`: a target, and either +-1 every `reload` ticks (`slow`) or a step in 32nds a tick.
#[derive(Default, Clone, Copy)]
struct Ramp {
    on: bool,
    slow: bool,
    counter: i32,
    reload: i32,
    step: i32,
    target: i32,
    stop: bool,
}

impl Ramp {
    fn start(&mut self, target: i32, d: i32, time: i32) {
        self.on = true;
        self.target = target;
        if d.abs() < time {
            self.slow = true;
            self.reload = (time / d).abs();
            self.counter = self.reload;
            self.step = if d < 0 { -1 } else { 1 };
        } else {
            self.slow = false;
            self.counter = 0;
            self.reload = 0;
            self.step = d * 32 / time;
        }
    }

    fn due(&mut self) -> bool {
        if !self.on {
            return false;
        }
        if self.slow {
            self.counter -= 1;
            if self.counter > 0 {
                return false;
            }
            self.counter = self.reload;
        }
        true
    }

    fn next(&self, cur: i32) -> i32 {
        if self.step.abs() >= 2 {
            ((cur * 32 + self.step).wrapping_mul(2048) >> 16) as i16 as i32
        } else {
            (cur + self.step) as i16 as i32
        }
    }

    /// The step clamped at the target.
    fn clamp(&self, v: i32) -> i32 {
        if (self.step > 0 && v > self.target) || (self.step < 0 && v < self.target) { self.target } else { v }
    }
}

const NCHAN: usize = 8;
const NSTREAM: usize = 8;
const STREAM_ADSR1: u16 = 0x080F;
const STREAM_ADSR2: u16 = 0x1FC0;
const STREAM_RELOOP: u32 = 21;

#[derive(Default, Clone, Copy)]
struct Stream {
    used: bool,
    handle: u32,
    lsn: u32,
    off: u32,
    nch: usize,
    data: u32,
    bytes: u32,
    ssa_off: u32,
    rate: u32,
    chunks: u32,
    next: u32,
    ch: [usize; 2],
    voice: [usize; 2],
    cur_half: [usize; 2],
    group: i32,
    vol: i32,
    pan: i32,
    keyed: bool,
    lsa_set: bool,
    looped: bool,
    restart_at: u32,
    keyed_tick: u32,
    /// lane snd8: the IRX's handler +16 / +18 (0..127, degrees), PauseSound's and StopSound's state,
    /// the ramps, 44's second location and sixth/seventh words (0 on every call this game makes).
    cur_vol: i32,
    cur_pan: i32,
    paused: bool,
    stopping: bool,
    vol_ramp: Ramp,
    pan_ramp: Ramp,
    pan_u: i32,
    loc2: u32,
    parent: i32,
    prio: i32,
}

/// lane snd8: libsd's effect presets as sceSdSetEffectAttr writes them (ps2sdk iop/sound/libsd/src/
/// effect.c, EffectParams / EffectSizes: Sony's libsd values), as snd989.c has them.
const FX_PRESETS: [[u32; 16]; 10] = [
    [0, 0, 0, 0, 0, 0x00010001, 0, 0, 0, 0x00010001, 0, 0, 0, 0, 0, 0],
    [0x005B007D, 0x54B86D80, 0x0000BED0, 0xBA800000, 0x53005800, 0x033304D6, 0x022703F0, 0x01EF0374,
     0x01B70336, 0x01B60335, 0x01B50334, 0x01B50334, 0x01B50334, 0x013601B4, 0x005C00B8, 0x80008000],
    [0x00250033, 0x4FA870F0, 0x4410BCE0, 0x9C00C0F0, 0x4EC05280, 0x031B03E4, 0x02AF03A4, 0x02660372,
     0x025D031C, 0x018E025C, 0x0135022F, 0x00B701D2, 0x00B5018F, 0x008000B4, 0x0026004C, 0x80008000],
    [0x007F00B1, 0x4FA870F0, 0x4510BCE0, 0xB4C0BEF0, 0x4EC05280, 0x076B0904, 0x065F0824, 0x061607A2,
     0x05ED076C, 0x042E05EC, 0x0305050F, 0x02B70462, 0x0265042F, 0x01B20264, 0x00800100, 0x80008000],
    [0x00A900E3, 0x4FA86F60, 0x4510BCE0, 0xA680BEF0, 0x52C05680, 0x0B580DFB, 0x0A3C0D09, 0x09730BD9,
     0x08DA0B59, 0x05E908D9, 0x04B007EC, 0x03D206EF, 0x031D05EA, 0x0238031C, 0x00AA0154, 0x80008000],
    [0x013901A5, 0x50006000, 0xB8004C00, 0xC000BC00, 0x5C006000, 0x11BB15BA, 0x10BD14C2, 0x0DC111BC,
     0x0DC311C0, 0x09C10DC0, 0x07C10BC4, 0x06CD0A00, 0x05C109C2, 0x041A05C0, 0x013A0274, 0x80008000],
    [0x0231033D, 0x50007E00, 0xB000B400, 0xB0004C00, 0x54006000, 0x1A311ED6, 0x183B1D14, 0x16B21BC2,
     0x15EF1A32, 0x105515EE, 0x0F2D1334, 0x0C5D11F6, 0x0AE11056, 0x07A20AE0, 0x02320464, 0x80008000],
    [0x00030003, 0x7FFF7FFF, 0, 0x81000000, 0, 0x0FFD1FFD, 0x00091009, 0,
     0x00091009, 0x1FFF1FFF, 0x1FFE1FFE, 0x1FFE1FFE, 0x1FFE1FFE, 0x10041008, 0x00040008, 0x80008000],
    [0x00030003, 0x7FFF7FFF, 0, 0, 0, 0x0FFD1FFD, 0x00091009, 0,
     0x00091009, 0x1FFF1FFF, 0x1FFE1FFE, 0x1FFE1FFE, 0x1FFE1FFE, 0x10041008, 0x00040008, 0x80008000],
    [0x00130017, 0x4FA870F0, 0x4510BCE0, 0x8500BEF0, 0x54C05F80, 0x02AF0371, 0x01DF02E5, 0x01D702B0,
     0x026A0358, 0x011E01D6, 0x00B1012D, 0x0059011F, 0x00E301A0, 0x00400058, 0x00140028, 0x80008000],
];
const FX_SIZES: [u16; 10] = [0x1, 0x26C, 0x1F4, 0x484, 0x6FE, 0xADE, 0xF6C, 0x1804, 0x1804, 0x3C0];

/// AutoReverb's per core and side depth: snd989.c's `fx_depth`.
#[derive(Default, Clone, Copy)]
struct Depth {
    cur: i32,
    target: i32,
    step: i32,
}

/// The server and its SPU2.
pub struct Server<D: Disc> {
    pub disc: D,
    pub spu: Spu2,
    pan_table: [[i16; 2]; 180],
    rnd_state: [u16; 250],
    rnd_index: usize,
    /// lane snd9: the LFOs' shape 1 (.data 0x1B214, a cosine) and the running LFOs in list order (handler, slot).
    lfo_sine: Vec<i16>,
    lfo_list: Vec<(usize, usize)>,
    banks: Vec<Bank>,
    bank_token: u32,
    voices: [Voice; NVOICE],
    voice_serial: u32,
    handlers: Vec<Handler>,
    handle_serial: u32,
    block_regs: [i8; 32],
    master: [i32; 32],
    duck: [i32; 32],
    ranges: [[i16; 2]; 32],
    playback_mode: i32,
    kon_pending: [u32; 2],
    koff_pending: [u32; 2],
    ticks: u32,
    started: bool,
    tick_left: i32,
    chan_count: usize,
    chan_bytes: u32,
    stream_spu: u32,
    chan_stream: [i32; NCHAN],
    streams: [Stream; NSTREAM],
    stream_serial: u32,
    /// Samples mixed (from the run's sample 0: the WAV's first).
    mixed: u64,
    /// lane snd8: each core's voices sending to its effect unit; the effect unit's type, depth and
    /// core 1's MMIX (cmd 100).
    vmixe: [u32; 2],
    fx_type: [i32; 2],
    fx_depth: [[Depth; 2]; 2],
    mmix: u16,
}

/// Why the server cannot start.
#[derive(Debug)]
pub struct NoTables;

impl<D: Disc> Server<D> {
    pub fn new(disc: D) -> Self {
        Server {
            disc,
            spu: Spu2::new(),
            pan_table: [[0; 2]; 180],
            rnd_state: [0; 250],
            rnd_index: 0,
            lfo_sine: vec![0; 2048],
            lfo_list: Vec::new(),
            banks: vec![Bank::default(); NBANK],
            bank_token: 0x5B00_0000,
            voices: [Voice::default(); NVOICE],
            voice_serial: 0,
            handlers: vec![Handler::default(); NHANDLER],
            handle_serial: 0,
            block_regs: [0; 32],
            master: [0; 32],
            duck: [0; 32],
            ranges: [[0; 2]; 32],
            playback_mode: 0,
            kon_pending: [0; 2],
            koff_pending: [0; 2],
            ticks: 0,
            started: false,
            tick_left: TICK_SAMPLES,
            chan_count: 0,
            chan_bytes: 0,
            stream_spu: 0,
            chan_stream: [-1; NCHAN],
            streams: [Stream::default(); NSTREAM],
            stream_serial: 0,
            mixed: 0,
            vmixe: [0; 2],
            fx_type: [-1; 2],
            fx_depth: [[Depth::default(); 2]; 2],
            mmix: 0x0F0C,
        }
    }

    pub fn started(&self) -> bool {
        self.started
    }

    /// The voices sounding now, with their SPU2 start address, pitch and the stream or sound owning
    /// them (for naming the voice behind a difference).
    pub fn voices_on(&self) -> Vec<String> {
        (0..NVOICE)
            .filter(|&i| self.spu.voice_on(i / 24, i % 24))
            .map(|i| {
                let v = &self.voices[i];
                let owner = match v.h {
                    Some(h) => format!("sound {:#x} (bank {:#x} rec {:#x})", self.handlers[h].handle,
                        self.banks[self.handlers[h].bank].handle, self.handlers[h].rec),
                    None => match self.streams.iter().find(|s| s.used && s.voice[..s.nch].contains(&i)) {
                        Some(s) => format!("stream {:#x} at sector {}", s.handle, s.lsn),
                        None => "none".into(),
                    },
                };
                format!("voice {i}: ssa {:#x} nax {:#x} pitch {:#06x} group {} {owner}",
                    self.spu.get_addr(i / 24, i % 24, Addr::Ssa), self.spu.get_addr(i / 24, i % 24, Addr::Nax),
                    self.spu.get_param(i / 24, i % 24, Param::Pitch), v.group)
            })
            .collect()
    }

    /// The samples mixed so far.
    pub fn mixed(&self) -> u64 {
        self.mixed
    }

    // ---- the IRX's own tables, off the disc ------------------------------------------------------

    fn irx_tables(&mut self) -> Result<(), NoTables> {
        let (lsn, size) = self.disc.find("RUN/IRX/SOUND/989SND.IRX").ok_or(NoTables)?;
        if size < 0x1000 || size > 1 << 20 {
            return Err(NoTables);
        }
        let mut irx = vec![0u8; (size as usize).div_ceil(2048) * 2048];
        if !self.disc.read(lsn, &mut irx) {
            return Err(NoTables);
        }
        irx.truncate(size as usize);
        let shoff = le32(&irx, 0x20) as usize;
        let shnum = le16(&irx, 0x30) as usize;
        let (mut text_off, mut data_off, mut data_addr) = (0usize, 0usize, 0usize);
        let mut i = 0;
        while i < shnum && shoff + 40 * (i + 1) <= irx.len() {
            let s = shoff + 40 * i;
            let (ty, addr, off) = (le32(&irx, s + 4), le32(&irx, s + 12), le32(&irx, s + 16) as usize);
            if ty == 1 && addr == 0 && text_off == 0 {
                text_off = off;
            } else if ty == 1 && (0x1B000..0x1C000).contains(&addr) {
                data_off = off;
                data_addr = addr as usize;
            }
            i += 1;
        }
        let at = |a: usize| data_off + a - data_addr;
        if text_off == 0 || data_off == 0 || data_off + (0x1C600 + 720 - data_addr) > irx.len() {
            return Err(NoTables);
        }
        let ptr = le32(&irx, at(0x1C5FC)) as usize;
        if ptr < data_addr || data_off + ptr - data_addr + 720 > irx.len() {
            return Err(NoTables);
        }
        for i in 0..180 {
            self.pan_table[i][0] = le16(&irx, at(ptr) + 4 * i) as i16;
            self.pan_table[i][1] = le16(&irx, at(ptr) + 4 * i + 2) as i16;
        }
        self.rnd_index = le16(&irx, at(0x1C400)) as i16 as usize;
        for i in 0..250 {
            self.rnd_state[i] = le16(&irx, at(0x1C404) + 2 * i);
        }
        for i in 0..2048 {
            self.lfo_sine[i] = le16(&irx, at(0x1B214) + 2 * i) as i16;
        }
        if self.pan_table[0][0] == 16383
            && self.pan_table[90][0] == self.pan_table[90][1]
            && self.rnd_index < 250
            && self.lfo_sine[0] == 32767
            && self.lfo_sine[512] == 0
            && self.lfo_sine[1024] == -32767
        {
            Ok(())
        } else {
            Err(NoTables)
        }
    }

    /// 0xB4CC: word i ^= word (i+103) mod 250, the index on.
    fn rand(&mut self) -> u32 {
        let i = self.rnd_index;
        let j = if i < 147 { i + 103 } else { i - 147 };
        let v = self.rnd_state[i] ^ self.rnd_state[j];
        self.rnd_state[i] = v;
        self.rnd_index = if i < 249 { i + 1 } else { 0 };
        v as u32
    }

    // ---- banks ------------------------------------------------------------------------------------

    fn spu_alloc(&self, size: u32) -> u32 {
        let size = (size + 63) & !63;
        let mut at = SPU_BASE;
        'again: loop {
            for k in &self.banks {
                if k.used && k.spu < at + size && at < k.spu + k.spu_size {
                    at = (k.spu + k.spu_size + 63) & !63;
                    continue 'again;
                }
            }
            break;
        }
        if at + size <= SPU_TOP { at } else { 0 }
    }

    fn bank_of(&self, handle: u32) -> Option<usize> {
        self.banks.iter().position(|k| k.used && k.handle == handle)
    }

    fn bank_load(&mut self, lsn: u32, offset: u32) -> u32 {
        let Some(ki) = self.banks.iter().position(|k| !k.used) else { return 0 };
        let mut hdr = vec![0u8; 4096];
        if !self.disc.read(lsn + offset / 2048, &mut hdr[..2048]) {
            return 0;
        }
        let o = (offset % 2048) as usize;
        let hs = le32(&hdr, o + 0x10);
        let dl = le32(&hdr, o + 0x14);
        let total = hs.wrapping_add(dl);
        if hs < 0x60 || total > 4 << 20 || hdr.get(o + 0x18..o + 0x1C) != Some(b"SBlk") {
            return 0;
        }
        let sectors = (o as u32 + total).div_ceil(2048);
        let mut f = vec![0u8; sectors as usize * 2048];
        if !self.disc.read(lsn + offset / 2048, &mut f) {
            return 0;
        }
        let f = f[o..o + total as usize].to_vec();
        let at = self.spu_alloc(dl);
        if at == 0 {
            return 0;
        }
        self.spu.write(at, &f[hs as usize..]);
        self.bank_token = self.bank_token.wrapping_add(0x100);
        self.banks[ki] = Bank { used: true, handle: self.bank_token, spu: at, spu_size: dl, file: f, hs };
        self.bank_token
    }

    // ---- volumes and pitch ------------------------------------------------------------------------

    /// 0x19B7C: a voice volume through its group's master and duck, squared over 32766.
    fn group_volume(&self, vol: i32, group: i32) -> i32 {
        if group >= 15 {
            return vol;
        }
        let g = group as usize;
        let mut v = vol.min(32766);
        let gm = ((self.master[g] as i64 * self.duck[g] as i64) >> 16) as i32;
        v = v.wrapping_mul(gm);
        v = (if v < 0 { v + 1023 } else { v }) >> 10;
        let sign = if v < 0 { -1 } else { 1 };
        let v = (v as i64 * v as i64 / 32766) as i32;
        v.wrapping_mul(sign) as i16 as i32
    }

    /// 0x19254: vol 0..127 at velocity 127, the pan in degrees.
    fn make_volume(&self, sound_vol: i32, sound_pan: i32, tone_vol: i32, tone_pan: i32) -> (i16, i16) {
        let mut t = 258 * 127 * tone_vol / 127;
        t = t.wrapping_mul(sound_vol) / 127;
        if t == 0 {
            return (0, 0);
        }
        if self.playback_mode == 1 {
            return (t as i16, t as i16);
        }
        let mut p = tone_pan + sound_pan;
        while p >= 360 {
            p -= 360;
        }
        while p < 0 {
            p += 360;
        }
        p = if p < 270 { p + 90 } else { p - 270 };
        if p < 180 {
            let e = self.pan_table[p as usize];
            ((t * e[0] as i32 / 16383) as i16, (t * e[1] as i32 / 16383) as i16)
        } else {
            // the back half (0x1949C): the table at p-180 with its sides crossed, and but in playback
            // mode 2 the quieter side's phase inverted (the left on a tie)
            let e = self.pan_table[(p - 180) as usize];
            let mut vl = (t * e[1] as i32 / 16383) as i16;
            let mut vr = (t * e[0] as i32 / 16383) as i16;
            if self.playback_mode != 2 {
                if vr < vl {
                    vr = vr.wrapping_neg();
                } else {
                    vl = vl.wrapping_neg();
                }
            }
            (vl, vr)
        }
    }

    fn voice_write_volume(&mut self, vi: usize) {
        let v = self.voices[vi];
        let l = (self.group_volume(v.vl as i32, v.group) as u16) >> 1;
        let r = (self.group_volume(v.vr as i32, v.group) as u16) >> 1;
        self.spu.set_param(vi / 24, vi % 24, Param::VolL, l);
        self.spu.set_param(vi / 24, vi % 24, Param::VolR, r);
    }

    fn tone(&self, t: (usize, usize)) -> &[u8] {
        &self.banks[t.0].file[t.1..]
    }

    // ---- voices -----------------------------------------------------------------------------------

    /// 0x178B8: a voice in the group's range, free first, else the weakest and oldest below `prio`.
    fn voice_alloc(&mut self, group: i32, prio: i32) -> Option<usize> {
        if group < 0 {
            return None;
        }
        let group = group.min(15) as usize;
        let (lo, hi) = (self.ranges[group][0] as i32, self.ranges[group][1] as i32);
        if lo < 0 || hi >= NVOICE as i32 || lo > hi {
            return None;
        }
        let (lo, hi) = (lo as usize, hi as usize);
        if let Some(i) = (lo..=hi).find(|&i| !self.voices[i].busy) {
            return Some(i);
        }
        let mut pick = lo;
        for i in lo + 1..=hi {
            let (a, b) = (&self.voices[i], &self.voices[pick]);
            if a.prio < b.prio || (a.prio == b.prio && a.serial < b.serial) {
                pick = i;
            }
        }
        if prio < self.voices[pick].prio || self.voices[pick].prio >= 126 {
            return None;
        }
        // stolen: its sound loses it, the SPU2 voice is cut
        if let Some(h) = self.voices[pick].h {
            self.handlers[h].vmask &= !(1u64 << pick);
        }
        self.kon_pending[pick / 24] &= !(1u32 << (pick % 24));
        self.spu.key_off(pick / 24, 1 << (pick % 24));
        Some(pick)
    }

    /// A negative tone volume/pan names a register: -1..-4 the sound's, -5 random, below that a
    /// global one.
    fn resolve_byte(&mut self, h: usize, v: i32, lo: i32, hi: i32) -> i32 {
        if v >= 0 {
            return v;
        }
        if v >= -4 {
            return self.handlers[h].regs[(-v - 1) as usize] as i32;
        }
        if v == -5 {
            let m = ((hi - lo + 1) as u32).max(1);
            return (self.rand() % m) as i32 + lo;
        }
        if -v - 6 < 32 {
            return self.block_regs[(-v - 6) as usize] as i32;
        }
        0
    }

    fn update_cur(&mut self, h: usize) {
        let hd = &mut self.handlers[h];
        hd.cur_vol = (hd.lfo_vol + ((hd.orig_vol.wrapping_mul(hd.app_vol)) >> 10)).clamp(0, 127);
        hd.cur_pan = hd.app_pan + hd.lfo_pan;
        while hd.cur_pan >= 360 {
            hd.cur_pan -= 360;
        }
        while hd.cur_pan < 0 {
            hd.cur_pan += 360;
        }
    }

    /// Grain TONE (0x465C): a voice for the tone, programmed now, keyed on at the next tick.
    fn grain_tone(&mut self, h: usize, param: u32) -> i32 {
        let bk = self.handlers[h].bank;
        let region = le32(&self.banks[bk].file, SBLK + 0x34);
        if (0x18u64 + region as u64 + param as u64 + 24) > self.banks[bk].hs as u64 {
            return 0;
        }
        let toff = SBLK + region as usize + param as usize;
        self.update_cur(h);
        let tone: [u8; 24] = self.banks[bk].file[toff..toff + 24].try_into().unwrap();
        let Some(vi) = self.voice_alloc(self.handlers[h].group, tone[0] as i8 as i32) else {
            return 0;
        };
        self.voice_serial = self.voice_serial.wrapping_add(1);
        let hd = self.handlers[h];
        self.voices[vi] = Voice {
            busy: true,
            h: Some(h),
            prio: tone[0] as i8 as i32,
            serial: self.voice_serial,
            group: hd.group,
            tone: (bk, toff),
            ..Voice::default()
        };
        let tvol = self.resolve_byte(h, tone[1] as i8 as i32, 0, 127);
        let mut tpan = le16(&tone, 4) as i16 as i32;
        if tpan < 0 {
            tpan = self.resolve_byte(h, tpan, 0, 359);
        }
        while tpan >= 360 {
            tpan -= 360;
        }
        while tpan < 0 {
            tpan += 360;
        }
        {
            let v = &mut self.voices[vi];
            v.tvol = tvol.max(0);
            v.tpan = tpan;
            v.note = 60;
            v.fine = 0;
            v.pb = hd.pb;
            v.pm = hd.pm;
        }
        self.handlers[h].vmask |= 1u64 << vi;
        let (vl, vr) = self.make_volume(hd.cur_vol, hd.cur_pan, self.voices[vi].tvol, tpan);
        self.voices[vi].vl = vl;
        self.voices[vi].vr = vr;
        let (core, n) = (vi / 24, vi % 24);
        let ssa = self.banks[bk].spu.wrapping_add(le32(&tone, 0x10));
        self.voice_write_volume(vi);
        let pitch = tone_pitch(&tone, 60, 0, hd.pb, hd.pm);
        self.spu.set_param(core, n, Param::Pitch, pitch as u16);
        self.spu.set_addr(core, n, Addr::Ssa, ssa);
        self.spu.set_param(core, n, Param::Adsr1, le16(&tone, 0x0A));
        self.spu.set_param(core, n, Param::Adsr2, le16(&tone, 0x0C));
        // lane snd8: the tone's flag 1 (+0x0E) sends the voice to the effect unit (0x17E78)
        if le16(&tone, 0x0E) & 1 != 0 {
            self.vmixe[core] |= 1 << n;
        } else {
            self.vmixe[core] &= !(1u32 << n);
        }
        self.kon_pending[core] |= 1 << n;
        self.koff_pending[core] &= !(1u32 << n);
        0
    }

    fn handler_retune(&mut self, h: usize) {
        self.update_cur(h);
        let hd = self.handlers[h];
        for i in 0..NVOICE {
            if hd.vmask & (1u64 << i) != 0 {
                let (vl, vr) = self.make_volume(hd.cur_vol, hd.cur_pan, self.voices[i].tvol, self.voices[i].tpan);
                self.voices[i].vl = vl;
                self.voices[i].vr = vr;
                if !hd.paused {
                    // 0x5FB0 at 0x626C: a paused sound's voices keep their 0
                    self.voice_write_volume(i);
                }
            }
        }
    }

    /// 0x6500: the pitch mod (app + LFO, 16 bits) and the bend (app + LFO, clamped) into the voices,
    /// written unless the sound is paused.
    fn handler_repitch(&mut self, h: usize) {
        {
            let hd = &mut self.handlers[h];
            hd.pm = (hd.app_pm + hd.lfo_pm) as i16 as i32;
            hd.pb = (hd.app_pb + hd.lfo_pb).clamp(-32768, 32767);
        }
        let hd = self.handlers[h];
        for i in 0..NVOICE {
            if hd.vmask & (1u64 << i) != 0 {
                self.voices[i].pb = hd.pb;
                self.voices[i].pm = hd.pm;
                if !hd.paused {
                    let v = self.voices[i];
                    let p = tone_pitch(self.tone(v.tone), v.note, v.fine, hd.pb, hd.pm);
                    self.spu.set_param(i / 24, i % 24, Param::Pitch, p as u16);
                }
            }
        }
    }

    fn handler_keyoff(&mut self, h: usize) {
        let m = self.handlers[h].vmask;
        for i in 0..NVOICE {
            if m & (1u64 << i) != 0 {
                self.kon_pending[i / 24] &= !(1u32 << (i % 24));
                self.koff_pending[i / 24] |= 1 << (i % 24);
            }
        }
    }

    fn handler_kill_voices(&mut self, h: usize) {
        let m = self.handlers[h].vmask;
        for i in 0..NVOICE {
            if m & (1u64 << i) != 0 {
                self.kon_pending[i / 24] &= !(1u32 << (i % 24));
                self.spu.key_off(i / 24, 1 << (i % 24));
            }
        }
    }

    fn handler_free(&mut self, h: usize) {
        for k in 0..4 {
            self.lfo_remove(h, k);
        }
        for v in &mut self.voices {
            if v.h == Some(h) {
                v.h = None;
            }
        }
        self.handlers[h].used = false;
    }

    /// lane snd9: out of its chain (0xDC14's end: the one before takes its next).
    fn handler_unlink(&mut self, h: usize) {
        let (p, n) = (self.handlers[h].cprev, self.handlers[h].cnext);
        if let Some(p) = p {
            self.handlers[p].cnext = n;
        }
        if let Some(n) = n {
            self.handlers[n].cprev = p;
        }
        self.handlers[h].cnext = None;
        self.handlers[h].cprev = None;
    }

    /// StopSound (0xDC14): its grains stop, its voices are keyed off now and are no longer its; out of
    /// its chain, and with `chain` (StopSound itself, 0xBAB8) the ones after it stopped too.
    fn handler_stop(&mut self, h: usize, chain: bool) {
        let nx = self.handlers[h].cnext;
        self.handler_kill_voices(h);
        self.handlers[h].vmask = 0;
        self.handler_free(h);
        self.handler_unlink(h);
        if let Some(nx) = nx {
            if chain && self.handlers[nx].used {
                self.handler_stop(nx, true);
            }
        }
    }

    // ---- lane snd9: LFOs, snd989.c's lfo_* (read from 989SND.IRX) -------------------------------------

    /// 0x224C: off the list.
    fn lfo_remove(&mut self, h: usize, k: usize) {
        if !self.handlers[h].lfo[k].running {
            return;
        }
        self.handlers[h].lfo[k].running = false;
        if let Some(i) = self.lfo_list.iter().position(|&e| e == (h, k)) {
            self.lfo_list.remove(i);
        }
    }

    /// 0x286C: the target's range.
    fn lfo_range(&mut self, h: usize, k: usize) {
        let rec_vol = byte(&self.banks[self.handlers[h].bank].file, self.handlers[h].rec) as i8 as i32;
        let l = &mut self.handlers[h].lfo[k];
        match l.target {
            1 => l.range = (rec_vol * l.depth as i32) >> 10,
            2 => l.range = (l.depth.wrapping_mul(45) as i32) >> 8,
            3 => l.range = (l.depth.wrapping_mul(0x17D) as i32) >> 6,
            4 => l.range = (l.depth.wrapping_mul(0x7FFF) as i32) >> 10,
            _ => {}
        }
    }

    /// The shapes (the table at .data 0x1C21C) at the phase's whole part.
    fn lfo_shape(&mut self, h: usize, k: usize, i: i32) -> i32 {
        let l = self.handlers[h].lfo[k];
        match l.ty {
            1 => self.lfo_sine[(i & 2047) as usize] as i32,
            2 => {
                if i < l.s18 {
                    0x7FFF
                } else {
                    -0x7FFF
                }
            }
            3 => {
                if i < 0x200 {
                    i * 0x7FFF / 512
                } else if i < 0x600 {
                    0x7FFF - (i - 0x200) * 0xFFFE / 1024
                } else {
                    (i - 0x600) * 0x7FFF / 512 - 0x7FFF
                }
            }
            4 => {
                if i < 0x400 {
                    i * 0x7FFF / 0x3FF
                } else {
                    (i - 0x400) * 0x7FFF / 1024 - 0x7FFF
                }
            }
            5 => {
                if i < 0x400 {
                    if l.s1c == 0 {
                        let a = self.rand();
                        let b = self.rand();
                        let l = &mut self.handlers[h].lfo[k];
                        l.s1c = 1;
                        l.s18 = -((a & 0x7FFF) as i32) * (b & 1) as i32;
                    }
                } else if l.s1c == 1 {
                    let a = self.rand();
                    let l = &mut self.handlers[h].lfo[k];
                    l.s1c = 0;
                    l.s18 = ((a & 0x7FFF) as i32 - 0x3FFF) * 2;
                }
                self.handlers[h].lfo[k].s18
            }
            _ => 0,
        }
    }

    /// 0x2370: one step; 1 = the volume or pan changed, 2 = the pitch.
    fn lfo_step(&mut self, h: usize, k: usize) -> i32 {
        let old = self.handlers[h].lfo[k].phase;
        {
            let l = &mut self.handlers[h].lfo[k];
            l.phase = (old as u32).wrapping_add(l.step.wrapping_mul(2)) as i32;
            if l.phase > 0x7FF_FFFF {
                l.phase -= 0x800_0000;
            }
        }
        let mut v = self.lfo_shape(h, k, old >> 16);
        let l = self.handlers[h].lfo[k];
        if l.flags & 1 != 0 {
            v = -v;
        }
        let hd = &mut self.handlers[h];
        match l.target {
            1 => {
                let r = ((l.range as u32).wrapping_mul(v.wrapping_sub(0x7FFF) as u32) as i32) >> 16;
                if hd.lfo_vol as i16 as i32 != r {
                    hd.lfo_vol = r as i16 as i32;
                    return 1;
                }
                0
            }
            2 => {
                let r = ((l.range as u32).wrapping_mul(v as u32) as i32) >> 15;
                if hd.lfo_pan as i16 as i32 != r {
                    hd.lfo_pan = r as i16 as i32;
                    return 1;
                }
                0
            }
            3 | 4 => {
                let r = ((v as u32).wrapping_mul(l.range as u32) as i32) >> 15;
                let p = if l.target == 3 { &mut hd.lfo_pm } else { &mut hd.lfo_pb };
                if *p as i16 as i32 != r {
                    *p = r as i16 as i32;
                    return 2;
                }
                0
            }
            5 => {
                let o = &mut hd.lfo[(l.other & 3) as usize];
                let t = ((o.orig_step >> 8).wrapping_mul(l.depth)) >> 10;
                o.step = o
                    .orig_step
                    .wrapping_add((((t.wrapping_mul(v as u32)) as i32) >> 15).wrapping_mul(0x100) as u32);
                0
            }
            6 => {
                let ok = (l.other & 3) as usize;
                let o = &mut hd.lfo[ok];
                let t = o.orig_depth.wrapping_mul(l.depth) >> 10;
                o.depth = o.orig_depth.wrapping_add((((t.wrapping_mul(v as u32)) as i32) >> 15) as i16 as i32 as u32) as u16
                    as u32;
                self.lfo_range(h, ok);
                0
            }
            _ => 0,
        }
    }

    /// Grain LFO_SETTINGS (0x4B50; 0x2174 starts it).
    fn grain_lfo(&mut self, h: usize, param: u32) {
        let bk = self.handlers[h].bank;
        let region = le32(&self.banks[bk].file, SBLK + 0x34);
        if region as u64 + param as u64 + 16 > self.banks[bk].hs as u64 {
            return;
        }
        let off = SBLK + region as usize + param as usize;
        let p: [u8; 16] = self.banks[bk].file[off..off + 16].try_into().unwrap();
        let k = (p[0] & 3) as usize;
        self.handlers[h].lfo[k].target = p[1] as i32;
        if p[1] == 0 {
            self.lfo_remove(h, k);
            self.handlers[h].lfo[k].ty = 0;
            return;
        }
        {
            let l = &mut self.handlers[h].lfo[k];
            l.ty = p[3] as i32;
            l.other = p[2] as i32;
            l.flags = p[8] as i32;
            l.depth = le16(&p, 6) as u32;
            l.orig_depth = l.depth;
            l.step = le32(&p, 12);
            l.orig_step = l.step;
            l.s18 = if l.ty == 2 { le16(&p, 4) as i32 } else { 0 };
            l.s1c = 0;
        }
        let ph = if self.handlers[h].lfo[k].flags & 2 != 0 { self.rand() & 0x7FF } else { le16(&p, 10) as u32 };
        self.handlers[h].lfo[k].phase = (ph << 16) as i32;
        if self.handlers[h].lfo[k].ty == 5 {
            let a = self.rand();
            let b = self.rand();
            let l = &mut self.handlers[h].lfo[k];
            l.s1c = 1;
            l.s18 = -((a & 0x7FFF) as i32) * (b & 1) as i32;
        }
        self.lfo_range(h, k);
        if !self.handlers[h].lfo[k].running {
            if self.lfo_list.len() == 10 {
                return;
            }
            self.handlers[h].lfo[k].running = true;
            self.lfo_list.push((h, k));
        }
        self.lfo_step(h, k);
    }

    /// 0x27D0: every running LFO in list order; the volume and pan through SetVolPan, the pitch.
    fn lfo_tick(&mut self) {
        let mut i = 0;
        while i < self.lfo_list.len() {
            let (h, k) = self.lfo_list[i];
            let r = self.lfo_step(h, k);
            if r & 1 != 0 {
                self.handler_setvolpan_ex(h, 0x7FFF_FFFF, -2, true);
            }
            if r & 2 != 0 {
                self.handler_repitch(h);
            }
            i += 1;
        }
    }

    /// lane snd8: SetVolPan on a block sound (0x5FB0): a volume below zero absolute (-vol*1024/127),
    /// 0x7FFFFFFF kept; a pan of -1 the SFX's own, -2 kept.
    fn handler_setvolpan(&mut self, h: usize, vol: i32, pan: i32) {
        self.handler_setvolpan_ex(h, vol, pan, false);
    }

    /// lane snd9: a change on a root not from its LFOs is passed to its children: each at the root's
    /// volume times its own (app * orig / 127), the same pan argument.
    fn handler_setvolpan_ex(&mut self, h: usize, vol: i32, pan: i32, lfo: bool) {
        let (ov, op) = (self.handlers[h].cur_vol, self.handlers[h].cur_pan);
        if vol < 0 {
            self.handlers[h].app_vol = (-vol << 10) / 127;
        } else if vol != 0x7FFF_FFFF {
            self.handlers[h].app_vol = vol;
        }
        if pan == -1 {
            let hdl = self.handlers[h];
            self.handlers[h].app_pan = le16(&self.banks[hdl.bank].file, hdl.rec + 2) as i16 as i32;
        } else if pan != -2 {
            self.handlers[h].app_pan = pan;
        }
        self.handler_retune(h);
        let hd = self.handlers[h];
        if !lfo && hd.cprev.is_none() && (hd.cur_vol != ov || hd.cur_pan != op) {
            let mut c = hd.cnext;
            while let Some(ci) = c {
                self.handler_setvolpan_ex(ci, hd.app_vol * hd.orig_vol / 127, pan, false);
                c = self.handlers[ci].cnext;
            }
        }
    }

    /// lane snd9: 0xD848 / 0xD8A4 -- the ones after it in its chain too (a root's children).
    fn handler_pause(&mut self, h: usize) {
        let mut c = Some(h);
        while let Some(ci) = c {
            self.handler_pause_one(ci);
            c = self.handlers[ci].cnext;
        }
    }

    fn handler_continue(&mut self, h: usize) {
        let mut c = Some(h);
        while let Some(ci) = c {
            self.handler_continue_one(ci);
            c = self.handlers[ci].cnext;
        }
    }

    /// PauseSound / ContinueSound on a block sound (0x188C8 / 0x18B60).
    fn handler_pause_one(&mut self, h: usize) {
        if self.handlers[h].paused {
            return;
        }
        self.handlers[h].paused = true;
        let m = self.handlers[h].vmask;
        for i in 0..NVOICE {
            if m & (1u64 << i) != 0 {
                self.spu.set_param(i / 24, i % 24, Param::VolL, 0);
                self.spu.set_param(i / 24, i % 24, Param::VolR, 0);
                self.spu.set_param(i / 24, i % 24, Param::Pitch, 0);
            }
        }
    }

    fn handler_continue_one(&mut self, h: usize) {
        if !self.handlers[h].paused {
            return;
        }
        let m = self.handlers[h].vmask;
        for i in 0..NVOICE {
            if m & (1u64 << i) != 0 {
                self.voice_write_volume(i);
                let v = self.voices[i];
                let p = tone_pitch(self.tone(v.tone), v.note, v.fine, v.pb, v.pm);
                self.spu.set_param(i / 24, i % 24, Param::Pitch, p as u16);
            }
        }
        self.handlers[h].paused = false;
    }

    fn reg_get(&self, h: usize, r: i32) -> Option<i8> {
        if (0..4).contains(&r) {
            Some(self.handlers[h].regs[r as usize])
        } else if r < 0 && -r - 1 < 32 {
            Some(self.block_regs[(-r - 1) as usize])
        } else {
            None
        }
    }

    fn reg_set(&mut self, h: usize, r: i32, v: i8) {
        if (0..4).contains(&r) {
            self.handlers[h].regs[r as usize] = v;
        } else if r < 0 && -r - 1 < 32 {
            self.block_regs[(-r - 1) as usize] = v;
        }
    }

    fn grain_byte(&self, h: usize, idx: i32, k: usize) -> u8 {
        let hd = &self.handlers[h];
        byte(&self.banks[hd.bank].file, hd.grains + 8 * idx as usize + k)
    }

    /// One grain (0x5E58's jalr): its result is added to the next grain's delay; < 0 ends the sound.
    fn grain_exec(&mut self, h: usize, idx: i32) -> i32 {
        let g: [u8; 4] = std::array::from_fn(|k| self.grain_byte(h, idx, k));
        let param = u32::from_le_bytes(g) & 0xFF_FFFF;
        let op = g[3];
        let (p0, p1, p2) = (g[0] as i8 as i32, g[1] as i8 as i32, g[2] as i8 as i32);
        let ngr = self.handlers[h].ngrains;
        match op {
            1 | 9 => self.grain_tone(h, param),
            4 => {
                // LFO_SETTINGS (lane snd9)
                self.grain_lfo(h, param);
                0
            }
            5 => {
                // STARTCHILDSOUND (lane snd9)
                self.grain_child(h, param);
                0
            }
            6 => {
                // STOPCHILDSOUND (lane snd9)
                self.grain_stopchild(h, param);
                0
            }
            // LOOP_START, CONTROL_NULL, MARKER, ON_STOP_MARKER: not modelled
            21 | 20 | 35 | 43 => 0,
            22 => {
                // LOOP_END: back to the LOOP_START before it
                let mut i = self.handlers[h].next - 1;
                while i >= 0 {
                    if self.grain_byte(h, i, 3) == 21 {
                        self.handlers[h].next = i - 1;
                        return 0;
                    }
                    i -= 1;
                }
                -1
            }
            23 => {
                // LOOP_CONTINUE: on past the LOOP_END after it
                let mut i = self.handlers[h].next + 1;
                while i < ngr {
                    if self.grain_byte(h, i, 3) == 22 {
                        self.handlers[h].next = i;
                        return 0;
                    }
                    i += 1;
                }
                -1
            }
            24 => -1,
            25 | 39 => {
                // RAND_PLAY / PLAY_CYCLE
                let (options, count) = (p0, p1);
                if self.handlers[h].skip || options <= 0 {
                    return -1;
                }
                let pick = if op == 25 {
                    let mut pick = (self.rand() % options as u32) as i32;
                    if pick == p2 {
                        pick += 1;
                        if pick == options {
                            pick = 0;
                        }
                    }
                    pick
                } else if p2 < 0 || p2 >= options {
                    0
                } else if p2 + 1 >= options {
                    0
                } else {
                    p2 + 1
                };
                let hd = self.handlers[h];
                let at = hd.grains + 8 * idx as usize + 2;
                if let Some(b) = self.banks[hd.bank].file.get_mut(at) {
                    *b = pick as u8;
                }
                let hd = &mut self.handlers[h];
                hd.next += pick * count;
                hd.to_play = count + 1;
                hd.to_skip = (options - 1 - pick) * count;
                hd.skip = true;
                0
            }
            26 => (self.rand() % param.wrapping_add(1).max(1)) as i32, // RAND_DELAY
            27 => {
                // RAND_PB
                let v = self.rand() % 32767;
                let bend = (v.wrapping_mul(65535) as i32) / 32767 - 32768;
                self.handlers[h].app_pb = bend * p0 / 100;
                self.handler_repitch(h);
                0
            }
            28 => {
                // PB (OpenGOAL's scale: a prediction)
                self.handlers[h].app_pb = if p0 < 0 { p0 * 32768 / 128 } else { p0 * 32767 / 127 };
                self.handler_repitch(h);
                0
            }
            29 => {
                // ADD_PB
                let hd = &mut self.handlers[h];
                hd.app_pb += if p0 < 0 { p0 * 32768 / 128 } else { p0 * 32767 / 127 };
                hd.app_pb = hd.app_pb.clamp(-32768, 32767);
                self.handler_repitch(h);
                0
            }
            30 => {
                // SET_REGISTER reg, value
                if self.reg_get(h, p0).is_some() {
                    self.reg_set(h, p0, p1 as i8);
                }
                0
            }
            31 => {
                // SET_REGISTER_RAND reg, lower, upper
                if self.reg_get(h, p0).is_some() {
                    let m = ((p2 - p1 + 1) as u32).max(1);
                    let v = p1 + (self.rand() % m) as i32;
                    self.reg_set(h, p0, v as i8);
                }
                0
            }
            32 => {
                if let Some(r) = self.reg_get(h, p0) {
                    if r < 127 {
                        self.reg_set(h, p0, r + 1);
                    }
                }
                0
            }
            33 => {
                if let Some(r) = self.reg_get(h, p0) {
                    if r > -128 {
                        self.reg_set(h, p0, r - 1);
                    }
                }
                0
            }
            40 => {
                // ADD_REGISTER value, reg
                if let Some(r) = self.reg_get(h, p1) {
                    self.reg_set(h, p1, (r as i32 + p0).clamp(-128, 127) as i8);
                }
                0
            }
            44 => {
                // COPY_REGISTER dst, src
                if self.reg_get(h, p0).is_some() {
                    if let Some(s) = self.reg_get(h, p1) {
                        self.reg_set(h, p0, s);
                    }
                }
                0
            }
            34 => {
                // TEST_REGISTER reg, action, cmp: a pass skips the next grain
                if let Some(r) = self.reg_get(h, p0) {
                    let v = r as i32;
                    let pass = if p1 == 0 {
                        v >= p2
                    } else if p1 == 1 {
                        v != p2
                    } else {
                        p2 >= v
                    };
                    if pass {
                        self.handlers[h].next += 1;
                    }
                }
                0
            }
            36 | 37 => {
                // GOTO_MARKER / GOTO_RANDOM_MARKER lower..upper
                let mut want = p0;
                if op == 37 {
                    let m = ((p1 - p0 + 1) as u32).max(1);
                    want = p0 + (self.rand() % m) as i32;
                }
                for i in 0..ngr {
                    if self.grain_byte(h, i, 3) == 35 && self.grain_byte(h, i, 0) as i8 as i32 == want {
                        self.handlers[h].next = i;
                        return 0;
                    }
                }
                0
            }
            38 => {
                // WAIT_FOR_ALL_VOICES: this grain again next tick while any sounds
                if self.handlers[h].vmask != 0 {
                    self.handlers[h].next -= 1;
                    return 1;
                }
                0
            }
            41 => {
                self.handler_keyoff(h);
                0
            }
            42 => {
                self.handler_kill_voices(h);
                0
            }
            _ => 0,
        }
    }

    /// 0x5E58: one grain and the step on; true = the sound's grains have ended.
    fn do_grain(&mut self, h: usize) -> bool {
        let next = self.handlers[h].next;
        let ret = self.grain_exec(h, next);
        if ret < 0 {
            return true;
        }
        let hd = &mut self.handlers[h];
        if hd.skip {
            hd.to_play -= 1;
            if hd.to_play == 0 {
                hd.skip = false;
                hd.next += hd.to_skip;
            }
        }
        hd.next += 1;
        if hd.next > hd.ngrains - 1 {
            hd.next = -1;
            return false;
        }
        let (bk, at) = (hd.bank, hd.grains + 8 * hd.next as usize + 4);
        let d = le16(&self.banks[bk].file, at) as i32;
        self.handlers[h].countdown = d.wrapping_add(ret) as i16 as i32;
        false
    }

    fn run_grains(&mut self, h: usize) -> bool {
        while self.handlers[h].next != -1 && self.handlers[h].countdown <= 0 {
            if self.do_grain(h) {
                return true;
            }
        }
        false
    }

    fn handle_new(&mut self, h: usize) -> u32 {
        self.handle_serial = (self.handle_serial + 1) & 0x7F_FFFF;
        if self.handle_serial == 0 {
            self.handle_serial = 1;
        }
        h as u32 | self.handle_serial << 8
    }

    fn handler_of(&self, handle: u32) -> Option<usize> {
        let i = (handle & 0xFF) as usize;
        if handle == 0 || i >= NHANDLER || !self.handlers[i].used || self.handlers[i].handle != handle {
            return None;
        }
        Some(i)
    }

    /// PlaySoundVolPanPMPB (17/18): a sound's grains started, its handle (0 if nothing plays).
    fn play_sound(&mut self, bankh: u32, sound: i32, vol: i32, pan: i32, pm: i32, pb: i32) -> u32 {
        let Some(bk) = self.bank_of(bankh) else { return 0 };
        match self.play_in(bk, sound, vol, pan, pm, pb, None, 0) {
            Some(h) => self.handlers[h].handle,
            None => 0,
        }
    }

    /// A sound started (0x3D0C): `parent` for a child (STARTCHILDSOUND), whose volume is the child
    /// record's and whose app volume, pan, pitch and registers are the parent's.
    #[allow(clippy::too_many_arguments)]
    fn play_in(
        &mut self,
        bk: usize,
        sound: i32,
        vol: i32,
        pan: i32,
        pm: i32,
        pb: i32,
        parent: Option<usize>,
        child_vol: i32,
    ) -> Option<usize> {
        let f = &self.banks[bk].file;
        if sound < 0 || sound >= le16(f, SBLK + 0x16) as i32 {
            return None;
        }
        let rec = SBLK + le32(f, SBLK + 0x1C) as usize + 12 * sound as usize;
        let ngrains = byte(f, rec + 4);
        if ngrains == 0 {
            return None;
        }
        // SFX flag 2 (0xDDD0): one at a time -- the sounds of this SFX still playing are stopped first;
        // not for a child
        if le16(f, rec + 6) & 2 != 0 && parent.is_none() {
            for i in 0..NHANDLER {
                if self.handlers[i].used && self.handlers[i].bank == bk && self.handlers[i].rec == rec {
                    self.handler_stop(i, true);
                }
            }
        }
        let h = self.handlers.iter().position(|h| !h.used)?;
        let f = &self.banks[bk].file;
        let grains = SBLK + le32(f, SBLK + 0x20) as usize + le32(f, rec + 8) as usize;
        let rec_pan = le16(f, rec + 2) as i16 as i32;
        self.handlers[h] = Handler {
            used: true,
            bank: bk,
            rec,
            grains,
            ngrains: ngrains as i32,
            group: byte(f, rec + 1) as i32,
            orig_vol: if parent.is_some() { child_vol } else { byte(f, rec) as i8 as i32 },
            app_vol: if vol == 0x7FFF_FFFF { 1024 } else { vol },
            app_pan: if pan == -1 || pan == -2 { rec_pan } else { pan },
            pm,
            pb,
            app_pm: pm,
            app_pb: pb,
            ..Handler::default()
        };
        if let Some(p) = parent {
            self.handlers[h].regs = self.handlers[p].regs;
        }
        let handle = self.handle_new(h);
        self.handlers[h].handle = handle;
        let done = self.run_grains(h);
        if done {
            self.handlers[h].next = -1; // ended at once: the tick frees it when its voices have
        }
        if let Some(p) = parent {
            // a child that ended at once with no voices and nothing after it: stopped, not linked
            if done && self.handlers[h].vmask == 0 && self.handlers[h].cnext.is_none() {
                self.handler_stop(h, false);
                return None;
            }
            // 0xD5F0: at its chain's tail
            let mut t = p;
            while let Some(n) = self.handlers[t].cnext {
                t = n;
            }
            self.handlers[t].cnext = Some(h);
            self.handlers[h].cprev = Some(t);
        }
        Some(h)
    }

    /// A register's value for a child record's word: -1..-4 the sound's, below -5 a global one.
    fn child_reg(&self, h: usize, v: i32) -> i32 {
        if v < -4 {
            if -v - 6 < 32 { self.block_regs[(-v - 6) as usize] as i32 } else { 0 }
        } else {
            self.handlers[h].regs[(-v - 1) as usize] as i32
        }
    }

    /// Grain STARTCHILDSOUND (0x59EC): [0] the volume, [1] the pan (a negative one a register's, -5
    /// random), [3] the sound (negative: by name, not met here); none if the sound's own volume is 0.
    fn grain_child(&mut self, h: usize, param: u32) {
        let bk = self.handlers[h].bank;
        let region = le32(&self.banks[bk].file, SBLK + 0x34);
        if region as u64 + param as u64 + 16 > self.banks[bk].hs as u64 || self.handlers[h].orig_vol == 0 {
            return;
        }
        let off = SBLK + region as usize + param as usize;
        let p: [u8; 16] = self.banks[bk].file[off..off + 16].try_into().unwrap();
        let mut v = le32(&p, 0) as i32;
        if v < 0 {
            v = if v == -5 { (self.rand() & 0x7F) as i32 } else { self.child_reg(h, v) };
        }
        let v = v.abs().min(127);
        let mut pan = le32(&p, 4) as i32;
        if pan < 0 {
            pan = if pan == -5 {
                (self.rand() % 360) as i32
            } else {
                self.child_reg(h, pan).abs().min(127) * 360 / 127
            };
        }
        let idx = le32(&p, 12) as i32;
        if idx < 0 {
            return;
        }
        let hd = self.handlers[h];
        let app_pan = if hd.app_pan == -1 || hd.app_pan == -2 { pan } else { hd.app_pan };
        self.play_in(bk, idx, hd.app_vol * hd.orig_vol / 127, app_pan, hd.app_pm, hd.app_pb, Some(h), v);
    }

    /// Grain STOPCHILDSOUND (0x5CE8): every one after it in its chain playing that sound stopped.
    fn grain_stopchild(&mut self, h: usize, param: u32) {
        let bk = self.handlers[h].bank;
        let f = &self.banks[bk].file;
        let region = le32(f, SBLK + 0x34);
        if region as u64 + param as u64 + 16 > self.banks[bk].hs as u64 {
            return;
        }
        let idx = le32(f, SBLK + region as usize + param as usize + 12) as i32;
        if idx < 0 {
            return;
        }
        let rec = SBLK + le32(f, SBLK + 0x1C) as usize + 12 * idx as usize;
        let mut c = self.handlers[h].cnext;
        while let Some(ci) = c {
            c = self.handlers[ci].cnext;
            if self.handlers[ci].rec == rec {
                self.handler_stop(ci, false);
            }
        }
    }

    // ---- streams ----------------------------------------------------------------------------------

    fn streams_init(&mut self, nch: i32, bytes: i32) {
        let nch = (nch.min(NCHAN as i32)).max(0) as usize;
        let bytes = ((bytes / 4096) * 4096).max(8192) as u32;
        self.chan_count = nch;
        self.chan_bytes = bytes;
        let at = self.spu_alloc(nch as u32 * bytes);
        if at != 0 {
            if let Some(k) = self.banks.iter_mut().find(|k| !k.used) {
                *k = Bank { used: true, handle: 0xFFFF_FFFF, spu: at, spu_size: nch as u32 * bytes, ..Bank::default() };
            }
        }
        self.stream_spu = at;
        for c in 0..nch {
            self.chan_stream[c] = -1;
        }
    }

    fn half_addr(&self, chan: usize, half: usize) -> u32 {
        self.stream_spu + half as u32 * self.chan_count as u32 * self.chan_bytes / 2 + chan as u32 * self.chan_bytes / 2
    }

    /// Chunk `c` of channel `ch` into half `half` of its ring, with the IRX's flags.
    fn stream_load(&mut self, s: usize, ch: usize, c: u32, half: usize) {
        let st = self.streams[s];
        let hb = self.chan_bytes / 2;
        let n = if c + 1 < st.chunks { hb } else { st.bytes - c * hb };
        let mut fo = if st.nch == 2 { st.data + (c * 2 + ch as u32) * hb } else { st.data + c * hb };
        fo += st.off;
        let first = st.lsn + fo / 2048;
        let sectors = (fo % 2048 + n).div_ceil(2048);
        let mut q = vec![0u8; (hb + 4096) as usize];
        if !self.disc.read(first, &mut q[..sectors as usize * 2048]) {
            q[..hb as usize].fill(0);
        }
        let q = &mut q[(fo % 2048) as usize..];
        let n = n as usize;
        if c + 1 < st.chunks {
            q[1] = 6;
            q[17] = 2;
            q[n - 15] = 3;
        } else if n > 32 {
            q[1] = 4;
            q[n - 15] = 7;
            q[n - 31] = 1;
        } else {
            q[1] = 1;
        }
        let addr = self.half_addr(st.ch[ch], half);
        self.spu.write(addr, &q[..n]);
    }

    /// A stream's voices programmed and keyed on at the next tick.
    fn stream_program(&mut self, s: usize) {
        let st = self.streams[s];
        for k in 0..st.nch {
            let vi = st.voice[k];
            let (core, n) = (vi / 24, vi % 24);
            let pan = st.cur_pan + if st.nch == 2 { if k == 1 { 90 } else { 270 } } else { 0 };
            let (vl, vr) = self.make_volume(st.cur_vol, pan, 127, 0);
            self.voices[vi].vl = vl;
            self.voices[vi].vr = vr;
            self.voice_write_volume(vi);
            self.spu.set_param(core, n, Param::Pitch, (st.rate.wrapping_mul(4096) / 48000) as u16);
            let ssa = self.half_addr(st.ch[k], 0) + st.ssa_off;
            self.spu.set_addr(core, n, Addr::Ssa, ssa);
            self.spu.set_param(core, n, Param::Adsr1, STREAM_ADSR1);
            self.spu.set_param(core, n, Param::Adsr2, STREAM_ADSR2);
            self.vmixe[core] &= !(1u32 << n); // (0x19000 with 0: no send)
            self.kon_pending[core] |= 1 << n;
            self.koff_pending[core] &= !(1u32 << n);
        }
        self.streams[s].keyed = true;
        self.streams[s].keyed_tick = self.ticks + 1;
    }

    fn play_stream(&mut self, w: &[u32]) -> u32 {
        let wd = |i: usize| w.get(i).copied().unwrap_or(0);
        let (loc1, w2, w3) = (wd(0), wd(2), wd(3));
        let mut off1 = w2 & 0xFFFF;
        let vol = (w2 >> 16) as i16 as i32;
        let pan = (w3 >> 16) as i16 as i32;
        let group = wd(4) as i32;
        let mut buf = vec![0u8; 4096];
        if self.chan_count == 0 || !self.disc.read(loc1 + off1 / 2048, &mut buf) {
            return 0;
        }
        let Some(s) = self.streams.iter().position(|s| !s.used) else { return 0 };
        let h = &buf[(off1 % 2048) as usize..];
        let mut st = Stream::default();
        if &h[..4] == b"VAGp" {
            st.nch = 1;
            st.bytes = u32::from_be_bytes(h[12..16].try_into().unwrap());
            st.rate = u32::from_be_bytes(h[16..20].try_into().unwrap());
            // the file as it is, header too: the voice starts past it
            st.bytes = st.bytes.wrapping_add(0x30);
            st.ssa_off = 0x30;
            // lane snd8: a .VAG starting inside its sector is streamed from the sector's start (its
            // chunks on the disc's sectors, the voice that far into the half: PCSX2's radio at 640)
            st.bytes = st.bytes.wrapping_add(off1 % 2048);
            st.ssa_off += off1 % 2048;
            off1 -= off1 % 2048;
        } else if &h[..4] == b" KPV" {
            st.nch = if le32(h, 0x14) == 2 { 2 } else { 1 };
            st.bytes = le32(h, 4);
            st.rate = le32(h, 0x10);
            st.data = 0x800;
        } else {
            self.streams[s] = st;
            return 0;
        }
        self.streams[s] = st;
        if st.bytes == 0 || st.rate == 0 {
            return 0;
        }
        // its channels: the first free
        let mut k = 0;
        for c in 0..self.chan_count {
            if k >= st.nch {
                break;
            }
            if self.chan_stream[c] < 0 {
                self.streams[s].ch[k] = c;
                k += 1;
            }
        }
        if k < st.nch {
            return 0;
        }
        for k in 0..st.nch {
            let Some(vi) = self.voice_alloc(group, 127) else { return 0 };
            self.streams[s].voice[k] = vi;
            let v = &mut self.voices[vi];
            v.busy = true;
            v.prio = 127;
            v.group = group;
            v.h = None;
        }
        {
            let st = &mut self.streams[s];
            st.used = true;
            st.lsn = loc1;
            st.off = off1;
            st.group = group;
            st.looped = wd(7) & 4 != 0;
            st.vol = vol;
            st.pan = pan;
            st.cur_vol = ((vol * 127) >> 10).clamp(0, 127);
            st.cur_pan = if st.nch == 2 { 0 } else { pan };
            st.loc2 = wd(1);
            st.parent = wd(5) as i32;
            st.prio = wd(6) as i32;
            let hb = self.chan_bytes / 2;
            st.chunks = (st.bytes + hb - 1) / hb;
        }
        for k in 0..st.nch {
            let c = self.streams[s].ch[k];
            self.chan_stream[c] = s as i32;
            self.stream_load(s, k, 0, 0);
            if self.streams[s].chunks > 1 {
                self.stream_load(s, k, 1, 1);
            }
            self.streams[s].cur_half[k] = 0;
        }
        self.streams[s].next = 2;
        self.stream_serial = (self.stream_serial + 1) & 0x7F_FFFF;
        let handle = 0x8000_0000 | (s as u32) << 24 | self.stream_serial;
        self.streams[s].handle = handle;
        self.stream_program(s);
        handle
    }

    /// lane snd8: a stream's SetVolPan (0x16898): 0x1661C's volume (below zero absolute, 0x7FFFFFFF
    /// kept, else vol*127>>10, at most 127), 0x16660's pan (-1 is 0, -2 kept, else wrapped), each voice
    /// at its own pan (a .VPK's 270 / 90).
    fn stream_volpan(&mut self, s: usize, vol: i32, mut pan: i32) {
        {
            let st = &mut self.streams[s];
            if vol < 0 {
                st.cur_vol = -vol;
            } else if vol != 0x7FFF_FFFF {
                st.cur_vol = (vol * 127) >> 10;
            }
            if st.cur_vol > 127 {
                st.cur_vol = 127;
            }
            if pan == -1 {
                st.cur_pan = 0;
            } else if pan != -2 {
                while pan >= 360 {
                    pan -= 360;
                }
                while pan < 0 {
                    pan += 360;
                }
                st.cur_pan = pan;
            }
        }
        let st = self.streams[s];
        for k in 0..st.nch {
            let vi = st.voice[k];
            let (vl, vr) =
                self.make_volume(st.cur_vol, st.cur_pan + if st.nch == 2 { if k == 1 { 90 } else { 270 } } else { 0 }, 127, 0);
            self.voices[vi].vl = vl;
            self.voices[vi].vr = vr;
            if !st.paused {
                self.voice_write_volume(vi);
            }
        }
    }

    /// PauseSound / ContinueSound on a stream (0x106D8 / 0x1092C).
    fn stream_pause(&mut self, s: usize) {
        if self.streams[s].paused {
            return;
        }
        self.streams[s].paused = true;
        let st = self.streams[s];
        for k in 0..st.nch {
            let vi = st.voice[k];
            self.spu.set_param(vi / 24, vi % 24, Param::VolL, 0);
            self.spu.set_param(vi / 24, vi % 24, Param::VolR, 0);
            self.spu.set_param(vi / 24, vi % 24, Param::Pitch, 0);
        }
    }

    fn stream_continue(&mut self, s: usize) {
        if !self.streams[s].paused {
            return;
        }
        self.streams[s].paused = false;
        let st = self.streams[s];
        for k in 0..st.nch {
            let vi = st.voice[k];
            self.spu.set_param(vi / 24, vi % 24, Param::Pitch, (st.rate.wrapping_mul(4096) / 48000) as u16);
            self.voice_write_volume(vi);
        }
    }

    /// StopSound on a stream (0x10C64): silenced and keyed off at the next tick.
    fn stream_stop(&mut self, s: usize) {
        self.streams[s].stopping = true;
    }

    fn stream_end(&mut self, s: usize, now: bool) {
        let st = self.streams[s];
        for k in 0..st.nch {
            let vi = st.voice[k];
            if now {
                self.kon_pending[vi / 24] &= !(1u32 << (vi % 24));
                self.spu.key_off(vi / 24, 1 << (vi % 24));
            }
            self.voices[vi].busy = false;
            self.chan_stream[st.ch[k]] = -1;
        }
        self.streams[s].used = false;
    }

    /// The tick's streams: a voice in the other half gets this half refilled behind it.
    fn stream_tick(&mut self) {
        for s in 0..NSTREAM {
            let st = self.streams[s];
            if st.used && st.restart_at != 0 && self.ticks >= st.restart_at {
                self.streams[s].restart_at = 0;
                self.streams[s].lsa_set = false;
                for k in 0..st.nch {
                    self.stream_load(s, k, 0, 0);
                    if st.chunks > 1 {
                        self.stream_load(s, k, 1, 1);
                    }
                    self.streams[s].cur_half[k] = 0;
                }
                self.streams[s].next = 2;
                self.stream_program(s);
                continue;
            }
            if st.used && st.stopping {
                // StopSound's: silenced and keyed off at this tick
                for k in 0..st.nch {
                    let vi = st.voice[k];
                    self.spu.set_param(vi / 24, vi % 24, Param::VolL, 0);
                    self.spu.set_param(vi / 24, vi % 24, Param::VolR, 0);
                    self.spu.set_param(vi / 24, vi % 24, Param::Pitch, 0);
                }
                self.stream_end(s, true);
                continue;
            }
            if st.used && !st.paused && self.streams[s].vol_ramp.due() {
                let r = self.streams[s].vol_ramp;
                let v = r.clamp(r.next(self.streams[s].cur_vol));
                self.stream_volpan(s, -v, -2);
                if v == r.target {
                    self.streams[s].vol_ramp.on = false;
                    if r.stop {
                        self.stream_stop(s);
                        continue;
                    }
                }
            }
            if st.used && !st.paused && self.streams[s].pan_ramp.due() {
                let r = self.streams[s].pan_ramp;
                let p = r.clamp(r.next(self.streams[s].pan_u));
                self.streams[s].pan_u = p;
                self.stream_volpan(s, 0x7FFF_FFFF, p.rem_euclid(360));
                if p == r.target {
                    self.streams[s].pan_ramp.on = false;
                }
            }
            let st = self.streams[s];
            if !st.used || !st.keyed {
                continue;
            }
            if !st.lsa_set {
                // after the key-on (which clears it): the end of half 0 goes on to half 1
                for k in 0..st.nch {
                    if st.chunks <= 1 {
                        break;
                    }
                    let a = self.half_addr(st.ch[k], 1);
                    self.spu.set_addr(st.voice[k] / 24, st.voice[k] % 24, Addr::Lsax, a);
                }
                self.streams[s].lsa_set = true;
            }
            let mut alive = false;
            let hb = self.chan_bytes / 2;
            for k in 0..st.nch {
                let vi = st.voice[k];
                let nax = self.spu.get_addr(vi / 24, vi % 24, Addr::Nax);
                if self.spu.voice_on(vi / 24, vi % 24) {
                    alive = true;
                }
                let (h0, h1) = (self.half_addr(st.ch[k], 0), self.half_addr(st.ch[k], 1));
                let half = if nax >= h0 && nax < h0 + hb {
                    0
                } else if nax >= h1 && nax < h1 + hb {
                    1
                } else {
                    continue;
                };
                if half != self.streams[s].cur_half[k] {
                    self.streams[s].cur_half[k] = half;
                    let next = self.streams[s].next;
                    if next < st.chunks {
                        self.stream_load(s, k, next, 1 - half);
                        let a = self.half_addr(st.ch[k], 1 - half);
                        self.spu.set_addr(vi / 24, vi % 24, Addr::Lsax, a);
                    }
                    if k == st.nch - 1 {
                        self.streams[s].next += 1;
                    }
                }
            }
            if !alive {
                if !st.looped {
                    self.stream_end(s, false);
                    continue;
                }
                // a looping stream's voices have ended: the IRX reads the first two chunks again and
                // keys on anew, STREAM_RELOOP ticks later (PCSX2's drive time, one fit)
                self.streams[s].keyed = false;
                self.streams[s].restart_at = self.ticks + STREAM_RELOOP;
            }
        }
    }

    fn stream_of(&self, handle: u32) -> Option<usize> {
        if handle & 0x8000_0000 == 0 {
            return None;
        }
        self.streams.iter().position(|s| s.used && s.handle == handle)
    }

    // ---- the tick: 240 a second -------------------------------------------------------------------

    fn tick(&mut self) {
        self.ticks += 1;
        self.fx_tick();
        // AutoVol ramps, then the grains
        for h in 0..NHANDLER {
            if !self.handlers[h].used {
                continue;
            }
            if !self.handlers[h].paused && self.handlers[h].vol_ramp.due() {
                // 0x3B90: the volume a step on, absolute
                let r = self.handlers[h].vol_ramp;
                let v = r.clamp(r.next(self.handlers[h].cur_vol));
                self.handler_setvolpan(h, -v, -2);
                if v == r.target {
                    self.handlers[h].vol_ramp.on = false;
                    if r.stop {
                        self.handler_stop(h, false);
                        continue;
                    }
                }
            }
            if !self.handlers[h].paused && self.handlers[h].pan_ramp.due() {
                // 0x2D14: the pan a step on
                let r = self.handlers[h].pan_ramp;
                let p = r.clamp(r.next(self.handlers[h].pan_u));
                self.handlers[h].pan_u = p;
                self.handler_setvolpan(h, 0x7FFF_FFFF, p.rem_euclid(360));
                if p == r.target {
                    self.handlers[h].pan_ramp.on = false;
                }
            }
            let hd = &mut self.handlers[h];
            if hd.paused || hd.next == -1 {
                continue;
            }
            hd.countdown -= 1;
            if hd.countdown > 0 {
                continue;
            }
            if self.run_grains(h) {
                self.handlers[h].next = -1;
            }
        }
        for c in 0..2 {
            if self.koff_pending[c] != 0 {
                self.spu.key_off(c, self.koff_pending[c]);
            }
            if self.kon_pending[c] != 0 || self.koff_pending[c] != 0 {
                // 0x1801C: VMIXEL/VMIXER before KON
                self.spu.set_vmixe(c, self.vmixe[c], self.vmixe[c]);
            }
            if self.kon_pending[c] != 0 {
                self.spu.key_on(c, self.kon_pending[c]);
            }
            self.koff_pending[c] = 0;
            self.kon_pending[c] = 0;
        }
        self.stream_tick();
        // lane snd9: the LFOs, on every other tick (0xEB7C's order: after the grains and the key-ons)
        if self.ticks & 1 == 0 {
            self.lfo_tick();
        }
        // voices that stopped are freed, a sound with no grains and no voices ends
        if self.ticks & 3 == 0 {
            for i in 0..NVOICE {
                if self.voices[i].busy && !self.spu.voice_on(i / 24, i % 24) {
                    let vh = self.voices[i].h;
                    if let Some(h) = vh {
                        self.handlers[h].vmask &= !(1u64 << i);
                    }
                    self.voices[i].busy = false;
                    self.voices[i].h = None;
                    self.spu.key_off(i / 24, 1 << (i % 24));
                    // lane snd9: 0x6784 -- a sound whose last voice this was, its grains ended, freed if
                    // it is a child or has nothing after it; then the one before it if left with nothing
                    // (an AutoVol running keeps it, as lane snd8's free did)
                    if let Some(h) = vh {
                        let hd = self.handlers[h];
                        if hd.vmask == 0
                            && hd.next == -1
                            && (hd.cprev.is_some() || hd.cnext.is_none())
                            && !hd.vol_ramp.on
                        {
                            self.handler_unlink(h);
                            self.handler_free(h);
                            if let Some(pv) = hd.cprev {
                                let p = self.handlers[pv];
                                if p.cnext.is_none() && p.vmask == 0 && p.next == -1 {
                                    self.handler_unlink(pv);
                                    self.handler_free(pv);
                                }
                            }
                        }
                    }
                }
            }
            // 0x4440: a sound with its grains ended, no voices and nothing after it ends (0xDC14)
            for h in 0..NHANDLER {
                let hd = &self.handlers[h];
                if hd.used && hd.next == -1 && hd.vmask == 0 && !hd.vol_ramp.on && hd.cnext.is_none() {
                    self.handler_stop(h, false);
                }
            }
        }
    }

    // ---- lane snd8: the effect unit (cmds 14, 16, 80, 100), snd989.c's fx_* -------------------------

    fn fx_write_depth(&mut self, core: usize) {
        self.spu.set_param(core, 0, Param::EVolL, self.fx_depth[core][0].cur as u16);
        self.spu.set_param(core, 0, Param::EVolR, self.fx_depth[core][1].cur as u16);
    }

    /// SetReverbType for one core (0xCB30): a new type zeroes the depth; the preset, its work area at
    /// the top of SPU RAM.
    fn fx_set_type(&mut self, core: usize, ty: i32) {
        if !(0..=9).contains(&ty) {
            return;
        }
        if ty != self.fx_type[core] {
            for side in 0..2 {
                self.fx_depth[core][side].cur = 0;
                self.fx_depth[core][side].step = 0;
            }
            self.fx_write_depth(core);
        }
        self.fx_type[core] = ty;
        let mut regs = [0u16; 32];
        for i in 0..16 {
            regs[2 * i] = FX_PRESETS[ty as usize][i] as u16;
            regs[2 * i + 1] = (FX_PRESETS[ty as usize][i] >> 16) as u16;
        }
        let size = (FX_SIZES[ty as usize] as u32) << 4;
        self.spu.set_fx(core, Some(&regs), 0x20_0000 - size, size, ty != 0);
    }

    /// AutoReverb on one core and side (0x357C).
    fn fx_auto(&mut self, core: usize, side: usize, depth: i32, time: i32) {
        let d = depth - self.fx_depth[core][side].cur;
        if time == 0 {
            self.fx_depth[core][side].cur = depth;
            self.fx_depth[core][side].step = 0;
            self.fx_write_depth(core);
            return;
        }
        if d == 0 {
            return;
        }
        self.fx_depth[core][side].target = depth;
        self.fx_depth[core][side].step = if d.abs() < time { if d < 0 { -1 } else { 1 } } else { d / time };
    }

    fn fx_tick(&mut self) {
        for c in 0..2 {
            for side in 0..2 {
                let x = self.fx_depth[c][side];
                if x.step == 0 {
                    continue;
                }
                let mut v = x.cur + x.step;
                if (x.step > 0 && v > x.target) || (x.step < 0 && v < x.target) {
                    v = x.target;
                }
                self.fx_depth[c][side].cur = v;
                self.fx_write_depth(c);
                if v == x.target {
                    self.fx_depth[c][side].step = 0;
                }
            }
        }
    }

    /// SetSoundParams' mask 4 (0x29E0 at direction 0, time 30, mode 4): the pan glided the short way
    /// round over 30 * distance / 180 ticks, at once when that is 0.
    fn autopan(&mut self, s: Option<usize>, h: usize, pan: i32) {
        let cur = match s {
            Some(s) => self.streams[s].cur_pan,
            None => self.handlers[h].cur_pan,
        };
        let mut d = pan - cur;
        if d < 0 {
            d += 360;
        }
        if d.abs() >= 181 {
            d -= 360;
        }
        let time = 30 * d.abs() / 180;
        let r = match s {
            Some(s) => &mut self.streams[s].pan_ramp,
            None => &mut self.handlers[h].pan_ramp,
        };
        if time == 0 {
            r.on = false;
            match s {
                Some(s) => self.stream_volpan(s, 0x7FFF_FFFF, pan),
                None => self.handler_setvolpan(h, 0x7FFF_FFFF, pan),
            }
            return;
        }
        if d == 0 {
            r.on = false;
            return;
        }
        r.start(cur + d, d, time);
        match s {
            Some(s) => self.streams[s].pan_u = cur,
            None => self.handlers[h].pan_u = cur,
        }
    }

    /// The clock spu2's mix calls between samples: the tick every 200 samples.
    fn clock(&mut self, mixed: i32) -> i32 {
        self.tick_left -= mixed;
        while self.tick_left <= 0 {
            self.tick();
            self.tick_left += TICK_SAMPLES;
        }
        self.tick_left
    }

    // ---- start-up -----------------------------------------------------------------------------------

    fn start(&mut self) -> Result<(), NoTables> {
        if self.started {
            return Ok(());
        }
        self.started = true;
        self.spu.reset();
        self.irx_tables()?;
        for i in 0..32 {
            self.master[i] = 1024;
            self.duck[i] = 65536;
            self.ranges[i] = if i < 16 { [0, 47] } else { [-1, -1] };
        }
        self.ranges[16][1] = 0;
        // the core volumes as PCSX2 shows 989SND leaving them
        self.spu.set_param(0, 0, Param::MVolL, 0x3FFF);
        self.spu.set_param(0, 0, Param::MVolR, 0x3FFF);
        self.spu.set_param(1, 0, Param::MVolL, 0x3FFF);
        self.spu.set_param(1, 0, Param::MVolR, 0x3FFF);
        self.spu.set_param(1, 0, Param::AVolL, 0x7FFF);
        self.spu.set_param(1, 0, Param::AVolR, 0x7FFF);
        Ok(())
    }

    // ---- the commands -------------------------------------------------------------------------------

    /// A command on 0x123456 (each of a batch's, or one sent alone), its words; its result.
    pub fn command(&mut self, no: i32, w: &[u32]) -> Result<i32, NoTables> {
        let wd = |i: usize| w.get(i).copied().unwrap_or(0);
        let wi = |i: usize| wd(i) as i32;
        Ok(match no {
            0 => {
                self.start()?;
                0
            }
            6 => {
                if let Some(k) = self.bank_of(wd(0)) {
                    for h in 0..NHANDLER {
                        if self.handlers[h].used && self.handlers[h].bank == k {
                            self.handler_stop(h, true);
                        }
                    }
                    self.banks[k].file = Vec::new();
                    self.banks[k].used = false;
                }
                0
            }
            9 => {
                let (g, v) = (wi(0), wi(1).clamp(0, 1024));
                if !(0..32).contains(&g) || g == 15 {
                    return Ok(0);
                }
                self.master[g as usize] = v;
                if g == 16 {
                    let m = ((v * 16383 + if v < 0 { 1023 } else { 0 }) >> 10) as u16;
                    self.spu.set_param(1, 0, Param::MVolL, m);
                    self.spu.set_param(1, 0, Param::MVolR, m);
                } else {
                    for i in 0..NVOICE {
                        if self.voices[i].busy && self.voices[i].group == g {
                            self.voice_write_volume(i);
                        }
                    }
                }
                0
            }
            10 => {
                let g = wi(0);
                if (0..32).contains(&g) { self.master[g as usize] } else { 0 }
            }
            11 => {
                self.playback_mode = wi(0);
                0
            }
            12 => self.playback_mode,
            17 | 18 => self.play_sound(wd(0), wi(1), wi(2), wi(3), wd(4) as i16 as i32, wd(5) as i16 as i32) as i32,
            19 | 20 => {
                // Pause/ContinueSound (0xC28C / 0xC32C): the voices held silent, streams too
                let hd = wd(0);
                if let Some(s) = self.stream_of(hd) {
                    if no == 19 { self.stream_pause(s) } else { self.stream_continue(s) }
                } else if let Some(h) = self.handler_of(hd) {
                    if no == 19 { self.handler_pause(h) } else { self.handler_continue(h) }
                }
                0
            }
            21 => {
                let hd = wd(0);
                if let Some(s) = self.stream_of(hd) {
                    self.stream_stop(s);
                } else if let Some(h) = self.handler_of(hd) {
                    self.handler_stop(h, true);
                }
                0
            }
            22 | 23 => {
                // 0xD900 / 0xDA6C: every sound (streams too) whose group's bit is in the mask
                let mask = wd(0);
                for s in 0..NSTREAM {
                    let st = self.streams[s];
                    if st.used && !st.stopping && (0..32).contains(&st.group) && mask >> st.group & 1 != 0 {
                        if no == 22 { self.stream_pause(s) } else { self.stream_continue(s) }
                    }
                }
                for h in 0..NHANDLER {
                    let hd = self.handlers[h];
                    if hd.used && (0..32).contains(&hd.group) && mask >> hd.group & 1 != 0 {
                        if no == 22 { self.handler_pause(h) } else { self.handler_continue(h) }
                    }
                }
                0
            }
            24 => {
                // 0xDB38: every sound stopped, streams too
                for s in 0..NSTREAM {
                    if self.streams[s].used {
                        self.stream_end(s, true);
                    }
                }
                for h in 0..NHANDLER {
                    if self.handlers[h].used {
                        self.handler_stop(h, true);
                    }
                }
                0
            }
            25 => {
                let hd = wd(0);
                if self.stream_of(hd).is_some() || self.handler_of(hd).is_some() { hd as i32 } else { 0 }
            }
            27 | 33 => {
                // SetSoundVolPan (0xBC28) / SetSoundParams_CB (0xBCBC): mask 1 the volume, 2 the pan at
                // once, 4 the pan glided (2 dropped when both), 8 the pitch modifier, 16 the bend
                let hd = wd(0);
                let (mut mask, base) = if no == 33 { (wi(1), 2) } else { (3, 1) };
                let s = self.stream_of(hd);
                let h = if s.is_none() {
                    match self.handler_of(hd) {
                        Some(h) => h,
                        None => return Ok(0),
                    }
                } else {
                    0
                };
                if mask & 6 == 6 {
                    mask &= !2;
                }
                let vol = if mask & 1 != 0 { wi(base) } else { 0x7FFF_FFFF };
                let pan = if mask & 2 != 0 { wi(base + 1) } else { -2 };
                if mask & 3 != 0 {
                    match s {
                        Some(s) => self.stream_volpan(s, vol, pan),
                        None => self.handler_setvolpan(h, vol, pan),
                    }
                }
                if mask & 4 != 0 {
                    self.autopan(s, h, wi(base + 1));
                }
                if s.is_none() && no == 33 && mask & 8 != 0 {
                    self.handlers[h].app_pm = wd(4) as i16 as i32;
                    self.handler_repitch(h);
                }
                if s.is_none() && no == 33 && mask & 16 != 0 {
                    self.handlers[h].app_pb = wd(5) as i16 as i32;
                    self.handler_repitch(h);
                }
                hd as i32
            }
            30 => {
                if let Some(h) = self.handler_of(wd(0)) {
                    self.handlers[h].app_pm = wd(1) as i16 as i32;
                    self.handler_repitch(h);
                }
                0
            }
            34 => {
                // AutoVol (0x38B4): to vol * the sound's volume >> 10 (-4: to 0, then stopped)
                let hd = wd(0);
                let (vol, time) = (wd(1) as i16 as i32, wd(2) as i16 as i32);
                let s = self.stream_of(hd);
                let h = if s.is_none() {
                    match self.handler_of(hd) {
                        Some(h) => h,
                        None => return Ok(0),
                    }
                } else {
                    0
                };
                let cur = match s {
                    Some(s) => self.streams[s].cur_vol,
                    None => self.handlers[h].cur_vol,
                };
                let (stop, tgt) = if vol == -4 {
                    (true, 0)
                } else {
                    let sc = if s.is_some() { 127 } else { self.handlers[h].orig_vol };
                    (false, ((vol * sc) >> 10).min(127))
                };
                if time == 0 {
                    match s {
                        Some(s) => {
                            self.streams[s].vol_ramp.on = false;
                            if stop { self.stream_stop(s) } else { self.stream_volpan(s, -tgt, -2) }
                        }
                        None => {
                            self.handlers[h].vol_ramp.on = false;
                            if stop { self.handler_stop(h, false) } else { self.handler_setvolpan(h, -tgt, -2) }
                        }
                    }
                    return Ok(0);
                }
                let r = match s {
                    Some(s) => &mut self.streams[s].vol_ramp,
                    None => &mut self.handlers[h].vol_ramp,
                };
                if tgt == cur {
                    r.on = false;
                    return Ok(0);
                }
                r.start(tgt, tgt - cur, time);
                r.stop = stop;
                0
            }
            14 => {
                for c in 0..2 {
                    if wd(0) >> c & 1 != 0 {
                        self.fx_set_type(c, wi(1));
                    }
                }
                0
            }
            16 => {
                for c in 0..2 {
                    if wd(0) >> c & 1 != 0 {
                        if wd(3) & 1 != 0 {
                            self.fx_auto(c, 0, wd(1) as i16 as i32, wi(2));
                        }
                        if wd(3) & 2 != 0 {
                            self.fx_auto(c, 1, wd(1) as i16 as i32, wi(2));
                        }
                    }
                }
                0
            }
            80 => {
                for c in 0..2 {
                    if wd(0) >> c & 1 != 0 {
                        self.fx_set_type(c, wi(1));
                        for side in 0..2 {
                            self.fx_depth[c][side].cur = wd(2) as i16 as i32;
                            self.fx_depth[c][side].step = 0;
                        }
                        self.fx_write_depth(c);
                    }
                }
                0
            }
            100 => {
                self.mmix = if wd(0) != 0 { self.mmix | 3 } else { self.mmix & !3 };
                self.spu.set_param(1, 0, Param::MMix, self.mmix);
                0
            }
            42 => {
                if self.chan_count != 0 {
                    return Ok(0);
                }
                self.streams_init(wi(0), wi(1));
                1
            }
            53 | 52 => {
                for s in 0..NSTREAM {
                    if self.streams[s].used {
                        self.stream_end(s, true);
                    }
                }
                if no == 53 {
                    self.chan_count = 0;
                    // lane snd8: the rings' block back to the allocator (M51's rings at 0x1AB380, PCSX2's)
                    for k in &mut self.banks {
                        if k.used && k.handle == 0xFFFF_FFFF {
                            k.used = false;
                        }
                    }
                    self.stream_spu = 0;
                }
                0
            }
            44 => self.play_stream(w) as i32,
            54 | 56 => 1,
            78 => {
                let (g, lo, hi) = (wi(0), wi(1), wi(2));
                if (0..32).contains(&g) {
                    self.ranges[g as usize] = [lo.max(0) as i16, hi.min(47) as i16];
                }
                0
            }
            103 => {
                let r = wi(0) - 1;
                if (0..32).contains(&r) {
                    self.block_regs[r as usize] = wd(1) as u8 as i8;
                }
                0
            }
            _ => 0, // 1, 8, 59-64, 76: as the port, 0
        })
    }

    /// The loader (0x123457): 3 BankLoadByLoc(sector, offset), 2 BankLoad(name, offset). The bank's
    /// handle, 0 when the load failed.
    pub fn load_by_loc(&mut self, lsn: u32, offset: u32) -> Result<u32, NoTables> {
        self.start()?;
        Ok(self.bank_load(lsn, offset))
    }

    pub fn load_by_name(&mut self, name: &str, offset: u32) -> Result<u32, NoTables> {
        self.start()?;
        let p = name.split_once(':').map_or(name, |(_, p)| p);
        match self.disc.find(p) {
            Some((lsn, _)) => Ok(self.bank_load(lsn, offset)),
            None => Ok(0),
        }
    }

    /// The mix up to `target` samples since the run's start (the port's vsync: `field * 800.8`),
    /// appended to `out` as L R pairs, in the port's chunks of 4096. Before StartSoundSystem it is
    /// silence.
    pub fn mix_to(&mut self, target: u64, out: &mut Vec<i16>) {
        while self.mixed < target {
            let n = (target - self.mixed).min(4096) as usize;
            let at = out.len();
            out.resize(at + 2 * n, 0);
            if self.started {
                self.mix(&mut out[at..]);
            }
            self.mixed += n as u64;
        }
    }

    /// spu2.c's `vi_spu2_mix` with 989SND's clock: the clock is called between samples with the
    /// frames mixed since its last call and answers how many more may be mixed before it is called
    /// again -- once at the start (with 0), at each limit, once at the end.
    fn mix(&mut self, out: &mut [i16]) {
        let frames = out.len() / 2;
        let (mut f, mut n) = (0usize, 0usize);
        while f < frames {
            let mut left = frames - f;
            let r = self.clock(n as i32);
            if r > 0 && (r as usize) < left {
                left = r as usize;
            }
            for i in 0..left {
                let s = self.spu.frame();
                out[2 * (f + i)] = s[0];
                out[2 * (f + i) + 1] = s[1];
            }
            f += left;
            n = left;
        }
        self.clock(n as i32);
    }
}

/// notepitch: sceSdNote2Pitch (reference/ps2sdk freesd.c).
static NOTE_TABLE: [u16; 140] = [
    0x8000, 0x879C, 0x8FAC, 0x9837, 0xA145, 0xAADC, 0xB504, 0xBFC8, 0xCB2F, 0xD744, 0xE411, 0xF1A1, 0x8000, 0x800E,
    0x801D, 0x802C, 0x803B, 0x804A, 0x8058, 0x8067, 0x8076, 0x8085, 0x8094, 0x80A3, 0x80B1, 0x80C0, 0x80CF, 0x80DE,
    0x80ED, 0x80FC, 0x810B, 0x811A, 0x8129, 0x8138, 0x8146, 0x8155, 0x8164, 0x8173, 0x8182, 0x8191, 0x81A0, 0x81AF,
    0x81BE, 0x81CD, 0x81DC, 0x81EB, 0x81FA, 0x8209, 0x8218, 0x8227, 0x8236, 0x8245, 0x8254, 0x8263, 0x8272, 0x8282,
    0x8291, 0x82A0, 0x82AF, 0x82BE, 0x82CD, 0x82DC, 0x82EB, 0x82FA, 0x830A, 0x8319, 0x8328, 0x8337, 0x8346, 0x8355,
    0x8364, 0x8374, 0x8383, 0x8392, 0x83A1, 0x83B0, 0x83C0, 0x83CF, 0x83DE, 0x83ED, 0x83FD, 0x840C, 0x841B, 0x842A,
    0x843A, 0x8449, 0x8458, 0x8468, 0x8477, 0x8486, 0x8495, 0x84A5, 0x84B4, 0x84C3, 0x84D3, 0x84E2, 0x84F1, 0x8501,
    0x8510, 0x851F, 0x852F, 0x853E, 0x854D, 0x855D, 0x856C, 0x857B, 0x858B, 0x859A, 0x85AA, 0x85B9, 0x85C8, 0x85D8,
    0x85E7, 0x85F7, 0x8606, 0x8615, 0x8625, 0x8634, 0x8644, 0x8653, 0x8663, 0x8672, 0x8682, 0x8691, 0x86A1, 0x86B0,
    0x86C0, 0x86CF, 0x86DF, 0x86EE, 0x86FE, 0x870D, 0x871D, 0x872C, 0x873C, 0x874B, 0x875B, 0x876B, 0x877A, 0x878A,
];

pub fn note2pitch(center_note: i32, center_fine: i32, note: i32, fine: i32) -> i32 {
    let f = fine + center_fine;
    let mut f2 = if f < 0 { f + 127 } else { f };
    f2 /= 128;
    let n = note + f2 - center_note;
    let mut v3 = n / 6;
    if n < 0 {
        v3 -= 1;
    }
    let mut off2 = f - f2 * 128;
    let v2 = if n < 0 { -1 } else { 0 };
    if v3 < 0 {
        v3 -= 1;
    }
    let v2 = v3 / 2 - v2;
    let mut val = v2 - 2;
    let mut off1 = n - v2 * 12;
    if off1 < 0 || (off1 == 0 && off2 < 0) {
        off1 += 12;
        val = v2 - 3;
    }
    if off2 < 0 {
        off1 = (off1 - 1) + f2;
        off2 += (f2 + 1) * 128;
    }
    if !(0..12).contains(&off1) || !(0..128).contains(&off2) {
        return 0;
    }
    let mut r = ((NOTE_TABLE[off1 as usize] as u32 * NOTE_TABLE[off2 as usize + 12] as u32) >> 16) as i32;
    if val < 0 {
        r = (r + (1 << (-val - 1))) >> -val;
    }
    r & 0xFFFF
}

/// The tone's pitch at a start note/fine moved by bend and mod (OpenGOAL's PitchBend: a prediction,
/// as the port has it).
fn tone_pitch(tone: &[u8], note: i32, fine: i32, pb: i32, pm: i32) -> i32 {
    let mut n = byte(tone, 2) as i8 as i32;
    let scale = n >= 0;
    let mut v = (note << 7) + fine + pm;
    if pb >= 0 {
        v += pb * ((byte(tone, 9) as i8 as i32) << 7) / 0x7FFF;
    } else {
        // 0x18DB8: a bend down is tone[8]*pb*128 >> 15, rounded to 0
        v += (byte(tone, 8) as i8 as i32) * pb * 128 / 32768;
    }
    let (note, fine) = (v / 128, v % 128);
    if n < 0 {
        n = -n;
    }
    let mut p = note2pitch(n, byte(tone, 3) as i8 as i32, note, fine);
    if scale {
        p = p.wrapping_mul(44100) / 48000;
    }
    p
}
