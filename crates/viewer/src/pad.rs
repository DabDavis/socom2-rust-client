//! A gamepad through the kernel's evdev interface (Linux): the first device
//! `/proc/bus/input/devices` lists with a joystick handler (`jsN`), its `eventN` node read on a
//! thread of its own. Buttons by POSITION (the kernel's codes are the same on a PlayStation and an
//! Xbox pad): BTN_SOUTH cross, BTN_EAST circle, BTN_WEST square, BTN_NORTH triangle, BTN_START
//! start; the d-pad as buttons (BTN_DPAD_*) or as the hat (ABS_HAT0X/Y).
//! No pad, or no permission on the node: no input from it.

use std::io::Read;
use std::sync::{Arc, Mutex};
use ui::fe::pad;

const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
const BTN_SOUTH: u16 = 0x130;
const BTN_EAST: u16 = 0x131;
const BTN_NORTH: u16 = 0x133;
const BTN_WEST: u16 = 0x134;
const BTN_START: u16 = 0x13b;
const BTN_DPAD_UP: u16 = 0x220;
const BTN_DPAD_DOWN: u16 = 0x221;
const BTN_DPAD_LEFT: u16 = 0x222;
const BTN_DPAD_RIGHT: u16 = 0x223;
const BTN_TL: u16 = 0x136;
const BTN_TR: u16 = 0x137;
const BTN_TL2: u16 = 0x138;
const BTN_TR2: u16 = 0x139;
const BTN_SELECT: u16 = 0x13a;
const BTN_THUMBL: u16 = 0x13d;
const BTN_THUMBR: u16 = 0x13e;
const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const ABS_RX: u16 = 0x03;
const ABS_RY: u16 = 0x04;
const ABS_HAT0X: u16 = 0x10;
const ABS_HAT0Y: u16 = 0x11;

/// The pad's buttons down, by `ui::fe::pad` index, as the reader thread last saw them.
#[derive(Clone, Default)]
pub struct Gamepad {
    down: Arc<Mutex<[bool; 16]>>,
    /// The sticks as CPad's bytes (lane pplayer's `--play`): left x, left y, right x, right y, 0
    /// left/up to 255 right/down; and whether the axes ever left 0..255 (a signed 16-bit pad).
    sticks: Arc<Mutex<([u8; 4], bool, bool)>>,
}

impl Gamepad {
    /// The first joystick's event node opened and read in the background; `Gamepad::default()`
    /// (nothing down, ever) when there is none.
    pub fn open() -> Gamepad {
        let Some((name, node)) = find() else { return Gamepad::default() };
        let Ok(mut f) = std::fs::File::open(format!("/dev/input/{node}")) else {
            eprintln!("[pad] {name}: /dev/input/{node} not readable");
            return Gamepad::default();
        };
        let g = Gamepad {
            down: Default::default(),
            sticks: Arc::new(Mutex::new(([128; 4], false, false))),
        };
        let d = g.down.clone();
        let sk = g.sticks.clone();
        let _ = std::thread::Builder::new().name("pad".into()).spawn(move || {
            // struct input_event on a 64-bit kernel: a timeval (16 bytes), type, code, value
            let mut b = [0u8; 24];
            while f.read_exact(&mut b).is_ok() {
                let ty = u16::from_le_bytes([b[16], b[17]]);
                let code = u16::from_le_bytes([b[18], b[19]]);
                let v = i32::from_le_bytes([b[20], b[21], b[22], b[23]]);
                let mut s = d.lock().unwrap();
                match (ty, code) {
                    (EV_KEY, c) => {
                        let i = match c {
                            BTN_SOUTH => pad::CROSS,
                            BTN_EAST => pad::CIRCLE,
                            BTN_WEST => pad::SQUARE,
                            BTN_NORTH => pad::TRIANGLE,
                            BTN_START => pad::START,
                            BTN_DPAD_UP => pad::UP,
                            BTN_DPAD_DOWN => pad::DOWN,
                            BTN_DPAD_LEFT => pad::LEFT,
                            BTN_DPAD_RIGHT => pad::RIGHT,
                            BTN_SELECT => 1,
                            BTN_TR => 10,
                            BTN_TR2 => 11,
                            BTN_TL => 12,
                            BTN_TL2 => 13,
                            BTN_THUMBR => 14,
                            BTN_THUMBL => 15,
                            _ => continue,
                        };
                        s[i] = v != 0;
                    }
                    (EV_ABS, ABS_HAT0X) => {
                        s[pad::LEFT] = v < 0;
                        s[pad::RIGHT] = v > 0;
                    }
                    (EV_ABS, ABS_HAT0Y) => {
                        s[pad::UP] = v < 0;
                        s[pad::DOWN] = v > 0;
                    }
                    (EV_ABS, c @ (ABS_X | ABS_Y | ABS_RX | ABS_RY)) => {
                        let mut k = sk.lock().unwrap();
                        if !(0..=255).contains(&v) {
                            k.1 = true;
                        }
                        let b = if k.1 {
                            ((v.clamp(-32768, 32767) + 32768) >> 8) as u8
                        } else {
                            v as u8
                        };
                        let i = match c {
                            ABS_X => 0,
                            ABS_Y => 1,
                            ABS_RX => 2,
                            _ => 3,
                        };
                        k.0[i] = b;
                        k.2 = true;
                    }
                    _ => {}
                }
            }
        });
        eprintln!("[pad] {name} (/dev/input/{node})");
        g
    }

    pub fn down(&self) -> [bool; 16] {
        *self.down.lock().unwrap()
    }

    /// The sticks' bytes (a stick within 24 of centre reads centred: a pad's rest is rarely 128).
    pub fn sticks(&self) -> [u8; 4] {
        let k = *self.sticks.lock().unwrap();
        if !k.2 {
            return [128; 4];
        }
        k.0.map(|b| if (b as i32 - 128).abs() < 24 { 128 } else { b })
    }

    /// An evdev pad reports no button pressure: the stance button's hard press is L3's (the left
    /// stick pressed) held with triangle.
    pub fn pressed_hard(&self) -> bool {
        self.down()[15]
    }
}

/// (name, eventN) of the first input device with a joystick handler.
fn find() -> Option<(String, String)> {
    let s = std::fs::read_to_string("/proc/bus/input/devices").ok()?;
    for dev in s.split("\n\n") {
        let name = dev
            .lines()
            .find_map(|l| l.strip_prefix("N: Name="))
            .map(|n| n.trim_matches('"').to_string())
            .unwrap_or_default();
        let Some(h) = dev.lines().find_map(|l| l.strip_prefix("H: Handlers=")) else {
            continue;
        };
        let hs: Vec<&str> = h.split_whitespace().collect();
        if hs.iter().any(|x| x.starts_with("js"))
            && let Some(ev) = hs.iter().find(|x| x.starts_with("event"))
        {
            return Some((name, ev.to_string()));
        }
    }
    None
}
