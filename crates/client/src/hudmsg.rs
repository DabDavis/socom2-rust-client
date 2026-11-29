//! The mission's message queues (lane hud2): gamez/zfts/fts_message.cpp's C2DMessage_Q and its lines
//! (C2DMessageString), as CHUD runs theMission's three -- `m_messages` (messages.rdr: the MESSAGE command's
//! and the players' lines), `m_messages3` (small_messages.rdr), `m_messages2` (subtitles.rdr). Each:
//!
//! - **Init** (`Queue::init`) over its rdr: scale, fadetime, left, bottom, maxsize, spacing, centered,
//!   descends, maxlength, a background (a texture stretched in two halves, or SUBTITLES' grey box) with
//!   its margins, TtySpeed.
//! - **Add_Message** (`Queue::add`): the leading spaces skipped; a repeat of the last text while lines
//!   are up fades its lines in again; else a line -- the text kept to be typed, the scale (the queue's,
//!   or the one given a seventh larger), the type's colour, the time it stays up -- and, too long for
//!   the queue's width with a space in it, cut at the last space that fits and the rest added one
//!   level deeper (its quirks as written: the cut measures and copies from the text WITH its leading
//!   spaces).
//! - **Tick** (`Queue::tick`): each line typed on (as many characters as `time * speed` allows, measured
//!   as they go) and faded in to 100 while its time lasts, out after (280 a second); the scroll; the
//!   oldest dropped past the size, then every line whose time is up and faded out.
//! - **Draw** (`Queue::leaves`): the lines placed from the newest up, the backgrounds behind them.
//!
//! The queue's own On/Off (CHUD's) is the caller's (`on`).

use gamez::rdr::{self, Value};
use ui::font::Font;
use ui::hud::Leaf;
use ui::string::Str;

/// The unit's statics (OVL1 data 0x3DE6D0..0x3DE720).
const FADE_RATE: f32 = 280.0;
const FADE_MAX: f32 = 100.0;
const QUEUE_FADE_RATE: f32 = 280.0;
const BACKGROUND_TRANS: f32 = 76.8;
const SUBTITLES_TRANS: f32 = 128.8;
const WRAP_PAD: i32 = -8;
const WRAP_WORD: i32 = 24;
const WRAP_CUT: i32 = 32;
const LINE_BASE: f32 = 4.0;
const SUBTITLES_TOP: f32 = -20.0;
const SUBTITLES_PAD: f32 = 27.0;
/// `s_subtitlesCornerTrans`: nothing writes it.
const SUBTITLES_CORNER_TRANS: f32 = 0.0;

/// func_002B7530's six colours (a message's kind indexes them).
pub const COLORS: [[f32; 4]; 6] = [
    [128.0, 128.0, 128.0, 100.0],
    [128.0, 128.0, 64.0, 100.0],
    [64.0, 64.0, 96.0, 100.0],
    [64.0, 128.0, 64.0, 100.0],
    [128.0, 64.0, 32.0, 100.0],
    [128.0, 64.0, 64.0, 100.0],
];

/// The C2D flag bits the record prints (trans, texture, gouraud/bit 5, on).
const F_TRANS: u32 = 1 << 2;
const F_TEXTURE: u32 = 1 << 3;
const F_ON: u32 = 1 << 6;

/// A C2DPoly triangle (the backgrounds' halves).
#[derive(Clone, Debug, PartialEq)]
pub struct Tri {
    pub prim: u32,
    pub trans: bool,
    pub gouraud: bool,
    pub rgb: [[f32; 4]; 3],
    pub uv: [[f32; 4]; 3],
    pub vertex: [[f32; 4]; 3],
    pub texture: Option<Vec<u8>>,
}

impl Default for Tri {
    /// C2DPoly's constructor: white at 100, then SetIsTrans, grey, SetTrans(128) (opaque: the trans bit
    /// cleared and set again), MakePrim(3).
    fn default() -> Tri {
        let mut t = Tri {
            prim: 3,
            trans: false,
            gouraud: false,
            rgb: [[255.0, 255.0, 255.0, 100.0]; 3],
            uv: [[0.0, 0.0, 1.0, 0.0], [1.0, 1.0, 1.0, 0.0], [1.0, 1.0, 1.0, 0.0]],
            vertex: [
                [-6.3e-05, -4.6e-05, 0.0001, 1.0],
                [-3e-05, -2e-05, 0.0001, 1.0],
                [-3e-05, -2e-05, 0.0001, 1.0],
            ],
            texture: None,
        };
        t.trans = true;
        t.prim |= 0x40;
        t.set_color(128.0, 128.0, 128.0);
        t.set_trans(128.0);
        t
    }
}

