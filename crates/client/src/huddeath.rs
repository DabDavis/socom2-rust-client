//! (lane ai31) The HUD on the player's death, single player: CHUD::Tick's dead-player arm (the owner's
//! `m_socom2_e1_4` down, off the network: `SetupSpectatingText` -- the piggyback lines "KILLED BY" and the
//! killer's display name, `theHUD->Off()`, `m_letterbox.AddLetterbox()` -- every frame the menu state is none),
//! the piggyback lines' clock (`m_socom2_1a0e8`: set to 0 by the owner-died arm, the lines held at 100 and
//! faded out over half a second after ten), CLetterBox (hud_letterbox.cpp) and the death camera's flashes
//! (CHUD::Flash's CFlashFX, hud_fader.cpp: ticked and drawn by CCoreState::Tick after phase 14 and the
//! compass). Held to cb-die-1's `[hd]` leaves by `client/tests/hud_death.rs`.

use crate::hud::Text;
use ui::font::Font;
use ui::hud::Leaf;

const F_TEXTURE: u32 = 1 << 3;
const F_TRANS: u32 = 1 << 2;
const F_ON: u32 = 1 << 6;

/// An untextured C2DBitmap (the letterbox's bars, a fader): its leaf as the record prints it (no texture).
#[derive(Clone, Debug)]
pub struct Plain {
    pub on: bool,
    pub b: ui::bitmap::Bitmap,
}

impl Plain {
    /// `SetHasTexture(false)` (no handle: bit 4 of the prim cleared), `Load(x1, y1, x2, y2, 0)`, `SetColor(0, 0,
    /// 0)`, `SetTrans(a)`, `SetIsTrans(true)`, `Off()` -- the letterbox's and CFader's constructors.
    fn black(x2: f32, y2: f32, a: f32) -> Plain {
        let mut b = ui::bitmap::Bitmap::default();
        b.prim &= !0x10;
        b.load(0.0, 0.0, x2, y2, None);
        b.set_color(0.0, 0.0, 0.0);
        b.set_trans(a);
        b.trans = true;
        b.prim |= 0x40;
        Plain { on: false, b }
    }

