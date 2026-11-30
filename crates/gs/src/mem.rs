//! The GS's 4 MiB of local memory, laid out as the hardware lays it (GS User's Manual ch. 8; the
//! tables are PCSX2's GSTables.cpp, as socom2-native-port's gs.c has them): a block is 256 bytes,
//! a page 32 blocks (8 KiB); each pixel format has its own arrangement of blocks in a page and of
//! columns in a block. The Z formats are their colour format with the block number XOR 0x18.

/// Pixel storage modes (PSM), the register field's values.
pub mod psm {
    pub const CT32: u32 = 0x00;
    pub const CT24: u32 = 0x01;
    pub const CT16: u32 = 0x02;
    pub const CT16S: u32 = 0x0A;
    pub const T8: u32 = 0x13;
    pub const T4: u32 = 0x14;
    pub const T8H: u32 = 0x1B;
    pub const T4HL: u32 = 0x24;
    pub const T4HH: u32 = 0x2C;
    pub const Z32: u32 = 0x30;
    pub const Z24: u32 = 0x31;
    pub const Z16: u32 = 0x32;
    pub const Z16S: u32 = 0x3A;

    /// Bits a pixel takes in a transfer (gs.c's psm_bits: anything unknown is 4).
    pub fn bits(psm: u32) -> u32 {
        match psm {
            CT32 | Z32 => 32,
            CT24 | Z24 => 24,
            CT16 | CT16S | Z16 | Z16S => 16,
            T8 | T8H => 8,
            _ => 4,
        }
    }
    /// An indexed format: its texels go through the CLUT.
    pub fn is_indexed(psm: u32) -> bool {
        matches!(psm, T8 | T4 | T8H | T4HL | T4HH)
    }
    pub fn is_4bit(psm: u32) -> bool {
        matches!(psm, T4 | T4HL | T4HH)
    }
}

pub const MEM_SIZE: usize = 4 << 20;
pub const VM_MASK: u32 = (MEM_SIZE as u32) - 1;
pub const NBLOCKS: usize = MEM_SIZE / 256;

