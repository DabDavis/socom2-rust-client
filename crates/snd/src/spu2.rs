//! The SPU2: 2 MB of sound RAM, two cores of 24 voices, the 48 kHz stereo mix.
//!
//! socom-port's `platform/spu2.c` (EQOA's native port, MIT, the same author) in Rust, sample for sample:
//! a voice is the hardware's -- PS-ADPCM decoded four samples a word, a 4-tap Gaussian interpolator
//! stepped by the 14-bit pitch (0x1000 = 48 kHz), the ADSR envelope, a two-channel volume that may
//! sweep. Its per-sample ORDER is PCSX2's (held there on EQOA's UI clicks and BGM, and on SOCOM's boot
//! cues and music by lanes snd2/snd3): the envelope steps before it is applied, the four taps sum in
//! 32 bits, the ADPCM prediction is ONE rounded sum `(c1*h1 + c2*h2 + 32) >> 6`, the decoder runs at
//! most 12 samples ahead and re-reads the block header every sample (989SND writes a stream's loop
//! flags into blocks a voice is already playing), a key-on starts at `SSA | 1`, and a filter id above
//! 4 predicts nothing (PCSX2's five-row table: the `.VPK`'s 0xC0 padding is silence).
//!
//! The mix is libsd's default routing: every voice to its core's dry L/R, core 0's output into core
//! 1's external input at AVOL, core 1's master volume to the DAC. No reverb (the port has none yet).
//! Addresses are 16-bit words inside, bytes at the API. spu2.c's write queue (`vi_spu2_at`) is not
//! here: SOCOM's server never stamps a write, every one lands at once.

use crate::gauss::GAUSS;

pub const RAM: usize = 2 * 1024 * 1024;
const RAM_WORDS_MASK: u32 = (RAM / 2 - 1) as u32;

/// Voice parameters, libsd's `SD_VP_*` numbering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Param {
    VolL,
    VolR,
    Pitch,
    Adsr1,
    Adsr2,
    MVolL,
    MVolR,
    AVolL,
    AVolR,
}

/// Voice addresses (`SD_VA_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Addr {
    Ssa,
    Lsax,
    Nax,
}

#[derive(Clone, Copy, Default)]
struct Env {
    shift: i32,
    step: i32,
    exp: bool,
    decrease: bool,
    counter: u32,
    level: i32,
}

