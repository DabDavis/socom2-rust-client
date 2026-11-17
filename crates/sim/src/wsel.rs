//! The single player's weapon selector (lane S22), written from the decomp's
//! `Apps/FTS/hud_weaponsel.cpp` (CWeaponSel: HudTick with its states -- OnOpen, HandleOpenFirstState,
//! AfterOpenFirst, AfterOpenSecond, HandleOpenState, OnScrollUp / OnScrollDown with their slides and
//! ends, OnClose, HandleCloseFirstState, AfterCloseFirst, AfterClose -- and the walks NextItem /
//! PrevItem over `CZKit::isSelectableItem`) and `Apps/FTS/hud_main.cpp` (CHUD::Tick: the selector
//! ticked at the frame's end, after the world's render, with the frame's dT, while the controller's
//! menu state is none or the selector's).
//!
//! What the sim needs of it is when and what it hands the kit: the open press (the Inventory
//! function, R2 by default), the rows' slides (their speeds are the frame's dT: 475 a second opening
//! and closing, twice that scrolling -- the frames a scroll takes decide which item a later press
//! takes), the select (the Inventory or the Select function, the body willing) and
//! `CZKit::SetCurItemByIndex`, the five-second close, triangle's close, L1 / L2 into the hot-swap
//! slots, and the controller's menu state (1 while open, `SetMenuState`). The icons, the arrows, the
//! texts, the colour pulses and the sounds are the HUD's, not modelled.
//!
//! Fed: the selector's bit on the body (`m_socom2_e1_4`, CHUD's and HandleOpenState's test: taken
//! as set -- the player's), the row's height (`s_fRowY`, from hud_main.cpp's layout float). Refused:
//! the network game's selector (CMPWeaponSel), a forced close (CHUD::Tick's `data_00408F08` with the
//! bit clear).

use crate::machine::{Body, Ctx};

type R<T> = Result<T, &'static str>;

thread_local! {
    static CONTROL: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// A negative control for the tests: 1 the scroll at the opening's speed (not twice it); 2 the walk
/// taking every item (isSelectableItem not asked); 3 the five-second close left out; (lane S23) 4
/// the hot-swap slots' assignment left out (L1 / L2 taken by nothing), 5 triangle's close left out, 6
/// the controller's hot swaps taken with the selector open (PreTick's `m_menustate != 1` left out); 0
/// none.
pub fn set_control(k: u8) {
    CONTROL.with(|c| c.set(k));
}
pub(crate) fn control() -> u8 {
    CONTROL.with(|c| c.get())
}

/// `CWeaponSel`'s state the sim reads (the HUD's own members aside).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WeaponSel {
    /// Modelled (a body given none never opens it).
    pub on: bool,
    /// `m_openstate`: 0 shut, 1 opening, 2 opened, 3 open, 4 scrolling up, 5 down, 6 closing, 7 folding.
    pub open: i32,
    /// `m_current_item`, `m_weaponnum[4]`.
    pub cur: i32,
    pub num: [i32; 4],
    /// `m_menuposx[4]`, `m_menuposy[4]`, `m_menugoalx`, `m_menugoaly`, `m_menustartx`.
    pub x: [f32; 4],
    pub y: [f32; 4],
    pub gx: f32,
    pub gy: f32,
    pub startx: f32,
    /// `data_0040C100`: the time the open menu has gone without a press.
    pub clock: f32,
    /// `s_fRowY`: the middle row's top (hud_main.cpp's bottom block less 134).
    pub row_y: f32,
    /// The layout's Select (function 0) and Inventory (function 4) pad buttons.
    pub buttons: [u8; 2],
    /// The controller's menu state as the selector sets it (`SetMenuState`): `Some(1)` opened,
    /// `Some(0)` shut, `None` untouched since the last take.
    pub menu: Option<i32>,
    /// The controller's menu state as the selector last left it (0 or 1).
    pub menu_state: i32,
    /// For the report: opens, selects, closes, error sounds.
    pub opens: u32,
    pub selects: u32,
    pub closes: u32,
    pub errors: u32,
}