const BT32: [[u8; 8]; 4] = [
    [0, 1, 4, 5, 16, 17, 20, 21],
    [2, 3, 6, 7, 18, 19, 22, 23],
    [8, 9, 12, 13, 24, 25, 28, 29],
    [10, 11, 14, 15, 26, 27, 30, 31],
];
const BT16: [[u8; 4]; 8] = [
    [0, 2, 8, 10],
    [1, 3, 9, 11],
    [4, 6, 12, 14],
    [5, 7, 13, 15],
    [16, 18, 24, 26],
    [17, 19, 25, 27],
    [20, 22, 28, 30],
    [21, 23, 29, 31],
];
const BT16S: [[u8; 4]; 8] = [
    [0, 2, 16, 18],
    [1, 3, 17, 19],
    [8, 10, 24, 26],
    [9, 11, 25, 27],
    [4, 6, 20, 22],
    [5, 7, 21, 23],
    [12, 14, 28, 30],
    [13, 15, 29, 31],
];
const BT8: [[u8; 8]; 4] = BT32;
const BT4: [[u8; 4]; 8] = BT16;
pub(crate) const CT32: [[u8; 8]; 8] = [
    [0, 1, 4, 5, 8, 9, 12, 13],
    [2, 3, 6, 7, 10, 11, 14, 15],
    [16, 17, 20, 21, 24, 25, 28, 29],
    [18, 19, 22, 23, 26, 27, 30, 31],
    [32, 33, 36, 37, 40, 41, 44, 45],
    [34, 35, 38, 39, 42, 43, 46, 47],
    [48, 49, 52, 53, 56, 57, 60, 61],
    [50, 51, 54, 55, 58, 59, 62, 63],
];
pub(crate) const CT16: [[u8; 16]; 8] = [
    [0, 2, 8, 10, 16, 18, 24, 26, 1, 3, 9, 11, 17, 19, 25, 27],
    [4, 6, 12, 14, 20, 22, 28, 30, 5, 7, 13, 15, 21, 23, 29, 31],
    [32, 34, 40, 42, 48, 50, 56, 58, 33, 35, 41, 43, 49, 51, 57, 59],
    [36, 38, 44, 46, 52, 54, 60, 62, 37, 39, 45, 47, 53, 55, 61, 63],
    [64, 66, 72, 74, 80, 82, 88, 90, 65, 67, 73, 75, 81, 83, 89, 91],
    [68, 70, 76, 78, 84, 86, 92, 94, 69, 71, 77, 79, 85, 87, 93, 95],
    [96, 98, 104, 106, 112, 114, 120, 122, 97, 99, 105, 107, 113, 115, 121, 123],
    [100, 102, 108, 110, 116, 118, 124, 126, 101, 103, 109, 111, 117, 119, 125, 127],
];
pub(crate) const CT8: [[u8; 16]; 16] = [
    [0, 4, 16, 20, 32, 36, 48, 52, 2, 6, 18, 22, 34, 38, 50, 54],
    [8, 12, 24, 28, 40, 44, 56, 60, 10, 14, 26, 30, 42, 46, 58, 62],
    [33, 37, 49, 53, 1, 5, 17, 21, 35, 39, 51, 55, 3, 7, 19, 23],
    [41, 45, 57, 61, 9, 13, 25, 29, 43, 47, 59, 63, 11, 15, 27, 31],
    [96, 100, 112, 116, 64, 68, 80, 84, 98, 102, 114, 118, 66, 70, 82, 86],
    [104, 108, 120, 124, 72, 76, 88, 92, 106, 110, 122, 126, 74, 78, 90, 94],
    [65, 69, 81, 85, 97, 101, 113, 117, 67, 71, 83, 87, 99, 103, 115, 119],
    [73, 77, 89, 93, 105, 109, 121, 125, 75, 79, 91, 95, 107, 111, 123, 127],
    [128, 132, 144, 148, 160, 164, 176, 180, 130, 134, 146, 150, 162, 166, 178, 182],
    [136, 140, 152, 156, 168, 172, 184, 188, 138, 142, 154, 158, 170, 174, 186, 190],
    [161, 165, 177, 181, 129, 133, 145, 149, 163, 167, 179, 183, 131, 135, 147, 151],
    [169, 173, 185, 189, 137, 141, 153, 157, 171, 175, 187, 191, 139, 143, 155, 159],
    [224, 228, 240, 244, 192, 196, 208, 212, 226, 230, 242, 246, 194, 198, 210, 214],
    [232, 236, 248, 252, 200, 204, 216, 220, 234, 238, 250, 254, 202, 206, 218, 222],
    [193, 197, 209, 213, 225, 229, 241, 245, 195, 199, 211, 215, 227, 231, 243, 247],
    [201, 205, 217, 221, 233, 237, 249, 253, 203, 207, 219, 223, 235, 239, 251, 255],
];
/// columnTable4, built from its four column patterns (gs.c's build_ct4).
pub(crate) static CT4: [[u16; 32]; 16] = build_ct4();
const fn build_ct4() -> [[u16; 32]; 16] {
    const C0: [[u16; 32]; 4] = [
        [
            0, 8, 32, 40, 64, 72, 96, 104, 2, 10, 34, 42, 66, 74, 98, 106, 4, 12, 36, 44, 68, 76, 100, 108, 6, 14, 38, 46, 70, 78, 102, 110,
        ],
        [
            16, 24, 48, 56, 80, 88, 112, 120, 18, 26, 50, 58, 82, 90, 114, 122, 20, 28, 52, 60, 84, 92, 116, 124, 22, 30, 54, 62, 86, 94,
            118, 126,
        ],
        [
            65, 73, 97, 105, 1, 9, 33, 41, 67, 75, 99, 107, 3, 11, 35, 43, 69, 77, 101, 109, 5, 13, 37, 45, 71, 79, 103, 111, 7, 15, 39, 47,
        ],
        [
            81, 89, 113, 121, 17, 25, 49, 57, 83, 91, 115, 123, 19, 27, 51, 59, 85, 93, 117, 125, 21, 29, 53, 61, 87, 95, 119, 127, 23, 31,
            55, 63,
        ],
    ];
    const C1: [[u16; 32]; 4] = [
        [
            192, 200, 224, 232, 128, 136, 160, 168, 194, 202, 226, 234, 130, 138, 162, 170, 196, 204, 228, 236, 132, 140, 164, 172, 198,
            206, 230, 238, 134, 142, 166, 174,
        ],
        [
            208, 216, 240, 248, 144, 152, 176, 184, 210, 218, 242, 250, 146, 154, 178, 186, 212, 220, 244, 252, 148, 156, 180, 188, 214,
            222, 246, 254, 150, 158, 182, 190,
        ],
        [
            129, 137, 161, 169, 193, 201, 225, 233, 131, 139, 163, 171, 195, 203, 227, 235, 133, 141, 165, 173, 197, 205, 229, 237, 135,
            143, 167, 175, 199, 207, 231, 239,
        ],
        [
            145, 153, 177, 185, 209, 217, 241, 249, 147, 155, 179, 187, 211, 219, 243, 251, 149, 157, 181, 189, 213, 221, 245, 253, 151,
            159, 183, 191, 215, 223, 247, 255,
        ],
    ];
    let mut t = [[0u16; 32]; 16];
    let mut y = 0;
    while y < 16 {
        let col = y >> 2;
        let r = y & 3;
        let mut x = 0;
        while x < 32 {
            // columns 2 and 3 repeat 0 and 1, 256 further on
            t[y][x] = (if col & 1 != 0 { C1[r][x] } else { C0[r][x] }) + (col as u16 >> 1) * 256;
            x += 1;
        }
        y += 1;
    }
    t
}

