//! VIF1, its code stream parsed word by word: a port of socom2-native-port's `platform/vif.c` (its
//! VIF1 half: VIF0 is VU0's, which the client does not run). A code's data may arrive across several
//! feeds. What lands:
//!
//! * MPG: micro memory, word by word.
//! * UNPACK: data memory, every vn/vl format, the write cycle (CYCLE.WL/CL, skipping and filling),
//!   FLG's TOPS (the double buffer: BASE/OFFSET, swapped at each MSCAL), STMASK and STMOD
//!   (eqoa-port's vif1.c, after PCSX2's Vif_Unpack.cpp: V2 written v1v0v1v0, V3 as V4 -- its w
//!   the stream's next element, which for the last vector is a word past the code's data: what an
//!   earlier code left in the buffer).
//! * DIRECT/DIRECTHL: PATH2's words, to [`VifHost::direct`].
//! * MSCAL/MSCALF/MSCNT: TOP/ITOP set, the double buffer flipped, VU1 run ([`VifHost`] told before and
//!   after).
//! * FLUSH*, MSKPATH3, MARK, NOP: nothing (nothing here runs concurrently); an unknown code takes no data.
//!
//! The i bit's interrupt and the VIF's register mirrors are the EE's business, not modelled.

use crate::core::{RunResult, Vu1, VuError};

/// What the VIF hands outward.
pub trait VifHost {
    /// Before a launch: VU1 as the run will start (TOP/ITOP set), from pair `pc`.
    fn before_launch(&mut self, _vu: &mut Vu1, _pc: u32) {}
    /// After it: what it did (or the interpreter's error).
    fn after_launch(&mut self, _vu: &mut Vu1, _result: Result<RunResult, VuError>) {}
    /// DIRECT's words (PATH2), as they arrive.
    fn direct(&mut self, _words: &[u32]) {}
    /// (lane r1) After `before_launch`: true when the host did the launch's work itself (the native renderer),
    /// so VU1 is not run (nor `after_launch` called). TPC is then left at `resume_pc`'s answer.
    fn skip_launch(&mut self, _vu: &mut Vu1, _pc: u32) -> bool {
        false
    }
}

/// A host that keeps nothing.
pub struct NoHost;
impl VifHost for NoHost {}

/// The data buffer's size in words (`buf[4 * 256 + 4]`).
pub const BUF_WORDS: usize = 4 * 256 + 4;
/// The port's `vif1_state` length: 22 registers and the buffer.
pub const STATE_WORDS: usize = 22 + BUF_WORDS;

/// VIF1's state (`struct vif`).
#[derive(Clone)]
pub struct Vif1 {
    pub code: u32,
    pub need: u32,
    pub got: u32,
    pub buf: Vec<u32>,
    pub mpg_addr: u32,
    pub mask: u32,
    pub row: [u32; 4],
    pub col: [u32; 4],
    pub mode: u32,
    pub wl: u32,
    pub cl: u32,
    pub base: u32,
    pub ofst: u32,
    pub tops: u32,
    pub top: u32,
    pub itop: u32,
    pub itops: u32,
    /// (lane r1) MSCAL/MSCALF/MSCNT tell the host (`before_launch`) and run nothing: VIF1 alone, a chain's
    /// data replayed into VU memory to be read (the native renderer's mesh decode). Off by default.
    pub no_run: bool,
}

