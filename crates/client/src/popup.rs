//! The message pop-ups (lane pworld10): hud_scorepopup.cpp's event pop-ups as the mission's walk and the HUD's tick
//! drive them, single player.
//!
//! **Loaded** (hudInit, CMission::Init's call): hud.rdr's `EventPopups`/`Common` (hudReadPopupCommon: the margins,
//! the prompt, the backdrop's opacity, the forced-open time, the opening and closing sounds) and each of its
//! `PopupDefinitions` (hudAddPopupDefinition: the `Trigger` block's `Type` picks the list -- `ActionIcon1stTime`
//! (Icons, Mission), `AnimCmd` (Name), `ObjUnderRet1stTime` (ObjName, Mission), `HudObjective` (Valve, Mission) --
//! then the message every trigger ends with: WindowPos, WindowSize's width, TextSize x 1.1429 (1 unless given),
//! LineInterval (20 unless given), TextId).
//!
//! **The walk's command** HUD_TRIGGER_POPUP (fts_mission.cpp, OVL1 0x2AE340; parsed by 0x2AE3A0: timeless, its one
//! string kept among the anim's names): with the player alive (`ftsGetPlayer()`'s `m_isAlive`) hudTriggerPopup(name)
//! -- the first `AnimCmd` trigger whose name equals it (strcasecmp), if not yet done and [`Popups::open`] opens its
//! message, done from then on; the command answers true at once, its dT untouched.
//!
//! **hudOpenPopup** (0x22B4A0): refused by the game (false, nothing changed) unless the HUD owner's menu state is
//! MENU_STATE_NONE (0), the owner alive (`m_socom2_e1_4`), the pop-ups on (OVL2 `data_0064FF90`: the r0001 image's
//! 1, no writer found), none already up (`data_0040E480`), the help windows on (the `HelpWindowsEnabled` valve: on
//! unless it is there and 0), the mission's abort valve (theMission+0x1AC) neither 1 nor 2. Opened: the menu state kept
//! (`data_0040F610`) and set to MENU_STATE_POPUP (3, the pause menu's statePauseTestMenu: CHUD::PauseGame is true --
//! the scheduler, every entity, the walk and the camera, stops from the next frame), the open time cleared
//! (`data_0040F620`). Its items -- the text wrapped (SkbWrapText on the HUD's font), each line, the prompt, the
//! backdrop and frame -- are the HUD's to draw: [`Popups::shown`] and [`Message::layout`] hand them over (lane hud5).
//!
//! **hudTickScorePopup** (CHUD::Tick's last call, every frame -- paused too): while one is up, the open time += dT;
//! the HUD owner's cross KEY_RISING once it passed `ForceOpenTime` closes it: the cross set KEY_UP, the menu state
//! given back, the items deleted, the closing sound. The `ObjUnderRet1stTime` triggers (the object under the
//! reticle, the else branch) are the reticle's: not run here (`Popups::reticle_object` refuses one).
//!
//! Not modelled, said: the opening/closing sounds, theReco.Suspend(true), StopRumbler.

use gamez::rdr::{self, Value};

/// KEY_STATE (zinput.h).
const KEY_UP: u8 = 0;
const KEY_RISING: u8 = 3;
/// PAD_CROSS in the frame's pad states (`sim::pause::CROSS`).
pub const CROSS: usize = 9;
/// MENU_STATE_NONE / MENU_STATE_POPUP.
pub const MENU_NONE: i32 = 0;
pub const MENU_POPUP: i32 = 3;

/// `CPopupMessage`: the window a pop-up opens and its text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Message {
    pub pos: [i32; 2],
    pub width: i32,
    /// TextSize x 1.1429
    pub text_size: f32,
    pub line_interval: f32,
    pub text_id: Vec<u8>,
}