/// The layout's Select (function 0) and Inventory (function 4) buttons from the record's `K`
/// bytes (0xc-0x1e: six stick bytes, then the 13 functions' buttons).
pub fn buttons_of(k: &[u8]) -> Option<[u8; 2]> {
    Some([*k.get(6)?, *k.get(6 + 4)?])
}

const PAD_UP: usize = 4;
const PAD_DOWN: usize = 5;
const PAD_TRIANGLE: usize = 6;
const PAD_L1: usize = 12;
const PAD_L2: usize = 13;
const KEY_FALLING: u8 = 1;

/// SOCOM 1's static `CWeaponSel::Increment(increment, val, goal)`: toward the goal, not past it.
fn increment(inc: f32, val: f32, goal: f32) -> f32 {
    let mut v = val;
    if v < goal {
        v += inc;
        if v > goal {
            v = goal;
        }
    } else if v > goal {
        v -= inc;
        if v < goal {
            v = goal;
        }
    }
    v
}

impl Body {
    /// `NextItem(cur)` / `PrevItem(cur)`: the item after (before) `cur` the kit may select, round.
    fn sel_walk(&self, cur: i32, up: bool) -> R<i32> {
        let n = self.kit.items.len() as i32;
        if n == 0 {
            return Ok(0);
        }
        let step = |i: i32| -> i32 {
            if up {
                if i + 1 >= n { 0 } else { i + 1 }
            } else if i - 1 < 0 {
                n - 1
            } else {
                i - 1
            }
        };
        let mut i = step(cur);
        let mut k = 0;
        while control() != 2 && !self.is_selectable_item(i)? {
            i = step(i);
            k += 1;
            if k > n {
                return Err("a kit with no item the selector may pick (NextItem would not end)");
            }
        }
        Ok(i)
    }

    /// `OnClose()`: shut down (6), the reticle back (the HUD's).
    fn sel_on_close(&mut self) {
        self.kit.wsel.open = 6;
        self.kit.wsel.closes += 1;
    }

    /// `AfterClose()`: the menu state back to none, the pad's cross, circle and triangle released
    /// (the record's pad carries it), shut (0).
    fn sel_after_close(&mut self) {
        self.kit.wsel.menu = Some(0);
        self.kit.wsel.open = 0;
    }

    /// `OnOpen()`: with a SEAL that can change weapons (not in state 9, no turret), the menu state
    /// set when the body allows the change, and the kit too -- else the error sound and shut; the
    /// rows' goals, the item and its neighbours, the clock restarted.
    fn sel_on_open(&mut self, cx: &Ctx, eb8: bool) -> R<()> {
        if self.stack.state == 9 || eb8 {
            self.kit.wsel.errors += 1;
            self.sel_after_close();
            return Ok(());
        }
        if self.can_change_item(cx)? {
            self.kit.wsel.menu = Some(1);
            if self.kit.zoomed_gate {
                return Err("the selector opened zoomed (CZKit::CanChangeItem's zoom class): not written");
            }
            // (CZKit::CanChangeItem: m_waiting_to_fire and m_firetime, which a gun's shot never sets)
        } else {
            self.kit.wsel.errors += 1;
            self.sel_after_close();
            return Ok(());
        }
        let cur = self.kit.selected;
        let prev = self.sel_walk(cur, false)?;
        let next = self.sel_walk(cur, true)?;
        let w = &mut self.kit.wsel;
        w.gy = w.row_y;
        w.gx = 10.0;
        w.open = 1;
        w.cur = cur;
        w.num[0] = prev;
        w.num[1] = cur;
        w.num[2] = next;
        w.x[1] = 0.0;
        w.y[1] = w.row_y;
        w.startx = w.x[1];
        w.clock = 0.0;
        w.opens += 1;
        Ok(())
    }

