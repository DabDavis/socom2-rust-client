//! (lane n7) The list box (`CUIListBox`, ztwod/zui_2d.cpp): what the scripts see of it -- its rows (a
//! watched UI variable's values, or the spec's OPTIONS), the highlighted row, the scroll, and the
//! actions its focus, pad, scroll and variable run. Its drawing is not modelled.
use crate::design::{Action, findstring, parse_action};
use gamez::rdr::{self, Data, Value};

/// A row (`ListItem`): its USERDATA (`m_text`), whether it is ready (`m_24`), its pad action
/// (`m_action`: an OPTIONS row's), its focus action (`m_action2`: FOCUS_ANIM, FOCUS_ARG) and its text
/// (`GetString`: a string row's).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Item {
    pub text: Option<Vec<u8>>,
    pub ready: bool,
    pub action: Option<Action>,
    pub focus: Option<(Vec<u8>, Option<Vec<u8>>)>,
    pub string: Vec<u8>,
    /// The variable's value it was made from (what GetContents writes back).
    pub value: Option<Value>,
}

/// One list box.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ListBox {
    /// The menu object.
    pub obj: usize,
    /// The UI variable it watches (the spec's UIVAR NAME).
    pub var: Option<Vec<u8>>,
    pub items: Vec<Item>,
    pub highlighted: i32,
    pub scroll: i32,
    pub offset: i32,
    pub scroll_y: f32,
    pub line_height: i32,
    /// `m_iHeight` (the image spec's SIZE y).
    pub height: i32,
    /// `m_184` (SPEED, 60 by default).
    pub speed: f32,
    pub follow_end: bool,
    pub no_highlight: bool,
    /// `m_ea` (PADHOG).
    pub padhog: bool,
    pub press_time: f32,
    pub repeat: f32,
    pub actions: Vec<Action>,
    /// `m_highlightColor == m_color148` (pressed, until the press runs out).
    pub pressed: bool,
}

/// What a list box asks its caller to run: an anim by name with its argument.
pub type Run = (Vec<u8>, Option<Vec<u8>>);

impl ListBox {
    /// `CUIListBoxSpec` + `LoadSpec` from the spec's rdr (the variable is not applied here).
    pub fn from_spec(obj: usize, raw: &Value, var: Option<Vec<u8>>) -> ListBox {
        let int = |t: &[u8], d: i32| {
            let mut v = [d];
            rdr::find_int(raw, t, &mut v);
            v[0]
        };
        let mut speed = [60.0f32];
        if rdr::findtag(raw, b"SPEED").is_some() {
            rdr::find_real(raw, b"SPEED", &mut speed);
        }
        let mut size = [0i32; 2];
        if !rdr::find_int(raw, b"SIZE", &mut size) {
            size[1] = int(b"YSIZE", 0);
        }
        let mut items = vec![];
        if let Some(opts) = rdr::findtag(raw, b"OPTIONS").and_then(|f| f.value()) {
            for o in opts.items() {
                let cap = rdr::findtag(o, b"CAPTION").and_then(|f| f.value());
                let string = match cap.map(|c| &c.data) {
                    Some(Data::Str(s)) => s.clone(),
                    _ => vec![],
                };
                items.push(Item {
                    text: findstring(o, b"USERDATA").map(<[u8]>::to_vec),
                    ready: true,
                    action: parse_action(o),
                    focus: findstring(o, b"FOCUS_ANIM").map(|a| (a.to_vec(), findstring(o, b"FOCUS_ARG").map(<[u8]>::to_vec))),
                    string,
                    value: None,
                });
            }
        }
        let actions = rdr::findtag(raw, b"ANIMATIONS")
            .and_then(|f| f.value())
            .map(|l| l.items().iter().filter_map(parse_action).collect())
            .unwrap_or_default();
        ListBox {
            obj,
            var,
            items,
            line_height: int(b"SPACING", 0),
            height: size[1],
            speed: speed[0],
            follow_end: rdr::findtag(raw, b"AUTOSCROLL").is_some(),
            no_highlight: rdr::findtag(raw, b"NOSELECT").is_some(),
            padhog: rdr::findtag(raw, b"PADHOG").is_some(),
            actions,
            ..Default::default()
        }
    }

