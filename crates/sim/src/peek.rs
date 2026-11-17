//! The peek asked (lane S26), written from the decomp's `zseal/seal_control.cpp`: CSealCtrl::PreTick's
//! d-pad hold into `m_desiredStance` (-1 a peek left, 1 right, 2 none -- `STANCE_NONE`, `STANCE_CROUCH`
//! and `STANCE_PRONE` by SOCOM 1's names) and the side-room check func_00596D60; `func_0057DC80` (a
//! side held without room: the peek let go, ClearToBase). The body's half -- func_0057D810's pushes
//! and pops, GetThrowAnim's lean -- is `crate::machine::Body::peek_step` and `crate::throw`.
//!
//! What the pad reads is the frame's (`[sim] I`'s CPad states: the controller reads libpad2 live, the
//! same frame's buttons under `PLAT_PAD_FIELDS`); a held side's pressure is the port's pad.c answer for
//! a held button with no `pressure` command (255: test/sim_weapon7.pad sets r1's only) -- fed.

use crate::machine::{Body, Ctx};

type R<T> = Result<T, &'static str>;

/// The ray's reach to each side (the PreTick's constants).
pub const LEFT_REACH: f32 = 7.8375;
pub const RIGHT_REACH: f32 = 9.5;

thread_local! {
    static CONTROL: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// Negative controls: 1 the side-room check's answer inverted, 2 the sides
/// swapped (the d-pad's right read as a peek left), 3 func_0057D810's first push forward (not
/// reversed), 4 func_0057D810's undo without its blend done (flag 0x10 not waited for), 5
/// GetThrowAnim's lean swapped, 6 the kit's node matrix from the c line's m_quat (lane S23's); 0 none.
pub fn set_control(k: u8) {
    CONTROL.with(|c| c.set(k));
}

pub(crate) fn control() -> u8 {
    CONTROL.with(|c| c.get())
}

/// The pad as the peek reads it: the CPad states (KEY_STATE by PAD_BUTTON: 1 pressed, 2 held, 3
/// released), the layout's function 0 button, the controller's menu state and the held sides'
/// pressure (0..1).
pub struct PadIn<'a> {
    pub state: &'a [u8],
    pub action: u8,
    pub menustate: i32,
    pub pressure: f32,
}

impl PadIn<'_> {
    fn st(&self, b: usize) -> u8 {
        self.state.get(b).copied().unwrap_or(0)
    }
    /// libpad2's button down now (`scePad2GetButtonInfo`: the CPad state pressed or held).
    fn down(&self, b: usize) -> bool {
        matches!(self.st(b), 1 | 2)
    }
}

/// CPad's PAD_BUTTON indices (zinput.h): right 2, left 3, triangle 6.
const PAD_RIGHT: usize = 2;
const PAD_LEFT: usize = 3;
const PAD_TRIANGLE: usize = 6;

/// CSealCtrl::PreTick's peek: `m_desiredStance` none; then, alive, the stance button (triangle)
/// up and the layout's function 0 not held (`fire`: KEY_STATE 2, menu state 0), the left side held
/// (before the right) with its pressure past 0.03 and room to the left (`room(-1, 7.8375)`) peeks
/// left, without room or pressure func_0057DC80; the right likewise (`room(1, 9.5)`).
pub fn controller(s: &mut Body, cx: &Ctx, pad: &PadIn, room: &mut dyn FnMut(&Body, i8, f32) -> R<bool>) -> R<()> {
    s.desired_stance = 2;
    let fire = pad.menustate == 0 && pad.st(pad.action as usize) == 2;
    if s.stack.state == 8 || pad.down(PAD_TRIANGLE) || fire {
        return Ok(());
    }
    let (left, right) = if control() == 2 {
        (PAD_RIGHT, PAD_LEFT)
    } else {
        (PAD_LEFT, PAD_RIGHT)
    };
    let pressed = !(pad.pressure <= 0.03);
    let mut side = |s: &mut Body, dir: i8, reach: f32| -> R<()> {
        if pressed && (room(s, dir, reach)? != (control() == 1)) {
            s.desired_stance = dir as i32;
        } else {
            f57dc80(s, cx)?;
        }
        Ok(())
    };
    if pad.down(left) {
        side(s, -1, LEFT_REACH)?;
    } else if pad.down(right) {
        side(s, 1, RIGHT_REACH)?;
    }
    Ok(())
}

/// `func_0057DC80`: peeking, ClearToBase(false).
fn f57dc80(s: &mut Body, cx: &Ctx) -> R<()> {
    if s.stack.state == 3 {
        s.clear_to_base(cx, false)?;
    }
    Ok(())
}

/// func_00596D60's segment: across the SEAL's frame at the root part's height (8 at most), `reach`
/// to the side, both through the node's matrix (`m` as `crate::throw::node_matrix` makes it).
pub fn room_segment(m: &[f32; 16], root_y: f32, dir: i8, reach: f32) -> ([f32; 3], [f32; 3]) {
    let mut h = root_y;
    if h > 8.0 {
        h = 8.0;
    }
    let from = [0.0, h, 0.0];
    let mut to = from;
    if dir == -1 {
        to[0] -= reach;
    } else if dir == 1 {
        to[0] += reach;
    }
    (crate::throw::transform(m, from), crate::throw::transform(m, to))
}