    /// `CWeaponSel::HudTick(pad, dT)` -- CHUD::Tick's call, at the frame's end. `pad` the frame's
    /// pad states (KEY_STATE by PAD_BUTTON), `eb8` the body's turret.
    pub fn sel_tick(&mut self, cx: &Ctx, pad: &[u8], dt: f32, eb8: bool) -> R<()> {
        if !self.kit.wsel.on {
            return Ok(());
        }
        let st = |b: usize| pad.get(b).copied().unwrap_or(0);
        let [b_select, b_inv] = self.kit.wsel.buttons;
        let fn_pressed = |b: u8| pad.get(b as usize).copied().unwrap_or(0) == 1;
        let v = 475.0f32 * dt;
        match self.kit.wsel.open {
            0 => {
                if fn_pressed(b_inv) && !self.is_changing_weapons(cx, true)? {
                    self.sel_on_open(cx, eb8)?;
                }
            }
            1 => {
                let w = &mut self.kit.wsel;
                w.x[1] = increment(v, w.x[1], w.gx);
                w.y[1] = increment(v, w.y[1], w.gy);
                if w.x[1] == w.gx && w.y[1] == w.gy {
                    // AfterOpenFirst
                    w.open = 2;
                    w.gy = 62.0;
                    w.gx = 0.0;
                    w.x[0] = w.x[1];
                    w.x[2] = w.x[1];
                    w.y[0] = w.y[1];
                    w.y[2] = w.y[1];
                }
            }
            2 => {
                let w = &mut self.kit.wsel;
                w.x[0] = w.x[1] - w.gx;
                w.y[0] = w.y[1] - w.gy;
                w.x[2] = w.x[1] + w.gx;
                w.y[2] = w.y[1] + w.gy;
                // AfterOpenSecond
                w.open = 3;
            }
            3 => {
                // (the selector's bit is the player's: never clear here)
                let mut restart = true;
                if st(PAD_UP) == KEY_FALLING {
                    // OnScrollUp
                    let next = self.sel_walk(self.kit.wsel.num[2], true)?;
                    let w = &mut self.kit.wsel;
                    w.open = 4;
                    w.x[3] = w.x[2];
                    w.y[3] = w.y[2];
                    w.gx = 0.0;
                    w.gy = w.y[2] - w.y[1];
                    w.num[3] = next;
                } else if st(PAD_DOWN) == KEY_FALLING {
                    // OnScrollDown
                    let prev = self.sel_walk(self.kit.wsel.num[0], false)?;
                    let w = &mut self.kit.wsel;
                    w.open = 5;
                    w.x[3] = w.x[0];
                    w.y[3] = w.y[0];
                    w.gx = 0.0;
                    w.gy = w.y[2] - w.y[1];
                    w.num[3] = prev;
                } else if control() != 4 && (st(PAD_L1) == KEY_FALLING || st(PAD_L2) == KEY_FALLING) {
                    // the item into a hot-swap slot (the other slot's item the error sound)
                    let k = if st(PAD_L1) == KEY_FALLING { 0 } else { 1 };
                    let n = self.kit.items.len() as i32;
                    let item = if n == 0 { -1 } else { self.kit.wsel.cur.rem_euclid(n) };
                    if self.kit.hotswap[1 - k] as i32 == item {
                        self.kit.wsel.errors += 1;
                    } else {
                        self.kit.hotswap[k] = item as f32;
                    }
                } else if control() != 5 && st(PAD_TRIANGLE) == KEY_FALLING {
                    self.sel_on_close();
                } else {
                    restart = false;
                    self.kit.wsel.clock += dt;
                    let select = (fn_pressed(b_select) || fn_pressed(b_inv)) && self.can_change_item(cx)?;
                    if select {
                        let cur = self.kit.wsel.cur;
                        self.set_cur_item(cur)?;
                        self.kit.wsel.selects += 1;
                        // (the controller's m_socom2_11c = 0, m_socom2_170_4 set: nothing the sim reads)
                    }
                    if select || (control() != 3 && self.kit.wsel.clock > 5.0) {
                        self.sel_on_close();
                    }
                }
                if restart {
                    self.kit.wsel.clock = 0.0;
                }
            }
            4 => {
                let w = &mut self.kit.wsel;
                let s = if control() == 1 { v } else { 2.0f32 * v };
                w.x[1] = increment(s, w.x[1], w.x[3] - w.gx);
                w.y[1] = increment(s, w.y[1], w.y[3] - 2.0 * w.gy);
                w.x[2] = increment(s, w.x[2], w.x[3] - w.gx);
                w.y[2] = increment(s, w.y[2], w.y[3] - w.gy);
                if w.y[2] == w.y[3] - w.gy {
                    // AfterScrollUp
                    w.open = 3;
                    w.cur = w.num[2];
                    w.x[0] = w.x[1];
                    w.y[0] = w.y[1];
                    w.num[0] = w.num[1];
                    w.x[1] = w.x[2];
                    w.y[1] = w.y[2];
                    w.num[1] = w.num[2];
                    w.x[2] = w.x[3];
                    w.y[2] = w.y[3];
                    w.num[2] = w.num[3];
                }
            }
            5 => {
                let w = &mut self.kit.wsel;
                let s = if control() == 1 { v } else { 2.0f32 * v };
                w.x[0] = increment(s, w.x[0], w.x[3] + w.gx);
                w.y[0] = increment(s, w.y[0], w.y[3] + w.gy);
                w.x[1] = increment(s, w.x[1], w.x[3] + 2.0 * w.gx);
                w.y[1] = increment(s, w.y[1], w.y[3] + 2.0 * w.gy);
                if w.y[0] == w.y[3] + w.gy {
                    // AfterScrollDown
                    w.open = 3;
                    w.cur = w.num[0];
                    w.x[2] = w.x[1];
                    w.y[2] = w.y[1];
                    w.num[2] = w.num[1];
                    w.x[1] = w.x[0];
                    w.y[1] = w.y[0];
                    w.num[1] = w.num[0];
                    w.x[0] = w.x[3];
                    w.y[0] = w.y[3];
                    w.num[0] = w.num[3];
                }
            }
            6 => {
                let w = &mut self.kit.wsel;
                w.x[0] = increment(v, w.x[0], w.x[1]);
                w.y[0] = increment(v, w.y[0], w.y[1]);
                w.x[2] = increment(v, w.x[2], w.x[1]);
                w.y[2] = increment(v, w.y[2], w.y[1]);
                if w.x[0] == w.x[1] && w.y[0] == w.y[1] {
                    // AfterCloseFirst
                    w.gy = w.y[1];
                    w.gx = w.x[1];
                    w.startx = 0.0;
                    w.open = 7;
                }
            }
            7 => {
                let w = &mut self.kit.wsel;
                w.x[1] = increment(v, w.x[1], w.startx);
                if w.x[1] == w.startx {
                    self.sel_after_close();
                }
            }
            _ => return Err("a selector state past 7"),
        }
        Ok(())
    }
}

/// A record's `[sim] Ws` line against the model: `None` equal.
pub fn sel_diff(w: &WeaponSel, l: &crate::record::SelLine) -> Option<String> {
    let bits = |a: &[f32]| a.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
    if w.open != l.after
        || w.cur != l.cur
        || w.num != l.num
        || bits(&w.x) != bits(&l.x)
        || bits(&w.y) != bits(&l.y)
        || w.gx.to_bits() != l.g[0].to_bits()
        || w.gy.to_bits() != l.g[1].to_bits()
        || w.clock.to_bits() != l.clock.to_bits()
    {
        return Some(format!(
            "the selector: state {} cur {} num {:?} x {:?} y {:?} g {} {} clock {:e}, the port's state {} cur {} num {:?} x {:?} y {:?} g {:?} clock {:e}",
            w.open, w.cur, w.num, w.x, w.y, w.gx, w.gy, w.clock, l.after, l.cur, l.num, l.x, l.y, l.g, l.clock
        ));
    }
    None
}
