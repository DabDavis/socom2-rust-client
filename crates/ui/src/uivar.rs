//! The UI's variables (`zui/zui_var.cpp` CUIVarManager, CUIVariable::Format): what a TEXT or an
//! IMAGE whose spec declares a UIVAR shows. A spec's variable is `Add(name, value, longevity)`:
//! the live one of that name (any case), its value replaced by the spec's unless it is permanent or
//! persistent; else a new one. A string watching it is set to `Format(value)`.
//!
//! The engine's own: `main` (main.cpp) adds VERSION_STRING, permanent, set to the string at OVL1
//! 0x3E17E0 (`main`'s second string argument, after the name at 0x3E17C8).

use gamez::rdr::{self, Value};

/// `UIVAR_LONGEVITY` (zui.h): dormant (a free slot) 0, temporary 1, permanent 2, persistent 3.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Longevity {
    Dormant = 0,
    Temporary = 1,
    Permanent = 2,
    Persistent = 3,
}

/// A `CUIVariable`: the name, the value (`None`: made with none), the longevity.
#[derive(Clone, Debug, PartialEq)]
pub struct Var {
    pub name: Vec<u8>,
    pub value: Option<Value>,
    pub longevity: Longevity,
}

/// `theUIVarManager`.
#[derive(Clone, Debug, Default)]
pub struct UiVars {
    pub vars: Vec<Var>,
}

/// OVL1's VERSION_STRING name and value (main.cpp's `theUIVarManager.Add`).
pub const VERSION_NAME_AT: u32 = 0x003E_17C8;
pub const VERSION_VALUE_AT: u32 = 0x003E_17E0;

impl UiVars {
    /// `Find(name)`: the live variable of that name, any case.
    pub fn find(&self, name: &[u8]) -> Option<usize> {
        self.vars
            .iter()
            .position(|v| v.longevity != Longevity::Dormant && v.name.eq_ignore_ascii_case(name))
    }

    /// `Add(name, value, longevity)`.
    pub fn add(&mut self, name: &[u8], value: Option<&Value>, longevity: Longevity) -> usize {
        let i = match self.find(name) {
            Some(i) => {
                let v = &mut self.vars[i];
                if let Some(x) = value
                    && v.longevity != Longevity::Persistent
                    && v.longevity != Longevity::Permanent
                {
                    v.value = Some(x.clone());
                }
                i
            }
            None => {
                self.vars.push(Var {
                    name: name.to_vec(),
                    value: value.cloned(),
                    longevity,
                });
                self.vars.len() - 1
            }
        };
        if longevity > self.vars[i].longevity {
            self.vars[i].longevity = longevity;
        }
        i
    }

    /// `*Add(name, 0, longevity) = s`: a string variable.
    pub fn set_string(&mut self, name: &[u8], s: &[u8], longevity: Longevity) {
        let i = self.add(name, None, longevity);
        self.vars[i].value = Some(Value {
            ty: rdr::STRING,
            flags: 0,
            length: 0,
            data: rdr::Data::Str(s.to_vec()),
        });
    }

    /// The engine's start-up variables out of the OVL1 image: VERSION_STRING. `None` when the
    /// image does not hold the name where main.cpp's code names it.
    pub fn engine(image: &dyn Fn(u32) -> Option<Vec<u8>>) -> Option<UiVars> {
        let mut v = UiVars::default();
        if image(VERSION_NAME_AT)? != b"VERSION_STRING" {
            return None;
        }
        v.set_string(b"VERSION_STRING", &image(VERSION_VALUE_AT)?, Longevity::Permanent);
        Some(v)
    }
}

/// `CUIVariable::Format(value, buf, size)` (a 10,499-byte buffer: the size tests always pass for
/// what the front end holds): an integer `%d`, a real `%f`, a string itself, an array its items
/// one after another; `None` (no value, or a type Format leaves alone) the empty string. A real is
/// refused (`None`): `%f`'s digits are the host's printf.
pub fn format(value: Option<&Value>) -> Option<Vec<u8>> {
    let Some(v) = value else { return Some(vec![]) };
    Some(match v.ty {
        rdr::INTEGER => v.int().to_string().into_bytes(),
        rdr::REAL => return None,
        rdr::STRING => v.string().unwrap_or(b"").to_vec(),
        rdr::ARRAY => {
            let mut out = vec![];
            for i in v.items() {
                out.extend(format(Some(i))?);
            }
            out
        }
        _ => vec![],
    })
}

/// `C2DString::Format(fmt)`'s copy before its `SetString(buf, true)`: `$~` ends the string, a
/// `$` at the end stays, any other `$` is kept as it is.
pub fn dollar(fmt: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    let mut i = 0;
    loop {
        let c = fmt.get(i).copied().unwrap_or(0);
        i += 1;
        if c == b'$' {
            match fmt.get(i).copied().unwrap_or(0) {
                0 => {
                    out.push(b'$');
                    return out;
                }
                b'~' => return out,
                _ => out.push(b'$'),
            }
        } else if c == 0 {
            return out;
        } else {
            out.push(c);
        }
    }
}
