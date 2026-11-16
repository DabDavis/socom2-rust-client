//! A string's packets (`ztwod/c2dstring.cpp`): `C2DString::Load` (the position, the text, the
//! font), and `MakePacket` -- a layout cursor walking the text glyph by glyph and piece by piece
//! (`C2DStringCursor`: newlines, `#B` brightness toggles, the font's drop shadow drawn first as a
//! piece of its own) feeding a packet writer (`C2DStringPacket::Write`): per font texture a
//! scratchpad packet of the texture's DMA reference (its GIF select), a cnt tag DIRECT to the GIF,
//! a PACKED GIF tag (RGBAQ, UV, XYZ2 under the sprite PRIM) and two loops per piece, kicked through
//! the relocator (`TakeDrawPacket` = `zSysFifoKick`).
//!
//! The writer leaves words of each quadword unwritten (UV's upper pair, the first corner's Z and
//! ADC, the halves above X and Y, the cnt tag's address): the scratchpad's history, which the
//! [`pkt::spr::Spr`] the packets are built in carries.

use crate::font::{Font, FontTex, Glyph};
use pkt::spr::{Ptr, Q, Spr, Word, q};

/// The screen as `C2D::Init` set it (C2D's statics), and c2dstring.cpp's two row offsets
/// (`s_yoffset0`/`s_yoffset1`: 0 but for the HUD, which sets and resets them).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub topx: f32,
    pub topy: f32,
    pub xpixel: f32,
    pub ypixel: f32,
    pub yoffset: [f32; 2],
}

/// The state c2dstring.cpp keeps across strings: the PRIM word (`s_prim`: 0x11E, a transparent
/// string's flush ORs alpha blending into it for good).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Statics {
    pub prim: u32,
}

impl Default for Statics {
    fn default() -> Self {
        Statics { prim: 0x11E }
    }
}

/// A `C2DString` as MakePacket reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct Str {
    pub text: Vec<u8>,
    pub posx: f32,
    pub posy: f32,
    pub scale: f32,
    /// `m_socom2_78`: the second scale (1).
    pub scale2: f32,
    /// `m_socom2_7c`, `m_socom2_80`: added to the position.
    pub off: [f32; 2],
    pub color: [f32; 4],
    pub centered: bool,
    /// `m_socom2_6a`: right-aligned.
    pub right: bool,
    /// `m_isTrans` (the constructor sets it).
    pub trans: bool,
    /// `m_socom2_8c`: starts bright.
    pub bright: bool,
    pub first_char: usize,
    /// What the string's `GetSpacing` slot answers -- a newline's step down: C2DString's own is
    /// 0.0 (OVL1 0x1FE1A0, the decomp's automatched draft); CRenderableString overrides it with its
    /// height (+0xBC, the UI's strings).
    pub spacing: f32,
    /// `m_length`, `m_numLines`, `m_shortLength`, `m_charwidth` as the calls leave them (`None`:
    /// the constructor leaves them unset).
    pub length: Option<f32>,
    pub num_lines: Option<i32>,
    pub short_length: Option<i32>,
    pub charwidth: Option<f32>,
}

impl Default for Str {
    /// The constructor: white, opaque (128), scale 1, transparent.
    fn default() -> Self {
        Str {
            text: vec![],
            posx: 0.0,
            posy: 0.0,
            scale: 1.0,
            scale2: 1.0,
            off: [0.0; 2],
            color: [255.0, 255.0, 255.0, 128.0],
            centered: false,
            right: false,
            trans: true,
            bright: false,
            first_char: 0,
            spacing: 0.0,
            length: None,
            num_lines: None,
            short_length: None,
            charwidth: None,
        }
    }
}

/// `UTF8CharLen`.
pub fn utf8_len(s: &[u8], at: usize) -> usize {
    let c = |i: usize| s.get(at + i).copied().unwrap_or(0);
    if c(0) < 0xC0 {
        1
    } else if c(0) < 0xE0 {
        2
    } else if c(1) != 0 {
        3
    } else {
        1
    }
}

/// `UTF8GetChar`.
pub fn utf8_char(s: &[u8], at: usize) -> u16 {
    let c = |i: usize| s.get(at + i).copied().unwrap_or(0);
    let (c0, c1) = (c(0) as u16, c(1));
    if c0 < 0xC0 {
        return c0;
    }
    if c0 < 0xE0 {
        return (c1 as u16).wrapping_add((c0 - 0xC0) << 6).wrapping_sub(0x80);
    }
    if c1 != 0 {
        let ch = ((c0 - 0xE0) << 12).wrapping_add(((c1 as u16).wrapping_sub(0x80)) << 6);
        return ch.wrapping_add((c(2) as u16).wrapping_sub(0x80));
    }
    c0
}

