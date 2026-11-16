//! The GS environment the engine sets around a world's frame -- zvid_init.cpp's packets and
//! zVid_Swap, RenderWorld's fog colour -- each packet read out of the decrypted OVL1 image (they
//! are static data there) and patched where the code patches it. Nothing here is invented: each
//! value names the decomp line it comes from.
//!
//! - start-up (`func_003B1180`, zSysInit's): the packet pointers set -- the frame restore's FBP
//!   halfword (`data_004A43B4` = 0x3E09B0), its XYOFFSET y halfword (`data_004A43B8` = 0x3E09C4),
//!   the clear colour (`zvid_clearColor` = 0x3E0A30) -- and `initcode` (0x3E0880, 16 quadwords:
//!   PRMODECONT, COLCLAMP, FOGCOL, DTHE, TEXA, TEX1, ALPHA, FBA, TEST, CLAMP, ZBUF, SCISSOR,
//!   FRAME, XYOFFSET) sent by `zvid_KickPacket(.., fifo false)`: sceDmaSendN on the GIF channel,
//!   PATH3. `zVid_Init`: renderBuf 140, displayBuf 0, framePsm 0 (renderBuf2 280 is the Z buffer,
//!   initcode's ZBUF 0x118).
//! - each frame, `CPipe::RenderWorld`: the camera's fog colour times 255 through `func_003B5A10`
//!   (times `CVisual::m_lensScale.xyz`, plus its w), truncated to int; `SetGSReg(61 FOGCOL)` as a
//!   FIFO packet (FLUSH, DIRECT 2: PATH2) and `zVid_ClearColor` into the restore packet's RGBAQ.
//! - `zVid_Swap(flip, restore)`: with flip, renderBuf and displayBuf swapped, SMODE2 =
//!   interlace | ffmode << 1, DISPFB1/2 = displayBuf | 0x1400 | framePsm << 15, DISPLAY2 =
//!   `sceGsSetDefDBuff`'s disp[1].display (the mode offsets 0 for NTSC), and with the fade's alpha
//!   255 and `pcrtcDo` 0, PMODE = 0x62. With restore (swapMode 0): the FBP halfword = renderBuf,
//!   the y halfword = 0x7200, `framecode`'s first 8 quadwords sent through the FIFO (a `ref` with
//!   FLUSHA, DIRECT 8: PATH2), then (`flag91`, which zVid_Init sets) its next 7: the clear sprite
//!   in the clear colour over the whole 640x448, ZTST always.
//!
//! The display: the loader's `sceGsResetGraph(0, 1, 2, 0)` (NTSC, interlaced, field mode) and
//! zvid_SetVideoMode's same values make sceGsSetDefDispEnv's NTSC interlaced arm: MAGH
//! (640 + 2559) / 640 = 4, DX 636, DY 50, DW 4 * 640 - 1, DH 448 - 1 (field mode: h - 1).

use crate::vu1init::Guest;
use gs::record::Priv;
use overlay::Overlays;

/// r0001 OVL1 `initcode` (decomp/data.txt).
pub const INITCODE: u32 = 0x003E_0880;
/// r0001 OVL1 `framecode`: 8 quadwords of set-up, then the 7 of the clear sprite.
pub const FRAMECODE: u32 = 0x003E_0980;
/// func_003B1180's pointers into framecode.
pub const FRAME_FBP: u32 = 0x003E_09B0;
pub const FRAME_OFY: u32 = 0x003E_09C4;
pub const CLEAR_COLOR: u32 = 0x003E_0A30;
/// r0001 OVL1 `data_003E0C40`: the post effect's 31-quadword packet (func_003B0D70's): a GIF tag
/// of 30 A+D pairs -- the frame copied as a texture into a half-size buffer at FBP 0x118 (the Z
/// buffer's pages), then that buffer drawn back over the frame through the ALPHA word.
pub const POSTCODE: u32 = 0x003E_0C40;

