//! The pop-up's looks (`ztwod/zui_2d.cpp` CPopUpDialog): what its POPUP command sets up
//! (TickZAnimCmd: the background, the place, the text and its offset, and with YESNO the two
//! buttons, each with three looks), what its Tick moves (the buttons' caption pulse, a press's end)
//! and what its Draw sends -- the bitmap, the two buttons when a valve takes the answer, the text
//! (a `CWrappedText`: laid out in lines by its SetString, each line a string), then
//! `zVid_Scissor(0, 0, 640, 448)`.
//!
//! The dialog is one object for the whole front end (`CMenuStack::GetPopUp()`): its buttons'
//! states and their pulse carry over from one pop-up to the next. Its font is the menu's (each
//! LoadFromDesign stores it and calls `Load`); the text's lines take the font the text had when the
//! command laid them out, and the colour it had BEFORE the command's own `SetColor` (SetString
//! runs first).
//!
//! Not modelled (refused when met): a 2D object it holds instead (`m_32c`), the INPUT_STRING text.

use crate::font::Font;
use crate::string::Str;

/// A YES or NO button's command (CPopUpButtonCmd) and its state (C2DButton: `m_state`, the
/// caption's `C2DString` pulse, `m_pressTime`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Button {
    /// The looks' image names and TEXT_COLORs: [`FOCUS`] (`m_pressed`: SetActive's, its caption
    /// pulsing 0.5..1 over 0.5 s), [`NORMAL`], [`PRESS`] (`m_active`: Slot27's).
    pub tex: [Vec<u8>; 3],
    pub color: [[f32; 3]; 3],
    /// POS, WIDTH and HEIGHT (`_fWidth`, `_fHeight`), TEXTOFFSET, HCENTERED, SCALE.
    pub pos: [i32; 2],
    pub size: [f32; 2],
    pub text: [i32; 2],
    pub centered: bool,
    pub scale: f32,
    /// `_szCaption` (`None`: a null name).
    pub caption: Option<Vec<u8>>,
    /// The look shown (`None`: none yet), the caption's pulse on, its `m_elapsedTime` and alpha,
    /// `m_pressTime`.
    pub shown: Option<usize>,
    pub pulse: bool,
    pub elapsed: f32,
    pub cap_trans: f32,
    pub press: f32,
}

pub const FOCUS: usize = 0;
pub const NORMAL: usize = 1;
pub const PRESS: usize = 2;

impl Button {
    /// A look shown (SetActive, SetNormal, Slot27 and the press's end: the background's texture,
    /// the caption's scale and style -- its colour, alpha 100, the pulse for the focus look).
    fn show(&mut self, look: usize) {
        self.shown = Some(look);
        self.pulse = look == FOCUS;
        self.cap_trans = 100.0;
    }
    /// `C2DButton::SetActive` (the pop-up's buttons take input: C2D's constructor).
    pub fn set_active(&mut self) {
        self.show(FOCUS);
    }
    /// `C2DButton::SetNormal`.
    pub fn set_normal(&mut self) {
        self.press = 0.0;
        self.show(NORMAL);
    }
    /// `C2DButton::Slot27`: pressed for 0.2 s.
    pub fn press(&mut self) {
        self.press = 0.2;
        self.show(PRESS);
    }
    /// `C2DButton::Tick`: the caption's pulse (C2DString::Tick, STRING_PULSE: 0.5..1 over 0.5 s),
    /// the background's (none: its looks have no period), the press's end (the focus look again).
    pub fn tick(&mut self, dt: f32) {
        if self.pulse {
            let (time, min, max) = (0.5f32, 0.5f32, 1.0f32);
            self.elapsed += dt / 2.0;
            if !(self.elapsed <= time) {
                self.elapsed -= time;
            }
            let s = (3.14f32 * (self.elapsed / time)).sin();
            self.cap_trans = 128.0 * (min + s * (max - min));
        }
        if self.press > 0.0 {
            if self.press > dt {
                self.press -= dt;
            } else {
                self.press = 0.0;
                self.show(FOCUS);
            }
        }
    }
}

/// The dialog's looks.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// A POPUP command ran.
    pub set: bool,
    /// The background's name, `m_width`, `m_height`, `m_textOffset`.
    pub background: Vec<u8>,
    pub size: [i32; 2],
    pub text_off: [i32; 2],
    /// The text as SetString got it, the face, scale and colour it was laid out with (the lines'
    /// colour: the text's before the command's SetColor), the width it wraps to.
    pub text: Vec<u8>,
    pub face: Vec<u8>,
    pub scale: f32,
    pub line_color: [f32; 3],
    pub width: f32,
    /// The text's colour after the command (the next command's lines take it).
    pub color: [f32; 3],
    /// A valve takes the answer (`m_330`): the buttons are drawn.
    pub yesno: bool,
    pub buttons: [Button; 2],
    /// What the dialog met that is not modelled.
    pub refused: Option<String>,
}

impl Default for Look {
    /// The constructor's: the text white (C2DString's), no command yet.
    fn default() -> Look {
        Look {
            set: false,
            background: vec![],
            size: [0; 2],
            text_off: [0; 2],
            text: vec![],
            face: vec![],
            scale: 1.0,
            line_color: [255.0; 3],
            width: 0.0,
            color: [255.0; 3],
            yesno: false,
            buttons: Default::default(),
            refused: None,
        }
    }
}

