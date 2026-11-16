//! The fonts (`ztwod/c2dfont.cpp`): `C2DFont::Load(rdr, name)` builds a face of the mission's
//! fonts.rdr (`faces` -> the name): its textures by name through the asset manager, the opacity
//! and scale, the glow texture, a glyph per `charoffsets` item (`LoadChar`), the cell's top and
//! bottom, the spacing, the drop shadow. A glyph is a map entry keyed by its code (an ordered map:
//! iteration is by code); `GetGlyph` finds one for a character.
//!
//! The Korean composer (`CHangulFont`, a face's `Korean` block) is not here: the disc's two faces
//! have none, and [`Font::load`] refuses (`None`) a face that does.

use gamez::rdr::{self, Value};
use std::collections::BTreeMap;

/// A texture the font names, as `GetTexHandle` finds it: its name and size (the loaders read the
/// height) and its GIF select (the packets reference it), or nothing (no library holds it: the
/// handle is null and the height 0).
#[derive(Clone, Debug, PartialEq)]
pub struct FontTex {
    pub name: Vec<u8>,
    pub width: u16,
    pub height: u16,
    pub select_qwc: u8,
    /// `select_qwc` quadwords (word 3 of the first, the texture's `this`, 0).
    pub select: Vec<u8>,
}

impl FontTex {
    pub fn from_texture(name: &[u8], t: &gamez::tex::Texture) -> FontTex {
        FontTex {
            name: name.to_vec(),
            width: t.width,
            height: t.height,
            select_qwc: t.select_qwc,
            select: t.select.clone(),
        }
    }
}

/// A `C2DGlyphPiece`: its rectangle in the texture (left, width, then the top and bottom rows
/// counted up from the texture's last) and its placement (x, y, horizontal and vertical scale).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub left: i16,
    pub width: i16,
    pub top: i16,
    pub bottom: i16,
    pub x: i16,
    pub y: i16,
    pub sx: f32,
    pub sy: f32,
}

/// A `C2DGlyph`.
#[derive(Clone, Debug, PartialEq)]
pub struct Glyph {
    pub code: u16,
    pub pieces: Vec<Piece>,
    /// `m_10`: a fixed advance (8 for the space), else -1.
    pub advance: i16,
    /// `m_12`: the baseline.
    pub baseline: i16,
    /// `m_14`, `m_16`: the left and right kerning.
    pub lkern: i16,
    pub rkern: i16,
    /// `m_18`: the font texture's index (the rdr's 1-based `texture`, less one).
    pub tex: i16,
    /// `m_1a`, `m_20`: a colour of its own (r, g, b as ints, a 128).
    pub colored: bool,
    pub color: [i32; 4],
}

impl Glyph {
    fn new(code: u16) -> Glyph {
        Glyph {
            code,
            pieces: vec![],
            advance: -1,
            baseline: 0,
            lkern: 0,
            rkern: 0,
            tex: 0,
            colored: false,
            color: [0; 4],
        }
    }

    /// `C2DGlyph::GetWidth`: the widest piece's right edge.
    pub fn width(&self) -> i32 {
        let mut w = 0;
        for p in &self.pieces {
            let r = (p.x as f32 + p.width as f32 * p.sx) as i32;
            if w < r {
                w = r;
            }
        }
        w
    }
}

/// A `C2DFont`.
#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    pub name: Vec<u8>,
    /// `m_textures`: each named texture's handle (`None`: no library holds it).
    pub textures: Vec<Option<FontTex>>,
    /// `m_1c`: the glow texture, if the face names one (`Some(None)`: named, not found).
    pub glow: Option<Option<FontTex>>,
    pub display_top: i32,
    pub display_bottom: i32,
    pub xpadding: u32,
    pub avg_width: f32,
    pub opacity: f32,
    pub scale_factor: f32,
    /// `m_3c`, `m_40`, `m_44`, `m_48`, `m_54`: the drop shadow -- on, its offset, colour, opacity.
    pub shadow: bool,
    pub shadow_off: [i32; 2],
    pub shadow_color: [f32; 3],
    pub shadow_opacity: f32,
    pub glyphs: BTreeMap<u16, Glyph>,
}

/// `zrdr_flat_findtag_startidx(rdr, tag, 0)`: the top level only; a tag last in the array answers
/// the slot past it (`Found::PastEnd`).
fn flat<'a>(rdr: Option<&'a Value>, tag: &[u8]) -> Option<rdr::Found<'a>> {
    let rdr = rdr?;
    if rdr.ty != rdr::ARRAY {
        return None;
    }
    let items = rdr.items();
    let i = items.iter().position(|it| it.ty == rdr::STRING && it.string() == Some(tag))?;
    Some(items.get(i + 1).map_or(rdr::Found::PastEnd, rdr::Found::Value))
}