/// zVid's state as zVid_Init leaves it and zVid_Swap moves it.
#[derive(Clone, Debug)]
pub struct ZVid {
    pub render_buf: u32,
    pub display_buf: u32,
    pub frame_psm: u32,
    /// `framecode` as it stands (patched in place, as the game patches it uncached).
    pub framecode: Vec<[u32; 4]>,
    pub initcode: Vec<[u32; 4]>,
    /// `data_003E0C40` as it stands (func_003B0E50 / 0E30 / 0D70 patch it uncached).
    pub postcode: Vec<[u32; 4]>,
    pub privr: Priv,
}

/// sceGsSetDefDispEnv's DISPLAY for the NTSC interlaced arm (gp->sceGsOutMode 2,
/// sceGsInterMode 1, sceGsFFMode 0), w 640, h 448, dx = dy = 0, no ROM offsets (the port's
/// `_GetGsDxDyOffset` gives none, as the models the call skips).
pub fn display_ntsc_interlaced(w: u64, h: u64, ffmode: bool) -> u64 {
    let magh = (w + 2559) / w;
    let dh = if ffmode { h * 2 - 1 } else { h - 1 };
    (636 & 0xFFF) | ((50 & 0xFFF) << 12) | ((magh - 1) << 23) | ((magh * w - 1) << 32) | (dh << 44)
}

fn read_qws(g: &Guest, at: u32, n: u32) -> Option<Vec<[u32; 4]>> {
    (0..n).map(|k| g.qw(at + 16 * k)).collect()
}

fn set_u16(code: &mut [[u32; 4]], base: u32, at: u32, v: u16) {
    let off = (at - base) as usize;
    let (q, w, half) = (off / 16, (off % 16) / 4, (off % 4) / 2);
    let x = &mut code[q][w];
    *x = if half == 0 {
        (*x & 0xFFFF_0000) | v as u32
    } else {
        (*x & 0xFFFF) | (v as u32) << 16
    };
}

impl ZVid {
    /// zVid_Init's values and the two packets out of the image. `None` if the image lacks them.
    pub fn new(ovl: &Overlays) -> Option<ZVid> {
        let g = Guest { ovl };
        let mut privr = Priv::default();
        // zvid_SetVideoMode (NTSC): data_004A43C8 interlace 1, data_004A43CC ffmode 0
        privr.0[Priv::SMODE2] = 1;
        Some(ZVid {
            render_buf: 140,
            display_buf: 0,
            frame_psm: 0,
            framecode: read_qws(&g, FRAMECODE, 15)?,
            initcode: read_qws(&g, INITCODE, 16)?,
            postcode: read_qws(&g, POSTCODE, 31)?,
            privr,
        })
    }

    /// initcode, as func_003B1180 sends it (PATH3).
    pub fn init_packet(&self) -> Vec<u32> {
        self.initcode.iter().flatten().copied().collect()
    }

    /// `zVid_ClearColor(rgb)`: the packed RGBAQ (alpha 0x80, Q 1.0) into the restore packet.
    pub fn clear_color(&mut self, rgb: [u32; 3]) {
        let q = ((CLEAR_COLOR - FRAMECODE) / 16) as usize;
        let v = rgb[0] as u64 | (rgb[1] as u64) << 8 | (rgb[2] as u64) << 16 | 0x80 << 24 | 0x3F80_0000 << 32;
        self.framecode[q][0] = v as u32;
        self.framecode[q][1] = (v >> 32) as u32;
    }

