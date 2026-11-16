//! The menu's images (`ztwod/c2dbitmap.cpp` C2DBitmap) and the texture relocator that loads their
//! textures (`zui/zui.cpp` CDblBufTextureRelocator).
//!
//! **The relocator.** Three GS buffers over texture memory ("Reloc0" 0-0.4, "Reloc1" 0.4-0.8,
//! "Reloc2" 0.8-1: `Init`'s `doAddBuffer`s). Before an image's packet (`PreGetSprPacket`) its
//! texture goes into buffer 2 -- or, bigger than texture memory less a megabyte, into the buffer to
//! fill (0 or 1, toggled) -- unless it is one of the three buffers' last: the buffer's list is the
//! handle (and its palette), `Load(true)` hooks it up (no library), builds the chain, rewrites the
//! selects and sends it on the GIF channel at once (PATH3), then the list is cleared.
//!
//! **The image.** A packet in the scratchpad: the texture's DMA reference (its select, FLUSH and
//! DIRECT), a cnt tag DIRECT of 7, a PACKED GIF tag of two loops (ST, RGBAQ, XYZ2: regs 0x512) under
//! the image's PRIM word (a sprite), then each corner: its ST as stored (0.01/-0.01 and 0.99/-0.99
//! by default), its colour converted (`FTOI0`), its place in the window (`FTOI4`) at the 2D depth.

use crate::string::Screen;
use gamez::world::Assets;
use pkt::spr::{Ptr, Q, Spr, Word};
use texmgr::{Chain, Refused, TexId, TexManager};

/// `CDblBufTextureRelocator`.
#[derive(Clone, Debug, PartialEq)]
pub struct Reloc {
    pub fill: usize,
    pub bufs: [usize; 3],
    pub last: [Option<TexId>; 3],
}

/// What a `PreGetSprPacket` loaded: the buffer and its chain as `Load(true)` sent it.
#[derive(Clone, Debug, PartialEq)]
pub struct Loaded {
    pub buffer: usize,
    pub chain: Chain,
}

impl Reloc {
    /// `Init`: the three buffers added to the manager.
    pub fn init(tm: &mut TexManager) -> Reloc {
        let b0 = tm.add_buffer("Reloc0".into(), 0.0, 0.4) as usize;
        let b1 = tm.add_buffer("Reloc1".into(), 0.4, 0.8) as usize;
        let b2 = tm.add_buffer("Reloc2".into(), 0.8, 1.0) as usize;
        Reloc {
            fill: 0,
            bufs: [b0, b1, b2],
            last: [None; 3],
        }
    }

    /// `PreGetSprPacket(tex)`: the load, if any (index 0-2 and its chain).
    pub fn pre_get(&mut self, tm: &mut TexManager, assets: &Assets, tex: Option<TexId>) -> Result<Option<(usize, Loaded)>, Refused> {
        let Some(t) = tex else { return Ok(None) };
        if self.last.contains(&Some(t)) {
            return Ok(None);
        }
        let (l, i) = tm.tex[t].lib.ok_or(Refused("a relocated texture of no library"))?;
        let bits = assets.libs[l].texdata[i].texel_bits as u32;
        let size = (tm.tex[t].height as u32 * tm.tex[t].width as u32 * bits) / 8;
        let mut idx = 2;
        if size > (tm.end - tm.base).wrapping_mul(256).wrapping_sub(0x100000) {
            idx = self.fill;
            self.fill = (idx == 0) as usize;
        }
        let b = self.bufs[idx];
        tm.add_dyn_tex(b, t);
        // Load(true): Hookup(m_assetLib -- none), MakeChain, UpdateTextureSelects, the send
        tm.hookup(b, None)?;
        let chain = tm.load(b).cloned().ok_or(Refused("an empty relocation buffer"))?;
        tm.update_selects(b)?;
        self.last[idx] = Some(t);
        tm.clear_list(b);
        Ok(Some((idx, Loaded { buffer: b, chain })))
    }
}

/// A `C2DBitmap`.
#[derive(Clone, Debug, PartialEq)]
pub struct Bitmap {
    pub tex: Option<TexId>,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub prim: u32,
    pub trans: bool,
    pub rgb: [[f32; 4]; 2],
    pub uv: [[f32; 4]; 2],
}

