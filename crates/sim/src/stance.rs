//! The stance button (lane S2): `CSealCtrl::PreTick`'s press read by its pressure (seal_control.cpp,
//! OVL2 0x594CF0) -- armed once the button is up, the press's peak pressure kept while it rises, the
//! press ended when it falls or passes 0.3; a light press (peak under 0.3) toggles crouch and stand,
//! a hard one goes prone (or, running, dives: `func_0057E540`) -- into `m_desiredState`. The body's
//! own stance change (the blend machine taking the desired state: UpdateStance, InState*) is not
//! written: the record's `m_state` is compared, not produced.

use crate::record::Stance;

pub const STAND: i32 = 0;
pub const CROUCH: i32 = 1;
pub const PRONE: i32 = 2;

/// The statics `data_0066B410` (peak), `data_0066B408` (ended), `data_00650658` (armed).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Button {
    pub peak: f32,
    pub ended: bool,
    pub armed: bool,
}

/// What the stance tests read of the body, from the record.
#[derive(Clone, Copy, Debug)]
pub struct Body {
    /// `m_desiredState`
    pub desired: i32,
    /// the top blend's state (`func_0057DBB0` walks the stack from the top for one in 0..2: only the
    /// top is recorded, so a desired state of 3 or more over a top in another state is refused)
    pub top_state: i32,
    pub inwater: bool,
    pub waterdepth: f32,
    /// `m_velM` as PreTick sees it (the last frame's)
    pub vel_m: [f32; 3],
}

/// `func_005857E0` with the set's anims 18 and 84 present (every SEAL set on the disc so far):
/// not in water deeper than 8.5.
fn can_stance(b: &Body) -> bool {
    !(b.inwater && !(b.waterdepth <= 8.5))
}

/// `func_00584C10`: not in water deeper than 2.
fn can_prone(b: &Body) -> bool {
    !(b.inwater && !(b.waterdepth <= 2.0))
}

/// The stance part of a frame (the controller's menu state 0, the pad's stance button's KEY_STATE
/// `state6` and pressure `held`): the button's statics and the new desired state. Refused: a hard
/// press while moving at 30 or more (`func_00584B00`'s weapon and 0x589900 tests, the dive), a
/// desired state the top blend cannot answer.
pub fn tick(btn: &mut Button, b: &Body, menu: bool, state6: u8, held: f32) -> Result<i32, &'static str> {
    tick_dive(btn, b, menu, state6, held, &mut || {
        Err("a hard press moving: func_00584B00's weapon change and 0x589900 tests, the dive")
    })
}

/// [`tick`] with the dive handed to the caller (lane pplayer11): a hard press in stand or crouch asks
/// `dive` -- func_00584B00 and, when it answers, func_0057E540 on the body -- and goes prone when it
/// dived (`m_desiredState = stateProne`); else on as a still SEAL's press.
pub fn tick_dive(
    btn: &mut Button,
    b: &Body,
    menu: bool,
    state6: u8,
    held: f32,
    dive: &mut dyn FnMut() -> Result<bool, &'static str>,
) -> Result<i32, &'static str> {
    if menu {
        return Ok(b.desired);
    }
    if btn.armed {
        let max = btn.peak;
        let p = held;
        if p > max {
            btn.peak = p;
            if !(p < 0.3) {
                btn.ended = true;
            }
        } else if p < max {
            btn.ended = true;
        }
    } else {
        btn.armed = state6 == 0;
    }
    let mut desired = b.desired;
    if btn.ended {
        btn.ended = false;
        btn.armed = false;
        let st = if (0..3).contains(&b.desired) {
            b.desired
        } else if (0..3).contains(&b.top_state) {
            b.top_state
        } else {
            return Err("a desired state of 3 or more: func_0057DBB0 walks the blend stack");
        };
        if btn.peak < 0.3 {
            desired = if can_stance(b) {
                match st {
                    CROUCH => STAND,
                    _ => CROUCH,
                }
            } else {
                STAND
            };
        } else {
            let v = b.vel_m;
            let fast = !(v[0] * v[0] + v[1] * v[1] + v[2] * v[2] < 900.0);
            // (func_00584B00's speed test answers false under 30: the dive not asked then)
            desired = if (st == STAND || st == CROUCH) && fast && dive()? {
                PRONE
            } else if can_stance(b) && can_prone(b) {
                match st {
                    PRONE => STAND,
                    _ => PRONE,
                }
            } else if can_stance(b) {
                match st {
                    STAND => CROUCH,
                    _ => STAND,
                }
            } else {
                STAND
            };
        }
        btn.peak = 0.0;
    }
    Ok(desired)
}

impl Button {
    pub fn of(s: &Stance) -> Button {
        Button {
            peak: s.peak,
            ended: s.ended,
            armed: s.armed,
        }
    }
}