impl Str {
    /// `Load(scale, s, font, x, y, false)`: the scale; the position as ints; the text (untranslated);
    /// the font (an opaque string takes its opacity); the characters' mean width.
    pub fn load(scale: f32, text: &[u8], font: &Font, x: f32, y: f32) -> Str {
        let mut s = Str { scale, ..Str::default() };
        s.posx = x as i32 as f32;
        s.posy = y as i32 as f32;
        s.text = text.to_vec();
        if s.color[3] == 128.0 {
            s.color[3] = 128.0 * font.opacity;
        }
        s.charwidth = Some(s.scale * font.avg_width * s.scale2 * font.scale_factor);
        s
    }

    /// `GetFullScale`.
    pub fn full_scale(&self, font: &Font) -> f32 {
        self.scale * self.scale2 * font.scale_factor
    }

    /// `GetCharWidth`: the glyph's width less one at the full scale, rounded, and the padding.
    pub fn char_width(&self, font: &Font, c: u16) -> i32 {
        let Some(g) = font.glyph(c) else { return 0 };
        let w = (g.width() - 1) as f32;
        let px = (w * (self.scale * self.scale2 * font.scale_factor) + 0.5) as i32;
        px.wrapping_add(font.xpadding as i32)
    }

    /// `UpdatePos`: the lines counted and the length measured.
    pub fn update_pos(&mut self, font: &Font) {
        let mut short = 0i32;
        let mut length = 0.0f32;
        let mut lines = 0;
        let scale = self.scale * self.scale2 * font.scale_factor;
        let n = self.text.len();
        let mut i = 0;
        while i < n {
            let c = self.text[i];
            if c == b'\n' {
                lines += 1;
                i += 1;
                length += short as f32;
                short = 0;
                continue;
            }
            if short == 0 && c == b' ' && lines != 0 {
                i += 1;
                continue;
            }
            let code = utf8_char(&self.text, i);
            i += utf8_len(&self.text, i);
            let Some(g) = font.glyph(code) else { continue };
            short = (short as f32 + (0.5 + scale * (g.width() - 1) as f32)) as i32;
            short = short.wrapping_add(font.xpadding as i32);
        }
        length += short as f32;
        self.short_length = Some(short);
        self.length = Some(length);
        self.num_lines = Some(lines);
    }
}

/// Why a string's packets are not made here (nothing refuses yet: a newline steps by
/// [`Str::spacing`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {}

struct Cursor<'a> {
    font: &'a Font,
    x: f32,
    y: f32,
    p: usize,
    glyph: Option<&'a Glyph>,
    piece: usize,
    color_set: bool,
    bright: bool,
    color: [i32; 4],
}

/// The bright alpha's scale (`s_brightalpha`).
const BRIGHT: f32 = 1.5;

impl<'a> Cursor<'a> {
    fn at(&self, s: &Str, i: usize) -> u8 {
        s.text.get(i).copied().unwrap_or(0)
    }

    /// `SetPiece`: a glyph without a colour of its own under a font with a drop shadow takes the
    /// shadow's colour, its alpha the string's capped at the shadow's opacity.
    fn set_piece(&mut self, s: &Str) {
        let g = self.glyph.unwrap();
        if self.font.shadow && !g.colored {
            self.color_set = true;
            self.color[0] = self.font.shadow_color[0] as i32;
            self.color[1] = self.font.shadow_color[1] as i32;
            self.color[2] = self.font.shadow_color[2] as i32;
            let cap = (128.0f32 * self.font.shadow_opacity) as i32 as f32;
            let alpha = s.color[3];
            self.color[3] = (if cap < alpha { cap } else { alpha }) as i32;
        }
    }

    fn string_color(&mut self, s: &Str) {
        self.color[0] = s.color[0] as i32;
        self.color[1] = s.color[1] as i32;
        self.color[2] = s.color[2] as i32;
        self.color[3] = if self.bright {
            (BRIGHT * s.color[3]) as i32
        } else {
            s.color[3] as i32
        };
    }

    /// `SeekGlyph`.
    fn seek(&mut self, s: &Str) -> Result<(), Refused> {
        while self.at(s, self.p) != 0 {
            if self.at(s, self.p) == b'\n' {
                self.x = (s.posx + s.off[0]) as i32 as f32;
                let spacing = s.spacing as i32;
                self.y += spacing as f32;
                self.p += 1;
                if self.at(s, self.p) == b' ' {
                    self.p += 1;
                }
                continue;
            }
            while self.at(s, self.p) == b'#' && self.at(s, self.p + 1) == b'B' {
                self.p += 2;
                self.bright = !self.bright;
                if self.at(s, self.p) == 0 {
                    return Ok(());
                }
            }
            let code = utf8_char(&s.text, self.p);
            self.glyph = self.font.glyph(code);
            if let Some(g) = self.glyph
                && !g.pieces.is_empty()
            {
                self.piece = 0;
                self.set_piece(s);
                break;
            }
            self.p += utf8_len(&s.text, self.p);
        }
        Ok(())
    }