/// Word address of a 32-bit pixel (z: a Z format, the block XOR 0x18).
#[inline]
pub fn pa32(x: i32, y: i32, bp: u32, bw: u32, z: bool) -> u32 {
    let (x, y) = (x as u32, y as u32);
    let bn = bp
        .wrapping_add(((y >> 5).wrapping_mul(bw).wrapping_add(x >> 6)).wrapping_mul(32))
        .wrapping_add((BT32[((y >> 3) & 3) as usize][((x >> 3) & 7) as usize] ^ if z { 0x18 } else { 0 }) as u32);
    (bn << 6).wrapping_add(CT32[(y & 7) as usize][(x & 7) as usize] as u32) & (VM_MASK >> 2)
}
/// Halfword address of a 16-bit pixel (s: PSMCT16S's block order).
#[inline]
pub fn pa16(x: i32, y: i32, bp: u32, bw: u32, s: bool, z: bool) -> u32 {
    let (x, y) = (x as u32, y as u32);
    let bt = if s { &BT16S } else { &BT16 };
    let bn = bp
        .wrapping_add(((y >> 6).wrapping_mul(bw).wrapping_add(x >> 6)).wrapping_mul(32))
        .wrapping_add((bt[((y >> 3) & 7) as usize][((x >> 4) & 3) as usize] ^ if z { 0x18 } else { 0 }) as u32);
    (bn << 7).wrapping_add(CT16[(y & 7) as usize][(x & 15) as usize] as u32) & (VM_MASK >> 1)
}
/// Byte address of an 8-bit pixel.
#[inline]
pub fn pa8(x: i32, y: i32, bp: u32, bw: u32) -> u32 {
    let (x, y) = (x as u32, y as u32);
    let bn = bp
        .wrapping_add(((y >> 6).wrapping_mul(bw >> 1).wrapping_add(x >> 7)).wrapping_mul(32))
        .wrapping_add(BT8[((y >> 4) & 3) as usize][((x >> 4) & 7) as usize] as u32);
    (bn << 8).wrapping_add(CT8[(y & 15) as usize][(x & 15) as usize] as u32) & VM_MASK
}
/// Nibble address of a 4-bit pixel.
#[inline]
pub fn pa4(x: i32, y: i32, bp: u32, bw: u32) -> u32 {
    let (x, y) = (x as u32, y as u32);
    let bn = bp
        .wrapping_add(((y >> 7).wrapping_mul(bw >> 1).wrapping_add(x >> 7)).wrapping_mul(32))
        .wrapping_add(BT4[((y >> 4) & 7) as usize][((x >> 5) & 3) as usize] as u32);
    (bn << 9).wrapping_add(CT4[(y & 15) as usize][(x & 31) as usize] as u32) & ((VM_MASK << 1) | 1)
}

