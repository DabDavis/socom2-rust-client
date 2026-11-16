//! Textures and palettes as the map loaders read them: `CTexture::Read` and
//! `CTexPalette::Read` (ztex/ztex_main.cpp; the palette's an m2c draft,
//! src/auto/ovl1/00355790.c), each over its key in a `_TXR.ZED` / `_PAL.ZED`
//! (`textures/<name>`, `palettes/texpal_<id>`), the archive opened with its data in
//! a buffer (LoadTextures_PS2 / LoadPalettes_PS2).
//!
//! **A texture** is its `texdat` key, read in place (`FetchLIP`): 16 bytes of
//! TEXTURE_PARAMS (u16 width, u16 height, u32 size, u32 gsaddr, then a word of
//! bitfields: texel bits 0-7, select quadwords 8-15, palette offset 16-23, then
//! transparent, palettized, mip child, bumpmap, bilinear, 1-bit transparency,
//! dynamic, context in bits 24-31), two gaps (i32 at 0x10, 0x14), the pixels at
//! 0x18 + the first gap, `size` bytes of them, then after the second gap a
//! quadword the loader makes the select's head (`GetTextureSelectBlock_ver2`,
//! which also writes an end tag after the select) and the GIF select itself:
//! `selectQwc` quadwords, a GIF tag (NLOOP in its low 15 bits) then A+D entries
//! (data u64, register at word 2). TEX0 (register 6, 7 in context 2) and
//! MIPTBP1/2 (0x34/0x36, +1) are found there; the palette id is TEX0's CBP.
//!
//! The game writes into the buffer as it reads (the head, the end tag, and the
//! texture's own pointer into the tag's last word, which [`Texture::select`]
//! holds as 0). Where those writes would land in the pixels or the select, or
//! where the game would read outside the archive's data, or find no TEX0 (it
//! then reads through a null pointer), this answers `None`.
//!
//! **A palette** is its `par` key (8 bytes of PALETTE_PARAMS: u32 gsaddr, then
//! a word of size bits 0-15, format 16-23, combo 24, dynamic 25) and its `buf`
//! key (`size` bytes of CLUT); its id is the gsaddr word.

use crate::zar::{Fetched, Key, Zar};

#[derive(Clone, Debug, PartialEq)]
pub struct Texture {
    /// TEXTURE_PARAMS as read.
    pub params: [u8; 16],
    pub width: u16,
    pub height: u16,
    pub size: u32,
    pub gsaddr: u32,
    pub texel_bits: u8,
    pub select_qwc: u8,
    pub pal_offset: u8,
    pub transparent: bool,
    pub palettized: bool,
    pub mip_child: bool,
    pub bumpmap: bool,
    pub bilinear: bool,
    pub transp_1bit: bool,
    pub dynamic: bool,
    pub context: bool,
    /// The GS pixel format (PSMCT32 0, PSMCT24 1, PSMCT16 2, PSMT8 19, PSMT4 20).
    pub format: u16,
    /// TEX0's CBP: the palette's GS address, which is its id.
    pub pal_id: u16,
    /// GS memory in 64-word blocks (`Compute64WordMemoryUsage`).
    pub gs_words: u16,
    pub tex0: u64,
    pub mip1: Option<u64>,
    pub mip2: Option<u64>,
    pub pixels: Vec<u8>,
    /// The 16 bytes after the pixels in the archive's buffer as the loader leaves it (the second
    /// gap's, or the select's head: zero but `m_ver2`): what a load of 512 KB or more sends last
    /// (MakeChain's second piece starts 0x80000 into the pixels, 16 bytes past the first's end).
    /// `None` past the archive's data.
    pub past: Option<[u8; 16]>,
    /// `select_qwc` quadwords; the tag's last word (the game's `this`) 0.
    pub select: Vec<u8>,
}

/// The game's writes into the buffer while reading, applied to what is read back.
struct View<'a> {
    data: &'a [u8],
    /// (position, 16 bytes): the head and the end tag
    patches: [(usize, [u8; 16]); 2],
}

impl View<'_> {
    fn bytes(&self, at: usize, n: usize) -> Option<Vec<u8>> {
        let mut v = self.data.get(at..at.checked_add(n)?)?.to_vec();
        for (p, q) in &self.patches {
            for (k, b) in q.iter().enumerate() {
                if let Some(i) = (p + k).checked_sub(at).filter(|&i| i < n) {
                    v[i] = *b;
                }
            }
        }
        Some(v)
    }
    fn u32(&self, at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(self.bytes(at, 4)?.try_into().ok()?))
    }
    fn u64(&self, at: usize) -> Option<u64> {
        Some(u64::from_le_bytes(self.bytes(at, 8)?.try_into().ok()?))
    }
    fn overlaps(&self, at: usize, n: usize) -> bool {
        self.patches.iter().any(|(p, _)| *p < at + n && at < p + 16)
    }
}