    /// `Highlight(idx)`.
    pub fn highlight(&mut self, i: i32) {
        self.highlighted = i;
        self.scroll = 0;
        self.offset = i * self.line_height;
    }

    /// The highlighted row's text an action is handed when it names no argument: its USERDATA, else
    /// its string (none when the row is not ready).
    fn row_arg(&self, it: &Item, a: &Action) -> Option<Option<Vec<u8>>> {
        if a.argument.is_some() {
            Some(a.argument.clone())
        } else if it.ready {
            Some(Some(it.text.clone().unwrap_or_else(|| it.string.clone())))
        } else {
            None
        }
    }

    fn events(&self, code: u8) -> Vec<Run> {
        self.actions
            .iter()
            .filter(|a| a.event && a.code == code)
            .filter_map(|a| Some((a.animation.clone()?, a.argument.clone())))
            .collect()
    }

    /// `UpdateUIVar(var)` with an array's values (`None`: not an array, nothing done): the rows made
    /// again, the last highlighted when the box follows its end; the actions on event 46.
    pub fn update(&mut self, values: Option<&[Value]>) -> Vec<Run> {
        let Some(vs) = values else { return vec![] };
        self.items = vs
            .iter()
            .map(|e| Item {
                text: None,
                // an array row is ready when its columns are (an image column's textures: not modelled)
                ready: true,
                action: None,
                focus: None,
                string: match &e.data {
                    Data::Str(s) => s.clone(),
                    _ => vec![],
                },
                value: Some(e.clone()),
            })
            .collect();
        if self.follow_end {
            self.highlight(self.items.len() as i32 - 1);
        }
        self.events(46)
    }

    /// `SetActive`: the highlighted row clamped and scrolled to, its focus action and the actions on
    /// event 2 (handed the row's text).
    pub fn set_active(&mut self) -> Vec<Run> {
        self.pressed = false;
        let mut out = vec![];
        if self.items.is_empty() {
            return out;
        }
        // `for (i = 0; i < m_highlighted && i < size - 1; i++)`
        let i = self.highlighted.min(self.items.len() as i32 - 1).max(0);
        self.highlighted = i;
        if self.highlighted < self.scroll {
            self.scroll = self.highlighted;
        }
        self.offset = (self.highlighted - self.scroll) * self.line_height;
        self.scroll_y = -(self.scroll * self.line_height) as f32;
        let it = self.items[i as usize].clone();
        if let Some(f) = &it.focus {
            out.push(f.clone());
        }
        for a in self.actions.iter().filter(|a| a.event && a.code == 2) {
            if let (Some(an), Some(arg)) = (&a.animation, self.row_arg(&it, a)) {
                out.push((an.clone(), arg));
            }
        }
        out
    }

    /// `Tick(dT)`: the scroll kept in the window (event 41 when it moved), the window slid (event 42
    /// on arrival), the press run down (back to active: `SetActive`'s runs), the repeat counted.
    pub fn tick(&mut self, dt: f32) -> Vec<Run> {
        let mut out = vec![];
        let scroll = self.scroll;
        while self.offset > self.height - (self.line_height + self.line_height) {
            self.offset -= self.line_height;
            self.scroll += 1;
        }
        while self.offset < 0 {
            self.offset += self.line_height;
            self.scroll -= 1;
        }
        if scroll != self.scroll {
            out.extend(self.events(41));
        }
        let target = -(self.scroll * self.line_height) as f32;
        let diff = target - self.scroll_y;
        let mut speed = 2.0 * diff.abs();
        if speed < self.speed {
            speed = self.speed;
        }
        let mut step = speed * dt;
        if self.press_time > 0.0 {
            if self.press_time > dt {
                self.press_time -= dt;
            } else {
                self.press_time = 0.0;
                if self.pressed {
                    out.extend(self.set_active());
                }
            }
        }
        if step <= diff.abs() {
            if diff < 0.0 {
                step = -step;
            }
            self.scroll_y += step;
        } else {
            self.scroll_y = target;
        }
        if diff != 0.0 && self.scroll_y == target {
            out.extend(self.events(42));
        }
        self.repeat += dt;
        out
    }

    fn set_pressed(&mut self) {
        self.pressed = true;
        self.press_time = 0.2;
    }

