//! The pause menu drawn (lane pplayer12): CZPauseTest's 2D objects (hud_pausemenu.cpp) as Init lays them out,
//! OpenPauseMenu turns them on and HudTick moves the bar and pulses the selected line; CZPauseTest::Draw's order
//! -- m_background (a C2DBitmapPoly over the screen, its corners 0 and 3 at 100, 1 and 2 at 0), then either the
//! question's m_panel2 tree or m_panel's (m_bitmap2a0 -> m_bitmap320 -> m_bitmap3a0 -> m_text420, the bar
//! m_poly6b0, ACCEPT, BACK) and the twelve lines. The state the menu keeps (`sim::pause::Pause`: open, the line,
//! the question and its yes) is the caller's; the strings are handed in (GetString's, the options').
//!
//! Held to the port record p12-pause-1 (`[hd]` leaves; client/tests/hud_pause.rs).

use crate::hud::Text;
use crate::hudmsg::BitmapPoly;
use crate::hudteam::Plain;
use ui::font::Font;
use ui::hud::Leaf;
use ui::string::Str;

/// The screen's width and height (data_004A44C4 / C8).
const W: f32 = 640.0;
const H: f32 = 448.0;
const COLOR0: [f32; 3] = [11.0, 21.0, 24.0];
const COLOR1: [f32; 3] = [35.0, 51.0, 56.0];
const COLOR2: [f32; 3] = [11.0, 45.0, 64.0];
const COLOR3: [f32; 3] = [35.0, 51.0, 56.0];
const PULSE_TO: [f32; 3] = [52.0, 76.5, 84.0];

/// The lines IsSelectable answers offline (the record p12-pause-1's drawn lines: RESUME, REPLAY MISSION, ABORT,
/// INVERT PITCH, HELP, AIM ASSIST, VIBRATION, FIREMODE/TACMAP; voice modulation, run and talk and the two network
/// lines off).
pub const SELECTABLE: [bool; 12] = [true, true, true, true, false, false, true, true, true, true, false, false];

/// One line: its text (none: never loaded, IsSelectable false) and whether it shows.
#[derive(Clone, Debug, Default)]
pub struct Line {
    pub text: Option<Vec<u8>>,
}

/// One HudTick's inputs from the menu's state (`sim::pause::Pause` before and after its tick).
#[derive(Clone, Copy, Debug, Default)]
pub struct TickIn {
    /// `m_open` at the tick's start and after it (a close this tick: ClosePauseMenu's data_00409080 = 1).
    pub open_before: bool,
    pub open: bool,
    /// `m_sel` at the tick's start (the bar's slide) and after the input.
    pub sel_before: usize,
    pub sel: usize,
    /// `m_socom2_bdc` at the tick's start (m_panel2 On / Off, the slide skipped) and after the input.
    pub panel_before: bool,
    pub panel: bool,
    /// `m_be4` (yes selected) after the input; `m_be0` (the question: 2 the abort's, 1 the replay's).
    pub yes: bool,
    pub question: i8,
    /// A line chosen (its m_flag3: the blink clock zeroed).
    pub chosen: bool,
    pub dt: f32,
}

/// The menu's drawn state.
#[derive(Clone, Debug)]
pub struct PauseDraw {
    /// data_004090A0 and s_pausePulseDir (statics: kept between opens).
    pub pulse: f32,
    pub dir: f32,
    /// m_poly6b0's top (the bar's place); None until the menu first opens.
    pub bar_y: Option<f32>,
    /// The lines' y (Init: 155 + 21 n over the selectable lines).
    pub line_y: [Option<f32>; 12],
    /// m_poly6b0's colour (Init's COLOR2 until the first HudTick pulses it) and the pulsed line's (HudTick's
    /// SetColor of `m_items[m_sel]`; the others reset to 100 each tick).
    pub bar_color: [f32; 3],
    pub line_color: Option<(usize, [f32; 3])>,
    /// (lane pplayer13) data_00409080: the menu draws while closed (ClosePauseMenu sets it, TickOffState's fade
    /// clears it once every group is at 0).
    pub fading: bool,
    /// The fade's four groups' transparencies: m_background's corners 0 and 3; m_bitmap2a0 (with m_poly6b0 and
    /// m_bitmap3a0); m_panel (with m_bitmap320); m_text420 (with ACCEPT, BACK and the lines).
    pub tr_bg: f32,
    pub tr_bitmap: f32,
    pub tr_panel: f32,
    pub tr_text: f32,
    /// The lines' transparencies (128 as OpenPauseMenu and a step leave them; the fade's; the blink's).
    pub line_tr: [f32; 12],
    /// s_pauseBlink (data_003DC418): the chosen line's blink clock, -1 idle.
    pub blink: f32,
    /// m_panel2's On (HudTick's first statement, from m_socom2_bdc at the tick's start).
    pub panel2_on: bool,
    /// The question's YES / NO texts' and inner boxes' colours (m_text1080 / m_bitmap1120, m_text1220 /
    /// m_bitmap12c0).
    pub yes_no: [([f32; 3], [f32; 3]); 2],
}