/// The local memory, with a generation per 256-byte block (bumped by every write, transfer or
/// drawing: the texture cache compares them).
pub struct LocalMem {
    pub bytes: Vec<u8>,
    pub blkgen: Vec<u32>,
    /// (lane r1) moved with every block's generation: nothing in memory changed while it stands
    pub mem_gen: u64,
    /// bumped whenever a write lands in a block a cached texture or CLUT read ([`LocalMem::watch`])
    pub watch_epoch: u32,
    watched: Vec<bool>,
    /// while set, every block written is marked in `drawn` (the rasteriser sets it)
    pub drawing: bool,
    pub drawn: Vec<bool>,
    /// a generation per block moved only by writes other than drawing (transfers), and their
    /// count: a GPU back end re-reads what a transfer wrote into a buffer it draws into
    pub trx_gen: Vec<u32>,
    pub trx_epoch: u64,
    /// blocks a GPU back end keeps a buffer of ([`LocalMem::watch_fb`]), and a count of writes
    /// into them
    fb_watched: Vec<bool>,
    pub fb_epoch: u64,
    /// (lane r0) moved whenever a block is newly marked by [`LocalMem::watch_fb`]
    pub fb_watch_gen: u64,
}

impl Default for LocalMem {
    fn default() -> Self {
        Self::new()
    }
}

impl LocalMem {
    pub fn new() -> Self {
        LocalMem {
            bytes: vec![0; MEM_SIZE],
            blkgen: vec![0; NBLOCKS],
            mem_gen: 0,
            watch_epoch: 0,
            watched: vec![false; NBLOCKS],
            drawing: false,
            drawn: vec![false; NBLOCKS],
            trx_gen: vec![0; NBLOCKS],
            trx_epoch: 0,
            fb_watched: vec![false; NBLOCKS],
            fb_epoch: 0,
            fb_watch_gen: 0,
        }
    }
    #[inline]
    fn r32(&self, wa: u32) -> u32 {
        let i = wa as usize * 4;
        u32::from_le_bytes([self.bytes[i], self.bytes[i + 1], self.bytes[i + 2], self.bytes[i + 3]])
    }
    #[inline]
    fn r16(&self, ha: u32) -> u32 {
        let i = ha as usize * 2;
        u16::from_le_bytes([self.bytes[i], self.bytes[i + 1]]) as u32
    }
    #[inline]
    pub fn touch(&mut self, block: u32) {
        let b = (block as usize) & (NBLOCKS - 1);
        self.blkgen[b] = self.blkgen[b].wrapping_add(1);
        self.mem_gen += 1;
        if self.watched[b] {
            self.watch_epoch = self.watch_epoch.wrapping_add(1);
        }
        if self.fb_watched[b] {
            self.fb_epoch += 1;
        }
        if self.drawing {
            self.drawn[b] = true;
        } else {
            self.trx_gen[b] = self.trx_gen[b].wrapping_add(1);
            self.trx_epoch += 1;
        }
    }
    /// Mark a block as read by a cache entry: a later write to it moves `watch_epoch`.
    pub fn watch(&mut self, block: u32) {
        self.watched[(block as usize) & (NBLOCKS - 1)] = true;
    }
    /// Mark a block as held in a GPU buffer: a later write to it moves `fb_epoch`.
    pub fn watch_fb(&mut self, block: u32) {
        let w = &mut self.fb_watched[(block as usize) & (NBLOCKS - 1)];
        if !*w {
            *w = true;
            self.fb_watch_gen += 1;
        }
    }
    /// Whether a GPU back end holds the block ([`LocalMem::watch_fb`]).
    pub fn is_fb_watched(&self, block: u32) -> bool {
        self.fb_watched[(block as usize) & (NBLOCKS - 1)]
    }
    /// The whole memory replaced (a state loaded): every cache entry is stale.
    pub fn load(&mut self, bytes: &[u8]) {
        self.bytes.copy_from_slice(&bytes[..MEM_SIZE]);
        for g in self.blkgen.iter_mut() {
            *g = g.wrapping_add(1);
        }
        self.mem_gen += 1;
        for g in self.trx_gen.iter_mut() {
            *g = g.wrapping_add(1);
        }
        self.trx_epoch += 1;
        self.fb_epoch += 1;
        self.watch_epoch = self.watch_epoch.wrapping_add(1);
    }

