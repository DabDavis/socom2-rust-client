//! Textures: the context a primitive samples with (TEX0/CLAMP/TEX1/TEXA as gs.c's setup reads
//! them), the decode of a texture out of local memory to RGBA8888 (gs.c's texel), and the sampler
//! (gs.c's wrap and sample: nearest, or bilinear in 8-bit fixed point).

use crate::mem::{LocalMem, psm};

/// What a textured primitive samples with (gs.c's struct texctx).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TexCtx {
    pub tbp: u32,
    pub tbw: u32,
    pub psm: u32,
    /// log2 width/height, clamped to 10 as gs.c does (the GS allows 1024 at most)
    pub tw: u32,
    pub th: u32,
    pub tcc: u32,
    pub tfx: u32,
    /// CPSM in the low byte; for a 4-bit format, CSA in bits 8-12 (gs.c folds it into the index)
    pub cpsm: u32,
    pub wms: u32,
    pub wmt: u32,
    pub minu: u32,
    pub maxu: u32,
    pub minv: u32,
    pub maxv: u32,
    pub ta0: u32,
    pub ta1: u32,
    pub aem: u32,
    /// TEX1's MMAG: bilinear. gs.c samples level 0 only, magnified or not (no MIPs, no MMIN)
    pub linear: bool,
}

impl TexCtx {
    pub fn width(&self) -> u32 {
        1 << self.tw
    }
    pub fn height(&self) -> u32 {
        1 << self.th
    }
}

/// A decoded texture: linear RGBA8888 (R in the low byte; alpha 0..255 as the GS keeps it,
/// 0x80 = 1.0).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Texture {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u32>,
    /// a serial for this decode (the GPU side keys its uploads on it)
    pub serial: u64,
}

/// A 16-bit colour to RGBA8888 with TEXA's alpha (gs.c's expand16).
#[inline]
pub fn expand16(c: u32, t: &TexCtx) -> u32 {
    let r = (c & 0x1F) << 3;
    let g = ((c >> 5) & 0x1F) << 3;
    let b = ((c >> 10) & 0x1F) << 3;
    let a = if c & 0x8000 != 0 {
        t.ta1
    } else if t.aem != 0 && c & 0x7FFF == 0 {
        0
    } else {
        t.ta0
    };
    r | g << 8 | b << 16 | a << 24
}

/// The CLUT buffer (gs.c keeps a 32-bit and a 16-bit table side by side).
#[derive(Clone)]
pub struct Clut {
    pub c32: [u32; 256],
    pub c16: [u16; 512],
}

impl Default for Clut {
    fn default() -> Self {
        Clut {
            c32: [0; 256],
            c16: [0; 512],
        }
    }
}

/// One texel (gs.c's texel).
#[inline]
pub fn texel(mem: &LocalMem, clut: &Clut, t: &TexCtx, u: i32, v: i32) -> u32 {
    match t.psm {
        psm::CT32 | psm::Z32 => mem.rd(t.psm, t.tbp, t.tbw, u, v),
        psm::CT24 | psm::Z24 => {
            let c = mem.rd(t.psm, t.tbp, t.tbw, u, v);
            c | if t.aem != 0 && c == 0 { 0 } else { t.ta0 << 24 }
        }
        psm::CT16 | psm::CT16S | psm::Z16 | psm::Z16S => expand16(mem.rd(t.psm, t.tbp, t.tbw, u, v), t),
        _ => {
            let mut i = mem.rd(t.psm, t.tbp, t.tbw, u, v);
            if psm::is_4bit(t.psm) {
                i += ((t.cpsm >> 8) & 31) * 16; // CSA folded into the index (load_clut)
            }
            if t.cpsm & 0xFF == 0 {
                clut.c32[(i & 255) as usize]
            } else {
                expand16(clut.c16[(i & 511) as usize] as u32, t)
            }
        }
    }
}

/// The whole texture decoded (gs.c's tex_decode, without its cache).
pub fn decode(mem: &LocalMem, clut: &Clut, t: &TexCtx) -> Vec<u32> {
    let (w, h) = (t.width() as i32, t.height() as i32);
    let mut px = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            px.push(texel(mem, clut, t, x, y));
        }
    }
    px
}

/// The blocks a texture reads (stepping 8 texels, as gs.c's tex_gensum).
pub fn blocks(t: &TexCtx) -> Vec<u32> {
    let (w, h) = (t.width() as i32, t.height() as i32);
    let mut out = Vec::new();
    let mut last = u32::MAX;
    let mut y = 0;
    while y < h {
        let mut x = 0;
        while x < w {
            let b = LocalMem::block_of(t.psm, t.tbp, t.tbw, x, y);
            if b != last {
                out.push(b);
            }
            last = b;
            x += 8;
        }
        y += 8;
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// gs.c's ffloor: a float's floor as an int, through the truncating cast.
#[inline]
pub fn ffloor(x: f32) -> i32 {
    let i = x as i32;
    i - (x < i as f32) as i32
}

/// A coordinate through a wrap mode (gs.c's wrap: REPEAT, CLAMP, REGION_CLAMP kept inside the
/// 2^n texture, REGION_REPEAT).
#[inline]
pub fn wrap(x: i32, size: i32, mode: u32, mn: u32, mx: u32) -> i32 {
    match mode {
        0 => x & (size - 1),
        1 => x.clamp(0, size - 1),
        2 => {
            let c = if x < mn as i32 {
                mn as i32
            } else if x > mx as i32 {
                mx as i32
            } else {
                x
            };
            c & (size - 1)
        }
        _ => ((((x as u32) & mn) | mx) as i32) & (size - 1),
    }
}

/// One sample at texel coordinates (u, v) (gs.c's sample).
pub fn sample(t: &TexCtx, px: &[u32], u: f32, v: f32) -> u32 {
    let (w, h) = (t.width() as i32, t.height() as i32);
    if !t.linear {
        let iu = ffloor(u);
        let iv = ffloor(v);
        return px[(wrap(iv, h, t.wmt, t.minv, t.maxv) * w + wrap(iu, w, t.wms, t.minu, t.maxu)) as usize];
    }
    let fu = u - 0.5f32;
    let fv = v - 0.5f32;
    let u0 = ffloor(fu);
    let v0 = ffloor(fv);
    let a = ((fu - u0 as f32) * 256f32) as i32;
    let b = ((fv - v0 as f32) * 256f32) as i32;
    let x0 = wrap(u0, w, t.wms, t.minu, t.maxu);
    let x1 = wrap(u0 + 1, w, t.wms, t.minu, t.maxu);
    let y0 = wrap(v0, h, t.wmt, t.minv, t.maxv) * w;
    let y1 = wrap(v0 + 1, h, t.wmt, t.minv, t.maxv) * w;
    let (c00, c10, c01, c11) = (
        px[(y0 + x0) as usize],
        px[(y0 + x1) as usize],
        px[(y1 + x0) as usize],
        px[(y1 + x1) as usize],
    );
    let mut out = 0u32;
    let mut k = 0;
    while k < 32 {
        let p00 = ((c00 >> k) & 255) as i32;
        let p10 = ((c10 >> k) & 255) as i32;
        let p01 = ((c01 >> k) & 255) as i32;
        let p11 = ((c11 >> k) & 255) as i32;
        let top = p00 * (256 - a) + p10 * a;
        let bot = p01 * (256 - a) + p11 * a;
        out |= ((((top * (256 - b) + bot * b) >> 16) & 255) as u32) << k;
        k += 8;
    }
    out
}