impl Default for Bitmap {
    /// The constructor: unplaced, the default ST, grey (128) and opaque -- `SetTrans(128)` leaves the
    /// image transparent whatever (its two tests end in the second's) -- then `MakePrim(6)`: a
    /// textured, blended sprite (0x56).
    fn default() -> Self {
        Bitmap {
            tex: None,
            x: 0,
            y: 0,
            w: 0,
            h: 0,
            prim: 6 | 0x10 | 0x40,
            trans: true,
            rgb: [[128.0, 128.0, 128.0, 128.0]; 2],
            uv: [[0.01, -0.01, 0.0, 0.0], [0.99, -0.99, 1.0, 0.0]],
        }
    }
}

/// The port's `ftoi` (platform/vu0.c, VU0's FTOI0): saturating, NaN 0, toward zero.
fn ftoi(f: f32) -> i32 {
    if f.is_nan() { 0 } else { f as i32 }
}

impl Bitmap {
    /// `Load(x1, y1, x2, y2, tex)`.
    pub fn load(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, tex: Option<TexId>) {
        self.tex = tex;
        self.x = x1 as i32;
        self.y = y1 as i32;
        self.w = (x2 as i32).wrapping_sub(x1 as i32);
        self.h = (y2 as i32).wrapping_sub(y1 as i32);
    }

    pub fn set_color(&mut self, r: f32, g: f32, b: f32) {
        for row in &mut self.rgb {
            row[0] = r;
            row[1] = g;
            row[2] = b;
        }
    }

    /// `SetTrans`: both alphas; the blending kept on (an opaque 128 drops it, the next test puts it
    /// back).
    pub fn set_trans(&mut self, a: f32) {
        self.rgb[0][3] = a;
        self.rgb[1][3] = a;
        if self.trans && a == 128.0 {
            self.trans = false;
            if self.prim & 0x40 != 0 {
                self.prim ^= 0x40;
            }
        }
        if !self.trans {
            self.trans = true;
            self.prim |= 0x40;
        }
    }

    /// `MakePacket(cam, mgr, 0)` (no matrix: the 2D depth `max_z`) after the relocator's
    /// `PreGetSprPacket`; the kick into `spr`. `select_qwc` the texture's select length (its
    /// reference's count), `tex_ref` the pointer the reference names.
    pub fn make_packet(&self, spr: &mut Spr, scr: &Screen, max_z: f32, select_qwc: Option<u32>) {
        self.make_packet_m(spr, scr, max_z, None, select_qwc)
    }

    /// `MakePacket(cam, mgr, &m)` (`Draw(m, mgr)`): the corners through the matrix (`Transform`,
    /// their depth the matrix's); without one at the 2D depth `max_z`.
    pub fn make_packet_m(&self, spr: &mut Spr, scr: &Screen, max_z: f32, m: Option<&pkt::vu0::M44>, select_qwc: Option<u32>) {
        let p0 = spr.get_packet(false);
        let mut p = p0;
        if let (Some(t), Some(n)) = (self.tex, select_qwc) {
            let q: Q = [
                Word::V(n | 0x3000_0000),
                Word::P(Ptr::TexBlock { tex: t as u32, off: 16 }),
                Word::V(0x1100_0000),
                Word::V(n | 0x5000_0000),
            ];
            spr.set(p, q);
            p += 1;
        }
        spr.set(p, pkt::spr::q([0x1000_0007, 0, 0, 0x5000_0007]));
        p += 1;
        let tag = 0x3000_4000_0000_8002u64 | (self.prim as u64) << 47;
        spr.set(p, pkt::spr::q([tag as u32, (tag >> 32) as u32, 0x512, 0]));
        p += 1;
        let (a, b) = (
            [self.x as f32, self.y as f32],
            [self.x.wrapping_add(self.w) as f32, self.y.wrapping_add(self.h) as f32],
        );
        let (a, b) = match m {
            Some(m) => (
                pkt::vu0::transform3(m, &[a[0], a[1], 0.0]),
                pkt::vu0::transform3(m, &[b[0], b[1], 0.0]),
            ),
            None => ([a[0], a[1], max_z], [b[0], b[1], max_z]),
        };
        // one `v` for both corners: its z is set from a's alone (b's stays a's)
        for (c, k) in [a, b].iter().zip(0..2) {
            let v = [scr.topx + c[0] * scr.xpixel, scr.topy + c[1] * scr.ypixel, a[2], 1.0];
            spr.set(p, pkt::spr::qf(self.uv[k]));
            spr.set(p + 1, self.rgb[k].map(|x| Word::V(ftoi(x) as u32)));
            spr.set(p + 2, v.map(|x| Word::V(ftoi(x * 16.0) as u32)));
            p += 3;
        }
        spr.fifo_kick(p0, p - p0);
    }
}