    /// A pixel's raw value in its format (gs.c's rd).
    pub fn rd(&self, psm: u32, bp: u32, bw: u32, x: i32, y: i32) -> u32 {
        use psm::*;
        match psm {
            CT32 | Z32 => self.r32(pa32(x, y, bp, bw, psm == Z32)),
            CT24 | Z24 => self.r32(pa32(x, y, bp, bw, psm == Z24)) & 0xFF_FFFF,
            CT16 | Z16 => self.r16(pa16(x, y, bp, bw, false, psm == Z16)),
            CT16S | Z16S => self.r16(pa16(x, y, bp, bw, true, psm == Z16S)),
            T8 => self.bytes[pa8(x, y, bp, bw) as usize] as u32,
            T4 => {
                let a = pa4(x, y, bp, bw);
                (self.bytes[(a >> 1) as usize] as u32 >> ((a & 1) * 4)) & 15
            }
            T8H => self.r32(pa32(x, y, bp, bw, false)) >> 24,
            T4HL => (self.r32(pa32(x, y, bp, bw, false)) >> 24) & 15,
            T4HH => self.r32(pa32(x, y, bp, bw, false)) >> 28,
            _ => 0,
        }
    }
    /// A pixel written in its format (gs.c's wr).
    pub fn wr(&mut self, psm: u32, bp: u32, bw: u32, x: i32, y: i32, v: u32) {
        if let Some(b) = self.put(psm, bp, bw, x, y, v) {
            self.touch(b);
        }
    }
    /// [`LocalMem::wr`]'s store alone: the block written (for its [`LocalMem::touch`]), None
    /// for a format that writes nothing.
    #[inline(always)]
    pub fn put(&mut self, psm: u32, bp: u32, bw: u32, x: i32, y: i32, v: u32) -> Option<u32> {
        use psm::*;
        let p32 = |m: &mut Self, a: u32, v: u32| {
            let i = a as usize * 4;
            m.bytes[i..i + 4].copy_from_slice(&v.to_le_bytes());
            Some(a >> 6)
        };
        let p16 = |m: &mut Self, a: u32, v: u32| {
            let i = a as usize * 2;
            m.bytes[i..i + 2].copy_from_slice(&(v as u16).to_le_bytes());
            Some(a >> 7)
        };
        match psm {
            CT32 | Z32 => p32(self, pa32(x, y, bp, bw, psm == Z32), v),
            CT24 | Z24 => {
                let a = pa32(x, y, bp, bw, psm == Z24);
                let o = self.r32(a);
                p32(self, a, (o & 0xFF00_0000) | (v & 0xFF_FFFF))
            }
            CT16 | Z16 => p16(self, pa16(x, y, bp, bw, false, psm == Z16), v),
            CT16S | Z16S => p16(self, pa16(x, y, bp, bw, true, psm == Z16S), v),
            T8 => {
                let a = pa8(x, y, bp, bw);
                self.bytes[a as usize] = v as u8;
                Some(a >> 8)
            }
            T4 => {
                let a = pa4(x, y, bp, bw);
                let b = &mut self.bytes[(a >> 1) as usize];
                *b = (*b & if a & 1 != 0 { 0x0F } else { 0xF0 }) | (((v & 15) << ((a & 1) * 4)) as u8);
                Some(a >> 9)
            }
            T8H => {
                let a = pa32(x, y, bp, bw, false);
                let o = self.r32(a);
                p32(self, a, (o & 0x00FF_FFFF) | (v << 24))
            }
            T4HL => {
                let a = pa32(x, y, bp, bw, false);
                let o = self.r32(a);
                p32(self, a, (o & 0xF0FF_FFFF) | ((v & 15) << 24))
            }
            T4HH => {
                let a = pa32(x, y, bp, bw, false);
                let o = self.r32(a);
                p32(self, a, (o & 0x0FFF_FFFF) | ((v & 15) << 28))
            }
            _ => None,
        }
    }
    /// (lane vujit2) [`LocalMem::put`] of `n` pixels along row `y` from `x` (`x + n <= 2048`) for the formats
    /// with a fixed block layout (`P`: CT32, Z32, CT16, CT16S, Z16, Z16S, T8, T4; others refused: false), value `i`
    /// of the row `val(i)`: each run of pixels in one block addressed from its block's base and the block's column
    /// table, and counted as `put`'s callers count its returns -- the accumulator `acc` (block, stores) touched
    /// out (`touch_n`) when the block changes, the new block listed into `blocks`.
    #[inline(always)]
    #[allow(clippy::too_many_arguments)]
    pub fn put_row<const P: u32>(&mut self, bp: u32, bw: u32, x: i32, y: i32, n: i32, val: impl Fn(i32) -> u32, acc: &mut (u32, u32), blocks: &mut Option<&mut Vec<u32>>) -> bool {
        use psm::*;
        let (bwx, shift): (i32, u32) = match P {
            CT32 | Z32 => (8, 6),
            CT16 | CT16S | Z16 | Z16S => (16, 7),
            T8 => (16, 8),
            T4 => (32, 9),
            _ => return false,
        };
        let mut i = 0;
        while i < n {
            let x0 = x + i;
            let end = (n - i).min(bwx - (x0 & (bwx - 1)));
            let yy = (y & 15) as usize;
            let a0 = match P {
                CT32 | Z32 => pa32(x0, y, bp, bw, P == Z32),
                CT16 | Z16 => pa16(x0, y, bp, bw, false, P == Z16),
                CT16S | Z16S => pa16(x0, y, bp, bw, true, P == Z16S),
                T8 => pa8(x0, y, bp, bw),
                _ => pa4(x0, y, bp, bw),
            };
            let base = a0 & !((1u32 << shift) - 1);
            for j in 0..end {
                let xx = x0 + j;
                let v = val(i + j);
                match P {
                    CT32 | Z32 => {
                        let a = (base + crate::mem::CT32[yy & 7][(xx & 7) as usize] as u32) as usize * 4;
                        self.bytes[a..a + 4].copy_from_slice(&v.to_le_bytes());
                    }
                    CT16 | CT16S | Z16 | Z16S => {
                        let a = (base + crate::mem::CT16[yy & 7][(xx & 15) as usize] as u32) as usize * 2;
                        self.bytes[a..a + 2].copy_from_slice(&(v as u16).to_le_bytes());
                    }
                    T8 => {
                        let a = (base + CT8[yy][(xx & 15) as usize] as u32) as usize;
                        self.bytes[a] = v as u8;
                    }
                    _ => {
                        let a = base + CT4[yy][(xx & 31) as usize] as u32;
                        let b = &mut self.bytes[(a >> 1) as usize];
                        *b = (*b & if a & 1 != 0 { 0x0F } else { 0xF0 }) | (((v & 15) << ((a & 1) * 4)) as u8);
                    }
                }
            }
            let blk = base >> shift;
            if blk != acc.0 {
                self.touch_n(acc.0, acc.1);
                *acc = (blk, 0);
                if let Some(l) = blocks.as_mut() {
                    l.push(blk & (NBLOCKS as u32 - 1));
                }
            }
            acc.1 += end as u32;
            i += end;
        }
        true
    }