impl Default for Vif1 {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
thread_local! {
    static SLOW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// (tests) [`Vif1::do_unpack`]'s general loop only.
fn slow_unpack() -> bool {
    #[cfg(test)]
    {
        SLOW.with(|c| c.get())
    }
    #[cfg(not(test))]
    {
        false
    }
}

const VSIZE: [u8; 16] = [4, 2, 1, 0, 8, 4, 2, 0, 12, 6, 3, 0, 16, 8, 4, 2];

impl Vif1 {
    pub fn new() -> Self {
        Vif1 {
            code: 0,
            need: 0,
            got: 0,
            buf: vec![0; BUF_WORDS],
            mpg_addr: 0,
            mask: 0,
            row: [0; 4],
            col: [0; 4],
            mode: 0,
            wl: 0,
            cl: 0,
            base: 0,
            ofst: 0,
            tops: 0,
            top: 0,
            itop: 0,
            itops: 0,
            no_run: false,
        }
    }

    /// From the port's `vif1_state` words (the recorder's SNAP): code, need, got, mpg_addr, mask,
    /// row, col, mode, wl, cl, base, ofst, tops, top, itop, itops, the buffer. `None` if short.
    pub fn from_state_words(w: &[u32]) -> Option<Self> {
        if w.len() < STATE_WORDS {
            return None;
        }
        let mut v = Vif1::new();
        [v.code, v.need, v.got, v.mpg_addr, v.mask] = w[0..5].try_into().ok()?;
        v.row.copy_from_slice(&w[5..9]);
        v.col.copy_from_slice(&w[9..13]);
        [v.mode, v.wl, v.cl, v.base, v.ofst, v.tops, v.top, v.itop, v.itops] = w[13..22].try_into().ok()?;
        v.buf.copy_from_slice(&w[22..22 + BUF_WORDS]);
        Some(v)
    }

    /// FBRST.RST: a code in progress dropped.
    pub fn reset_code(&mut self) {
        self.need = 0;
        self.got = 0;
    }

    /// An UNPACK's data words (`unpack_words`): num vectors written, WL > CL filling (no data for those).
    fn unpack_words(&self, code: u32) -> u32 {
        let mut num = (code >> 16) & 0xFF;
        let (vn, vl) = ((code >> 26) & 3, (code >> 24) & 3);
        if num == 0 {
            num = 256;
        }
        let mut n = num;
        if self.wl > self.cl && self.cl != 0 {
            n = self.cl * (num / self.wl) + if num % self.wl < self.cl { num % self.wl } else { self.cl };
        }
        let mut bits = n * (vn + 1) * (32 >> vl);
        if vn == 3 && vl == 3 {
            bits = n * 16; // V4-5: 16 bits a vector
        }
        bits.div_ceil(32)
    }

    fn buf_byte(&self, i: usize) -> u8 {
        // the buffer as the C code's byte view; past it (never reached: num <= 256) a zero
        self.buf.get(i / 4).map_or(0, |w| (w >> ((i & 3) * 8)) as u8)
    }

    fn do_unpack(&mut self, vu: &mut Vu1) {
        let code = self.code;
        let cmd = (code >> 24) & 0x7F;
        let mut num = (code >> 16) & 0xFF;
        let upk = cmd & 0xF;
        let (vn, vl, usn, masked) = ((upk >> 2) & 3, upk & 3, (code >> 14) & 1 != 0, cmd & 0x10 != 0);
        let mut addr = code & 0x3FF;
        let wl = if self.wl != 0 { self.wl } else { 256 };
        let mut cl = 0u32;
        let qmask = 1023u32;
        let mut src = 0usize;
        if num == 0 {
            num = 256;
        }
        if code & 0x8000 != 0 {
            addr += self.tops;
        }
        // (lane vujit2) the common case -- no mask, no ROW mode, skipping writes (every element has data): the
        // element's decode chosen once, not per word (the loop below, held equal by this file's `unpack_fast_is_the_loop`)
        if !masked && self.mode == 0 && self.cl >= wl && upk != 15 && vl < 3 && !slow_unpack() {
            let (step, skip) = (VSIZE[upk as usize] as usize, self.cl - wl);
            macro_rules! go {
                ($vn:literal, $vl:literal) => {
                    self.unpack_fast::<$vn, $vl>(vu, num, addr, wl, skip, step, usn)
                };
            }
            match (vn, vl) {
                (0, 0) => go!(0, 0),
                (0, 1) => go!(0, 1),
                (0, 2) => go!(0, 2),
                (1, 0) => go!(1, 0),
                (1, 1) => go!(1, 1),
                (1, 2) => go!(1, 2),
                (2, 0) => go!(2, 0),
                (2, 1) => go!(2, 1),
                (2, 2) => go!(2, 2),
                (3, 0) => go!(3, 0),
                (3, 1) => go!(3, 1),
                (3, 2) => go!(3, 2),
                _ => unreachable!(),
            }
            return;
        }
        for _ in 0..num {
            let dst = ((addr & qmask) * 4) as usize;
            let c3 = cl.min(3);
            let nel = vn + 1;
            let has_data = self.cl >= wl || cl < self.cl;
            let d = if upk == 15 {
                // V4-5: RGBA5551
                let c = self.buf_byte(src) as u32 | (self.buf_byte(src + 1) as u32) << 8;
                [(c & 0x1F) << 3, (c & 0x3E0) >> 2, (c & 0x7C00) >> 7, (c & 0x8000) >> 8]
            } else {
                let mut e = [0u32; 4];
                for (k, ek) in e.iter_mut().enumerate().take((nel + (vn == 2) as u32) as usize) {
                    let q = src + k * (4 >> vl);
                    // (q is a multiple of the element's size: a 32-bit element is a buffer word,
                    // a 16-bit one half of one)
                    let word = |i: usize| self.buf.get(i / 4).copied().unwrap_or(0);
                    *ek = match vl {
                        0 => word(q),
                        1 => {
                            let x = (word(q) >> ((q & 2) * 8)) & 0xFFFF;
                            if usn { x } else { x as u16 as i16 as i32 as u32 }
                        }
                        _ => {
                            let x = self.buf_byte(q) as u32;
                            if usn { x } else { x as u8 as i8 as i32 as u32 }
                        }
                    };
                }
                match vn {
                    0 => [e[0]; 4],
                    1 => [e[0], e[1], e[0], e[1]],
                    _ => e,
                }
            };
            for (f, &df) in d.iter().enumerate() {
                let mut m = if masked { (self.mask >> (c3 * 8 + f as u32 * 2)) & 3 } else { 0 };
                if !has_data && m == 0 {
                    m = 1; // a filling write with no data: ROW
                }
                let mode = if upk == 15 { 0 } else { self.mode };
                if m != 3
                    && let Some(l) = vu.wlog.as_mut()
                {
                    l.push((((dst + f) >> 2) as u16, 1 << ((dst + f) & 3)));
                }
                let slot = &mut vu.mem[dst + f];
                match m {
                    0 => match mode {
                        1 => *slot = df.wrapping_add(self.row[f]),
                        2 => {
                            self.row[f] = self.row[f].wrapping_add(df);
                            *slot = self.row[f];
                        }
                        3 => {
                            self.row[f] = df;
                            *slot = df;
                        }
                        _ => *slot = df,
                    },
                    1 => *slot = self.row[f],
                    2 => *slot = self.col[c3 as usize],
                    _ => {}
                }
            }
            addr = addr.wrapping_add(1);
            cl += 1;
            if self.cl < wl {
                // filling
                if cl <= self.cl {
                    src += VSIZE[upk as usize] as usize;
                } else if cl == wl {
                    cl = 0;
                }
            } else {
                // skipping
                src += VSIZE[upk as usize] as usize;
                if cl >= wl {
                    addr = addr.wrapping_add(self.cl - wl);
                    cl = 0;
                }
            }
        }
    }

    /// [`Vif1::do_unpack`]'s loop for an unmasked unpack in mode 0 while skipping (`CL >= WL`): `VN`/`VL` the
    /// element's count-1 and size code, as that loop decodes them (V3 reads a fourth element, as it does).
    #[allow(clippy::too_many_arguments)]
    #[inline(always)]
    fn unpack_fast<const VN: u32, const VL: u32>(&self, vu: &mut Vu1, num: u32, mut addr: u32, wl: u32, skip: u32, step: usize, usn: bool) {
        let buf = &self.buf[..];
        let word = |i: usize| buf.get(i / 4).copied().unwrap_or(0);
        let (mut src, mut cl) = (0usize, 0u32);
        for _ in 0..num {
            let dst = ((addr & 1023) * 4) as usize;
            let mut e = [0u32; 4];
            let n = (VN + 1 + (VN == 2) as u32) as usize;
            for (k, ek) in e.iter_mut().enumerate().take(n) {
                let q = src + k * (4 >> VL);
                *ek = match VL {
                    0 => word(q),
                    1 => {
                        let x = (word(q) >> ((q & 2) * 8)) & 0xFFFF;
                        if usn { x } else { x as u16 as i16 as i32 as u32 }
                    }
                    _ => {
                        let x = (word(q) >> ((q & 3) * 8)) & 0xFF;
                        if usn { x } else { x as u8 as i8 as i32 as u32 }
                    }
                };
            }
            let d = match VN {
                0 => [e[0]; 4],
                1 => [e[0], e[1], e[0], e[1]],
                _ => e,
            };
            vu.mem[dst..dst + 4].copy_from_slice(&d);
            if let Some(l) = vu.wlog.as_mut() {
                l.push(((dst >> 2) as u16, 15));
            }
            addr = addr.wrapping_add(1);
            cl += 1;
            src += step;
            if cl >= wl {
                addr = addr.wrapping_add(skip);
                cl = 0;
            }
        }
    }

    /// A code's data has all arrived.
    fn finish(&mut self, vu: &mut Vu1) {
        let cmd = (self.code >> 24) & 0x7F;
        match cmd {
            0x20 => self.mask = self.buf[0],
            0x30 => self.row.copy_from_slice(&self.buf[0..4]),
            0x31 => self.col.copy_from_slice(&self.buf[0..4]),
            c if c >= 0x60 => self.do_unpack(vu),
            _ => {}
        }
    }

    fn mscal(&mut self, vu: &mut Vu1, host: &mut impl VifHost, pc: Option<u32>) {
        // the double buffer flips at each run
        self.top = self.tops;
        self.tops = if self.tops == self.base { self.base + self.ofst } else { self.base };
        self.itop = self.itops;
        vu.state.top = self.top;
        vu.state.itop = self.itop;
        let pc = pc.unwrap_or(vu.state.tpc) & 2047;
        host.before_launch(vu, pc);
        if self.no_run || host.skip_launch(vu, pc) {
            return;
        }
        let r = vu.run(pc);
        host.after_launch(vu, r);
    }

    /// A new code.
    fn start(&mut self, vu: &mut Vu1, host: &mut impl VifHost, code: u32) {
        let cmd = (code >> 24) & 0x7F;
        let imm = code & 0xFFFF;
        let num = (code >> 16) & 0xFF;
        self.code = code;
        self.need = 0;
        self.got = 0;
        match cmd {
            0x00 => {}
            0x01 => {
                // STCYCL
                self.wl = (imm >> 8) & 0xFF;
                self.cl = imm & 0xFF;
                if self.wl == 0 {
                    self.wl = 256;
                }
            }
            0x02 => {
                // OFFSET
                self.ofst = imm & 0x3FF;
                self.tops = self.base;
            }
            0x03 => self.base = imm & 0x3FF,
            0x04 => self.itops = imm & 0x3FF,
            0x05 => self.mode = imm & 3,
            0x06 | 0x07 | 0x10 | 0x11 | 0x13 => {}
            0x14 | 0x15 => self.mscal(vu, host, Some(imm)),
            0x17 => self.mscal(vu, host, None),
            0x20 => self.need = 1,
            0x30 | 0x31 => self.need = 4,
            0x4A => {
                self.need = if num != 0 { num } else { 256 } * 2;
                self.mpg_addr = imm * 8;
            }
            0x50 | 0x51 => self.need = if imm != 0 { imm } else { 65536 } * 4,
            c if c >= 0x60 => self.need = self.unpack_words(code),
            _ => {}
        }
    }

    /// Words of the VIF1 stream (`vif_feed`), as DMA or the FIFO delivers them.
    pub fn feed(&mut self, w: &[u32], vu: &mut Vu1, host: &mut impl VifHost) {
        let mut i = 0;
        while i < w.len() {
            if self.need == 0 {
                self.start(vu, host, w[i]);
                i += 1;
                continue;
            }
            let cmd = (self.code >> 24) & 0x7F;
            if cmd == 0x50 || cmd == 0x51 {
                // DIRECT: straight through, as much as is here
                let k = (w.len() - i).min(self.need as usize);
                host.direct(&w[i..i + k]);
                i += k;
                self.need -= k as u32;
                continue;
            }
            if cmd == 0x4A {
                // MPG: into micro memory word by word
                vu.load_micro(self.mpg_addr & 0x3FFF, &w[i..i + 1]);
                i += 1;
                self.mpg_addr = self.mpg_addr.wrapping_add(4);
                self.need -= 1;
                continue;
            }
            if (self.got as usize) < BUF_WORDS {
                self.buf[self.got as usize] = w[i];
            }
            self.got += 1;
            i += 1;
            self.need -= 1;
            if self.need == 0 {
                self.finish(vu);
            }
        }
    }
}

#[cfg(test)]
mod unpack_tests {
    use super::*;

    /// The fast unpack against the general loop: random unmasked mode-0 unpacks (every size, signed and not,
    /// CL >= WL, TOPS-relative), the VU memory compared word for word; then the fast path's controls (masked,
    /// mode 1, filling) taken by both alike.
    #[test]
    fn unpack_fast_is_the_loop() {
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        let mut r = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        let mut fast_taken = 0;
        for i in 0..20000 {
            let mut v = Vif1::new();
            for w in v.buf.iter_mut() {
                *w = r() as u32;
            }
            v.wl = (r() % 6) as u32;
            v.cl = (r() % 6) as u32;
            v.mode = if i % 5 == 0 { (r() % 4) as u32 } else { 0 };
            v.mask = r() as u32;
            v.row = [r() as u32, r() as u32, r() as u32, r() as u32];
            v.col = [r() as u32, r() as u32, r() as u32, r() as u32];
            v.tops = (r() % 1024) as u32;
            let upk = (r() % 16) as u32;
            let masked = if i % 7 == 0 { 0x10 } else { 0 };
            let num = (r() % 257) as u32 & 0xFF;
            v.code = (0x60 | masked | upk) << 24 | num << 16 | (r() as u32 & 0xC000) | (r() as u32 & 0x3FF);
            let wl = if v.wl != 0 { v.wl } else { 256 };
            if masked == 0 && v.mode == 0 && v.cl >= wl && upk != 15 && upk & 3 < 3 {
                fast_taken += 1;
            }
            let mut a = Vu1::new();
            for w in a.mem.iter_mut() {
                *w = r() as u32;
            }
            let mut b = Vu1::new();
            b.mem.copy_from_slice(&a.mem);
            let mut v2 = v.clone();
            v.do_unpack(&mut a);
            SLOW.with(|c| c.set(true));
            v2.do_unpack(&mut b);
            SLOW.with(|c| c.set(false));
            assert!(a.mem == b.mem, "case {i}: code {:08x} wl {} cl {}", v.code, v.wl, v.cl);
            assert!(v.row == v2.row);
        }
        assert!(fast_taken > 1000, "the fast path taken {fast_taken} times");
    }
}
