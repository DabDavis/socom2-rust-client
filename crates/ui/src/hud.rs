//! The in-mission HUD's 2D leaves (lane hud): what each `C2DBitmap` / `C2DString` / `C2DPoly` /
//! `C2DLine` Draw builds its packet from -- the port's `[hd]` lines (socom-port
//! modules/port_trace_hud.cpp) and the client's computed HUD (`client::hud`) both produce them.

/// One HUD draw call (`[hd]`, socom-port's modules/port_trace_hud.cpp): the state the leaf's
/// packet is built from, as the tick left it.
#[derive(Clone, Debug)]
pub enum Leaf {
    /// `CHUD::DrawPhase(phase)`.
    Phase(i32),
    /// (lane hud) Which object the next leaf is (`[hd] o`): `b'h'` an offset inside theHUD (the
    /// port's host layout), `b'm'` inside theMission, `b'a'` an address elsewhere.
    Obj { space: u8, off: u64 },
    /// `C2DBitmap::Draw(cam)` (no matrix) or `Draw(m, mgr)` (the matrix).
    Bitmap {
        on: bool,
        first: bool,
        flags: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        prim: u32,
        rgb: [[f32; 4]; 2],
        uv: [[f32; 4]; 2],
        texture: Option<String>,
        m: Option<[f32; 16]>,
    },
    /// `C2DString::Draw(cam)` (`reloc` false) or `Draw(mgr, cam, depth)`.
    Str {
        reloc: bool,
        on: bool,
        flags: u32,
        num_chars: i32,
        depth: i32,
        font: String,
        pos: [f32; 2],
        scale: f32,
        scale2: f32,
        off: [f32; 2],
        color: [f32; 4],
        centered: bool,
        right: bool,
        bright: bool,
        first_char: u32,
        spacing: f32,
        length: f32,
        num_lines: i32,
        short_length: i32,
        charwidth: f32,
        ty: i32,
        text: Vec<u8>,
    },
    /// `C2DPoly::Draw(cam)`.
    Poly {
        on: bool,
        flags: u32,
        prim: u32,
        rgb: [[f32; 4]; 3],
        uv: [[f32; 4]; 3],
        vertex: [[f32; 4]; 3],
        texture: Option<String>,
    },
    /// `C2DLine::Draw(cam)`: the object's words.
    Line { on: bool, flags: u32, words: Vec<u32> },
}


fn f4(w: &[u32]) -> [f32; 4] {
    std::array::from_fn(|i| f32::from_bits(w[i]))
}

/// A `[hd]` line's leaf: `kind` the word after `[hd]`, `it` the words after it, `line` the whole line
/// (a string's text is read between its first and last quote).
pub fn parse(kind: &str, it: &mut std::str::SplitAsciiWhitespace, line: &str) -> Option<Leaf> {
    let hex = |s: Option<&str>| s.and_then(|x| u32::from_str_radix(x, 16).ok());
    let int = |s: Option<&str>| s.and_then(|x| x.parse::<i32>().ok());
    Some(match kind {
        "P" => Leaf::Phase(int(it.next())?),
        "o" => {
            let space = it.next()?.bytes().next()?;
            Leaf::Obj { space, off: u64::from_str_radix(it.next()?, 16).ok()? }
        }
        "b" => {
            let m = it.next()? == "m";
            let on = it.next()? == "1";
            let first = it.next()? == "1";
            let flags = hex(it.next())?;
            let (x, y, w, h) = (int(it.next())?, int(it.next())?, int(it.next())?, int(it.next())?);
            let prim = hex(it.next())?;
            let v = words(it, 16)?;
            let tex = it.next()?;
            let mw = if m { Some(m16(&words(it, 16)?)) } else { None };
            Leaf::Bitmap {
                on,
                first,
                flags,
                x,
                y,
                w,
                h,
                prim,
                rgb: [f4(&v[0..4]), f4(&v[4..8])],
                uv: [f4(&v[8..12]), f4(&v[12..16])],
                texture: (tex != "-").then(|| tex.to_string()),
                m: mw,
            }
        }
        "s" => {
            let reloc = it.next()? == "r";
            let on = it.next()? == "1";
            let flags = hex(it.next())?;
            let num_chars = int(it.next())?;
            let depth = int(it.next())?;
            let font = it.next()?.to_string();
            let v = words(it, 10)?;
            let centered = it.next()? == "1";
            let right = it.next()? == "1";
            let bright = it.next()? == "1";
            let first_char = it.next()?.parse().ok()?;
            let spacing = f32::from_bits(hex(it.next())?);
            let length = f32::from_bits(hex(it.next())?);
            let num_lines = int(it.next())?;
            let short_length = int(it.next())?;
            let charwidth = f32::from_bits(hex(it.next())?);
            let ty = int(it.next())?;
            // the text: between the first and the last quote, \xNN escapes
            let a = line.find('"')?;
            let b = line.rfind('"')?;
            let raw = line.get(a + 1..b)?.as_bytes();
            let mut text = vec![];
            let mut i = 0;
            while i < raw.len() {
                if raw[i] == b'\\' && raw.get(i + 1) == Some(&b'x') && i + 3 < raw.len() {
                    text.push(u8::from_str_radix(std::str::from_utf8(&raw[i + 2..i + 4]).ok()?, 16).ok()?);
                    i += 4;
                } else {
                    text.push(raw[i]);
                    i += 1;
                }
            }
            Leaf::Str {
                reloc,
                on,
                flags,
                num_chars,
                depth,
                font,
                pos: [f32::from_bits(v[0]), f32::from_bits(v[1])],
                scale: f32::from_bits(v[2]),
                scale2: f32::from_bits(v[3]),
                off: [f32::from_bits(v[4]), f32::from_bits(v[5])],
                color: f4(&v[6..10]),
                centered,
                right,
                bright,
                first_char,
                spacing,
                length,
                num_lines,
                short_length,
                charwidth,
                ty,
                text,
            }
        }
        "p" => {
            let on = it.next()? == "1";
            let flags = hex(it.next())?;
            let (_x, _y) = (int(it.next())?, int(it.next())?);
            let prim = hex(it.next())?;
            let v = words(it, 36)?;
            let tex = it.next()?;
            Leaf::Poly {
                on,
                flags,
                prim,
                rgb: [f4(&v[0..4]), f4(&v[4..8]), f4(&v[8..12])],
                uv: [f4(&v[12..16]), f4(&v[16..20]), f4(&v[20..24])],
                vertex: [f4(&v[24..28]), f4(&v[28..32]), f4(&v[32..36])],
                texture: (tex != "-").then(|| tex.to_string()),
            }
        }
        "l" => {
            let on = it.next()? == "1";
            let flags = hex(it.next())?;
            Leaf::Line { on, flags, words: it.filter_map(|x| u32::from_str_radix(x, 16).ok()).collect() }
        }
        _ => return None,
    })
}

fn words(it: &mut dyn Iterator<Item = &str>, n: usize) -> Option<Vec<u32>> {
    (0..n).map(|_| it.next().and_then(|w| u32::from_str_radix(w, 16).ok())).collect()
}

fn m16(w: &[u32]) -> [f32; 16] {
    std::array::from_fn(|i| f32::from_bits(w[i]))
}