impl Env {
    /// The rate: a counter that steps the level when it passes 0x8000; shifts above 11 slow the
    /// counter, shifts below 11 enlarge the step.
    fn step(&mut self) {
        let mut inc: u32 = 0x8000u32 >> (if self.shift > 11 { self.shift - 11 } else { 0 }).min(31);
        let mut step: i32 = self.step.wrapping_shl((if self.shift < 11 { 11 - self.shift } else { 0 }) as u32);
        if self.exp {
            if !self.decrease && self.level > 0x6000 {
                inc >>= 2;
            }
            if self.decrease {
                step = (step.wrapping_mul(self.level) >> 15) as i16 as i32;
            }
        }
        if inc == 0 {
            inc = 1;
        }
        self.counter = self.counter.wrapping_add(inc);
        if self.counter >= 0x8000 {
            self.counter = 0;
            self.level = self.level.wrapping_add(step).clamp(0, 0x7fff);
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
enum Phase {
    #[default]
    Attack,
    Decay,
    Sustain,
    Release,
    Stopped,
}

#[derive(Clone, Copy, Default)]
struct Adsr {
    e: Env,
    reg: u32, // ADSR2 << 16 | ADSR1
    phase: Phase,
    target: i32,
}

impl Adsr {
    fn settings(&mut self) {
        let r = self.reg;
        let e = &mut self.e;
        match self.phase {
            Phase::Attack => {
                e.exp = (r >> 15) & 1 != 0;
                e.decrease = false;
                e.shift = ((r >> 10) & 0x1f) as i32;
                e.step = 7 - ((r >> 8) & 3) as i32;
                self.target = 0x7fff;
            }
            Phase::Decay => {
                e.exp = true;
                e.decrease = true;
                e.shift = ((r >> 4) & 0xf) as i32;
                e.step = -8;
                self.target = (((r & 0xf) + 1) << 11) as i32;
            }
            Phase::Sustain => {
                e.exp = (r >> 31) & 1 != 0;
                e.decrease = (r >> 30) & 1 != 0;
                e.shift = ((r >> 24) & 0x1f) as i32;
                e.step = if e.decrease { -8 + ((r >> 22) & 3) as i32 } else { 7 - ((r >> 22) & 3) as i32 };
                self.target = 0;
            }
            Phase::Release => {
                e.exp = (r >> 21) & 1 != 0;
                e.decrease = true;
                e.shift = ((r >> 16) & 0x1f) as i32;
                e.step = -8;
                self.target = 0;
            }
            Phase::Stopped => {}
        }
    }

    fn run(&mut self) {
        if self.phase == Phase::Stopped {
            return;
        }
        self.e.step();
        if self.phase == Phase::Sustain {
            if self.e.level == 0 {
                self.phase = Phase::Stopped; // a decreasing sustain that reaches silence
            }
            return;
        }
        if (!self.e.decrease && self.e.level >= self.target) || (self.e.decrease && self.e.level <= self.target) {
            match self.phase {
                Phase::Attack => self.phase = Phase::Decay,
                Phase::Decay => self.phase = Phase::Sustain,
                Phase::Release => {
                    self.phase = Phase::Stopped;
                    self.e.level = 0;
                    return;
                }
                _ => {}
            }
            self.settings();
        }
    }
}

/// A volume register: bit 15 clear is a fixed level (bits 0..14, doubled), set is a sweep.
#[derive(Clone, Copy, Default)]
struct Vol {
    e: Env,
    reg: u16,
}

impl Vol {
    fn set(&mut self, reg: u16) {
        self.reg = reg;
        if reg & 0x8000 == 0 {
            self.e.level = (reg << 1) as i16 as i32;
            return;
        }
        self.e.exp = (reg >> 14) & 1 != 0;
        self.e.decrease = (reg >> 13) & 1 != 0;
        self.e.shift = ((reg >> 2) & 0x1f) as i32;
        self.e.step = if self.e.decrease { -8 + (reg & 3) as i32 } else { 7 - (reg & 3) as i32 };
    }

    fn run(&mut self) {
        if self.reg & 0x8000 != 0 {
            self.e.step();
        }
    }
}

fn apply(sample: i32, volume: i32) -> i32 {
    (sample.wrapping_mul(volume) >> 15) as i16 as i32
}

const COEF: [[i32; 2]; 5] = [[0, 0], [60, 0], [115, -52], [98, -55], [122, -60]];

#[derive(Clone, Copy)]
struct Voice {
    vol: [Vol; 2],
    adsr: Adsr,
    pitch: u16,
    ssa: u32,
    lsa: u32,
    nax: u32,
    custom_loop: bool,
    header: u16,
    hist1: i16,
    hist2: i16,
    fifo: [i16; 32],
    rd: u32,
    wr: u32,
    counter: u32,
}

impl Default for Voice {
    fn default() -> Self {
        Voice {
            vol: [Vol::default(); 2],
            adsr: Adsr::default(),
            pitch: 0,
            ssa: 0,
            lsa: 0,
            nax: 0,
            custom_loop: false,
            header: 0,
            hist1: 0,
            hist2: 0,
            fifo: [0; 32],
            rd: 0,
            wr: 0,
            counter: 0,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Core {
    v: [Voice; 24],
    mvol: [Vol; 2],
    avol: [u16; 2],
    endx: u32,
}

/// The SPU2.
pub struct Spu2 {
    ram: Vec<u8>,
    core: [Core; 2],
    frames: u64,
}

impl Default for Spu2 {
    fn default() -> Self {
        Self::new()
    }
}

impl Spu2 {
    pub fn new() -> Self {
        Spu2 { ram: vec![0; RAM], core: [Core::default(); 2], frames: 0 }
    }

    fn word(&self, w: u32) -> u16 {
        let a = ((w & RAM_WORDS_MASK) as usize) * 2;
        u16::from_le_bytes([self.ram[a], self.ram[a + 1]])
    }

    /// vi_spu2_reset: the voices and cores, not the RAM.
    pub fn reset(&mut self) {
        self.core = [Core::default(); 2];
        for c in &mut self.core {
            for v in &mut c.v {
                v.pitch = 0x3fff;
                v.ssa = 0x5000 >> 1;
                v.adsr.phase = Phase::Stopped;
            }
        }
        self.core[1].avol = [0x7fff, 0x7fff];
    }

    /// The samples mixed so far.
    pub fn now(&self) -> u64 {
        self.frames
    }

    pub fn set_param(&mut self, core: usize, voice: usize, param: Param, value: u16) {
        let c = &mut self.core[core & 1];
        let v = &mut c.v[voice % 24];
        match param {
            Param::VolL => v.vol[0].set(value),
            Param::VolR => v.vol[1].set(value),
            Param::Pitch => v.pitch = value,
            Param::Adsr1 => v.adsr.reg = (v.adsr.reg & 0xffff_0000) | value as u32,
            Param::Adsr2 => v.adsr.reg = (v.adsr.reg & 0xffff) | (value as u32) << 16,
            Param::MVolL => c.mvol[0].set(value),
            Param::MVolR => c.mvol[1].set(value),
            Param::AVolL => c.avol[0] = value,
            Param::AVolR => c.avol[1] = value,
        }
    }

    /// A voice's register as read back (VOLL/VOLR the register, ENVX not exposed).
    pub fn get_param(&self, core: usize, voice: usize, param: Param) -> u16 {
        let v = &self.core[core & 1].v[voice % 24];
        match param {
            Param::VolL => v.vol[0].reg,
            Param::VolR => v.vol[1].reg,
            Param::Pitch => v.pitch,
            Param::Adsr1 => v.adsr.reg as u16,
            Param::Adsr2 => (v.adsr.reg >> 16) as u16,
            _ => 0,
        }
    }

    pub fn set_addr(&mut self, core: usize, voice: usize, which: Addr, byteaddr: u32) {
        let v = &mut self.core[core & 1].v[voice % 24];
        let w = (byteaddr >> 1) & RAM_WORDS_MASK;
        match which {
            Addr::Ssa => v.ssa = w,
            Addr::Lsax => {
                v.lsa = w;
                v.custom_loop = true;
            }
            Addr::Nax => v.nax = w,
        }
    }

    pub fn get_addr(&self, core: usize, voice: usize, which: Addr) -> u32 {
        let v = &self.core[core & 1].v[voice % 24];
        let r = match which {
            Addr::Ssa => v.ssa,
            Addr::Lsax => v.lsa,
            Addr::Nax => v.nax,
        };
        r.wrapping_shl(1)
    }

    pub fn key_on(&mut self, core: usize, mask: u32) {
        let c = &mut self.core[core & 1];
        for n in 0..24 {
            if mask & (1 << n) != 0 {
                let v = &mut c.v[n];
                v.nax = v.ssa | 1;
                v.custom_loop = false;
                v.header = 0;
                c.endx &= !(1u32 << n);
                v.adsr.phase = Phase::Attack;
                v.adsr.e.level = 0;
                v.adsr.e.counter = 0;
                v.adsr.settings();
                v.counter = 0;
                v.hist1 = 0;
                v.hist2 = 0;
                v.fifo = [0; 32];
                v.rd = 0;
                v.wr = 0;
            }
        }
    }

    pub fn key_off(&mut self, core: usize, mask: u32) {
        let c = &mut self.core[core & 1];
        for n in 0..24 {
            if mask & (1 << n) != 0 {
                let v = &mut c.v[n];
                if v.adsr.phase == Phase::Stopped {
                    continue;
                }
                v.adsr.phase = Phase::Release;
                v.adsr.e.counter = 0;
                v.adsr.settings();
            }
        }
    }

    pub fn endx(&self, core: usize) -> u32 {
        self.core[core & 1].endx
    }

    /// Whether a voice still sounds: its envelope has not stopped (989SND's tick frees one that has).
    pub fn voice_on(&self, core: usize, voice: usize) -> bool {
        self.core[core & 1].v[voice % 24].adsr.phase != Phase::Stopped
    }

    pub fn write(&mut self, byteaddr: u32, src: &[u8]) {
        let a = (byteaddr as usize) & (RAM - 1);
        let n = src.len().min(RAM - a);
        self.ram[a..a + n].copy_from_slice(&src[..n]);
    }

    fn decode(&mut self, ci: usize, n: usize) {
        let header_addr = self.core[ci].v[n].nax & !7;
        let header = self.word(header_addr);
        let data_word = self.word(self.core[ci].v[n].nax);
        let c = &mut self.core[ci];
        let v = &mut c.v[n];
        v.header = header;
        if v.header & 0x400 != 0 && !v.custom_loop {
            v.lsa = v.nax & !7;
        }
        if v.wr.wrapping_sub(v.rd) as i32 > 12 {
            return;
        }
        if v.adsr.phase != Phase::Stopped {
            let mut data = data_word as u32;
            let shift = (v.header & 0xf) as u32;
            let mut filter = ((v.header >> 4) & 0xf) as usize;
            if filter > 4 {
                filter = 0;
            }
            for i in 0..4u32 {
                let mut s = (((data & 0xf) << 12) as u16 as i16) as i32;
                s >>= shift.min(31);
                s += (COEF[filter][0] * v.hist1 as i32 + COEF[filter][1] * v.hist2 as i32 + 32) >> 6;
                let s = s.clamp(-32768, 32767);
                v.hist2 = v.hist1;
                v.hist1 = s as i16;
                v.fifo[(v.wr.wrapping_add(i) & 31) as usize] = s as i16;
                data >>= 4;
            }
        }
        v.wr = v.wr.wrapping_add(4);
        v.nax = v.nax.wrapping_add(1);
        if v.nax & 7 == 0 {
            if v.header & 0x100 != 0 {
                c.endx |= 1 << n;
                v.nax = v.lsa;
                if v.header & 0x200 == 0 {
                    v.adsr.phase = Phase::Stopped;
                    v.adsr.e.level = 0;
                }
            }
            v.nax = v.nax.wrapping_add(1);
        }
    }

    fn voice_run(&mut self, ci: usize, n: usize, l: &mut i32, r: &mut i32) {
        {
            let v = &mut self.core[ci].v[n];
            v.vol[0].run();
            v.vol[1].run();
        }
        self.decode(ci, n);
        let v = &mut self.core[ci].v[n];
        if v.adsr.phase != Phase::Stopped {
            let idx = ((v.counter & 0x0ff0) >> 4) as usize;
            let g = &GAUSS[idx];
            let mut s = (v.fifo[(v.rd & 31) as usize] as i32 * g[0] as i32) >> 15;
            s += (v.fifo[(v.rd.wrapping_add(1) & 31) as usize] as i32 * g[1] as i32) >> 15;
            s += (v.fifo[(v.rd.wrapping_add(2) & 31) as usize] as i32 * g[2] as i32) >> 15;
            s += (v.fifo[(v.rd.wrapping_add(3) & 31) as usize] as i32 * g[3] as i32) >> 15;
            v.adsr.run(); // the envelope steps BEFORE it applies
            s = s.wrapping_mul(v.adsr.e.level) >> 15;
            *l += s.wrapping_mul(v.vol[0].e.level as i16 as i32) >> 15;
            *r += s.wrapping_mul(v.vol[1].e.level as i16 as i32) >> 15;
        }
        v.counter += if v.pitch > 0x3fff { 0x3fff } else { v.pitch as u32 };
        v.rd = v.rd.wrapping_add(v.counter >> 12);
        v.counter &= 0xfff;
    }

    fn frame_inner(&mut self) -> [i16; 2] {
        let (mut l0, mut r0, mut l1, mut r1) = (0i32, 0i32, 0i32, 0i32);
        for c in &mut self.core {
            c.mvol[0].run();
            c.mvol[1].run();
        }
        for n in 0..24 {
            if self.core[0].v[n].adsr.phase != Phase::Stopped {
                self.voice_run(0, n, &mut l0, &mut r0);
            }
        }
        for n in 0..24 {
            if self.core[1].v[n].adsr.phase != Phase::Stopped {
                self.voice_run(1, n, &mut l1, &mut r1);
            }
        }
        let c0 = &self.core[0];
        let c1 = &self.core[1];
        // core 0's output, at its master volume, is core 1's external input
        let l0 = apply(clamp16(l0), c0.mvol[0].e.level as i16 as i32);
        let r0 = apply(clamp16(r0), c0.mvol[1].e.level as i16 as i32);
        let l1 = clamp16(l1) + apply(l0, c1.avol[0] as i16 as i32);
        let r1 = clamp16(r1) + apply(r0, c1.avol[1] as i16 as i32);
        [
            apply(clamp16(l1), c1.mvol[0].e.level as i16 as i32) as i16,
            apply(clamp16(r1), c1.mvol[1].e.level as i16 as i32) as i16,
        ]
    }

    /// One 48 kHz stereo frame (spu2.c's `vi_spu2_frame`), the sample count stepped. The caller runs
    /// any clock between frames (`Server` runs 989SND's tick, as spu2.c's `vi_spu2_mix` does).
    pub fn frame(&mut self) -> [i16; 2] {
        let s = self.frame_inner();
        self.frames += 1;
        s
    }
}

fn clamp16(x: i32) -> i32 {
    x.clamp(-32768, 32767)
}
