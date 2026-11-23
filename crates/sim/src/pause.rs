//! The pause menu (lane pplayer10): `CZPauseTest` (Apps/FTS/hud_pausemenu.cpp) as far as the play reads it --
//! the menu state it sets (3, statePauseTestMenu: `CHUD::PauseGame` then keeps the task scheduler, so every
//! entity and the camera, from ticking; CameraZoom::Tick still runs), the camera's zoom and sight it holds,
//! and the options its lines toggle.
//!
//! CHUD::Tick runs after the scheduler (st_core.cpp), so a menu opened in frame n stops the world from
//! frame n + 1. Closed (`TickOffState`): nothing until `s_pauseDelay` (2 s) after ReInit; then START
//! pressed (KEY_FALLING, 1) with the controller's input on, no abort chosen (data_00409070) and the menu
//! state neither 5 nor 3 opens it -- off line also a pad whose `scePad2GetState` is not 1 (m_dc), which
//! this side's pad never is: always connected. Open (`HudTick`, `HandleSelectionInput` with the input on):
//! up/down step the line among the selectable ones (offline: m_flag0 -- lines 0, 1, 2, 3, 6, 7, 8, 9;
//! line 7 also needs the `NoAutoAim` valve at 0) once 0.2 s passed since the last step (`s_pauseMoveDelay`);
//! START pressed or TRIANGLE released (START not held) closes; CROSS released chooses the line: 0 RESUME
//! (closes), 3 the look's inversion (`hackPitchFactor *= -1`), 7 `_AutoAim` toggled, 6 the help windows
//! and 8 the rumble (switches the play does not read: kept), 1 and 2 the questions (lane loop: their yes/no
//! panel -- `m_socom2_bdc`, LEFT to yes, RIGHT to no, CROSS released answers, TRIANGLE released says no; a yes
//! sets the `mission_abort` valve, 2 for line 1's question (the restart: CExitState::Init's Pop(1), the mission again) and
//! 1 for line 2's (the abort: the exit screen), [`Pause::abort`], marks the abort
//! chosen and closes), the others REFUSED -- 9 (the fire mode / tactical map swap: the controls' layout). Not modelled (the HUD's and the sound's): the fades, the strings, the
//! sounds paused, the radio menu closed, the recogniser suspended, the lens effects (the kit's), the
//! heartbeat; `OpenPauseMenu`'s START set to KEY_DOWN and ClosePauseMenu's face buttons set to KEY_UP are
//! written into the frame's pad state (the readers after the HUD's tick: none this side runs).

use crate::camera::Camera;

pub const START: usize = 0;
pub const RIGHT: usize = 2;
pub const LEFT: usize = 3;
pub const UP: usize = 4;
pub const DOWN: usize = 5;
pub const TRIANGLE: usize = 6;
pub const CIRCLE: usize = 7;
pub const SQUARE: usize = 8;
pub const CROSS: usize = 9;

/// KEY_STATE (zinput.h).
const KEY_UP: u8 = 0;
const KEY_FALLING: u8 = 1;
const KEY_DOWN: u8 = 2;
const KEY_RISING: u8 = 3;

/// The menu state the pause menu sets (statePauseTestMenu).
pub const MENU_PAUSE: i32 = 3;

/// The options the lines toggle (`hackPitchFactor`, `_AutoAim`, the help windows, the rumble).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    pub pitch_factor: f32,
    pub auto_aim: bool,
    pub help: bool,
    pub rumble: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pause {
    pub open: bool,
    /// `m_sel`: the selected line.
    pub sel: i8,
    /// `data_00409088`: the time since ReInit (counted to the delay).
    pub since: f32,
    /// `data_00409070`: an abort chosen (the menu no longer opens).
    pub aborted: bool,
    /// `m_oldmenustate`.
    pub old_menu: i32,
    /// `data_00409090` / `data_00409098`: the time since the last step, a step allowed.
    pub move_t: f32,
    pub move_ok: bool,
    /// The `NoAutoAim` valve's value (`None`: no such valve -- line 7 selectable).
    pub no_auto_aim: Option<i32>,
    /// (lane loop) `m_socom2_bdc`: the yes/no panel up; `m_be4`: yes selected; `m_be0`: the question (the line's
    /// kind, -1 none).
    pub panel: bool,
    pub yes: bool,
    pub question: i8,
    /// (lane loop) the `mission_abort` valve's value a yes set this tick (the caller takes it: CMission::Tick reads it).
    pub abort: Option<u16>,
    /// (lane pplayer13) a line chosen this tick (HandleSelectionInput's cross on a line, the question's panel not
    /// up): its `m_flag3` -- every line's -- zeroes the blink clock (data_003DC418; the HUD's `PauseDraw`).
    pub chosen: bool,
}

/// Offline `m_flag0` by line (Init's table).
const FLAG0: [bool; 12] = [true, true, true, true, false, false, true, true, true, true, false, false];

impl Pause {
    /// CHUD::Init's `Init` and ReInit: the first selectable line, the delay restarted.
    pub fn new(no_auto_aim: Option<i32>) -> Pause {
        let mut p = Pause { open: false, sel: 0, since: 0.0, aborted: false, old_menu: 0, move_t: 0.0, move_ok: false, no_auto_aim, panel: false, yes: false, question: -1, abort: None, chosen: false };
        let mut s: i8 = -1;
        loop {
            s += 1;
            if s == 12 {
                s = 0;
            }
            if p.selectable(s) {
                break;
            }
        }
        p.sel = s;
        p
    }