    /// (lane vujit2) [`LocalMem::wr`] of the row `y`'s pixels `x..x + vals.len()` (`x + len <= 2048`): by
    /// [`LocalMem::put_row`] for the formats it takes, each block touched as many times as `wr` would (false, nothing
    /// written: a format it does not take).
    pub fn wr_row(&mut self, psm: u32, bp: u32, bw: u32, x: i32, y: i32, vals: &[u32]) -> bool {
        use psm::*;
        let (mut acc, mut none) = ((u32::MAX, 0u32), None);
        let n = vals.len() as i32;
        let v = |i: i32| vals[i as usize];
        let ok = match psm {
            CT32 => self.put_row::<CT32>(bp, bw, x, y, n, v, &mut acc, &mut none),
            Z32 => self.put_row::<Z32>(bp, bw, x, y, n, v, &mut acc, &mut none),
            CT16 => self.put_row::<CT16>(bp, bw, x, y, n, v, &mut acc, &mut none),
            CT16S => self.put_row::<CT16S>(bp, bw, x, y, n, v, &mut acc, &mut none),
            Z16 => self.put_row::<Z16>(bp, bw, x, y, n, v, &mut acc, &mut none),
            Z16S => self.put_row::<Z16S>(bp, bw, x, y, n, v, &mut acc, &mut none),
            _ => false,
        };
        self.touch_n(acc.0, acc.1);
        ok
    }