    /// `Advance`.
    fn advance(&mut self, s: &Str) -> Result<(), Refused> {
        if self.color_set {
            self.color_set = false;
            self.string_color(s);
        } else if self.piece + 1 < self.glyph.unwrap().pieces.len() {
            self.piece += 1;
            self.set_piece(s);
        } else {
            let p = self.p;
            self.p += utf8_len(&s.text, p);
            if self.at(s, self.p) == b'#' && self.at(s, self.p + 1) == b'B' {
                self.p += 1;
                self.bright = !self.bright;
                if self.at(s, self.p) != 0 {
                    return self.advance(s);
                }
                return Ok(());
            }
            self.x += s.char_width(self.font, utf8_char(&s.text, p)) as f32;
            self.seek(s)?;
        }
        Ok(())
    }
}

/// A font texture's DMA reference as `GetTextureSelectBlock_ver2` built it: a ref of the select's
/// quadwords at the select (the font's `tex`-th texture: [`Ptr::TexBlock`] with `tex` the font
/// texture's index and the offset 16, past the head), FLUSH, DIRECT of as many.
pub fn dma_ref(tex: usize, t: &FontTex) -> Q {
    let n = t.select_qwc as u32;
    [
        Word::V(n | 0x3000_0000),
        Word::P(Ptr::TexBlock { tex: tex as u32, off: 16 }),
        Word::V(0x1100_0000),
        Word::V(n | 0x5000_0000),
    ]
}

fn set_half(spr: &mut Spr, at: u32, half: usize, v: u16) {
    let w = half / 2;
    let old = spr.word(at, w).v().unwrap_or(0);
    let shift = 16 * (half % 2);
    spr.set_word(at, w, Word::V(old & !(0xFFFF << shift) | (v as u32) << shift));
}

struct Packet {
    depth: u32,
    trans: bool,
    start: Option<u32>,
    tag: u32,
    limit: u32,
    end: u32,
    count: u32,
    texture: i32,
}

impl Packet {
    fn flush(&mut self, spr: &mut Spr, st: &mut Statics) {
        let start = self.start.unwrap();
        let qwc = self.end - (self.tag + 1);
        spr.set_word(self.tag, 0, Word::V(qwc | 0x1000_0000));
        spr.set_word(self.tag, 2, Word::V(0));
        spr.set_word(self.tag, 3, Word::V(qwc | 0x5000_0000));
        if self.trans {
            st.prim |= 0x40;
        }
        let tag = self.count as u64 | 0x4000_0000_8000 | (st.prim as u64) << 47 | 0x3000_0000_0000_0000;
        spr.set(self.tag + 1, q([tag as u32, (tag >> 32) as u32, 0x531, 0]));
        spr.fifo_kick(start, self.end - start);
        self.start = None;
        self.count = 0;
    }