impl Tri {
    fn set_color(&mut self, r: f32, g: f32, b: f32) {
        for c in &mut self.rgb {
            c[0] = r;
            c[1] = g;
            c[2] = b;
        }
    }

    /// `C2DPoly::SetTrans(float)`.
    fn set_trans(&mut self, a: f32) {
        for c in &mut self.rgb {
            c[3] = a;
        }
        if self.trans && a == 128.0 {
            self.trans = false;
            self.prim &= !0x40;
        }
        if !self.trans {
            self.trans = true;
            self.prim |= 0x40;
        }
    }

    /// `C2DPoly::SetTrans(vertex, float)`: past 2 the last corner; the gouraud bit set.
    fn set_trans_at(&mut self, v: usize, a: f32) {
        self.rgb[v.min(2)][3] = a;
        if !self.trans {
            self.trans = true;
            self.prim |= 0x40;
        }
        if !self.gouraud {
            self.gouraud = true;
            self.prim |= 0x8;
        }
    }

    fn set_uv(&mut self, uv: [f32; 6]) {
        for i in 0..3 {
            self.uv[i][0] = uv[2 * i];
            self.uv[i][1] = -uv[2 * i + 1];
        }
    }

    fn set_pos(&mut self, p: [f32; 6]) {
        for i in 0..3 {
            self.vertex[i][0] = p[2 * i];
            self.vertex[i][1] = p[2 * i + 1];
        }
    }

    /// `C2DPoly::Load`: the texture, placed only with one.
    fn load(&mut self, p: [f32; 6], tex: Option<&[u8]>) {
        self.texture = tex.map(<[u8]>::to_vec);
        if tex.is_some() {
            self.set_pos(p);
            // the textured primitive's bit (the records' m_prim 0x53: as hud.rs's backing)
            self.prim |= 0x10;
        }
    }

    fn leaf(&self, on: bool) -> Leaf {
        Leaf::Poly {
            on,
            flags: if self.texture.is_some() { F_TEXTURE } else { 0 } | if self.trans { F_TRANS } else { 0 } | if on { F_ON } else { 0 },
            prim: self.prim,
            rgb: self.rgb,
            uv: self.uv,
            vertex: self.vertex,
            texture: self.texture.as_ref().map(|t| String::from_utf8_lossy(t).into_owned()),
        }
    }
}

/// A C2DBitmapPoly: two triangles over four corners.
#[derive(Clone, Debug, PartialEq)]
pub struct BitmapPoly {
    pub on: bool,
    pub tris: [Tri; 2],
}

impl Default for BitmapPoly {
    fn default() -> BitmapPoly {
        let mut b = BitmapPoly {
            on: true,
            tris: [Tri::default(), Tri::default()],
        };
        b.tris[0].set_uv([0.0, 0.0, 0.0, 1.0, 1.0, 1.0]);
        b.tris[1].set_uv([0.0, 0.0, 1.0, 1.0, 1.0, 0.0]);
        b.set_color(128.0, 128.0, 128.0);
        b.set_trans(128.0);
        b
    }
}