fn h(rec: &[u8], o: usize) -> u16 {
    rec.get(o..o + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
}
fn w(rec: &[u8], o: usize) -> i32 {
    rec.get(o..o + 4).map_or(0, |b| i32::from_le_bytes(b.try_into().unwrap()))
}
fn f(rec: &[u8], o: usize) -> f32 {
    f32::from_bits(w(rec, o) as u32)
}
fn b(rec: &[u8], o: usize) -> u8 {
    rec.get(o).copied().unwrap_or(0)
}

impl Look {
    /// `CPopUpDialog::TickZAnimCmd` on its command's record (CPopUpAnimCmd): `name` an index's name
    /// in the running anim, `string` a string table's text by id, `face` the menu's font.
    pub fn command(&mut self, rec: &[u8], name: &dyn Fn(u8) -> Option<Vec<u8>>, string: &dyn Fn(u16) -> Vec<u8>, face: &[u8]) {
        self.set = true;
        let text = match h(rec, 0x12) {
            0 => name(b(rec, 0x10)),
            id => Some(string(id)),
        };
        if text.as_deref() == Some(b"INPUT_STRING") {
            self.refused = Some("a pop-up showing the INPUT_STRING argument".into());
        }
        self.size = [w(rec, 0x24), w(rec, 0x20)];
        self.text_off = [w(rec, 0x2C), w(rec, 0x28)];
        self.yesno = b(rec, 0x52) != 0;
        if self.yesno {
            for (k, at) in [0x54usize, 0xA0].into_iter().enumerate() {
                let r = &rec[at.min(rec.len())..];
                let bt = &mut self.buttons[k];
                bt.caption = match h(r, 0x16) {
                    0 => name(b(r, 0x14)),
                    id => Some(string(id)),
                };
                bt.size = [w(r, 0xC) as f32, w(r, 0x10) as f32];
                bt.scale = f(r, 0x48);
                bt.pos = [w(r, 4), w(r, 8)];
                bt.text = [w(r, 0x18), w(r, 0x1C)];
                for s in 0..3 {
                    bt.tex[s] = name(b(r, s)).unwrap_or_default();
                    for c in 0..3 {
                        bt.color[s][c] = w(r, 0x20 + 12 * s + 4 * c) as f32;
                    }
                }
                bt.centered = b(r, 0x44) == 1;
            }
            self.buttons[0].set_active();
            self.buttons[1].set_normal();
        }
        // the text: its scale, width, SetString(text, false) (laid out in the colour it has), then
        // its colour
        self.scale = f(rec, 0x30);
        self.width = (self.size[0] - self.text_off[0] * 2) as f32;
        self.text = text.unwrap_or_default();
        self.face = face.to_vec();
        self.line_color = self.color;
        self.color = [w(rec, 0x34) as f32, w(rec, 0x38) as f32, w(rec, 0x3C) as f32];
        self.background = name(b(rec, 0x14)).unwrap_or_default();
    }

    /// `CPopUpDialog::Tick`: the two buttons' ticks.
    pub fn tick(&mut self, dt: f32) {
        for bt in &mut self.buttons {
            bt.tick(dt);
        }
    }
}

/// `CWrappedText::SetString(s, false)`: the lines, each a string at the text's scale times the
/// font's factor, in the running colour and bold state -- leading spaces and new lines skipped,
/// characters added while the line is narrower than `width` or has no space to go back to, `#C`
/// and three bytes a colour (ending the line), `#B` the bold toggled (and kept), a new line ending
/// it; a line past the width backed up to its last space. `spacing` is the text's `GetSpacing`.
pub fn wrap(text: &[u8], font: &Font, scale: f32, width: f32, spacing: f32, color: [f32; 3]) -> Vec<Str> {
    let mut out = vec![];
    if text.is_empty() {
        return out;
    }
    let len = text.len();
    let at = |i: usize| text.get(i).copied().unwrap_or(0);
    let mut color = color;
    let mut bold = false;
    let mut pos = 0usize;
    while pos < len {
        let mut line = Str {
            scale: scale * font.scale_factor,
            spacing,
            ..Str::default()
        };
        // SetFont: an opaque string takes the font's opacity
        line.color[3] = 128.0 * font.opacity;
        line.color[..3].copy_from_slice(&color);
        line.update_pos(font);
        line.bright = bold;
        let mut lastspace = 0usize;
        let mut any = false;
        while (at(pos) == b' ' || at(pos) == b'\n') && pos < len {
            pos += 1;
        }
        while pos < len && (line.length.unwrap_or(0.0) < width || lastspace == 0) {
            if at(pos) == b' ' {
                lastspace = pos;
            }
            if at(pos) == b'#' && at(pos + 1) == b'C' && pos + 4 < len {
                color = [at(pos + 2) as i8 as f32, at(pos + 3) as i8 as f32, at(pos + 4) as i8 as f32];
                pos += 5;
                break;
            }
            if at(pos) == b'#' && at(pos + 1) == b'B' {
                bold = !bold;
            }
            line.text.push(at(pos));
            any = true;
            line.update_pos(font);
            pos += 1;
            if at(pos) == b'\n' {
                break;
            }
        }
        if !(line.length.unwrap_or(0.0) < width) && lastspace > 0 && lastspace < pos {
            loop {
                if at(pos) == b'#' && at(pos + 1) == b'B' {
                    bold = !bold;
                }
                if line.text.len() > 1 {
                    line.text.pop();
                }
                pos -= 1;
                if !(lastspace < pos) {
                    break;
                }
            }
        }
        if any {
            out.push(line);
        }
    }
    out
}