/// `GetInt(rdr, i)`: an array's i-th item's `Int()`, 0 for none.
fn get_int(rdr: Option<&Value>, i: usize) -> i32 {
    rdr.and_then(|r| r.item(i)).map_or(0, Value::int)
}

/// `FindIntAt`: the tag's int, `def` without one.
fn find_int_at(rdr: &Value, tag: &[u8], def: i32) -> i32 {
    let mut v = [def];
    rdr::find_int(rdr, tag, &mut v);
    v[0]
}

/// `ReadPoint`: a pair a tag names at the top level.
fn read_point(rdr: Option<&Value>, tag: &[u8]) -> Option<[i32; 2]> {
    let t = match flat(rdr, tag) {
        Some(rdr::Found::PastEnd) => return None,
        Some(rdr::Found::Value(v)) => Some(v),
        None => None,
    };
    Some([get_int(t, 0), get_int(t, 1)])
}

/// `AddPiece`: a rectangle from the two corners, its rows counted up from the texture's last.
fn add_piece(ul: Option<&Value>, lr: Option<&Value>, height: i32) -> Piece {
    let (left, right) = (get_int(ul, 0), get_int(lr, 0));
    let (top, bottom) = (get_int(ul, 1), get_int(lr, 1));
    Piece {
        left: left as i16,
        width: (right - left) as i16,
        top: (height - top - 1) as i16,
        bottom: (height - bottom) as i16,
        x: 0,
        y: 0,
        sx: 1.0,
        sy: 1.0,
    }
}

impl Font {
    /// `C2DFont::Load(fonts, name)`, a texture found by `tex` (`CAssetList::GetTexHandle`).
    /// `None` where this side refuses: a face with a Korean block (the composer is not written),
    /// or a past-the-end read the game would make (none on the disc).
    pub fn load(fonts: &Value, name: &[u8], tex: &dyn Fn(&[u8]) -> Option<FontTex>) -> Option<Font> {
        let face = rdr::findtag(fonts, b"faces")
            .and_then(|f| f.value())
            .and_then(|f| rdr::findtag(f, name))
            .and_then(|f| f.value());
        let mut texlist = match flat(face, b"texture") {
            Some(f) => Some(f),
            None => flat(face, b"textures"),
        };
        if matches!(texlist, Some(rdr::Found::PastEnd)) {
            return None;
        }
        let texlist = texlist.take().and_then(|f| f.value());
        let mut textures = vec![];
        for it in texlist.map_or(&[][..], Value::items) {
            if let Some(s) = it.string() {
                textures.push(tex(s));
            }
        }
        let face_v = face;
        let mut f = Font {
            name: name.to_vec(),
            textures,
            glow: None,
            display_top: 0,
            display_bottom: 0,
            xpadding: 0,
            avg_width: 0.0,
            opacity: 1.0,
            scale_factor: 1.0,
            shadow: false,
            shadow_off: [0; 2],
            shadow_color: [0.0; 3],
            shadow_opacity: 1.0,
            glyphs: BTreeMap::new(),
        };
        let Some(face) = face_v else {
            // the null face: every find answers nothing; the mean width 0/0
            f.avg_width = f32::NAN;
            return Some(f);
        };
        let mut v = [f.opacity];
        rdr::find_real(face, b"opacity", &mut v);
        f.opacity = v[0];
        let mut v = [1.0f32];
        rdr::find_real(face, b"scale", &mut v);
        f.scale_factor = v[0];
        if let Some(glow) = findstring(face, b"glowtexture") {
            f.glow = Some(tex(glow));
        }
        let chars = rdr::findtag(face, b"charoffsets");
        if matches!(chars, Some(rdr::Found::PastEnd)) {
            return None;
        }
        let chars = chars.and_then(|c| c.value());
        let n = chars.map_or(0, Value::count);
        let mut total: u32 = 0;
        for i in 0..n {
            total = total.wrapping_add(f.load_char(&chars.unwrap().items()[i])? as u32);
        }
        if flat(Some(face), b"Korean").is_some() {
            return None;
        }
        f.avg_width = total as f32 / n as f32;
        let mut bot = [0];
        rdr::find_int(face, b"boty", &mut bot);
        let mut top = [0];
        rdr::find_int(face, b"topy", &mut top);
        f.display_top = top[0] as f32 as i32;
        f.display_bottom = bot[0] as f32 as i32;
        let mut x = [0];
        rdr::find_int(face, b"xspacing", &mut x);
        f.xpadding = x[0] as u32;
        match flat(Some(face), b"dropshadow") {
            Some(rdr::Found::PastEnd) => return None,
            Some(rdr::Found::Value(shadow)) => {
                f.shadow = true;
                f.shadow_off = read_point(Some(shadow), b"offset")?;
                if let Some(c) = rdr::find_pnt3d(shadow, b"color") {
                    f.shadow_color = c;
                }
                let mut op = [1.0f32];
                rdr::find_real(shadow, b"opacity", &mut op);
                f.shadow_opacity = op[0];
            }
            None => {}
        }
        Some(f)
    }