impl BitmapPoly {
    pub fn load_zero(&mut self, tex: Option<&[u8]>) {
        self.tris[0].load([0.0; 6], tex);
        self.tris[1].load([0.0; 6], tex);
    }
    pub fn set_color(&mut self, r: f32, g: f32, b: f32) {
        self.tris[0].set_color(r, g, b);
        self.tris[1].set_color(r, g, b);
    }
    pub fn set_trans(&mut self, a: f32) {
        self.tris[0].set_trans(a);
        self.tris[1].set_trans(a);
    }
    pub fn set_trans_at(&mut self, corner: usize, a: f32) {
        match corner {
            0 => {
                self.tris[0].set_trans_at(0, a);
                self.tris[1].set_trans_at(0, a);
            }
            1 => self.tris[0].set_trans_at(1, a),
            2 => {
                self.tris[0].set_trans_at(2, a);
                self.tris[1].set_trans_at(1, a);
            }
            _ => self.tris[1].set_trans_at(3, a),
        }
    }
    pub fn trans(&self) -> f32 {
        self.tris[0].rgb[0][3]
    }
    pub fn set_uv(&mut self, u0: f32, v0: f32, u1: f32, v1: f32) {
        self.tris[0].set_uv([u0, v0, u0, v1, u1, v1]);
        self.tris[1].set_uv([u0, v0, u1, v1, u1, v0]);
    }
    /// `SetPos(x, y, w, h)`.
    pub fn set_rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let (p1, p2, p3, p4) = ([x, y], [x, y + h], [x + w, y + h], [x + w, y]);
        self.tris[0].set_pos([p1[0], p1[1], p2[0], p2[1], p3[0], p3[1]]);
        self.tris[1].set_pos([p1[0], p1[1], p3[0], p3[1], p4[0], p4[1]]);
    }
    /// `SetPos(x1, y1, .. x4, y4)`: the corners 1-2-3 and 1-3-4.
    pub fn set_pos8(&mut self, p: [f32; 8]) {
        self.tris[0].set_pos([p[0], p[1], p[2], p[3], p[4], p[5]]);
        self.tris[1].set_pos([p[0], p[1], p[4], p[5], p[6], p[7]]);
    }
    fn v(&mut self, t: usize, i: usize) -> &mut [f32; 4] {
        &mut self.tris[t].vertex[i]
    }
    fn copy(&mut self, d: (usize, usize), s: (usize, usize)) {
        let x = *self.v(s.0, s.1);
        *self.v(d.0, d.1) = x;
    }
    /// `FlipImage_Xaxis`.
    pub fn flip_x(&mut self) {
        self.copy((0, 0), (0, 1));
        self.copy((0, 1), (1, 0));
        self.copy((1, 0), (0, 0));
        self.copy((1, 1), (1, 2));
        self.copy((1, 2), (0, 2));
        self.copy((0, 2), (1, 1));
    }
    /// `FlipImage_Yaxis`.
    pub fn flip_y(&mut self) {
        self.copy((1, 0), (1, 2));
        self.copy((1, 2), (0, 0));
        self.copy((0, 0), (1, 0));
        self.copy((0, 2), (0, 1));
        self.copy((0, 1), (1, 1));
        self.copy((1, 1), (0, 2));
    }
    /// `FlipImage_XYaxis`.
    pub fn flip_xy(&mut self) {
        self.copy((0, 0), (0, 2));
        self.copy((0, 2), (1, 0));
        self.copy((1, 1), (1, 0));
        self.copy((1, 0), (0, 0));
    }
    pub fn leaves(&self, out: &mut Vec<Leaf>) {
        if self.on {
            out.push(self.tris[0].leaf(true));
            out.push(self.tris[1].leaf(true));
        }
    }
}

/// A C2DMessageString.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub s: Str,
    pub display_time: f32,
    pub time: f32,
    pub tty_speed: f32,
    /// `m_text`: the whole text being typed.
    pub text: Vec<u8>,
}

/// `C2DString::AddCharacter(c)`: stored; but for a new line its advance added to the length as it was.
fn add_character(s: &mut Str, c: u8, font: &Font) {
    s.text.push(c);
    if c == b'\n' {
        return;
    }
    let Some(g) = font.glyph(c as i8 as i32 as u16) else { return };
    let len = s.length.unwrap_or(0.0);
    let mut x = len as i32;
    if g.advance == -1 {
        x = (x as f32 + s.scale2 * (s.scale * g.width() as f32) * font.scale_factor) as i32;
    } else {
        x += g.advance as i32;
    }
    x += font.xpadding as i32 + g.rkern as i32;
    s.length = Some(len + x as f32);
}

/// `C2DString::SetFont`: an opaque string takes the font's opacity.
fn set_font(s: &mut Str, font: &Font) {
    if s.color[3] == 128.0 {
        s.color[3] = 128.0 * font.opacity;
    }
}