fn i32_at(b: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// `CTexture::Compute64WordMemoryUsage`.
pub fn gs_words(width: u16, height: u16, bits: u8, palettized: bool, transp_1bit: bool) -> u32 {
    let (w, h) = (width as u32, height as u32);
    let mut n = w.wrapping_mul(h);
    if bits < 9 && h * 2 < w && (bits as u32) * w < 2048 {
        n = n.wrapping_mul(2);
    }
    match bits {
        4 => n >>= 3,
        8 => n >>= 2,
        16 => n >>= if palettized { 2 } else { 1 },
        24 | 32 => {
            if palettized {
                n >>= 2
            } else if transp_1bit {
                n >>= 1
            }
        }
        _ => {}
    }
    if n & 0x3f != 0 {
        n += 64 - (n & 0x3f);
    }
    n >> 6
}

/// `CTexture::Read` over a texture's key (the one under `textures`).
pub fn read_texture(zar: &Zar, key: &Key) -> Option<Texture> {
    let texdat = key.find(b"texdat")?; // none: the game reads TEX0 through null
    let p = zar.fetch_lip(texdat)?;
    let data = zar.data();
    let params: [u8; 16] = data.get(p..p + 16)?.try_into().ok()?;
    let width = u16::from_le_bytes([params[0], params[1]]);
    let height = u16::from_le_bytes([params[2], params[3]]);
    let size = u32::from_le_bytes(params[4..8].try_into().ok()?);
    let gsaddr = u32::from_le_bytes(params[8..12].try_into().ok()?);
    let bitsw = u32::from_le_bytes(params[12..16].try_into().ok()?);
    let bit = |n: u32| bitsw >> n & 1 != 0;
    let (texel_bits, select_qwc, pal_offset) = (bitsw as u8, (bitsw >> 8) as u8, (bitsw >> 16) as u8);
    let (palettized, transp_1bit, context) = (bit(25), bit(29), bit(31));

    let pix = (p as i64 + 0x18 + i32_at(data, p + 0x10)? as i64) as usize;
    let head = (pix as i64 + size as i64 + i32_at(data, p + 0x14)? as i64) as usize;
    let gs = head + 16;
    let n = select_qwc as usize;
    // GetTextureSelectBlock_ver2: the head zeroed but its ver2 flag, an end tag after the select
    // (the head's flag bit is not modelled: a read that lands on it is refused below)
    let mut end = [0u8; 16];
    end[3] = 0x15;
    // the head: zeroed, then TEXSELECT_HEAD's m_ver2 (bit 1 of word 3) set
    let mut hq = [0u8; 16];
    hq[12] = 2;
    let v = View {
        data,
        patches: [(head, hq), (gs + 16 * n, end)],
    };
    if v.overlaps(pix, size as usize) || v.overlaps(gs, 16 * n) {
        return None;
    }
    let pixels = v.bytes(pix, size as usize)?;
    let past = v.bytes(pix + size as usize, 16).and_then(|b| b.try_into().ok());
    let mut select = v.bytes(gs, 16 * n)?;
    if n > 0 {
        select[12..16].fill(0); // m_gifSelect->u32[3] = this
    }
    // SetGifPtrs: FindGifReg over the tag's NLOOP entries (the tag read as written above)
    let find = |reg: u32| -> Option<Option<u64>> {
        let count = (v.u32(gs)? & 0x7fff) as usize;
        for i in 1..=count {
            let e = gs + 16 * i; // (the end tag, entry n, reads as written: register 0)
            if v.u32(e + 8)? == reg {
                return Some(Some(v.u64(e)?));
            }
        }
        Some(None)
    };
    let c = context as u32;
    let tex0 = find(6 + c)??;
    let mip1 = find(0x34 + c)?;
    let mip2 = find(0x36 + c)?;
    let format = match texel_bits {
        32 => 0,
        24 => 1,
        8 => 19,
        4 => 20,
        _ if palettized => 19,
        _ => 2,
    };
    Some(Texture {
        params,
        width,
        height,
        size,
        gsaddr,
        texel_bits,
        select_qwc,
        pal_offset,
        transparent: bit(24),
        palettized,
        mip_child: bit(26),
        bumpmap: bit(27),
        bilinear: bit(28),
        transp_1bit,
        dynamic: bit(30),
        context,
        format,
        pal_id: ((tex0 >> 37) & 0x3fff) as u16,
        gs_words: gs_words(width, height, texel_bits, palettized, transp_1bit) as u16,
        tex0,
        mip1,
        mip2,
        pixels,
        past,
        select,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    /// PALETTE_PARAMS as read.
    pub params: [u8; 8],
    pub gsaddr: u32,
    /// The CLUT's bytes (512 or 1,024 on the disc).
    pub size: u16,
    pub format: u8,
    pub combo: bool,
    /// `m_id`: the gsaddr word.
    pub id: u32,
    pub clut: Vec<u8>,
}

/// `CTexPalette::Read` over a palette's key (the one under `palettes`): `None`
/// where the game answers false, or reads on with what it never wrote (a `par`
/// key shorter than 8 bytes, a `buf` that does not fetch).
pub fn read_palette(zar: &Zar, key: &Key) -> Option<Palette> {
    let Fetched::Read(par) = zar.fetch_size(key.find(b"par")?, 8) else {
        return None;
    };
    let params: [u8; 8] = par.try_into().ok()?;
    let gsaddr = u32::from_le_bytes(params[0..4].try_into().ok()?);
    let w = u32::from_le_bytes(params[4..8].try_into().ok()?);
    let size = w as u16;
    let Fetched::Read(clut) = zar.fetch_size(key.find(b"buf")?, size as usize) else {
        return None;
    };
    Some(Palette {
        params,
        gsaddr,
        size,
        format: (w >> 16) as u8,
        combo: w >> 24 & 1 != 0,
        id: gsaddr,
        clut: clut.to_vec(),
    })
}