impl Default for PauseDraw {
    fn default() -> Self {
        PauseDraw {
            pulse: 0.0,
            dir: 1.0,
            bar_y: None,
            line_y: [None; 12],
            bar_color: COLOR2,
            line_color: None,
            fading: false,
            tr_bg: 0.0,
            tr_bitmap: 100.0,
            tr_panel: 80.0,
            tr_text: 110.0,
            line_tr: [128.0; 12],
            blink: -1.0,
            panel2_on: false,
            yes_no: [([100.0; 3], COLOR3); 2],
        }
    }
}

fn plain(r: [f32; 4], c: [f32; 3], trans: f32) -> Plain {
    let mut p = Plain::new(false);
    p.b.load(r[0], r[1], r[2], r[3], None);
    p.b.set_color(c[0], c[1], c[2]);
    p.b.set_trans(trans);
    p
}

fn text(scale: f32, s: &[u8], font: &Font, x: f32, y: f32, centred: bool, color: [f32; 4]) -> Text {
    let mut t = Str::load(scale, s, font, x, y);
    t.centered = centred;
    t.color = color;
    t.update_pos(font);
    Text { on: true, s: t }
}

/// The bar's top for a line at `y` (`(int)(m_posy + m_socom2_80) - 21 - -2`: m_socom2_80 0 here).
fn bar_target(y: f32) -> f32 {
    (y as i32) as f32 - 21.0 - -2.0
}

/// A string as Load leaves it (its transparency the font's: never SetTrans-ed), the colour set.
fn text_rgb(s: &[u8], font: &Font, x: f32, y: f32, rgb: [f32; 3]) -> Text {
    let mut t = Str::load(1.1, s, font, x, y);
    t.centered = true;
    t.color[..3].copy_from_slice(&rgb);
    t.update_pos(font);
    Text { on: true, s: t }
}

/// The pulsed text's and box's colours at pulse `p` (HudTick's: `100 + 28 p, 100 + 28 p, 100 - 36 p`; the box's
/// `from + (to - from) p`, from s_pauseColor3).
fn pulsed(p: f32) -> ([f32; 3], [f32; 3]) {
    let d: [f32; 3] = std::array::from_fn(|i| PULSE_TO[i] - COLOR3[i]);
    (
        [100.0 + 28.0 * p, 100.0 + 28.0 * p, 100.0 + -36.0 * p],
        [COLOR3[0] + d[0] * p, COLOR3[1] + d[1] * p, COLOR3[2] + d[2] * p],
    )
}

/// The question's texts (SetStrings: ReInit's): the abort's (m_textcf0, d88, e20) and the replay's (eb8, f50,
/// fe8), each at 165, 185, 205.
const ASK_ABORT: [&[u8]; 3] = [b"Are you sure you want", b"to abort the game?", b" "];
const ASK_REPLAY: [&[u8]; 3] = [b"Are you sure you want", b"to replay the mission?", b" "];

impl PauseDraw {
    /// Init's places of the lines that show (`selectable`).
    pub fn init(&mut self, selectable: &[bool; 12]) {
        let mut n = 0;
        for (i, s) in selectable.iter().enumerate() {
            self.line_y[i] = s.then(|| {
                let y = 155.0 + 21.0 * n as f32;
                n += 1;
                y
            });
        }
    }

    /// The tick that opens the menu: HudTick's slide on the line selected before (m_panel2 off: the menu was closed),
    /// TickOffState's OpenPauseMenu -- the bar at the first line, the transparencies set (the background's corners
    /// 100, m_panel 80, m_bitmap2a0 / m_poly6b0 100, m_bitmap320 80, m_bitmap3a0 100, the title and prompts 110, the
    /// lines 128 and their colours 100) -- then the blink's step.
    pub fn open(&mut self, sel_before: usize, dt: f32) {
        self.panel2_on = false;
        self.slide(sel_before, dt);
        self.bar_y = self.line_y[0].map(bar_target);
        self.tr_bg = 100.0;
        self.tr_panel = 80.0;
        self.tr_bitmap = 100.0;
        self.tr_text = 110.0;
        self.line_tr = [128.0; 12];
        self.line_color = None;
        self.blink_step(0, dt);
    }