impl Line {
    /// `C2DMessageString::Tick`.
    fn tick(&mut self, dt: f32, font: &Font) {
        self.time += dt;
        let typed = self.time * self.tty_speed;
        while self.s.length.unwrap_or(0.0) < typed && self.s.text.len().saturating_sub(self.s.first_char) < self.text.len() {
            let n = self.s.text.len() - self.s.first_char;
            let c = self.text[n];
            add_character(&mut self.s, c, font);
            self.s.update_pos(font);
        }
        let mut a = self.s.color[3];
        if self.time > self.display_time {
            if a != 0.0 {
                a -= dt * FADE_RATE;
                if a < 0.0 {
                    a = 0.0;
                }
                self.s.color[3] = a;
            }
        } else if a != FADE_MAX {
            a += dt * FADE_RATE;
            if a > FADE_MAX {
                a = FADE_MAX;
            }
            self.s.color[3] = a;
        }
    }

    fn expired(&self) -> bool {
        self.time > self.display_time && self.s.color[3] == 0.0
    }
}

/// A C2DMessage_Q.
#[derive(Clone, Debug, PartialEq)]
pub struct Queue {
    pub on: bool,
    /// `m_font` set (none: nothing is added).
    pub has_font: bool,
    /// The queue font's `m_scale_factor` (Draw's line heights).
    pub font_scale: f32,
    pub background1: BitmapPoly,
    pub background2: BitmapPoly,
    pub scale: f32,
    pub maxsize: u32,
    pub top: i32,
    pub left: i32,
    pub transstep: f32,
    pub spacing: i32,
    pub maxlength: f32,
    pub tty_speed: f32,
    pub m438: i32,
    pub m43c: f32,
    pub m440: f32,
    pub xmargin: i32,
    pub ymargin: i32,
    pub m44c: f32,
    pub m450: f32,
    pub depth: i32,
    pub lines_added: i32,
    pub last_text: Vec<u8>,
    pub centered: bool,
    pub descends: bool,
    pub enabled: bool,
    pub scrolling: bool,
    pub subtitles: bool,
    pub lines: Vec<Line>,
}

impl Default for Queue {
    /// The constructor (the margins and the longest line are the allocator's until Init reads them:
    /// 0 here, read only with a background / maxlength).
    fn default() -> Queue {
        Queue {
            on: true,
            has_font: false,
            font_scale: 1.0,
            background1: BitmapPoly::default(),
            background2: BitmapPoly::default(),
            scale: 1.0,
            maxsize: 3,
            top: 100,
            left: 20,
            transstep: 3.0,
            spacing: 20,
            maxlength: 0.0,
            tty_speed: 100000.0,
            m438: 0,
            m43c: 0.0,
            m440: 0.0,
            xmargin: 0,
            ymargin: 0,
            m44c: 0.0,
            m450: 0.0,
            depth: 0,
            lines_added: 0,
            last_text: vec![],
            centered: false,
            descends: false,
            enabled: true,
            scrolling: false,
            subtitles: false,
            lines: vec![],
        }
    }
}

impl Queue {
    /// `Init(font, file)`; `tex` answers whether a texture handle by that name exists.
    pub fn init(&mut self, font: &Font, file: Option<&Value>, tex: &dyn Fn(&[u8]) -> bool) {
        self.has_font = true;
        self.font_scale = font.scale_factor;
        let Some(r) = file else { return };
        let mut f = [0f32];
        let mut i = [0i32];
        if rdr::find_real(r, b"scale", &mut f) {
            self.scale = f[0];
        }
        if rdr::find_real(r, b"fadetime", &mut f) {
            self.transstep = f[0];
        }
        if rdr::find_int(r, b"left", &mut i) {
            self.left = i[0];
        }
        if rdr::find_int(r, b"bottom", &mut i) {
            self.top = i[0];
        }
        if rdr::find_int(r, b"maxsize", &mut i) {
            self.maxsize = i[0] as u32;
        }
        if rdr::find_int(r, b"spacing", &mut i) {
            self.spacing = i[0];
        }
        if rdr::findtag(r, b"centered").is_some() {
            self.centered = true;
        }
        self.descends = rdr::findtag(r, b"descends").is_some();
        if rdr::find_real(r, b"maxlength", &mut f) {
            self.maxlength = f[0];
        }
        if let Some(Some(name)) = rdr::find_string(r, b"background") {
            self.xmargin = 0;
            self.ymargin = 0;
            if rdr::find_int(r, b"XMargin", &mut i) {
                self.xmargin = i[0];
            }
            if rdr::find_int(r, b"YMargin", &mut i) {
                self.ymargin = i[0];
            }
            self.subtitles = name.eq_ignore_ascii_case(b"SUBTITLES");
            if self.subtitles {
                let t: Option<&[u8]> = tex(b"newweapnbkrnd.tif").then_some(b"newweapnbkrnd.tif");
                for b in [&mut self.background1, &mut self.background2] {
                    b.load_zero(t);
                    b.set_color(128.0, 128.0, 128.0);
                    b.set_uv(0.3, 0.3, 0.4, 0.4);
                    b.set_trans(SUBTITLES_TRANS);
                    b.on = true;
                }
            } else if tex(name) {
                self.background1.load_zero(Some(name));
                self.background1.set_uv(1.0, 1.0, 0.05, 0.0);
                self.background1.on = true;
                self.background1.set_trans(BACKGROUND_TRANS);
                self.background2.load_zero(Some(name));
                self.background2.set_uv(0.05, 0.0, 1.0, 1.0);
                self.background2.on = true;
                self.background2.set_trans(BACKGROUND_TRANS);
            } else {
                self.background1.on = false;
                self.background2.on = false;
            }
            self.m440 = -self.ymargin as f32;
            self.m43c = 1.0;
        } else {
            self.background1.on = false;
            self.background2.on = false;
        }
        if rdr::find_real(r, b"TtySpeed", &mut f) {
            self.tty_speed = f[0];
        }
        self.depth = 0;
        self.lines_added = 0;
        self.last_text.clear();
        self.scrolling = false;
    }

