//! The player's controller ahead of the body: the layouts read from controller.rdr
//! (`CCtrlrConfigs::Init`, `func_002C67F0`), the stick reads the layout routes (fts_controller.cpp),
//! and `CSealCtrl::ThrottlesPreTick` with `TickAimPitch` (seal_control.cpp) -- the throttles the body
//! moves by. The kit (zoom, scope, binoculars) and the controller's menu state are not modelled: a
//! frame takes them from the record's gate ([`crate::record::Gate`]).

use gamez::rdr::{self, Value};

pub const STICK_NONE: u8 = 0;
pub const STICK_LEFT: u8 = 1;
pub const STICK_RIGHT: u8 = 2;
/// `PAD_BUTTON_NONE` (PAD_MAX_BUTTONS): a function with no button.
pub const BUTTON_NONE: u8 = 16;
const KEY_DOWN: u8 = 2;

/// A layout (`CCtrlrConfig`, its bytes 0xc-0x1f as the record's `K` line prints them).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub name: Vec<u8>,
    pub look: u8,
    pub strafe: u8,
    /// 0xE: the turn's stick.
    pub turn: u8,
    pub pitch_held: u8,
    pub pitch: u8,
    pub holds_look: bool,
    pub buttons: [u8; 13],
}

/// The game functions' names (c_arrFuncNames).
const FUNCS: [&[u8]; 13] = [
    b"Action",
    b"AimMode",
    b"Fire",
    b"FireMode",
    b"Inventory",
    b"Jump",
    b"Reload",
    b"StrafeLeft",
    b"StrafeRight",
    b"SwapWeapon1",
    b"SwapWeapon2",
    b"TeamCommand",
    b"TACMAP",
];

fn eq(a: &[u8], b: &[u8]) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// ReadBtnName.
fn button(name: &[u8]) -> u8 {
    let t: [(&[u8], u8); 11] = [
        (b"Circle", 7),
        (b"L1", 12),
        (b"L2", 13),
        (b"LeftStickTap", 15),
        (b"R1", 10),
        (b"R2", 11),
        (b"RightStickTap", 14),
        (b"Square", 8),
        (b"X", 9),
        (b"Select", 1),
        (b"Pause", 0),
    ];
    t.iter().find(|(n, _)| eq(name, n)).map(|x| x.1).unwrap_or(BUTTON_NONE)
}

fn find_string<'a>(v: &'a Value, tag: &[u8]) -> Option<&'a [u8]> {
    rdr::find_string(v, tag).flatten()
}

/// `func_002C67F0`: one layout from its rdr item.
fn layout(config: &Value) -> Layout {
    let mut l = Layout {
        name: find_string(config, b"Name").unwrap_or_default().to_vec(),
        look: STICK_NONE,
        strafe: STICK_NONE,
        turn: STICK_NONE,
        pitch_held: 0,
        pitch: 0,
        holds_look: false,
        buttons: [BUTTON_NONE; 13],
    };
    let Some(mappings) = rdr::findtag(config, b"Mappings").and_then(|f| f.value()) else {
        return l;
    };
    for m in mappings.items() {
        let result = find_string(m, b"Result");
        let input = rdr::findtag(m, b"Input").and_then(|f| f.value());
        let control = input.and_then(|i| find_string(i, b"Control"));
        let (Some(result), Some(control), Some(input)) = (result, control, input) else {
            continue;
        };
        if let Some(f) = FUNCS.iter().position(|n| eq(result, n)) {
            l.buttons[f] = button(control);
            continue;
        }
        if eq(result, b"MoveLong") {
            if eq(control, b"LeftStickVert") {
                l.look = STICK_LEFT;
            } else if eq(control, b"RightStickVert") {
                l.look = STICK_RIGHT;
            }
            if find_string(input, b"AimMode").is_some_and(|a| eq(a, b"Off")) {
                l.holds_look = true;
            }
        } else if eq(result, b"Pitch") {
            let mask = if eq(control, b"LeftStickVert") {
                1
            } else if eq(control, b"RightStickVert") {
                2
            } else {
                0
            };
            let has_aim = rdr::findtag(input, b"AimMode").is_some();
            let aim = find_string(input, b"AimMode");
            let on = aim.is_none_or(|a| !eq(a, b"Off"));
            if !has_aim || on {
                l.pitch_held |= mask;
            }
            if !has_aim || !on {
                l.pitch |= mask;
            }
        } else if eq(result, b"Rotate") {
            if eq(control, b"LeftStickHoriz") {
                l.turn = STICK_LEFT;
            } else if eq(control, b"RightStickHoriz") {
                l.turn = STICK_RIGHT;
            }
        } else if eq(result, b"Strafe") {
            if eq(control, b"LeftStickHoriz") {
                l.strafe = STICK_LEFT;
            } else if eq(control, b"RightStickHoriz") {
                l.strafe = STICK_RIGHT;
            }
        }
    }
    l
}