    /// HudTick's slide: the bar toward the line `sel` (400 a second within 31, else at once).
    fn slide(&mut self, sel: usize, dt: f32) {
        let (Some(cur), Some(y)) = (self.bar_y, self.line_y.get(sel).copied().flatten()) else {
            return;
        };
        let target = bar_target(y);
        if target != cur {
            let dir = if target < cur { -1.0f32 } else { 1.0 };
            let dist = (target - cur).abs();
            let mut ny = if dist <= 31.0 {
                cur + 1.0 * (400.0 * (dir * dt))
            } else {
                cur + 640.0 * dir
            };
            if dir == -1.0 {
                if ny < target {
                    ny = target;
                }
            } else if ny > target {
                ny = target;
            }
            self.bar_y = Some(ny);
        }
    }

    /// HudTick's last part: the chosen line's blink (0 for 0.1 s, 128 to 0.2, 0 to 0.3, then 128 and idle).
    fn blink_step(&mut self, sel: usize, dt: f32) {
        if !(self.blink < 0.0) {
            self.blink += dt;
            let hi = !(self.blink < 0.1) && self.blink < 0.2;
            self.line_tr[sel] = if hi || self.blink >= 0.3 { 128.0 } else { 0.0 };
            if !(self.blink < 0.3) {
                self.blink = -1.0;
            }
        }
    }

    /// One HudTick that did not open the menu: m_panel2 On / Off by the question at the tick's start; the bar slid
    /// toward the line selected at the start (not with the question up: the slide runs before the input); closed,
    /// TickOffState's fade while data_00409080 holds -- each group's transparency less 300 dT, floored at 0, the
    /// flag cleared once all four are; open, a step resets the lines to 128, a close starts the fade, the pulse
    /// stepped by 7 dT and turned at 0 and 1, then the question's YES / NO (the selected one pulsed) or the selected
    /// line and the bar coloured; a chosen line's blink.
    pub fn tick(&mut self, t: &TickIn) {
        self.panel2_on = t.panel_before;
        if !t.panel_before {
            self.slide(t.sel_before, t.dt);
        }
        if !t.open_before {
            if self.fading {
                let k = 300.0 * t.dt;
                let step = |v: f32| {
                    let x = v - k;
                    if x < 0.0 { (0.0, true) } else { (x, false) }
                };
                let (bg, d0) = step(self.tr_bg);
                let (bm, d1) = step(self.tr_bitmap);
                let (pn, d2) = step(self.tr_panel);
                let (tx, d3) = step(self.tr_text);
                (self.tr_bg, self.tr_bitmap, self.tr_panel, self.tr_text) = (bg, bm, pn, tx);
                self.line_tr = [tx; 12];
                if d0 && d1 && d2 && d3 {
                    self.fading = false;
                }
            }
        } else {
            if !t.panel_before && t.sel != t.sel_before {
                self.line_tr = [128.0; 12];
            }
            if !t.open {
                // ClosePauseMenu
                self.fading = true;
            }
            self.pulse += self.dir * (7.0 * t.dt);
            if self.pulse > 1.0 {
                self.pulse = 1.0;
                self.dir = -self.dir;
            }
            if self.pulse < 0.0 {
                self.pulse = 0.0;
                self.dir = -self.dir;
            }
            let (tc, bc) = pulsed(self.pulse);
            if t.panel {
                self.line_color = None;
                let k = if t.yes { 0 } else { 1 };
                self.yes_no[k] = (tc, bc);
                self.yes_no[1 - k] = ([100.0; 3], COLOR3);
            } else {
                self.line_color = Some((t.sel, tc));
                self.bar_color = bc;
            }
        }
        if t.chosen {
            self.blink = 0.0;
        }
        self.blink_step(t.sel, t.dt);
    }

    /// Whether CZPauseTest::Draw draws (`m_open` or data_00409080).
    pub fn drawn(&self, open: bool) -> bool {
        open || self.fading
    }

