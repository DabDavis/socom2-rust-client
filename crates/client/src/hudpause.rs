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
}

impl Default for PauseDraw {
    fn default() -> Self {
        PauseDraw { pulse: 0.0, dir: 1.0, bar_y: None, line_y: [None; 12], bar_color: COLOR2, line_color: None }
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

    /// OpenPauseMenu: the bar at the first line.
    pub fn open(&mut self) {
        self.bar_y = self.line_y[0].map(bar_target);
    }

    /// HudTick's drawn part, the menu open: the bar slid toward the line selected at the tick's start (`sel_before`:
    /// the slide runs before HandleSelectionInput; 400 a second within 31, else at once), the pulse stepped by 7 dT
    /// and turned at 0 and 1, the line selected after the input (`sel`) and the bar coloured by it.
    pub fn tick(&mut self, sel_before: usize, sel: usize, question: bool, dt: f32) {
        if !question
            && let (Some(cur), Some(y)) = (self.bar_y, self.line_y.get(sel_before).copied().flatten())
        {
            let target = bar_target(y);
            if target != cur {
                let dir = if target < cur { -1.0f32 } else { 1.0 };
                let dist = (target - cur).abs();
                let mut ny = if dist <= 31.0 { cur + 1.0 * (400.0 * (dir * dt)) } else { cur + 640.0 * dir };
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
        self.pulse += self.dir * (7.0 * dt);
        if self.pulse > 1.0 {
            self.pulse = 1.0;
            self.dir = -self.dir;
        }
        if self.pulse < 0.0 {
            self.pulse = 0.0;
            self.dir = -self.dir;
        }
        if !question {
            let p = self.pulse;
            let d: [f32; 3] = std::array::from_fn(|i| PULSE_TO[i] - COLOR3[i]);
            self.line_color = Some((sel, [100.0 + 28.0 * p, 100.0 + 28.0 * p, 100.0 + -36.0 * p]));
            self.bar_color = [COLOR3[0] + d[0] * p, COLOR3[1] + d[1] * p, COLOR3[2] + d[2] * p];
        }
    }

    /// CZPauseTest::Draw's leaves: `lines` the twelve lines' texts (None: not selectable), `title` the mission's
    /// name, `question` the question's (m_socom2_bdc: its leaves refused here -- None returned).
    pub fn leaves(&self, lines: &[Option<Vec<u8>>; 12], title: Option<&[u8]>, sel: usize, question: bool, font: &Font, face: &str, out: &mut Vec<Leaf>) -> Option<()> {
        let mut bg = BitmapPoly::default();
        bg.set_rect(0.0, 0.0, W, H);
        bg.set_color(0.0, 0.0, 0.0);
        bg.set_trans_at(1, 0.0);
        bg.set_trans_at(2, 0.0);
        bg.set_trans_at(0, 100.0);
        bg.set_trans_at(3, 100.0);
        bg.leaves(out);
        if question {
            return None;
        }
        let _ = sel;
        out.push(plain([164.0, 119.0, 476.0, 361.0], COLOR1, 80.0).leaf());
        out.push(plain([170.0, 125.0, 470.0, 355.0], COLOR0, 100.0).leaf());
        out.push(plain([164.0, 56.0, 476.0, 106.0], COLOR1, 80.0).leaf());
        out.push(plain([170.0, 62.0, 470.0, 100.0], COLOR0, 100.0).leaf());
        // (None: the caller has no mission name -- func_002A42A0's, the line left out)
        if let Some(title) = title {
            out.push(text(1.3, title, font, W / 2.0, 92.0, true, [128.0, 128.0, 64.0, 110.0]).leaf(face));
        }
        let mut bar = BitmapPoly::default();
        bar.set_color(COLOR2[0], COLOR2[1], COLOR2[2]);
        bar.set_trans(100.0);
        if let Some(y) = self.bar_y {
            bar.set_rect(171.0, y, 297.0, 21.0);
        }
        bar.set_color(self.bar_color[0], self.bar_color[1], self.bar_color[2]);
        bar.leaves(out);
        // (Init's SetString(" ", true) after the Load: the strings drawn are the Load's -- the record's)
        out.push(text(0.8, b"\xa6 ACCEPT", font, 245.0, 345.0, false, [128.0, 128.0, 64.0, 110.0]).leaf(face));
        out.push(text(0.8, b"\xac BACK", font, 337.0, 345.0, false, [128.0, 128.0, 64.0, 110.0]).leaf(face));
        for (i, l) in lines.iter().enumerate() {
            match (l, self.line_y[i]) {
                (Some(s), Some(y)) => {
                    let c = match self.line_color {
                        Some((k, c)) if k == i => [c[0], c[1], c[2], 128.0],
                        _ => [100.0, 100.0, 100.0, 128.0],
                    };
                    out.push(text(1.1, s, font, W / 2.0, y, true, c).leaf(face));
                }
                _ => {
                    let mut t = Text { on: false, s: Str::default() };
                    t.s.text = l.clone().unwrap_or_default();
                    out.push(t.leaf("-"));
                }
            }
        }
        Some(())
    }
}