    pub fn leaf(&self) -> Leaf {
        let b = &self.b;
        Leaf::Bitmap {
            on: self.on,
            first: true,
            flags: if b.prim & 0x10 != 0 { F_TEXTURE } else { 0 } | if b.trans { F_TRANS } else { 0 } | if self.on { F_ON } else { 0 },
            x: b.x,
            y: b.y,
            w: b.w,
            h: b.h,
            prim: b.prim,
            rgb: b.rgb,
            uv: b.uv,
            texture: None,
            m: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Slide {
    None,
    In,
    Out,
}

/// CLetterBox: two black bars, 127 of 128 opaque, slid 128 lines a second in to 64 lines deep or out to nothing.
#[derive(Clone, Debug)]
pub struct Letterbox {
    pub bars: [Plain; 2],
    /// `m_slidedir`: the constructor leaves it unset; every CHUD::Tick sets it (AddLetterbox or, for a living
    /// owner with no menu up, RemoveLetterbox) before the letterbox's Tick reads it.
    slide: Slide,
    pub curpos: f32,
}

impl Default for Letterbox {
    fn default() -> Self {
        Letterbox {
            bars: [Plain::black(1.0, 1.0, 127.0), Plain::black(1.0, 1.0, 127.0)],
            slide: Slide::None,
            curpos: 0.0,
        }
    }
}

impl Letterbox {
    /// `AddLetterbox`.
    pub fn add(&mut self) {
        self.slide = Slide::In;
        self.bars[0].on = true;
        self.bars[1].on = true;
    }

    /// `RemoveLetterbox`.
    pub fn remove(&mut self) {
        self.slide = Slide::Out;
    }

    /// `Tick` (the top bar sliding out spans zVid.renderWidth: 640 here).
    pub fn tick(&mut self, dt: f32) {
        match self.slide {
            Slide::In => {
                if self.curpos == 64.0 {
                    self.slide = Slide::None;
                    return;
                }
                self.curpos += 128.0 * dt;
                if !(self.curpos < 64.0) {
                    self.curpos = 64.0;
                    self.slide = Slide::None;
                }
            }
            Slide::Out => {
                if self.curpos == 0.0 {
                    self.slide = Slide::None;
                    return;
                }
                self.curpos -= 128.0 * dt;
                if self.curpos <= 0.0 {
                    self.curpos = 0.0;
                    self.slide = Slide::None;
                    self.bars[0].on = false;
                    self.bars[1].on = false;
                }
            }
            Slide::None => return,
        }
        self.bars[0].b.load(0.0, 0.0, 640.0, self.curpos, None);
        self.bars[1].b.load(0.0, 448.0, 640.0, 448.0 - self.curpos, None);
    }

    /// `Draw`: a bar only while it is on.
    pub fn leaves(&self, out: &mut Vec<Leaf>) {
        for b in &self.bars {
            if b.on {
                out.push(b.leaf());
            }
        }
    }
}

/// CFader's fade direction (CFader's `m_fadedir` at 0x80 and CFlashFX's own at 0xa0 are separate members:
/// FadeIn/FadeOut write the fader's, Flash and the phase change the flash's).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Dir {
    In,
    Out,
    Fade,
}

/// A CFlashFX (CHUD::Flash: a black full-screen fader, its minimum brightness and colour set, then Flash).
#[derive(Clone, Debug)]
pub struct Flash {
    pub bmp: Plain,
    fader_dir: Dir,
    fadetime: f32,
    fadetotal: f32,
    faderate: f32,
    brightness: f32,
    min_brightness: f32,
    dir: Dir,
    fade_duration: f32,
    fadein_time: f32,
    timer: f32,
}

impl Flash {
    /// `CHUD::Flash(brightness, color, fadeout, fade, fadein)`: CFader's constructor, SetMinBrightness, SetColor,
    /// CFlashFX::Flash (FadeOut inlined).
    pub fn new(min: f32, color: [f32; 3], fadeout: f32, fade: f32, fadein: f32) -> Flash {
        let mut f = Flash {
            bmp: Plain::black(640.0, 448.0, 128.0),
            fader_dir: Dir::In,
            fadetime: 0.0,
            fadetotal: 0.0,
            faderate: 0.0,
            brightness: 0.0,
            min_brightness: 0.0,
            dir: Dir::In,
            fade_duration: 0.0,
            fadein_time: 0.0,
            timer: 0.0,
        };
        // SetMinBrightness: the rate over the constructor's total of 0 (a division by zero, overwritten below)
        f.min_brightness = min;
        f.faderate = (1.0 - min) / f.fadetotal;
        f.bmp.b.set_color(color[0], color[1], color[2]);
        f.fade_duration = fade;
        f.fadein_time = fadein;
        f.dir = Dir::Out;
        f.timer = fadeout;
        f.fade_out(fadeout);
        f
    }

    fn fade_out(&mut self, t: f32) {
        self.fader_dir = Dir::Out;
        self.fadetime = t;
        self.fadetotal = t;
        self.brightness = 1.0;
        self.faderate = (1.0 - self.min_brightness) / self.fadetotal;
    }

    fn fade_in(&mut self, t: f32) {
        self.fader_dir = Dir::In;
        self.fadetime = t;
        self.fadetotal = t;
        self.brightness = self.min_brightness;
        self.faderate = (1.0 - self.min_brightness) / self.fadetotal;
    }

    /// `SetBrightness`: clamped to [min, 1], the bitmap that transparent.
    fn set_brightness(&mut self, f: f32) {
        self.brightness = f;
        if f > 1.0 {
            self.brightness = 1.0;
        } else if f < self.min_brightness {
            self.brightness = self.min_brightness;
        }
        self.bmp.b.set_trans(128.0 * (1.0 - self.brightness));
    }

    /// CFader::Tick.
    fn fader_tick(&mut self, dt: f32) {
        let dt = if dt < 0.1 { dt } else { 0.1 };
        if self.fadetime > 0.0 {
            self.bmp.on = true;
            if self.fader_dir == Dir::In {
                self.brightness += self.faderate * dt;
            } else {
                self.brightness -= self.faderate * dt;
            }
            self.set_brightness(self.brightness);
        } else if self.fader_dir == Dir::In {
            self.bmp.on = false;
        } else {
            self.bmp.on = true;
            self.brightness -= self.faderate * dt;
            self.set_brightness(self.brightness);
        }
        self.fadetime -= dt;
    }

    /// CFlashFX::Tick.
    pub fn tick(&mut self, dt: f32) {
        let dt = if dt < 0.1 { dt } else { 0.1 };
        self.fader_tick(dt);
        self.timer -= dt;
        match self.dir {
            Dir::Out => {
                if self.timer < 0.0 {
                    if self.fade_duration > 0.0 {
                        self.timer = self.fade_duration;
                        self.dir = Dir::Fade;
                    } else if self.fadein_time > 0.0 {
                        self.timer = self.fadein_time;
                        self.dir = Dir::In;
                        self.fade_in(self.timer);
                    }
                }
            }
            Dir::Fade => {
                if self.timer < 0.0 && self.fadein_time > 0.0 {
                    self.timer = self.fadein_time;
                    self.dir = Dir::In;
                    self.fade_in(self.timer);
                }
            }
            Dir::In => {}
        }
    }
}

/// CHUD's piggyback lines (`m_piggyback_text[6]`) and their clock.
#[derive(Clone, Debug)]
pub struct Piggyback {
    pub lines: [Text; 6],
    /// `m_socom2_1a0e8`: CHUD::Init's end leaves 0 (its -1 after the lines' Loads is overwritten there), so the
    /// mission's first ten seconds run it (lines 0-3 held at 100, then faded to 0 and the clock stopped at -1); the
    /// owner-died arm's 0 starts it again. ReInit_Init's -1 then 0 the same.
    pub clock: f32,
}

/// `s_piggyback_spacing`.
const SPACING: f32 = 18.0;

impl Piggyback {
    /// CHUD::Init: `Load(0.9, GetString(0xec46), font, 52, 25 + 18 i, true)`, Off, `SetColor(100, 100, 20)`; the clock
    /// 0 (Init's last line). Init's
    /// text is never drawn (SetupSpectatingText sets every line before it turns them on): left empty here.
    pub fn init(font: &Font) -> Piggyback {
        let lines = std::array::from_fn(|i| {
            let y = (25.0 + i as f32 * SPACING) as i32 as f32;
            let mut s = ui::string::Str::load(0.9, b"", font, 52.0, y);
            s.color[0] = 100.0;
            s.color[1] = 100.0;
            s.color[2] = 20.0;
            Text { on: false, s }
        });
        Piggyback { lines, clock: 0.0 }
    }

    /// CHUD::Tick's head: the clock run, the first four lines held at 100 on its first frame and faded out over half
    /// a second after ten (stopped at -1 once out).
    pub fn tick_clock(&mut self, dt: f32) {
        let first = self.clock == 0.0;
        if self.clock < 0.0 {
            return;
        }
        self.clock += dt;
        if self.clock > 10.0 && self.lines[0].s.color[3] > 0.0 {
            let mut trans = 100.0 * (1.0 - (self.clock - 10.0) / 0.5);
            if trans < 0.0 {
                trans = 0.0;
                self.clock = -1.0;
            }
            for l in &mut self.lines[..4] {
                l.s.color[3] = trans;
            }
        } else if first {
            for l in &mut self.lines[..4] {
                l.s.color[3] = 100.0;
            }
        }
    }

    /// SetupSpectatingText (menu state none): `killed_by` GetString(0xec4f), `name` the watched entity's display name
    /// (`m_socom2_fc4`: the killer's id, m_lastHitBy -- `None`: no such entity, both lines blank), both centred at
    /// half the render width; the rest blank; all six on. The caller then turns the HUD off and adds the letterbox.
    pub fn spectating(&mut self, killed_by: &[u8], name: Option<&[u8]>) {
        match name {
            Some(n) => {
                let l = &mut self.lines[0];
                l.s.text = killed_by.to_vec();
                l.s.centered = true;
                l.s.posx = 320.0;
                l.s.posy = 25.0;
                l.on = true;
                let l = &mut self.lines[1];
                l.s.text = n.to_ascii_uppercase();
                l.s.centered = true;
                l.s.posx = 320.0;
                l.s.posy = (25.0 + SPACING) as i32 as f32;
                l.on = true;
            }
            None => {
                self.lines[0].s.text = b" ".to_vec();
                self.lines[1].s.text = b" ".to_vec();
            }
        }
        for l in &mut self.lines[2..] {
            l.s.text = b" ".to_vec();
        }
        for l in &mut self.lines {
            l.on = true;
        }
    }

    /// A living owner's CHUD::Tick (menu state none): the six lines off.
    pub fn off(&mut self) {
        for l in &mut self.lines {
            l.on = false;
        }
    }

    pub fn leaves(&self, face: &str, out: &mut Vec<Leaf>) {
        for l in &self.lines {
            out.push(l.leaf(face));
        }
    }
}