/// `CCtrlrConfigs::Init`'s read: every layout in controller.rdr, in order.
pub fn layouts(files: &mut gamez::files::Files) -> Option<Vec<Layout>> {
    let r = gamez::chars::read_rdr(files, b"controller.rdr")?;
    let configs = rdr::findtag(&r, b"ControllerConfigs")?.value()?;
    Some(configs.items().iter().map(layout).collect())
}

impl Layout {
    /// The bytes 0xc-0x1e the record's `K` line prints (0x1f is padding).
    pub fn bytes(&self) -> Vec<u8> {
        let mut b = vec![
            self.look,
            self.strafe,
            self.turn,
            self.pitch_held,
            self.pitch,
            self.holds_look as u8,
        ];
        b.extend_from_slice(&self.buttons);
        b
    }
    fn state(&self, func: usize, pad: &[u8]) -> u8 {
        let b = self.buttons[func];
        if b == BUTTON_NONE {
            0
        } else {
            pad.get(b as usize).copied().unwrap_or(0)
        }
    }
}

/// The aim limits from dynamics.rdr (`CharacterDynamics::Load`: the angles in degrees made radians).
#[derive(Clone, Copy, Debug)]
pub struct AimLimits {
    pub init: f32,
    pub min: f32,
    pub max: f32,
    pub pitch_rate: f32,
    /// (lane pplayer3) `m_proneMinAimPitch`, `m_proneMaxAimPitch` (the constructor's -20 and 20
    /// degrees without the tags).
    pub prone_min: f32,
    pub prone_max: f32,
}

const DEG2RAD: f32 = 0.017453292;

pub fn aim_limits(files: &mut gamez::files::Files) -> Option<AimLimits> {
    let r = gamez::chars::read_rdr(files, b"dynamics.rdr")?;
    let get = |t: &[u8]| {
        let mut v = [0.0f32];
        rdr::find_real(&r, t, &mut v).then_some(v[0])
    };
    // no tag: the member keeps the bss's zero (theCharacterDynamics is never constructed with others)
    Some(AimLimits {
        init: get(b"init_aim_pitch").map(|d| DEG2RAD * d)?,
        min: get(b"min_aim_pitch").map(|d| DEG2RAD * d)?,
        max: get(b"max_aim_pitch").map(|d| DEG2RAD * d)?,
        pitch_rate: get(b"pitch_rate")?,
        prone_min: get(b"prone_min_aim_pitch").map_or(-0.34906584, |d| DEG2RAD * d),
        prone_max: get(b"prone_max_aim_pitch").map_or(0.34906584, |d| DEG2RAD * d),
    })
}

/// The controller's state a frame carries.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ctrl {
    pub throttle: [f32; 4],
    pub aim_pitch: f32,
    pub m_138: f32,
    /// `data_0066B3D8`, the look's latch (1 armed, 2 set once the stick moves forward).
    pub look_latch: u8,
}

/// The kit and menu state ThrottlesPreTick reads, from the record.
#[derive(Clone, Copy, Debug)]
pub struct Gate {
    pub menu_up: bool,
    pub zoom: f32,
    pub binocs: bool,
    pub scope: bool,
    pub prone: bool,
    /// (lane pplayer3) Prone, the tilt's inputs: the node's -z turned by its matrix
    /// (`TransformVectors(m_matrix, unit_nz)`) and the ground's normal `m_1344`. `None` refuses a
    /// prone TickAimPitch.
    pub tilt: Option<([f32; 3], [f32; 3])>,
}

