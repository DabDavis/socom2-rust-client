//! A TELETYPE's typing (`ztwod/zui_2d.cpp` CTeleType: LoadSpec, SetString, Tick, the commands it
//! takes in TickZAnimCmd), measured with C2DString's own arithmetic (`c2dstring.cpp` AddCharacter,
//! UpdatePos -- the string module's), for the one thing the scripts see of it: the menu's
//! `ON_TTY_DONE` event (21) when the text is typed out.
//!
//! What its Draw reads is kept too (`ui::menu`'s TELETYPE packets): the cursor's pulse and fade
//! (`m_cc`, the cursor bitmap's alpha), the window (`m_shown`, the scroll `m_1a8`), the string's
//! colour, alignment and spacing. Not modelled: the typing noise, C2DString::Tick's flash (a
//! teletype's string is never STRING_PULSE).

use crate::font::Font;
use crate::string::{self, Str};

/// `g_fTtySpeedFactor` (1; OnSetTtySpeedFactor sets it).
pub const SPEED_FACTOR: f32 = 1.0;

/// A `CTeleType`'s typing state.
#[derive(Clone, Debug)]
pub struct Tty {
    /// The string shown so far (`m_string`), its scale (`m_scale`) and its last measure.
    pub shown: Str,
    /// `m_text` (the text to type, NUL past its end), `m_len`, `m_typed`.
    pub text: Vec<u8>,
    pub len: i32,
    pub typed: i32,
    /// `m_e8` (the typing clock, in length), `m_f0` (the line's start), `m_cc`, `m_1a0` (a #P
    /// pause), `m_interval`, `m_maxLength`.
    pub e8: f32,
    pub f0: f32,
    pub cc: f32,
    pub pause: f32,
    pub interval: f32,
    pub max_length: f32,
    /// `m_pulseRate` (1 for none), `m_fadeCursor`, `m_showCursor`, the cursor bitmap's alpha
    /// (`m_cursor`'s `SetTrans`: 128 from LoadSpec).
    pub pulse_rate: f32,
    pub fade_cursor: bool,
    pub show_cursor: bool,
    pub cursor_trans: f32,
    /// (lane snd5) The typing noises played (PlayCountSound: the menu state's count sound), and
    /// `g_bTtyNoise` off (`quiet`: finish's ticks).
    pub noise: u32,
    pub quiet: bool,
    /// `m_shown` (MAXHEIGHT: the window's height, -1 none), `m_1a8` (the lines scrolled past).
    pub window: i32,
    pub scroll: i32,
    /// The spec names a FONT of its own (LoadSpec's alternate font).
    pub own_font: bool,
}

impl Tty {
    /// `LoadSpec` (CRenderableString's first: the scale, `SetString(caption, true)` -- the
    /// teletype's own, through the vtable -- then the typing's interval and length, 100000 for
    /// none, the shown string emptied). `translate` is TranslateString.
    pub fn load(spec: &crate::design::TtySpec, translate: &dyn Fn(&[u8]) -> Vec<u8>) -> Tty {
        let mut t = Tty {
            shown: Str { scale: spec.scale, ..Str::default() },
            text: vec![],
            len: 0,
            typed: 0,
            e8: 0.0,
            f0: 0.0,
            cc: 0.0,
            pause: 0.0,
            interval: 0.0,
            max_length: 0.0,
            pulse_rate: 1.0,
            fade_cursor: false,
            show_cursor: true,
            cursor_trans: 128.0,
            noise: 0,
            quiet: false,
            window: -1,
            scroll: 0,
            own_font: spec.font.is_some(),
        };
        // CRenderableString::LoadSpec's: the alignment, the colour (SetColor: the alpha stays the
        // font's, SetFont's 128 * opacity, set by the caller), its height the spacing
        t.shown.centered = spec.hcentered;
        t.shown.right = spec.right;
        t.shown.color[..3].copy_from_slice(&spec.color);
        t.shown.spacing = spec.spacing;
        t.set_string(&translate(&spec.caption));
        t.interval = spec.interval;
        t.e8 = 0.0;
        t.f0 = 0.0;
        t.max_length = if spec.max_length == 0.0 { 100000.0 } else { spec.max_length };
        t.window = spec.max_height;
        t.shown.text.clear();
        t.pulse_rate = if spec.pulse_rate == 0.0 { 1.0 } else { spec.pulse_rate };
        t.cursor_trans = 128.0;
        t.show_cursor = !spec.no_cursor;
        t.fade_cursor = spec.fade_cursor;
        t
    }

    /// `CTeleType::SetString(s)` past its translation: the shown string emptied, the counters
    /// cleared and the text kept (nothing to type: the length and count zeroed).
    pub fn set_string(&mut self, s: &[u8]) {
        self.shown.text.clear();
        if s.is_empty() {
            self.len = 0;
            self.typed = 0;
            return;
        }
        self.typed = 0;
        self.e8 = 0.0;
        self.f0 = 0.0;
        self.len = s.len() as i32;
        self.cc = 0.0;
        self.scroll = 0;
        self.text = s.to_vec();
    }

    fn at(&self, i: i32) -> u8 {
        if i < 0 {
            return 0;
        }
        self.text.get(i as usize).copied().unwrap_or(0)
    }

    fn update_pos(&mut self, font: &Font) {
        self.shown.update_pos(font);
    }

    fn length(&self) -> f32 {
        self.shown.length.unwrap_or(0.0)
    }

    fn short_length(&self) -> i32 {
        self.shown.short_length.unwrap_or(0)
    }

