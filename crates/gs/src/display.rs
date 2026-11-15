//! The displayed frame as frames.c reads it out of GS memory at a VBlank: the circuit PMODE
//! enables (2 over 1), its DISPFB/DISPLAY, the width divided by MAGH, the height halved when
//! interlaced and over 512 lines, the buffer's width by 448 when DISPLAY is unset, at most 1024
//! either way.

use crate::mem::LocalMem;
use crate::record::Priv;

/// Where the displayed picture is in GS memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayRect {
    /// base in blocks (DISPFB's FBP x 32), width in 64s, format
    pub fbp: u32,
    pub fbw: u32,
    pub psm: u32,
    pub dbx: u32,
    pub dby: u32,
    pub w: u32,
    pub h: u32,
}

/// The rectangle frames.c reads, or None when PMODE enables neither circuit.
pub fn rect(p: &Priv) -> Option<DisplayRect> {
    let pmode = p.0[Priv::PMODE];
    let en = if pmode & 2 != 0 {
        2
    } else if pmode & 1 != 0 {
        1
    } else {
        return None;
    };
    let dispfb = p.0[if en == 2 { Priv::DISPFB2 } else { Priv::DISPFB1 }];
    let display = p.0[if en == 2 { Priv::DISPLAY2 } else { Priv::DISPLAY1 }];
    let fbp = (dispfb & 0x1FF) as u32 * 32;
    let fbw = ((dispfb >> 9) & 0x3F) as u32;
    let psm = ((dispfb >> 15) & 0x1F) as u32;
    let dbx = ((dispfb >> 32) & 0x7FF) as u32;
    let dby = ((dispfb >> 43) & 0x7FF) as u32;
    let magh = ((display >> 23) & 15) as u32 + 1;
    let mut w = (((display >> 32) & 0xFFF) as u32 + 1) / magh;
    let mut h = ((display >> 44) & 0x7FF) as u32 + 1;
    if p.0[Priv::SMODE2] & 1 != 0 && h > 512 {
        h /= 2;
    }
    if display >> 32 == 0 {
        w = fbw * 64;
        h = 448;
    }
    Some(DisplayRect {
        fbp,
        fbw,
        psm,
        dbx,
        dby,
        w: w.min(1024),
        h: h.min(1024),
    })
}

/// The frame as RGB bytes (frames.c's PPM body).
pub fn read_rgb(mem: &LocalMem, r: &DisplayRect) -> Vec<u8> {
    let mut out = Vec::with_capacity((r.w * r.h * 3) as usize);
    for y in 0..r.h {
        for x in 0..r.w {
            let p = mem.read_pixel(r.psm, r.fbp, r.fbw, (r.dbx + x) as i32, (r.dby + y) as i32);
            out.extend_from_slice(&[p as u8, (p >> 8) as u8, (p >> 16) as u8]);
        }
    }
    out
}
