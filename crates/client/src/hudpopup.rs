//! The message pop-up drawn (lane hud6): hudOpenPopup's items (hud_scorepopup.cpp, OVL1 0x22B4A0) for the
//! message `client::popup::Popups::shown` hands over (lane pworld10) -- the text TranslateString'd, wrapped by
//! SkbWrapText (zui_skbkeys.cpp: by token, not by word) on the HUD's font at the message's scale over its width,
//! each line and the prompt a CHudBrightText (alpha 80) at `Message::layout`'s places, the backdrop and the frame
//! untextured CPlainBmps; CHudPopups::Draw's order: the frame, the backdrop, the lines, the prompt.
//!
//! Not held to a record (no port record traces the pop-up's items): the leaves follow the decomp as written.

use crate::hudteam::Plain;
use ui::font::Font;
use ui::hud::Leaf;
use ui::string::Str;

#[derive(Clone, Copy, PartialEq)]
enum Tok {
    Word,
    Space,
    Newline,
}

/// `SkbWrapText(lines, text, font, false, scale, width)`: the text cut into word, space and newline tokens (a
/// run of spaces one token), then `SkbWrapTokens` -- a line takes words while the line so far, measured as a
/// C2DString at `scale` (Load, UpdatePos: `m_length`), fits `width`; a newline ends it. `None` where a line's
/// first word does not fit (the game's false: the lines before it kept, the rest dropped -- `Some` of those
/// lines' count is not told apart here: the caller draws what came back).
pub fn wrap(text: &[u8], font: &Font, scale: f32, width: f32) -> (Vec<Vec<u8>>, bool) {
    let mut lines = vec![];
    if text.is_empty() {
        return (lines, true);
    }
    // (start, end, kind): a word's end set where it stops
    let mut toks: Vec<(usize, usize, Tok)> = vec![];
    let mut state: Option<Tok> = None;
    let mut i = 0;
    loop {
        let c = text.get(i).copied().unwrap_or(0);
        let newline = c == b'\n';
        let space = c == b' ';
        let not_end = c != 0 && !newline;
        let word_char = not_end && !space;
        if state == Some(Tok::Word) && !word_char {
            toks.last_mut().unwrap().1 = i;
        }
        let new_space = state != Some(Tok::Space) && space;
        if newline || new_space || (state != Some(Tok::Word) && word_char) {
            let k = if newline {
                Tok::Newline
            } else if space {
                Tok::Space
            } else {
                Tok::Word
            };
            toks.push((i, i, k));
            state = if newline { None } else { Some(k) };
        }
        if c == 0 {
            break;
        }
        i += 1;
    }
    let mut i = 0;
    while i < toks.len() {
        let first = i;
        let mut fits = true;
        let start = toks[i].0;
        let mut end = start;
        while fits && i < toks.len() {
            let t = toks[i];
            match t.2 {
                Tok::Word => {
                    let mut s = Str::load(scale, &text[start..t.1], font, 0.0, 0.0);
                    s.update_pos(font);
                    fits = s.length.unwrap_or(0.0) <= width;
                    if fits {
                        end = t.1;
                        i += 1;
                    } else if first == i {
                        return (lines, false);
                    }
                }
                Tok::Space => i += 1,
                Tok::Newline => {
                    fits = false;
                    i += 1;
                }
            }
        }
        lines.push(text[start..end].to_vec());
    }
    (lines, true)
}

/// A CHudBrightText: `Load(size, text, font, x, y, translate)` after its constructor's SetTrans(80) -- `text` as the
/// caller translated it (the tables' GetScale/GetOffset not modelled: the string tables carry none here).
fn bright(size: f32, text: &[u8], font: &Font, x: f32, y: f32) -> crate::hud::Text {
    let mut s = Str::load(size, text, font, x, y);
    s.color[3] = 80.0;
    s.update_pos(font);
    crate::hud::Text { on: true, s }
}

/// The open pop-up's leaves in CHudPopups::Draw's order; `text` the message's translated text, `prompt` the
/// common block's PromptText TRANSLATED (lane loop2: hud_scorepopup.cpp's `prompt->Load(textSize, ptext, font, textx,
/// texty, true)` -- C2DString::Load's last argument is `translate`, not a centring: the lines pass false, the prompt
/// true; read as "centred" the prompt drew `_60000_PRESS_TO_CONTINUE_MSG` raw, centred on its x). Whether the wrap held (false: a word
/// wider than the window -- the game keeps the lines before it).
pub fn leaves(
    m: &crate::popup::Message,
    c: &crate::popup::Common,
    text: &[u8],
    prompt: &[u8],
    font: &Font,
    face: &str,
    out: &mut Vec<Leaf>,
) -> bool {
    let probe = m.layout(c, 0);
    let (lines, ok) = wrap(text, font, probe.wrap_scale, probe.wrap_width);
    let l = m.layout(c, lines.len());
    let plain = |r: [f32; 4], color: [f32; 3], trans: f32| {
        let mut p = Plain::new(false);
        p.b.load(r[0], r[1], r[2], r[3], None);
        p.b.set_color(color[0], color[1], color[2]);
        p.b.set_trans(trans);
        p
    };
    out.push(plain(l.frame, l.frame_color, l.frame_trans).leaf());
    out.push(plain(l.bg, l.bg_color, l.bg_trans).leaf());
    for (line, y) in lines.iter().zip(&l.line_y) {
        out.push(bright(l.text_size, line, font, l.text_x, *y).leaf(face));
    }
    out.push(bright(l.text_size, prompt, font, l.text_x, l.prompt_y).leaf(face));
    ok
}