/// What a trigger waits for (the four lists).
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// ActionIcon1stTime: the icons' names, the mission
    Icons { names: Vec<Vec<u8>>, map: Option<Vec<u8>> },
    /// AnimCmd: HUD_TRIGGER_POPUP's name
    AnimCmd { name: Option<Vec<u8>> },
    /// ObjUnderRet1stTime: the object under the reticle, the mission
    Object { name: Option<Vec<u8>>, map: Option<Vec<u8>> },
    /// HudObjective: the valve, the mission
    Valve { name: Option<Vec<u8>>, map: Option<Vec<u8>> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Trigger {
    pub kind: Kind,
    pub done: bool,
    pub message: Message,
}

/// hud.rdr's EventPopups/Common (the statics' defaults where a tag is missing).
#[derive(Clone, Debug, PartialEq)]
pub struct Common {
    /// s_fPopupTextY (10), s_fPopupTextX (20), s_fPopupMargin (20)
    pub top: f32,
    pub left: f32,
    pub bottom: f32,
    /// g_strPopup2: the prompt's text id
    pub prompt: Option<Vec<u8>>,
    /// data_003DC8C0
    pub opacity: f32,
    /// data_0040F618
    pub force_open: f32,
    /// g_strPopup0 / g_strPopup1
    pub open_sound: Option<Vec<u8>>,
    pub close_sound: Option<Vec<u8>>,
}

impl Default for Common {
    fn default() -> Self {
        Common {
            top: 10.0,
            left: 20.0,
            bottom: 20.0,
            prompt: None,
            opacity: 1.0,
            force_open: 0.0,
            open_sound: None,
            close_sound: None,
        }
    }
}

/// The game's state hudOpenPopup reads (the caller's).
#[derive(Clone, Copy, Debug)]
pub struct Gate {
    /// the HUD owner's (offline the player's) menu state
    pub menu: i32,
    /// the owner's `m_socom2_e1_4`
    pub owner_alive: bool,
    /// the `HelpWindowsEnabled` valve (`None`: not there -- on)
    pub help: Option<i32>,
    /// the mission's abort valve's value (`None`: no valve)
    pub abort: Option<u16>,
}

/// The pop-ups' state.
#[derive(Clone, Debug, Default)]
pub struct Popups {
    pub common: Common,
    /// in the loader's order, each list's own
    pub triggers: Vec<Trigger>,
    /// the caller's hudOpenPopup state before the walk (`None`: HUD_TRIGGER_POPUP refused); its menu state the walk's
    /// after
    pub gate: Option<Gate>,
    /// `data_0064FF90` (the image's 1)
    pub on: bool,
    /// `data_0040E480`: the trigger whose message is up
    pub open: Option<usize>,
    /// `data_0040F620`
    pub open_time: f32,
    /// `data_0040F610`: the menu state given back at the close
    pub saved_menu: i32,
    /// the triggers opened, in order (their index), and the closes
    pub opened: Vec<usize>,
    pub closes: usize,
    pub fed_closes: usize,
    /// HUD_TRIGGER_POPUP's ticks; names no AnimCmd trigger has; refused by the game (hudOpenPopup false)
    pub cmd_ticks: usize,
    pub unknown: usize,
    pub refused_by_game: usize,
}

/// GetTagIPNT2D: a tag's first two numbers as integers, 0 for what is missing.
fn tag_ipnt2d(r: &Value, tag: &[u8]) -> [i32; 2] {
    let t = rdr::findtag(r, tag).and_then(|f| f.value());
    let at = |i| t.and_then(|t| t.item(i)).map_or(0, |v| v.int());
    [at(0), at(1)]
}

fn string(r: Option<&Value>, tag: &[u8]) -> Option<Vec<u8>> {
    rdr::find_string(r?, tag).flatten().map(<[u8]>::to_vec)
}

fn real(r: &Value, tag: &[u8], dflt: f32) -> f32 {
    let mut v = [dflt];
    rdr::find_real(r, tag, &mut v);
    v[0]
}

impl Message {
    /// CPopupMessage::Read.
    fn read(popup: &Value) -> Message {
        let pos = tag_ipnt2d(popup, b"WindowPos");
        let width = tag_ipnt2d(popup, b"WindowSize")[0];
        let text_size = real(popup, b"TextSize", 1.0) * 1.1429f32;
        let line_interval = real(popup, b"LineInterval", 20.0);
        Message {
            pos,
            width,
            text_size,
            line_interval,
            text_id: string(Some(popup), b"TextId").unwrap_or_default(),
        }
    }

    /// hudOpenPopup's layout for `lines` wrapped lines (SkbWrapText's, on the HUD's font at [`Layout::wrap_scale`]
    /// over [`Layout::wrap_width`] -- the caller's): each item's place as the opener loads it.
    pub fn layout(&self, c: &Common, lines: usize) -> Layout {
        let x = self.pos[0];
        let y = self.pos[1];
        let textx = x as f32 + c.left;
        let texty = y as f32 + c.top;
        // s_fPopupTextScale (1.0, .data) x the message's size
        let wrap_scale = 1.0f32 * self.text_size;
        let wrap_width = ((self.width as f32 - 2.0 * c.left) as i32) as f32;
        let ys = (0..lines).map(|i| texty + self.line_interval * (i + 1) as f32).collect();
        let prompt_y = 14.0 + (texty + self.line_interval * (lines + 1) as f32);
        let right = x + self.width;
        let bottom = (prompt_y + c.bottom) as i32;
        Layout {
            wrap_scale,
            wrap_width,
            text_size: self.text_size,
            text_x: textx,
            line_y: ys,
            prompt_y,
            bg: [x as f32, y as f32, right as f32, bottom as f32],
            bg_color: [11.0, 21.0, 24.0],
            bg_trans: 100.0,
            frame: [(x - 7) as f32, (y - 7) as f32, (right + 7) as f32, (bottom + 7) as f32],
            frame_color: [35.0, 51.0, 56.0],
            frame_trans: 80.0,
        }
    }
}

/// The pop-up's items as hudOpenPopup loads them (CHudPopups::Draw: the frame, the backdrop, then the items).
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    /// SkbWrapText's scale and width
    pub wrap_scale: f32,
    pub wrap_width: f32,
    /// each line's and the prompt's CHudBrightText::Load size (the message's size, not the wrap's scale)
    pub text_size: f32,
    pub text_x: f32,
    /// the lines' y, in order; the prompt's (centred: Load's last argument true)
    pub line_y: Vec<f32>,
    pub prompt_y: f32,
    /// CPlainBmp::Load(left, top, right, bottom), SetColor, SetTrans
    pub bg: [f32; 4],
    pub bg_color: [f32; 3],
    pub bg_trans: f32,
    pub frame: [f32; 4],
    pub frame_color: [f32; 3],
    pub frame_trans: f32,
}

