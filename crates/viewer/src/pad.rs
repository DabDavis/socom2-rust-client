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
const ABS_HAT0X: u16 = 0x10;
const ABS_HAT0Y: u16 = 0x11;

/// The pad's buttons down, by `ui::fe::pad` index, as the reader thread last saw them.
#[derive(Clone, Default)]
pub struct Gamepad {
    down: Arc<Mutex<[bool; 16]>>,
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
        let g = Gamepad { down: Default::default() };
        let d = g.down.clone();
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
        let Some(h) = dev.lines().find_map(|l| l.strip_prefix("H: Handlers=")) else { continue };
        let hs: Vec<&str> = h.split_whitespace().collect();
        if hs.iter().any(|x| x.starts_with("js"))
            && let Some(ev) = hs.iter().find(|x| x.starts_with("event"))
        {
            return Some((name, ev.to_string()));
        }
    }
    None
}