    /// The inline Unscroll(dT).
    fn unscroll(&mut self, dt: f32) {
        if !self.descends {
            let trans = self.background2.trans();
            if trans != 0.0 {
                let mut t = trans - dt * QUEUE_FADE_RATE;
                if t < 0.0 {
                    t = 0.0;
                }
                self.background1.set_trans(t);
                self.background2.set_trans(t);
            }
        } else {
            self.m440 = self.top as f32;
            self.m43c = 0.0;
            self.m44c = 0.0;
            self.m450 = self.m440 - self.m438 as f32;
        }
    }

    /// `ScrollUp(dT)`.
    pub fn scroll_up(&mut self, dt: f32) {
        if !self.descends {
            let trans = self.background2.trans();
            let max = if self.subtitles { SUBTITLES_TRANS } else { BACKGROUND_TRANS };
            if trans != max {
                let mut t = trans + dt * QUEUE_FADE_RATE;
                if t > max {
                    t = max;
                }
                self.background1.set_trans(t);
                self.background2.set_trans(t);
            }
        } else {
            self.m440 = -self.ymargin as f32;
            self.m450 = self.m440 - self.m438 as f32;
            self.m43c = 0.0;
        }
    }

    /// `Clear_Messages`.
    pub fn clear(&mut self) {
        self.lines.clear();
        self.has_font = false;
        self.depth = 0;
        self.lines_added = 0;
        self.last_text.clear();
        self.scrolling = false;
    }