impl Popups {
    /// hudInit's pop-up part from hud.rdr (`None`: no definitions there).
    pub fn read(hud: &Value) -> Popups {
        let mut p = Popups {
            on: true,
            ..Default::default()
        };
        let common = rdr::findtag(hud, b"EventPopups")
            .and_then(|f| f.value())
            .and_then(|e| rdr::findtag(e, b"Common"))
            .and_then(|f| f.value());
        if let Some(c) = common {
            let d = Common::default();
            p.common = Common {
                top: real(c, b"TopMargin", d.top),
                left: real(c, b"LeftMargin", d.left),
                bottom: real(c, b"BottomMargin", d.bottom),
                prompt: string(Some(c), b"PromptText"),
                opacity: real(c, b"BackgroundOpacity", d.opacity),
                force_open: real(c, b"ForceOpenTime", d.force_open),
                open_sound: string(Some(c), b"OpeningSound"),
                close_sound: string(Some(c), b"ClosingSound"),
            };
        }
        if let Some(defs) = rdr::findtag(hud, b"PopupDefinitions").and_then(|f| f.value()) {
            for popup in defs.items() {
                let trig = rdr::findtag(popup, b"Trigger").and_then(|f| f.value());
                let ty = string(trig, b"Type");
                let kind = match ty.as_deref().map(<[u8]>::to_ascii_lowercase).as_deref() {
                    Some(b"actionicon1sttime") => {
                        let icons = trig.and_then(|t| rdr::findtag(t, b"Icons")).and_then(|f| f.value());
                        let names = icons
                            .map(|i| i.items().iter().map(|v| v.string().unwrap_or_default().to_vec()).collect())
                            .unwrap_or_default();
                        Kind::Icons {
                            names,
                            map: string(trig, b"Mission"),
                        }
                    }
                    Some(b"animcmd") => Kind::AnimCmd {
                        name: string(trig, b"Name"),
                    },
                    Some(b"objunderret1sttime") => Kind::Object {
                        name: string(trig, b"ObjName"),
                        map: string(trig, b"Mission"),
                    },
                    Some(b"hudobjective") => Kind::Valve {
                        name: string(trig, b"Valve"),
                        map: string(trig, b"Mission"),
                    },
                    _ => continue,
                };
                p.triggers.push(Trigger {
                    kind,
                    done: false,
                    message: Message::read(popup),
                });
            }
        }
        p
    }