    /// CZPauseTest::Draw's leaves: `lines` the twelve lines' texts (None: not selectable), `title` the mission's
    /// name (m_text420: None, the line left out), `panel` m_socom2_bdc and `question` m_be0 (2 the abort's, 1 the
    /// replay's): the question's m_panel2 tree instead of the menu's.
    pub fn leaves(
        &self,
        lines: &[Option<Vec<u8>>; 12],
        title: Option<&[u8]>,
        panel: bool,
        question: i8,
        font: &Font,
        face: &str,
        out: &mut Vec<Leaf>,
    ) {
        let mut bg = BitmapPoly::default();
        bg.set_rect(0.0, 0.0, W, H);
        bg.set_color(0.0, 0.0, 0.0);
        bg.set_trans_at(1, 0.0);
        bg.set_trans_at(2, 0.0);
        bg.set_trans_at(0, self.tr_bg);
        bg.set_trans_at(3, self.tr_bg);
        bg.leaves(out);
        if panel {
            // m_panel2 (Init's SetPos: 320 -/+ 138, 125-275) and m_bitmapbf0 (320 -/+ 128, 135-265); an off root
            // draws nothing below it
            let mut p2 = plain([182.0, 125.0, 458.0, 275.0], COLOR1, 80.0);
            p2.on = self.panel2_on;
            out.push(p2.leaf());
            if !p2.on {
                return;
            }
            out.push(plain([192.0, 135.0, 448.0, 265.0], COLOR0, 100.0).leaf());
            for (k, ask) in [ASK_ABORT, ASK_REPLAY].iter().enumerate() {
                let on = (k == 0) == (question == 2);
                for (i, s) in ask.iter().enumerate() {
                    let mut t = text_rgb(s, font, W / 2.0, 165.0 + 20.0 * i as f32, [100.0; 3]);
                    t.on = on;
                    out.push(t.leaf(face));
                }
            }
            // the boxes: outer (4 wider) then inner, YES at 320 - 60, NO at 320 + 60, 223-249; then YES, NO at 245
            let bx = |c: f32, grow: f32, rgb: [f32; 3]| {
                let mut p = Plain::new(false);
                p.b.load(c - 40.0 - grow, 223.0 - grow, grow + (40.0 + c), 249.0 + grow, None);
                p.b.set_color(rgb[0], rgb[1], rgb[2]);
                p.leaf()
            };
            out.push(bx(260.0, 4.0, COLOR3));
            out.push(bx(260.0, 0.0, self.yes_no[0].1));
            out.push(bx(380.0, 4.0, COLOR3));
            out.push(bx(380.0, 0.0, self.yes_no[1].1));
            out.push(text_rgb(b"YES", font, 260.0, 245.0, self.yes_no[0].0).leaf(face));
            out.push(text_rgb(b"NO", font, 380.0, 245.0, self.yes_no[1].0).leaf(face));
            return;
        }
        out.push(plain([164.0, 119.0, 476.0, 361.0], COLOR1, self.tr_panel).leaf());
        out.push(plain([170.0, 125.0, 470.0, 355.0], COLOR0, self.tr_bitmap).leaf());
        out.push(plain([164.0, 56.0, 476.0, 106.0], COLOR1, self.tr_panel).leaf());
        out.push(plain([170.0, 62.0, 470.0, 100.0], COLOR0, self.tr_bitmap).leaf());
        let prompt = [128.0, 128.0, 64.0, self.tr_text];
        if let Some(title) = title {
            out.push(text(1.3, title, font, W / 2.0, 92.0, true, prompt).leaf(face));
        }
        let mut bar = BitmapPoly::default();
        bar.set_color(COLOR2[0], COLOR2[1], COLOR2[2]);
        bar.set_trans(self.tr_bitmap);
        if let Some(y) = self.bar_y {
            bar.set_rect(171.0, y, 297.0, 21.0);
        }
        bar.set_color(self.bar_color[0], self.bar_color[1], self.bar_color[2]);
        bar.leaves(out);
        // (Init's SetString(" ", true) after the Load: the strings drawn are the Load's -- the record's)
        out.push(text(0.8, b"\xa6 ACCEPT", font, 245.0, 345.0, false, prompt).leaf(face));
        out.push(text(0.8, b"\xac BACK", font, 337.0, 345.0, false, prompt).leaf(face));
        for (i, l) in lines.iter().enumerate() {
            match (l, self.line_y[i]) {
                (Some(s), Some(y)) => {
                    let c = match self.line_color {
                        Some((k, c)) if k == i => [c[0], c[1], c[2], self.line_tr[i]],
                        _ => [100.0, 100.0, 100.0, self.line_tr[i]],
                    };
                    out.push(text(1.1, s, font, W / 2.0, y, true, c).leaf(face));
                }
                _ => {
                    let mut t = Text {
                        on: false,
                        s: Str::default(),
                    };
                    t.s.text = l.clone().unwrap_or_default();
                    out.push(t.leaf("-"));
                }
            }
        }
    }
}

/// (lane pplayer13) OpenPauseMenu's title: `TranslateString(func_002A42A0(&theMission))`. func_002A42A0 has no
/// source (r0001 0x2A42A0, two instructions: `jr ra; addiu v0, a0, 0xA0`) -- the address of CMission's
/// m_description, which CMission::Read copies from mission.rdr's "description" ("MISSION DESCRIPTION : MISSING"
/// without one; a 0x40 buffer).
pub fn mission_name(mission_rdr: &gamez::rdr::Value, tables: &ui::loc::Tables) -> Vec<u8> {
    let desc = ui::design::findstring(mission_rdr, b"description").unwrap_or(b"MISSION DESCRIPTION : MISSING");
    ui::menu::translate(tables, desc)
}