    /// `Add_Message(text, type, centered, time, scale)`; `translate` is TranslateString (the scratch
    /// string's measure reads the translated text). Refused: a type past the six colours.
    pub fn add(
        &mut self,
        text: &[u8],
        ty: usize,
        centered: bool,
        time: i32,
        scale: f32,
        font: &Font,
        translate: &dyn Fn(&[u8]) -> Vec<u8>,
    ) -> Result<(), &'static str> {
        if !self.has_font || !self.enabled {
            return Ok(());
        }
        let color = *COLORS.get(ty).ok_or("a message kind past the six colours")?;
        let count = self.lines.len();
        let at = |j: usize| text.get(j).copied().unwrap_or(0);
        let mut i = 0;
        while at(i) == b' ' {
            i += 1;
        }
        let rest = &text[i.min(text.len())..];
        let cut128 = |s: &[u8]| s.iter().take(128).copied().take_while(|&c| c != 0).collect::<Vec<u8>>();
        if self.depth == 0 {
            if cut128(&self.last_text) == cut128(rest) {
                self.scrolling = count > 0;
            } else {
                self.scrolling = false;
                self.lines_added = 0;
            }
            self.last_text = cut128(rest);
        }
        if !self.scrolling {
            let s = if scale == 0.0 { self.scale } else { scale * 1.1429 };
            let time = if time == 0 { self.transstep as i32 } else { time };
            let mut msg = Line {
                s: Str::default(),
                display_time: time as f32,
                time: 0.0,
                tty_speed: 10000.0,
                text: vec![],
            };
            // SetString(text + i, true): C2DString::SetString("", true), the text kept
            msg.s.text.clear();
            msg.text = rest.to_vec();
            msg.s.scale = s;
            set_font(&mut msg.s, font);
            msg.s.color = color;
            msg.s.color[3] = 0.0;
            msg.tty_speed = self.tty_speed;
            msg.s.centered = centered;
            msg.s.update_pos(font);
            let mut tmp = Str {
                text: translate(rest),
                scale: s,
                ..Str::default()
            };
            set_font(&mut tmp, font);
            tmp.update_pos(font);
            let width = (WRAP_PAD as f32 + (self.maxlength - (self.xmargin * 2) as f32)) as i32;
            if self.maxlength != 0.0 && tmp.length.unwrap_or(0.0) > width as f32 && text.contains(&b' ') {
                tmp.text = translate(b"");
                tmp.update_pos(font);
                let mut j = 0usize;
                while tmp.length.unwrap_or(0.0) < width as f32 && at(j) != 0 {
                    add_character(&mut tmp, at(j), font);
                    tmp.update_pos(font);
                    j += 1;
                }
                while at(j) == b' ' && j > 0 {
                    j -= 1;
                }
                let end = j;
                while at(j) != b' ' && j > 0 {
                    j -= 1;
                    if end as i32 - j as i32 > WRAP_WORD {
                        j = if (WRAP_CUT as usize) < text.len() { WRAP_CUT as usize } else { end };
                        break;
                    }
                }
                if j == 0 {
                    if self.depth != 0 {
                        self.depth -= 1;
                    }
                    return Ok(());
                }
                let buf = text[..j.min(text.len())].to_vec();
                msg.text = buf;
                msg.s.update_pos(font);
                msg.s.color[3] = 0.0;
                self.lines.push(msg);
                self.lines_added += 1;
                if at(j) != 0 {
                    self.depth += 1;
                    self.add(&text[j..], ty, centered, time, scale, font, translate)?;
                }
                if self.depth != 0 {
                    self.depth -= 1;
                }
                return Ok(());
            }
            self.unscroll(0.0);
            msg.s.color[3] = 0.0;
            self.lines.push(msg);
            self.lines_added += 1;
            self.m44c = 0.0;
        } else {
            let mut n = 0;
            let mut j = self.lines.len();
            while n < self.lines_added && (n as usize) < count && j > 0 {
                j -= 1;
                self.lines[j].s.color[3] = 0.0;
                n += 1;
            }
            self.unscroll(0.0);
        }
        if self.depth != 0 {
            self.depth -= 1;
        }
        Ok(())
    }

    /// `Tick(dT)` (nothing while off).
    pub fn tick(&mut self, dt: f32, font: &Font) {
        if !self.on {
            return;
        }
        for l in &mut self.lines {
            l.tick(dt, font);
        }
        self.m43c += dt;
        self.m44c += dt;
        if !self.descends {
            self.m438 = self.top;
            if !self.lines.is_empty() {
                self.scroll_up(dt);
            } else {
                self.unscroll(dt);
            }
        } else if self.m44c > self.transstep && self.m438 == self.top {
            self.scroll_up(0.0);
            self.m44c = 0.0;
        } else if self.m43c > 1.0 {
            self.m438 = self.m440 as i32;
        } else {
            self.m438 = (self.m440 - self.m450 * (1.0 - self.m43c)) as i32;
        }
        if self.lines.len() > self.maxsize as usize {
            self.lines.remove(0);
        }
        let mut k = 0;
        while k < self.lines.len() {
            if self.lines[k].expired() {
                self.lines.remove(k);
                if self.lines.is_empty() {
                    self.scroll_up(0.0);
                }
            } else {
                k += 1;
            }
        }
    }

    /// Draw's `m_438 + m_ymargin - (m_438 - m_spacing * m_maxsize - m_ymargin)`: unsigned throughout
    /// (`m_maxsize` is), then made a float.
    fn height_u(&self) -> f32 {
        let su = (self.spacing as u32).wrapping_mul(self.maxsize);
        let inner = (self.m438 as u32).wrapping_sub(su).wrapping_sub(self.ymargin as u32);
        ((self.m438 + self.ymargin) as u32).wrapping_sub(inner) as f32
    }

    /// `Draw(cam)`'s placing (the lines' positions, the backgrounds), then its leaves in draw order:
    /// the backgrounds' triangles, then the lines oldest first. `font_scale` the queue font's
    /// `m_scale_factor`.
    pub fn draw(&self, face: &str, out: &mut Vec<Leaf>) {
        if !self.on {
            return;
        }
        let mut q = self.clone();
        q.place();
        q.background1.leaves(out);
        q.background2.leaves(out);
        for l in &q.lines {
            out.push(line_leaf(&l.s, face));
        }
    }

    /// Draw's placing: the lines from the newest up, the backgrounds behind them.
    fn place(&mut self) {
        let mut count = 0i32;
        let mut height = 0.0f32;
        let mut first = -99.0f32;
        let mut y = first;
        for line in self.lines.iter_mut().rev() {
            // the line's font is the queue's (Add_Message's SetFont(m_font))
            let scale = self.font_scale;
            let d = self.font_scale - line.s.scale * scale;
            height += self.spacing as f32 * d + count as f32 * d;
            y = self.m438 as f32 + LINE_BASE - (count * self.spacing) as f32 - height;
            if first == -99.0 {
                first = y;
            }
            let (x, yy) = if !self.centered && !line.s.centered {
                (self.left, y as i32)
            } else if !line.s.centered {
                ((self.left as f32 - line.s.length.unwrap_or(0.0) / 2.0) as i32, y as i32)
            } else {
                ((self.left as f32 + self.maxlength / 2.0) as i32, y as i32)
            };
            line.s.posx = x as f32;
            line.s.posy = yy as f32;
            count += 1;
        }
        let ms = self.maxsize as i32;
        if !self.centered {
            let w = self.left as f32 + self.maxlength / 2.0 - (self.left - self.xmargin) as f32;
            let h = self.height_u();
            let top = (self.m438 - self.spacing * ms - self.ymargin) as f32;
            self.background1.set_rect((self.left - self.xmargin) as f32, top, w, h);
            self.background2.set_rect(self.left as f32 + self.maxlength / 2.0, top, w, h);
        } else if self.subtitles {
            self.background1.set_trans_at(0, SUBTITLES_CORNER_TRANS);
            self.background1.set_trans_at(1, SUBTITLES_CORNER_TRANS);
            self.background2.set_trans_at(3, SUBTITLES_CORNER_TRANS);
            self.background2.set_trans_at(2, SUBTITLES_CORNER_TRANS);
            let x = self.left as f32 - self.maxlength / 2.0 - self.xmargin as f32;
            let w = self.left as f32 - x;
            let (top, h) = if count <= 0 {
                (0.0, 0.0)
            } else {
                (y + SUBTITLES_TOP, SUBTITLES_PAD + (first - y))
            };
            self.background1.set_rect(x, top, w, h);
            self.background2.set_rect(self.left as f32, top, w, h);
        } else {
            let x = self.left as f32 - self.maxlength / 2.0 - self.xmargin as f32;
            let w = self.left as f32 - x;
            let su = (self.spacing as u32).wrapping_mul(self.maxsize);
            let h = self.height_u();
            let top = (self.m438 as u32).wrapping_sub(su).wrapping_sub(self.ymargin as u32) as f32;
            self.background1.set_rect(x, top, w, h);
            self.background2.set_rect(self.left as f32, top, w, h);
        }
    }
}

fn line_leaf(s: &Str, face: &str) -> Leaf {
    Leaf::Str {
        reloc: false,
        on: true,
        flags: F_TEXTURE | if s.trans { F_TRANS } else { 0 } | F_ON,
        num_chars: s.text.len() as i32,
        depth: crate::hud::STRING_DEPTH,
        font: face.to_string(),
        pos: [s.posx, s.posy],
        scale: s.scale,
        scale2: s.scale2,
        off: s.off,
        color: s.color,
        centered: s.centered,
        right: s.right,
        bright: s.bright,
        first_char: s.first_char as u32,
        spacing: s.spacing,
        length: s.length.unwrap_or(0.0),
        num_lines: s.num_lines.unwrap_or(0),
        short_length: s.short_length.unwrap_or(0),
        charwidth: s.charwidth.unwrap_or(0.0),
        ty: 0,
        text: s.text.clone(),
    }
}