    /// `n` [`LocalMem::touch`]es of a block at once (the counters as n single ones leave them).
    pub fn touch_n(&mut self, block: u32, n: u32) {
        if n == 0 {
            return;
        }
        let b = (block as usize) & (NBLOCKS - 1);
        self.blkgen[b] = self.blkgen[b].wrapping_add(n);
        self.mem_gen += 1;
        if self.watched[b] {
            self.watch_epoch = self.watch_epoch.wrapping_add(n);
        }
        if self.fb_watched[b] {
            self.fb_epoch += n as u64;
        }
        if self.drawing {
            self.drawn[b] = true;
        } else {
            self.trx_gen[b] = self.trx_gen[b].wrapping_add(n);
            self.trx_epoch += n as u64;
        }
    }
    /// The 256-byte block a pixel lives in (gs.c's block_of).
    pub fn block_of(psm: u32, bp: u32, bw: u32, x: i32, y: i32) -> u32 {
        use psm::*;
        match psm {
            CT32 | Z32 | CT24 | Z24 | T8H | T4HL | T4HH => (pa32(x, y, bp, bw, psm == Z32 || psm == Z24) >> 6) & 16383,
            CT16 | Z16 => (pa16(x, y, bp, bw, false, psm == Z16) >> 7) & 16383,
            CT16S | Z16S => (pa16(x, y, bp, bw, true, psm == Z16S) >> 7) & 16383,
            T8 => (pa8(x, y, bp, bw) >> 8) & 16383,
            _ => (pa4(x, y, bp, bw) >> 9) & 16383,
        }
    }
    /// A frame-buffer pixel as RGBA8888 for display (gs.c's gs_read_pixel: 16-bit expanded, its
    /// alpha bit as 0x80).
    pub fn read_pixel(&self, psm: u32, bp: u32, bw: u32, x: i32, y: i32) -> u32 {
        let c = self.rd(psm, bp, bw, x, y);
        if psm == psm::CT16 || psm == psm::CT16S {
            return ((c & 0x1F) << 3)
                | (((c >> 5) & 0x1F) << 11)
                | (((c >> 10) & 0x1F) << 19)
                | if c & 0x8000 != 0 { 0x8000_0000 } else { 0 };
        }
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each format's addressing is a bijection over a page's worth of pixels: every address of
    /// the 8 KiB page reached exactly once (the tables can only be self-consistent this way).
    #[test]
    fn page_bijection() {
        let check = |w: i32, h: i32, units: usize, f: &dyn Fn(i32, i32) -> u32| {
            let mut seen = vec![false; units];
            for y in 0..h {
                for x in 0..w {
                    let a = f(x, y) as usize;
                    assert!(a < units && !seen[a], "address {a} twice or out of the page");
                    seen[a] = true;
                }
            }
        };
        check(64, 32, 2048, &|x, y| pa32(x, y, 0, 1, false));
        check(64, 32, 2048, &|x, y| pa32(x, y, 0, 1, true));
        check(64, 64, 4096, &|x, y| pa16(x, y, 0, 1, false, false));
        check(64, 64, 4096, &|x, y| pa16(x, y, 0, 1, true, false));
        check(128, 64, 8192, &|x, y| pa8(x, y, 0, 2));
        check(128, 128, 16384, &|x, y| pa4(x, y, 0, 2));
    }

    #[test]
    fn roundtrip_formats() {
        let mut m = LocalMem::new();
        for &p in &[
            psm::CT32,
            psm::CT24,
            psm::CT16,
            psm::CT16S,
            psm::T8,
            psm::T4,
            psm::T8H,
            psm::T4HL,
            psm::T4HH,
            psm::Z32,
            psm::Z16,
        ] {
            for y in 0..40 {
                for x in 0..70 {
                    let v = (x as u32 * 2654435761u32) ^ (y as u32 * 40503);
                    m.wr(p, 64, 2, x, y, v);
                    let mask = match psm::bits(p) {
                        32 => u32::MAX,
                        24 => 0xFF_FFFF,
                        16 => 0xFFFF,
                        8 => 0xFF,
                        _ => 0xF,
                    };
                    assert_eq!(m.rd(p, 64, 2, x, y), v & mask, "psm {p:#x} at {x},{y}");
                }
            }
        }
    }
}