    /// [`Popups::read`] on the disc's hud.rdr (`zrdr_read("hud.rdr", "data/common")`: the common readers' archive).
    pub fn load(files: &mut gamez::files::Files) -> Result<Popups, String> {
        let hud = gamez::chars::read_rdr(files, b"hud.rdr").ok_or("hud.rdr not found")?;
        Ok(Popups::read(&hud))
    }

    /// hudResetPopupTriggers (CHUD::Init / ReInit_Init): every message to be shown again.
    pub fn reset(&mut self) {
        for t in &mut self.triggers {
            t.done = false;
        }
    }

    /// hudOpenPopup on trigger `k`'s message: whether it opened.
    pub fn open(&mut self, k: usize, g: &mut Gate) -> bool {
        if g.menu != MENU_NONE || !g.owner_alive {
            return false;
        }
        if !(self.on && self.open.is_none() && g.help.is_none_or(|v| v != 0)) {
            return false;
        }
        if matches!(g.abort, Some(1 | 2)) {
            return false;
        }
        self.saved_menu = g.menu;
        self.open = Some(k);
        self.open_time = 0.0;
        g.menu = MENU_POPUP;
        self.opened.push(k);
        true
    }

    /// HUD_TRIGGER_POPUP's tick (func_002AE340) on its name, `player_alive` ftsGetPlayer's `m_isAlive` (`None`: no
    /// player). Its answer: done (true), the dT untouched.
    pub fn anim_cmd(&mut self, name: Option<&[u8]>, player_alive: Option<bool>, g: &mut Gate) -> bool {
        self.cmd_ticks += 1;
        if player_alive != Some(true) {
            return true;
        }
        // hudTriggerPopup(const char *): the first by-name trigger equal (strcasecmp; a missing name compares as "")
        let name = name.unwrap_or_default();
        let k = self
            .triggers
            .iter()
            .position(|t| matches!(&t.kind, Kind::AnimCmd { name: n } if n.as_deref().unwrap_or_default().eq_ignore_ascii_case(name)));
        let Some(k) = k else {
            self.unknown += 1;
            return true;
        };
        if !self.triggers[k].done {
            if crate::particles::nc("popupnone") {
                return true;
            }
            if self.open(k, g) {
                self.triggers[k].done = true;
            } else {
                self.refused_by_game += 1;
            }
        }
        true
    }

    /// hudTickScorePopup's pop-up part (CHUD::Tick, every frame): `state` the HUD owner's pad states this frame,
    /// `menu` its menu state. Whether it closed.
    pub fn hud_tick(&mut self, state: &mut [u8], menu: &mut i32, dt: f32) -> bool {
        if self.open.is_none() {
            return false;
        }
        self.open_time += dt;
        if state.get(CROSS) == Some(&KEY_RISING) && self.open_time > self.common.force_open {
            state[CROSS] = KEY_UP;
            self.open = None;
            *menu = self.saved_menu;
            self.closes += 1;
            return true;
        }
        false
    }

    /// The record walk's close: a walk ran, so the pop-up (if up) was closed by the HUD's tick before it -- the menu
    /// state given back (into `gate`), counted apart (`fed_closes`).
    pub fn fed_close(&mut self) {
        if self.open.take().is_some() {
            if let Some(g) = self.gate.as_mut() {
                g.menu = self.saved_menu;
            }
            self.fed_closes += 1;
        }
    }

    /// TranslateString on a text id (a name starting `_` looked up in the string tables -- HudC's 60000+ for the
    /// pop-ups -- else the words themselves): the message's text before SkbWrapText.
    pub fn text(tables: &ui::loc::Tables, id: &[u8]) -> Vec<u8> {
        ui::menu::translate(tables, id)
    }

    /// The message up (CHudPopups::Draw draws only then), for the HUD's drawer.
    pub fn shown(&self) -> Option<&Message> {
        self.open.map(|k| &self.triggers[k].message)
    }

    /// The object-under-the-reticle triggers (hudTickScorePopup's else branch): not run here -- refused when this
    /// mission has one (`map` the mission's database name).
    pub fn reticle_object(&self, map: &[u8]) -> Result<(), String> {
        match self
            .triggers
            .iter()
            .find(|t| matches!(&t.kind, Kind::Object { map: Some(m), .. } if m.eq_ignore_ascii_case(map)))
        {
            Some(_) => Err("the pop-up under the reticle (ObjUnderRet1stTime): the reticle's object not computed".into()),
            None => Ok(()),
        }
    }
}