    /// `AddCharacter(c)`: stored; but for a new line its advance added to the length AS IT WAS
    /// (`m_length += (int)m_length + advance`, SOCOM 1's) -- every reader measures again first.
    fn add_character(&mut self, c: u8, font: &Font) {
        self.shown.text.push(c);
        if c == b'\n' {
            return;
        }
        let Some(g) = font.glyph(c as i8 as i32 as u16) else { return };
        let mut x = self.length() as i32;
        if g.advance == -1 {
            x = (x as f32 + self.shown.scale2 * (self.shown.scale * g.width() as f32) * font.scale_factor) as i32;
        } else {
            x += g.advance as i32;
        }
        x += font.xpadding as i32 + g.rkern as i32;
        self.shown.length = Some(self.length() + x as f32);
    }

    /// `CTeleType::Tick(dT)`; `event` is told each time the menu would run `ON_TTY_DONE`.
    pub fn tick(&mut self, dt: f32, font: &Font, event: &mut dyn FnMut()) {
        let dt = dt * SPEED_FACTOR;
        const TWO_PI: f32 = 6.283_185_5;
        if self.pause > 0.0 {
            self.pause -= dt;
            self.cc += dt * self.pulse_rate;
            if self.cc > TWO_PI {
                self.cc -= TWO_PI;
            }
            self.cursor_trans = 96.0 + 32.0 * self.cc.sin();
            return;
        }
        self.update_pos(font);
        if !(self.typed < self.len) {
            if self.at(self.typed) != 0 {
                while self.at(self.typed) != 0 {
                    let c = self.at(self.typed);
                    self.typed += 1;
                    self.add_character(c, font);
                }
                // PlayCountSound: the typing noise (g_bTtyNoise)
                if self.typed > 0 && !self.quiet {
                    self.noise += 1;
                }
            }
            self.cc += dt * self.pulse_rate;
            if self.fade_cursor {
                if self.cc > 1.0 {
                    self.cc = 1.0;
                }
                self.cursor_trans = 128.0 * (1.0 - self.cc);
            } else {
                if self.cc > TWO_PI {
                    self.cc -= TWO_PI;
                }
                self.cursor_trans = 96.0 + 32.0 * self.cc.sin();
            }
            return;
        }
        let last = self.e8;
        let full = self.shown.scale * font.scale_factor;
        let mut wrap = false;
        if dt > 0.0 || (self.typed > 0 && self.at(self.typed - 1) == b' ') {
            // the next word, measured in a string of its own at the full scale
            let mut word = Str { scale: full, ..Str::default() };
            let mut i = self.typed;
            while i < self.len && self.at(i) != b' ' && self.at(i) != b'\n' {
                word.text.push(self.at(i));
                i += 1;
            }
            word.update_pos(font);
            if word.length.unwrap_or(0.0) + self.short_length() as f32 > self.max_length {
                wrap = true;
                self.typed -= 1;
            }
        }
        self.cursor_trans = 128.0;
        self.e8 += dt * self.interval * full;
        if (self.e8 > self.max_length && self.at(self.typed) == b' ' && self.short_length() as f32 > self.max_length) || wrap {
            self.shown.text.push(b'\n');
            self.f0 += self.short_length() as f32;
            self.e8 -= self.short_length() as f32;
            self.typed += 1;
            if self.e8 < 0.0 {
                self.e8 = 0.0;
            } else {
                self.tick(0.0, font, event);
            }
        } else if self.at(self.typed) == b'\n' {
            self.shown.text.push(b'\n');
            self.f0 = self.length();
            self.e8 = 0.01;
            self.typed += 1;
        } else if self.at(self.typed) == b'#' {
            self.typed += 1;
            if self.at(self.typed) == b'N' {
                self.shown.text.push(b'\n');
                self.f0 = self.length();
                self.e8 = 0.01;
                self.typed += 1;
            } else if self.at(self.typed) == b'P' {
                self.typed += 1;
                let mut buf = vec![];
                while self.at(self.typed) != b' ' && self.typed < self.len {
                    buf.push(self.at(self.typed));
                    self.typed += 1;
                }
                self.typed += 1;
                self.pause = atof(&buf);
            }
        } else if self.e8 + self.f0 > self.length() {
            if self.typed < self.len {
                // PlayCountSound: the typing noise (g_bTtyNoise)
                if dt > 0.0 && self.typed > 0 && !self.quiet {
                    self.noise += 1;
                }
                let n = string::utf8_len(&self.text, self.typed as usize).max(1);
                for _ in 0..n {
                    let c = self.at(self.typed);
                    self.add_character(c, font);
                    self.typed += 1;
                }
                self.update_pos(font);
                if self.typed == self.len {
                    event();
                }
                self.tick(0.0, font, event);
            } else if last + self.f0 <= self.length() {
                event();
            }
        }
    }

    /// The scroll commands (TickZAnimCmd's cases 2 and 3): typed out, `m_1a8` a line on while the
    /// lines past it outgrow the window (`down`), or a line back while above 0.
    pub fn scroll_cmd(&mut self, down: bool) {
        if self.typed < self.len {
            return;
        }
        if down {
            let lines = self.shown.num_lines.unwrap_or(0);
            if (lines - self.scroll) as f32 * self.shown.spacing > self.window as f32 {
                self.scroll += 1;
            }
        } else if self.scroll > 0 {
            self.scroll -= 1;
        }
    }

    /// The `Finish` command (TickZAnimCmd's case 4): typed out at once, `Tick(100000)` until done.
    pub fn finish(&mut self, font: &Font, event: &mut dyn FnMut()) {
        while self.typed < self.len {
            // g_bTtyNoise off for each tick: typed out in silence
            self.quiet = true;
            self.tick(100000.0, font, event);
            self.quiet = false;
        }
    }
}

fn atof(s: &[u8]) -> f32 {
    let t: String = s
        .iter()
        .map(|&c| c as char)
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-' || *c == '+')
        .collect();
    t.parse::<f64>().unwrap_or(0.0) as f32
}