    /// `C2DStringPacket::Write`.
    fn write(&mut self, spr: &mut Spr, st: &mut Statics, c: &Cursor, s: &Str, scr: &Screen, pre: &mut dyn FnMut(&mut Spr, usize)) {
        let g = c.glyph.unwrap();
        let font = c.font;
        if self.start.is_some() && self.texture != g.tex as i32 {
            self.flush(spr, st);
        }
        if self.start.is_none() {
            let mut tex = None;
            if self.texture != g.tex as i32 {
                let Some(t) = font.texture(g.tex as i32) else { return };
                // m_mgr->PreGetSprPacket(tex)
                pre(spr, g.tex as usize);
                tex = Some(t);
            }
            let start = spr.get_packet(true);
            self.limit = spr.packet_end;
            self.start = Some(start);
            self.end = start;
            if let Some(t) = tex {
                spr.set(self.end, dma_ref(g.tex as usize, t));
                self.end += 1;
            }
            self.tag = self.end;
            self.end = self.tag + 2;
        }
        self.texture = g.tex as i32;
        let piece = &g.pieces[c.piece];
        let from = if g.colored { g.color } else { c.color };
        let col = [from[0], from[1], from[2], c.color[3]].map(|v| Word::V(v as u32));
        let e = self.end;
        let fs = s.full_scale(font);
        spr.set(e, col);
        spr.set_word(e + 1, 0, Word::V(((piece.left as i32) << 4) as u32));
        spr.set_word(e + 1, 1, Word::V(((piece.bottom as i32) << 4) as u32));
        let mut dx = piece.x as f32;
        if c.color_set {
            dx += font.shadow_off[0] as f32;
        }
        set_half(spr, e + 2, 0, (((scr.topx + scr.xpixel * (c.x + dx * fs)) as i32) << 4) as u16);
        let h = piece.top.wrapping_sub(piece.bottom);
        let mut dy = (g.baseline as i32 - piece.y as i32) as f32 + (-(h as f32) + h as f32 * piece.sy);
        if c.color_set {
            dy += font.shadow_off[1] as f32;
        }
        let sumy = 0.5 + (c.y + dy * fs);
        set_half(
            spr,
            e + 2,
            2,
            (((scr.topy + scr.ypixel * (sumy + scr.yoffset[0])) as i32) << 4) as u16,
        );
        spr.set(e + 3, col);
        spr.set_word(e + 4, 0, Word::V((15 + ((piece.left as i32 + piece.width as i32 - 1) << 4)) as u32));
        spr.set_word(e + 4, 1, Word::V(((piece.top as i32) << 4) as u32));
        let prod = piece.width as f32 * piece.sx;
        let mut dx2 = (prod + piece.x as f32) - 1.0;
        if c.color_set {
            dx2 += font.shadow_off[0] as f32;
        }
        set_half(
            spr,
            e + 5,
            0,
            (((scr.topx + scr.xpixel * (c.x + (0.5 + dx2 * fs))) as i32) << 4) as u16,
        );
        let h2 = piece.top.wrapping_sub(piece.bottom) as i32;
        let mut dy2 = (g.baseline as i32 - piece.y as i32) - h2;
        if c.color_set {
            dy2 += font.shadow_off[1];
        }
        let sumy2 = c.y + dy2 as f32 * fs;
        set_half(
            spr,
            e + 5,
            2,
            (((scr.topy + scr.ypixel * (sumy2 + scr.yoffset[1])) as i32) << 4) as u16,
        );
        spr.set_word(e + 5, 2, Word::V(self.depth));
        spr.set_word(e + 5, 3, Word::V(0));
        self.end += 6;
        self.count += 2;
        if self.end >= self.limit.wrapping_sub(6) {
            self.flush(spr, st);
        }
    }
}

/// `MakePacket(mgr, depth)` with a relocator whose `PreGetSprPacket` does nothing (the font
/// textures' selects as the texture manager left them): the kicks go to `spr`.
pub fn make_packet(s: &mut Str, font: &Font, scr: &Screen, st: &mut Statics, spr: &mut Spr, depth: i32) -> Result<(), Refused> {
    make_packet_reloc(s, font, scr, st, spr, depth, &mut |_, _| {})
}

/// `MakePacket(mgr, depth)` with the relocator's `PreGetSprPacket` as `pre` (told the font
/// texture's index each time a packet begins on a texture other than the last: a string's first
/// packet, and each change of texture -- after the last packet's flush, so the kicks in `spr` so
/// far are the ones before the load).
pub fn make_packet_reloc(
    s: &mut Str,
    font: &Font,
    scr: &Screen,
    st: &mut Statics,
    spr: &mut Spr,
    depth: i32,
    pre: &mut dyn FnMut(&mut Spr, usize),
) -> Result<(), Refused> {
    if s.text.is_empty() || s.text[0] == 0 {
        return Ok(());
    }
    let mut packet = Packet {
        depth: (depth << 4) as u32,
        trans: s.trans,
        start: None,
        tag: 0,
        limit: 0,
        end: 0,
        count: 0,
        texture: -1,
    };
    let mut c = Cursor {
        font,
        x: (s.posx + s.off[0]) as i32 as f32,
        y: (s.posy + s.off[1]) as i32 as f32,
        p: s.first_char,
        glyph: None,
        piece: 0,
        color_set: false,
        bright: s.bright,
        color: [0, 0, 0, 128],
    };
    if s.centered || s.right {
        s.update_pos(font);
        let len = s.length.unwrap();
        if s.centered {
            c.x -= 0.5 * len;
        }
        if s.right {
            c.x -= len;
        }
    }
    c.seek(s)?;
    if c.at(s, c.p) != 0 && !c.color_set {
        c.string_color(s);
    }
    while c.at(s, c.p) != 0 {
        packet.write(spr, st, &c, s, scr, pre);
        c.advance(s)?;
    }
    s.short_length = Some(c.x as i32);
    if packet.start.is_some() {
        packet.flush(spr, st);
    }
    Ok(())
}