    fn selectable(&self, line: i8) -> bool {
        let r = FLAG0[line as usize];
        if line == 7 && r {
            return self.no_auto_aim.is_none_or(|v| v == 0);
        }
        r
    }

    /// CZPauseTest::HudTick on the frame's pad `state` (KEY_STATE per button, written as the menu writes
    /// it), the controller's input switch and menu state, the camera (its zoom held and given back) and the
    /// options. Err: a line chosen whose effect is not written.
    pub fn hud_tick(&mut self, state: &mut [u8], input: bool, menu: &mut i32, cam: Option<&mut Camera>, opt: &mut Options, dt: f32) -> Result<(), &'static str> {
        self.chosen = false;
        if !self.open {
            // TickOffState
            if self.since < 2.0 {
                self.since += dt;
                return Ok(());
            }
            let start = state[START] == KEY_FALLING;
            if start && input && !self.aborted && *menu != 5 && *menu != MENU_PAUSE {
                // OpenPauseMenu
                state[START] = KEY_DOWN;
                self.old_menu = *menu;
                *menu = MENU_PAUSE;
                self.open = true;
                if let Some(c) = cam {
                    c.pause_hold()?;
                }
            }
            return Ok(());
        }
        if !self.move_ok {
            self.move_t += dt;
            if !(self.move_t <= 0.2) {
                self.move_t = 0.0;
                self.move_ok = true;
            }
        }
        let held = |k: u8| k == KEY_FALLING || k == KEY_DOWN;
        if self.move_ok && self.panel {
            // the panel's yes and no (RIGHT to no, LEFT to yes: no wait restarted)
            if self.yes && held(state[RIGHT]) {
                self.yes = false;
            } else if !self.yes && held(state[LEFT]) {
                self.yes = true;
            }
        } else if self.move_ok {
            let (up, down) = (state[UP], state[DOWN]);
            if held(up) || held(down) {
                if held(down) {
                    let mut s = self.sel;
                    loop {
                        s += 1;
                        if s == 12 {
                            s = 0;
                        }
                        if self.selectable(s) {
                            break;
                        }
                    }
                    self.sel = s;
                    self.move_ok = false;
                }
                if held(up) {
                    let mut s = self.sel;
                    loop {
                        s -= 1;
                        if s == -1 {
                            s = 11;
                        }
                        if self.selectable(s) {
                            break;
                        }
                    }
                    self.sel = s;
                    self.move_ok = false;
                }
            }
        }
        if !input {
            return Ok(());
        }
        // HandleSelectionInput
        let chosen = state[CROSS] == KEY_RISING;
        let mut cam = cam;
        if state[START] == KEY_FALLING {
            self.close(state, menu, cam.as_deref_mut())?;
        }
        if self.panel {
            // the question's answer: TRIANGLE released is a no
            let mut answer = chosen;
            if state[TRIANGLE] == KEY_RISING {
                answer = true;
                self.yes = false;
                self.question = -1;
            }
            if answer {
                if self.yes {
                    // data_0043668C->SetValue: 1 for line 2's question (the player's controller's StopRumbler: the
                    // rumble's, not modelled), 2 for line 1's
                    match self.question {
                        2 => self.abort = Some(1),
                        1 => self.abort = Some(2),
                        _ => {}
                    }
                    self.aborted = true;
                    self.panel = false;
                    self.yes = false;
                    self.question = -1;
                    self.close(state, menu, cam)?;
                } else {
                    self.panel = false;
                    self.yes = false;
                    self.question = -1;
                }
            }
            return Ok(());
        }
        if state[START] != KEY_DOWN && state[TRIANGLE] == KEY_RISING {
            self.close(state, menu, cam.as_deref_mut())?;
        }
        if chosen {
            match self.sel {
                0 => {}
                3 => opt.pitch_factor *= -1.0,
                6 => opt.help = !opt.help,
                7 => opt.auto_aim = !opt.auto_aim,
                8 => opt.rumble = !opt.rumble,
                // the question's panel put up (its strings: the HUD's)
                1 | 2 => {
                    self.panel = true;
                    self.question = self.sel;
                }
                _ => return Err("the pause menu's fire mode / tactical map swap (the controls' layout): not written"),
            }
            self.chosen = true;
            // m_flag4: RESUME's line closes
            if self.sel == 0 {
                self.close(state, menu, cam)?;
            }
        }
        Ok(())
    }

    /// ClosePauseMenu (nothing when not open).
    fn close(&mut self, state: &mut [u8], menu: &mut i32, cam: Option<&mut Camera>) -> Result<(), &'static str> {
        if !self.open {
            return Ok(());
        }
        for b in [CROSS, SQUARE, TRIANGLE, CIRCLE] {
            state[b] = KEY_UP;
        }
        *menu = self.old_menu;
        self.open = false;
        self.panel = false;
        self.yes = false;
        self.question = -1;
        if let Some(c) = cam {
            c.pause_release()?;
        }
        Ok(())
    }
}