    /// `GetTexture(i)`: in range, the handle; else none.
    pub fn texture(&self, i: i32) -> Option<&FontTex> {
        if i >= 0 && (i as usize) < self.textures.len() {
            self.textures[i as usize].as_ref()
        } else {
            None
        }
    }

    /// `LoadChar`: a glyph by its `Code` and `Elems`, or an item list (the character, its two
    /// corners); its texture, baseline, kernings and colour; its width.
    fn load_char(&mut self, rdr: &Value) -> Option<i32> {
        let ti = find_int_at(rdr, b"texture", 1) - 1;
        let height = self.texture(ti).map_or(0, |t| t.height as i32);
        let mut code = [0i32];
        let g: &mut Glyph;
        if rdr::find_int(rdr, b"Code", &mut code) {
            let c = code[0] as u16;
            g = self.glyphs.entry(c).or_insert_with(|| Glyph::new(c));
            g.code = c;
            let elems = rdr::findtag(rdr, b"Elems");
            if matches!(elems, Some(rdr::Found::PastEnd)) {
                return None;
            }
            let elems = elems.and_then(|e| e.value());
            for e in elems.map_or(&[][..], Value::items) {
                let ul = rdr::findtag(e, b"UL").and_then(|f| f.value());
                let lr = rdr::findtag(e, b"LR").and_then(|f| f.value());
                let mut p = add_piece(ul, lr, height);
                let pos = read_point(Some(e), b"DispPos")?;
                let mut sx = [1.0f32];
                rdr::find_real(e, b"HorScale", &mut sx);
                let mut sy = [1.0f32];
                rdr::find_real(e, b"VertScale", &mut sy);
                p.sx = sx[0];
                p.sy = sy[0];
                p.x = pos[0] as i16;
                p.y = (-pos[1]) as i16;
                g.pieces.push(p);
            }
        } else {
            let first = rdr.item(0);
            let mut c = 0i32;
            if let Some(first) = first {
                if first.ty == rdr::STRING {
                    c = *first.string()?.first().unwrap_or(&0) as i32;
                } else if first.ty == rdr::INTEGER {
                    c = first.int();
                }
            }
            code[0] = c;
            let c = c as u16;
            g = self.glyphs.entry(c).or_insert_with(|| Glyph::new(c));
            g.code = c;
            g.pieces.push(add_piece(rdr.item(1), rdr.item(2), height));
        }
        g.tex = ti as i16;
        g.baseline = find_int_at(rdr, b"baseline", 0) as i16;
        g.lkern = find_int_at(rdr, b"lKerning", 0) as i16;
        g.rkern = find_int_at(rdr, b"rKerning", 0) as i16;
        if rdr::findtag(rdr, b"color").is_some() {
            let c = rdr::find_pnt3d(rdr, b"color");
            // (an unread PNT3D is the stack's: refuse rather than guess)
            let c = c?;
            g.colored = true;
            g.color = [c[0] as i32, c[1] as i32, c[2] as i32, 128];
        }
        if code[0] == b' ' as i32 {
            g.advance = 8;
        }
        Some(g.width())
    }

    /// `GetGlyph`: the font's own; none for a carriage return; else a letter by the code's
    /// remainder (`(char)(code % 26 + 'A')`), else the first glyph.
    pub fn glyph(&self, code: u16) -> Option<&Glyph> {
        if let Some(g) = self.glyphs.get(&code) {
            return Some(g);
        }
        if code == b'\r' as u16 {
            return None;
        }
        if (0xAC00..0xD7A4).contains(&code) {
            // the composer (m_faces): none on the disc's faces (load refuses one)
        }
        let k = ((code % 26) as u8 + b'A') as i8 as i16 as u16;
        self.glyphs.get(&k).or_else(|| self.glyphs.values().next())
    }
}

/// `zrdr_findstring`.
fn findstring<'a>(rdr: &'a Value, tag: &[u8]) -> Option<&'a [u8]> {
    let t = rdr::findtag(rdr, tag)?.value()?;
    if t.ty == rdr::STRING {
        return t.string();
    }
    if t.ty == rdr::ARRAY {
        return t.item(0).and_then(Value::string);
    }
    None
}