    /// zVid_Swap(flip, restore) as a mission frame takes it (syncMode NTSC, swapMode 0, the fade
    /// alpha 255, pcrtcDo 0, flag91 on): the privileged registers written, and with restore the
    /// VIF1 words of the FIFO kicks that send the restore packet (each a `ref` the DMAC reads:
    /// its upper half FLUSHA + DIRECT n, then the n quadwords).
    pub fn swap(&mut self, flip: bool, restore: bool) -> Vec<u32> {
        if flip {
            std::mem::swap(&mut self.render_buf, &mut self.display_buf);
            let p = &mut self.privr.0;
            p[Priv::SMODE2] = 1; // data_004A43C8 | data_004A43CC << 1
            let fb = self.display_buf as u64 | 0x1400 | (self.frame_psm as u64) << 15;
            p[Priv::DISPFB1] = fb;
            p[Priv::DISPFB2] = fb;
            p[Priv::DISPLAY2] = display_ntsc_interlaced(640, 448, false);
            p[Priv::PMODE] = 0x62;
        }
        let mut out = Vec::new();
        if restore {
            set_u16(&mut self.framecode, FRAMECODE, FRAME_FBP, self.render_buf as u16);
            set_u16(&mut self.framecode, FRAMECODE, FRAME_OFY, 0x7200);
            for (from, n) in [(0usize, 8u32), (8, 7)] {
                out.extend([0x1300_0000, 0x5000_0000 | n]);
                out.extend(self.framecode[from..from + n as usize].iter().flatten());
            }
        }
        out
    }
}

impl ZVid {
    /// func_0033B5B0 / func_0033B570's body for one of the pipe's colours (mode `n`, `rgba`,
    /// the ALPHA word `reg`): func_003B0E50(rgba) into quadword 25 (RGBAQ), func_003B0E30(reg)
    /// into 23 (ALPHA), then func_003B0D70(n): quadword 10 the frame as a texture (TEX0: TBP
    /// renderBuf << 5, TBW 10, PSM 0, TW/TH 10/9, TCC, TFX decal), 18 the FRAME back (renderBuf, FBW
    /// 10), and the packet sent n times through `zvid_KickPacket(.., fifo, copy)`: each a `cnt`
    /// with FLUSHA, DIRECT 31. Nothing when n is 0 (the caller's test).
    pub fn post_effect(&mut self, n: u32, rgba: u32, reg: u64) -> Vec<u32> {
        let mut out = Vec::new();
        if n == 0 {
            return out;
        }
        let set = |code: &mut Vec<[u32; 4]>, q: usize, v: u64| {
            code[q][0] = v as u32;
            code[q][1] = (v >> 32) as u32;
        };
        set(&mut self.postcode, 25, rgba as u64);
        set(&mut self.postcode, 23, reg);
        let tex0 = ((self.render_buf as u64) << 5) | (0xA802u64 << 16 | 0x8000 | 6 << 32);
        set(&mut self.postcode, 10, tex0);
        set(&mut self.postcode, 18, self.render_buf as u64 | 0xA0000);
        for _ in 0..n {
            out.extend([0x1300_0000, 0x5000_0000 | 31]);
            out.extend(self.postcode.iter().flatten());
        }
        out
    }
}

/// SetGSReg(reg, data) as the VIF1 words its FIFO packet makes: the cnt tag's upper half (FLUSH,
/// DIRECT 2), the A+D GIF tag (NLOOP 1, EOP), the pair.
pub fn set_gs_reg(reg: u32, data: u64) -> Vec<u32> {
    vec![
        0x1100_0000,
        0x5000_0002,
        0x0000_8001,
        0x1000_0000,
        0xE,
        0,
        data as u32,
        (data >> 32) as u32,
        reg,
        0,
    ]
}

/// RenderWorld's fog colour: the camera's (directional if enabled) times 255, through
/// func_003B5A10 (xyz times the lens scale's xyz, plus its w), each truncated by `(int)`.
pub fn fog_rgb(fog: [f32; 4], lens: [f32; 4]) -> [u32; 3] {
    let mut f = [fog[0] * 255.0, fog[1] * 255.0, fog[2] * 255.0];
    for k in 0..3 {
        f[k] = f[k] * lens[k];
        f[k] = f[k] + lens[3];
    }
    f.map(|x| x as i32 as u32)
}