    fn step(&mut self, next: bool) -> (bool, Vec<Run>) {
        let n = self.items.len() as i32;
        if next && self.highlighted >= n - 1 || !next && self.highlighted <= 0 {
            return (self.padhog, vec![]);
        }
        let d = if next { 1 } else { -1 };
        self.highlighted += d;
        self.offset += d * self.line_height;
        let it = self.items[self.highlighted as usize].clone();
        let mut out = vec![];
        if let Some(f) = &it.focus {
            out.push(f.clone());
        }
        let code = if next { 43 } else { 44 };
        for a in self.actions.iter().filter(|a| a.event && a.code == code) {
            if let (Some(an), Some(arg)) = (&a.animation, self.row_arg(&it, a)) {
                out.push((an.clone(), arg));
            }
        }
        (true, out)
    }

    /// `HandlePad(pad)` (`pad` a KEY_STATE per button; the sticks not modelled): whether it took the
    /// input, what to run, and whether the selection sound plays. `Err` where the game's walk is not
    /// modelled.
    pub fn handle_pad(&mut self, pad: &[u8; 16]) -> Result<(bool, Vec<Run>, bool), String> {
        if self.items.is_empty() {
            return Ok((false, vec![], false));
        }
        let n = self.items.len() as i32;
        if self.highlighted >= n {
            self.highlighted = n - 1;
            if self.highlighted < self.scroll {
                self.scroll = self.highlighted;
            }
            self.offset = (self.highlighted - self.scroll) * self.line_height;
        }
        let it = self.items[self.highlighted.max(0) as usize].clone();
        // the row's own action (event < 16: a pad button's); a variable's row has none (Event 0,
        // no animation: pad button 0's press answers false)
        match &it.action {
            Some(a) if !a.event && (a.code as usize) < 16 && pad[a.code as usize] == 1 && it.ready => {
                self.repeat = 0.0;
                let Some(an) = &a.animation else { return Ok((false, vec![], false)) };
                let arg = a.argument.clone().or(it.text.clone());
                self.set_pressed();
                return Ok((true, vec![(an.clone(), arg)], false));
            }
            None if pad[0] == 1 && it.ready => return Ok((false, vec![], false)),
            _ => {}
        }
        for a in self.actions.clone() {
            // `Event != 0 && State == pad[Event]` -- the code as the pad's index whatever the type
            if a.code != 0 && (a.code as usize) < 16 && a.state == pad[a.code as usize] {
                self.repeat = 0.0;
                let Some(an) = a.animation.clone() else { return Ok((false, vec![], false)) };
                let arg = if a.argument.is_some() {
                    a.argument.clone()
                } else if it.ready {
                    Some(it.text.clone().unwrap_or_else(|| it.string.clone()))
                } else {
                    None
                };
                if it.ready {
                    self.set_pressed();
                }
                return Ok((true, vec![(an, arg)], false));
            }
            // an event's code past the 16 states reads CPad past m_state: the padding (16-18), then
            // the pressures' float bytes (m_held, 0x14 on) -- never a state value 0-3 a released pad
            // leaves there but 0, which no parsed action's state is (UP is 0: refused below)
            if a.code as usize >= 16 && a.state == 0 {
                return Err(format!("a list box action of code {} on state UP", a.code));
            }
        }
        const UP: usize = 4;
        const DOWN: usize = 5;
        let up = pad[UP] == 1 || pad[UP] == 2 && self.repeat > 0.4;
        let down = !up && (pad[DOWN] == 1 || pad[DOWN] == 2 && self.repeat > 0.4);
        if up || down {
            if pad[UP] == 1 || !up && pad[DOWN] == 1 {
                self.repeat = 0.0;
            }
            let before = self.highlighted;
            let (t, r) = self.step(down);
            return Ok((t, r, self.highlighted != before));
        }
        if self.padhog && (pad[3] == 1 || pad[2] == 1) {
            return Ok((true, vec![], false));
        }
        Ok((false, vec![], false))
    }
}

/// A UI variable's rows: an rdr array's items (`None` for anything else).
pub fn rows(v: &crate::equip::UiValue) -> Option<Vec<Value>> {
    match v {
        crate::equip::UiValue::Rdr(r) => match &r.data {
            Data::Array(a) => Some(a.clone()),
            _ => None,
        },
        crate::equip::UiValue::List(l) => Some(l.iter().map(|s| crate::lan::string(s)).collect()),
        _ => None,
    }
}