impl Ctrl {
    /// `CSealCtrl::ThrottlesPreTick(pad, dT)` then `TickAimPitch`. `sticks` is `m_220` (the
    /// game's reading) and `dilated` `m_210` (equal after CPad::Tick), `pad` each button's
    /// KEY_STATE. Refused: a pitch stick off zero (hackPitchFactor, the options' inversion, is not
    /// in the record), a prone SEAL out of its limits (the tilt from the node's matrix).
    pub fn throttles_pre_tick(
        &mut self,
        l: &Layout,
        sticks: [f32; 4],
        dilated: [f32; 4],
        pad: &[u8],
        g: &Gate,
        aim: &AimLimits,
        dt: f32,
    ) -> Result<(), &'static str> {
        if g.menu_up {
            self.throttle[0] = 0.0;
            self.throttle[2] = 0.0;
            self.throttle[1] = 0.0;
            return Ok(());
        }
        let x = |s: u8| match s {
            STICK_LEFT => sticks[0],
            STICK_RIGHT => sticks[2],
            _ => 0.0,
        };
        // func_002C6230's -(stick x), negated again
        let turn0 = -x(l.turn);
        let mut turn = -turn0;
        let mut side = if l.strafe != STICK_NONE {
            -x(l.strafe)
        } else if l.state(7, pad) == KEY_DOWN {
            -1.0
        } else if l.state(8, pad) == KEY_DOWN {
            1.0
        } else {
            0.0
        };
        let look = !l.holds_look || l.state(1, pad) != KEY_DOWN;
        let mut fwd = if look {
            match l.look {
                STICK_LEFT => sticks[1],
                STICK_RIGHT => sticks[3],
                _ => 0.0,
            }
        } else {
            0.0
        };
        let mask = if l.state(1, pad) == KEY_DOWN { l.pitch_held } else { l.pitch };
        let mut raw = 0.0f32;
        if mask & 1 != 0 {
            raw += dilated[1];
        }
        if mask & 2 != 0 {
            raw += dilated[3];
        }
        raw = raw.clamp(-1.0, 1.0);
        self.m_138 = raw;
        if raw != 0.0 {
            return Err("a pitch stick off zero: hackPitchFactor (the options' inversion) is not in the record");
        }
        let mut pitch = 0.0f32 * 1.72;
        turn *= 1.72f32;
        if self.look_latch == 1 && fwd != 0.0 {
            self.look_latch = 2;
        }
        let mut zoom = g.zoom;
        if zoom != 0.0 {
            zoom = 1.0f32 / zoom;
        }
        turn *= zoom;
        pitch *= zoom;
        if g.binocs {
            turn *= 0.2f32;
            pitch *= 0.2f32;
        }
        if g.scope || g.binocs {
            fwd *= 0.2f32;
            side *= 0.2f32;
        }
        self.throttle[0] = if fwd == 0.0 { 0.0 } else { fwd };
        self.throttle[2] = turn;
        self.throttle[1] = if side == 0.0 { 0.0 } else { side };
        self.tick_aim_pitch(dt, pitch, g, aim)
    }

    /// `TickAimPitch` for a zero pitch throttle: the limits (the latch pins both at the initial
    /// pitch), the throttle's step zero, an aim outside them eased back at 0.5 a second.
    fn tick_aim_pitch(&mut self, dt: f32, throttle: f32, g: &Gate, aim: &AimLimits) -> Result<(), &'static str> {
        if throttle != 0.0 {
            return Err("TickAimPitch with a pitch throttle (not reached: refused above)");
        }
        let (mut lo, mut hi) = match (self.look_latch == 2, g.prone) {
            (true, false) => (aim.init, aim.init),
            (false, false) => (aim.min, aim.max),
            // (lane pplayer3) prone: the prone limits, the latch's initial pitch kept inside them
            (true, true) => {
                let (lo, hi) = (aim.prone_min, aim.prone_max);
                if aim.init > hi {
                    (hi, hi)
                } else if aim.init < lo {
                    (lo, lo)
                } else {
                    (aim.init, aim.init)
                }
            }
            (false, true) => (aim.prone_min, aim.prone_max),
        };
        if g.prone {
            // the ground's tilt under the node's forward: pi/2 - acos|dot| (ClampAcos), negated
            // when the ground faces the way
            let (up, n) = g.tilt.ok_or("TickAimPitch prone without the node's matrix and m_1344")?;
            let dot = n[0] * up[0] + n[1] * up[1] + n[2] * up[2];
            let c = dot.abs();
            let ac = if c >= 1.0 { 0.0 } else if c <= -1.0 { 3.1415927f32 } else { c.acos() };
            let mut tilt = 1.5707964f32 - ac;
            if dot > 0.0 {
                tilt = -tilt;
            }
            lo += tilt;
            hi += tilt;
        }
        self.throttle[3] = 0.0;
        if self.aim_pitch > hi {
            self.aim_pitch -= 0.5f32 * dt;
            if self.aim_pitch < hi {
                self.aim_pitch = hi;
            }
        } else if self.aim_pitch < lo {
            self.aim_pitch += 0.5f32 * dt;
            if self.aim_pitch > lo {
                self.aim_pitch = lo;
            }
        }
        if self.look_latch == 2 && lo == self.aim_pitch {
            self.look_latch = 0;
        }
        // offline: m_netlife 1 holds the aim to [-1.4, 1.4], any other to [-0.4, -0.1]; m_netlife is
        // not in the record, so an aim where the two differ is refused
        if !(-0.4..=-0.1).contains(&self.aim_pitch) {
            return Err("TickAimPitch's last clamp: m_netlife (which range) is not in the record");
        }
        Ok(())
    }
}
