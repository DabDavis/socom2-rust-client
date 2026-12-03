//! The front end's frame: `CGameMenu` as `CMenuState::Tick` runs it (`zui/zui.cpp` Tick,
//! HandlePad, SwitchMenu, LoadFromDesign's scripts, the focus; `zanim_menu.cpp` the menu stack
//! and the UI command handlers the front end's path reaches; `ztwod/zui_2d.cpp` C2DButton's
//! HandlePad and the 2D objects' commands).
//!
//! The pad is given as `CPad::m_state` (a KEY_STATE per button: up 0, falling 1, down 2,
//! rising 3) and the frame's time as the game measured it; the sticks are taken as centred.
//! What the front end reaches that is not modelled -- the pop-up's input, the soft keyboard, the
//! film backgrounds' playing, handlers not written here -- is refused (`Zanim::refused`).

use crate::design::{Action, Design, Spec};
use crate::exec::{Arg, Host, NodeId, Zanim};
use crate::menu::{Kind, Menu};
use crate::zanim::Set as SetData;

/// `PAD_BUTTON`s.
pub mod pad {
    pub const START: usize = 0;
    pub const RIGHT: usize = 2;
    pub const LEFT: usize = 3;
    pub const UP: usize = 4;
    pub const DOWN: usize = 5;
    pub const TRIANGLE: usize = 6;
    pub const CIRCLE: usize = 7;
    pub const SQUARE: usize = 8;
    pub const CROSS: usize = 9;
}

/// A KEY_STATE per button.
pub type Pad = [u8; 16];

/// `CMenuStack`'s entries (`m_entries`, `m_top`, `m_count`) and history.
#[derive(Clone, Debug, Default)]
pub struct MenuStack {
    entries: Vec<(i32, Vec<u8>)>,
    top: i32,
    count: i32,
    pub history: Vec<Vec<u8>>,
}

impl MenuStack {
    fn new() -> MenuStack {
        MenuStack {
            entries: vec![(-1, vec![]); 40],
            top: 0,
            count: 0,
            history: vec![],
        }
    }
    fn push(&mut self, id: i32, arg: &[u8]) {
        self.top += 1;
        self.entries[self.top as usize] = (id, arg.to_vec());
        self.count += 1;
    }
    fn top(&self) -> &(i32, Vec<u8>) {
        &self.entries[self.top as usize]
    }
    /// `HandleCommand`.
    fn handle(&mut self) {
        let t = self.top as usize;
        self.entries[t].1.clear();
        match self.entries[t].0 {
            -1 => {}
            0 => self.entries[t].0 = -1,
            1 => self.top -= 1,
            _ => {
                self.entries[t].0 = -1;
                self.top -= 1;
            }
        }
        self.count -= 1;
    }
    /// `Back`.
    fn back(&mut self) {
        if let Some(p) = self.history.pop() {
            self.push(5, &p);
        }
    }
}

/// The memory cards as the port's run finds them (`tools/fe_record.sh`: `SOCOM_MC0` a fresh
/// directory, no `SOCOM_MC1`): a formatted, empty card in port 0 and none in port 1.
#[derive(Clone, Debug)]
pub struct Card {
    pub dirs: Vec<Vec<u8>>,
    /// `m_selPort` (MC_ChPort) and which ports hold a card (IsInserted, IsFormatted).
    pub port: usize,
    pub inserted: [bool; 2],
    /// What `HasChanged(1, &slot)` leaves in the slot for an unchanged card: the port's answer is
    /// a value the call does not write (141 on its runs), not modelled -- given by the caller,
    /// else the valve is made and left as it is.
    pub changed_slot: Option<i32>,
}

/// The scene the scripts work on: the menu's tree, its world's model nodes (under `world`, a node
/// outside the menu's walk), the stack, the fade.
pub struct Scene {
    pub menu: Menu,
    pub design: Design,
    pub world: NodeId,
    pub stack: MenuStack,
    pub card: Card,
    /// `m_fadeSteps`, `m_ReaderName`, `m_900`, the fader's `GetTrans()`.
    pub fade_steps: i32,
    pub reader: Vec<u8>,
    pub suspend: f32,
    pub fader_trans: f32,
    /// The text each 2D object was set to by a script (`SetString` / `SetStringId`).
    pub captions: Vec<Option<Caption>>,
    /// The film background: `m_has_mpeg_background`, `m_movierunning`, `m_loopMPEG`.
    pub film: (bool, bool, bool),
    /// The pop-up (`CMenuStack::GetPopUp()`: one for the whole front end).
    pub popup: Popup,
    /// `SetMission`'s database (the map DEPLOY loads).
    pub mission: Option<Vec<u8>>,
    /// A mission's reader file (`mission.rdr`, `vehicles.rdr`), by database and name: its
    /// readerm.zar's, as UpdateMissionArchive registers it.
    pub mission_rdr: Option<Box<dyn FnMut(&[u8], &[u8]) -> Option<gamez::rdr::Value>>>,
    /// The UI variables (`theUIVarManager`).
    pub uivars: crate::equip::UiVars,
    /// (lane ai31) The single-player career as `CCareerStats::SetUIVars` prints it (theMission +0x1950: the
    /// thirteen numbers in its order, and m_kills for the valve sp_career_kills) -- the caller's (`sim::sealstats`'s
    /// `Career`, taken up by the exit screen's func_001F21B0); None: SetCareerStatsUIVars refused.
    pub career: Option<(Vec<Vec<u8>>, i32)>,
    /// (lane ai31) `theMission.m_state == MISSION_SUCCESS` for the exit screen's IsMissionSuccessful (the caller's;
    /// None: refused).
    pub mission_success: Option<bool>,
    /// (lane ai31) The exit screen's way out, taken by `Frontend::tick` after the frame: CloseAndSwitch's
    /// `Outcome::CloseAndSwitch`, ReplayMission's `Outcome::Replay`.
    pub leave: Option<Outcome>,
    /// `CZWeapon::m_listWeapons` (zweapon.rdr; empty when not given).
    pub weapons: crate::equip::Weapons,
    /// A character type's weapons (`CCharacterType::GetByNameMod(name)->m_weapons`), by name.
    pub char_weapons: Box<dyn Fn(&[u8]) -> Option<Vec<crate::equip::CharWeap>>>,
    /// The custom character types SetMission makes and the equipment handlers change.
    pub loadouts: crate::equip::Loadouts,
    /// The string tables (`g_stringTables`: UIMn, CMenuState::Init's) for TranslateString.
    pub tables: crate::loc::Tables,
    /// A face by name (`C2DFont::Load` over fonts.rdr), for the teletypes' measure.
    pub fonts: Box<dyn FnMut(&[u8]) -> Option<std::rc::Rc<crate::font::Font>>>,
    /// Each TELETYPE object's typing (by object index) and its font.
    pub ttys: Vec<Option<(crate::tty::Tty, std::rc::Rc<crate::font::Font>)>>,
    /// ON_TTY_DONE events the frame's teletypes raised, run after their tick.
    pub tty_events: usize,
    /// Whether pad 0 is plugged in (`CPad::m_dc == 1`: the port's pad is, PLAT_PAD unset).
    pub pad_connected: bool,
    /// (lane snd5) The menu state's sound (`crate::sound`): none, no sound calls made.
    pub sound: Option<Box<crate::sound::Sounds>>,
    /// (lane n7) The LAN path's state (`crate::lan`).
    pub lan: crate::lan::Lan,
}

impl Scene {
    /// `TranslateString`: a name's string when a table holds it, else the name.
    pub fn translate(&self, s: &[u8]) -> Vec<u8> {
        let id = self.tables.id(s);
        if id > 0 { self.tables.string(id as i32).to_vec() } else { s.to_vec() }
    }
}

/// `CPopUpDialog`'s state the scripts reach: its answer's valve (`m_330`), the choice, whether
/// TRIANGLE cancels (`m_339`) and the dialog stays up (`m_keep`), the YES and NO buttons' widths
/// (`_fWidth`: a button of width 0 is not there), its text.
#[derive(Clone, Debug, PartialEq)]
pub struct Popup {
    pub valve: Option<usize>,
    pub choice: u8,
    pub cancellable: bool,
    pub keep: bool,
    pub yes_width: i32,
    pub no_width: i32,
    pub text: Caption,
    /// What its Draw reads (`ui::popup`: the command's looks, the buttons' states).
    pub look: crate::popup::Look,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Caption {
    Text(Vec<u8>),
    Id(u16),
}

/// What a frame of the front end ended in ([`Frontend::tick`]).
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Still in the menus.
    Continue,
    /// DEPLOY: `SwitchMenu("LOAD_SCREEN")` past its fade -- `theGame.Switch(LoadState)`, the
    /// front end over. The mission is SetMission's database (`m51`, `mp1`, ...; `None` when no
    /// script set one), the loadout each custom character type's weapons (`UiCharType<n>`).
    Deploy { mission: Option<Vec<u8>>, loadout: Vec<Loadout> },
    /// Another game state the menus switched to (`POP_TO_MENU_STATE`, `MENU_SCREEN`, `SHUTDOWN`,
    /// `REBOOT`): not a front-end screen, not modelled past the switch.
    State(Vec<u8>),
    /// Something the front end reached is not modelled: the reason (`Zanim::refused`).
    Refused(String),
    /// (lane ai31) The exit screen's CloseAndSwitch(screen): the front end again, on that screen (SetDefaultMenu).
    CloseAndSwitch(Vec<u8>),
    /// (lane ai31) The exit screen's ReplayMission: the mission again (`theGame.Pop(1)`).
    Replay,
}

/// A custom character type as DEPLOY leaves it: its index (`UiCharType<index + 1>`), the type it
/// was copied from (vehicles.rdr's character), whether `UiCharSet` selects it, and its weapons
/// (item id and InternalName; `EQUIP_END` pads a two-slot weapon).
#[derive(Clone, Debug, PartialEq)]
pub struct Loadout {
    pub index: usize,
    pub base: Vec<u8>,
    pub selected: bool,
    pub weapons: Vec<(u8, Vec<u8>)>,
}

/// The front end: the scripts and the scene.
pub struct Frontend {
    pub z: Zanim,
    pub s: Scene,
    pub zar: Vec<SetData>,
    /// `m_904`: the script libraries loaded.
    sets: Vec<Vec<u8>>,
    /// The screens loaded, by the frame they were loaded in.
    pub screens: Vec<(usize, Vec<u8>)>,
    pub frame: usize,
    /// Where the menus left the game, once they do.
    pub outcome: Option<Outcome>,
    /// The design reader: a dialog's name to its design (its libraries loaded).
    pub designs: Box<dyn FnMut(&[u8], &crate::equip::UiVars) -> Option<Design>>,
    /// `CNode::CreateInstance(name)`'s model: the library model's tree.
    pub models: Box<dyn FnMut(&[u8]) -> Option<gamez::node::Node>>,
    /// Each world node's model node (the instance's tree as the library holds it), by menu node.
    pub model_nodes: Vec<(NodeId, gamez::node::Node)>,
}

impl Host for Scene {
    fn database_node(&mut self, name: &[u8], scope: u8) -> Option<NodeId> {
        let m = &self.menu;
        let mut node = None;
        if scope == 3 || scope == 0 {
            node = m.find_child(self.world, name, true);
        }
        if node.is_none() && scope == 4 {
            node = m.find_child(m.top, name, true);
        }
        node
    }
    fn find_child(&mut self, parent: NodeId, name: &[u8]) -> Option<NodeId> {
        self.menu.find_child(parent, name, true)
    }
    fn sound(&mut self, z: &mut Zanim, a: usize, pc: usize) {
        if let Some(s) = &mut self.sound {
            s.zanim_sound(z, a, pc);
        }
    }
    fn stop_particles(&mut self, z: &mut Zanim, a: usize) {
        // (lane snd5) CZAnim::State's StopSounds (no particles in the menus)
        if let Some(s) = &mut self.sound {
            s.stop_anim(z, a);
        }
    }
    fn set_active(&mut self, n: NodeId, on: bool) {
        self.menu.nodes[n].active = on;
    }
    fn active(&self, n: NodeId) -> bool {
        self.menu.nodes[n].active
    }
    fn opacity(&self, n: NodeId) -> f32 {
        self.menu.nodes[n].opacity
    }
    fn set_opacity(&mut self, n: NodeId, o: f32) {
        self.menu.nodes[n].opacity = o;
    }
    fn position(&self, n: NodeId) -> [f32; 3] {
        let m = &self.menu.nodes[n].matrix;
        [m[12], m[13], m[14]]
    }
    fn set_position(&mut self, n: NodeId, p: [f32; 3]) {
        self.menu.set_position(n, p[0], p[1], p[2]);
    }
    fn rotation(&self, n: NodeId) -> Option<[f32; 4]> {
        Some(crate::menu::to_quat(&self.menu.nodes[n].matrix))
    }
    fn set_rotation(&mut self, n: NodeId, q: [f32; 4]) {
        gamez::chars::quat_to_matrix(&q, &mut self.menu.nodes[n].matrix);
    }
    fn has_c2d(&self, n: NodeId) -> bool {
        self.menu.nodes[n].visual.is_some()
    }
    fn c2d_command(&mut self, z: &mut Zanim, n: NodeId, rec: &[u8]) -> Option<bool> {
        let o = self.menu.nodes[n].visual?;
        let h = |o: usize| rec.get(o..o + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
        let w = |o: usize| rec.get(o..o + 4).map_or(0, |b| i32::from_le_bytes(b.try_into().unwrap()));
        let (ty, arg, string_id) = (rec.get(6).copied().unwrap_or(0), h(8), h(0xC));
        if self.menu.objs[o].kind == Kind::Popup {
            // CPopUpDialog::TickZAnimCmd: the dialog set up from the record (CPopUpAnimCmd)
            let a = z.cur_anim?;
            if self.menu.nodes[n].name == b"POPUP" {
                self.menu.set_position(n, w(0x18) as f32, w(0x1C) as f32, 0.0);
            }
            let yesno = rec.get(0x52).copied().unwrap_or(0) != 0;
            let valve = if yesno {
                let nm = z.name(a, rec.get(0x53).copied().unwrap_or(0) as usize).map(<[u8]>::to_vec).unwrap_or_default();
                Some(z.valve_create(&nm, 2))
            } else {
                None
            };
            let cap = h(0x12);
            let mut look = std::mem::take(&mut self.popup.look);
            {
                let nm = |i: u8| z.name(a, i as usize).map(<[u8]>::to_vec);
                let tables = &self.tables;
                look.command(rec, &nm, &|id| tables.string(id as i32).to_vec(), &self.design.font);
            }
            self.popup = Popup {
                look,
                valve,
                choice: 1,
                cancellable: rec.get(0x50).copied().unwrap_or(0) != 0,
                keep: rec.get(0x51).copied().unwrap_or(0) != 0,
                yes_width: if yesno { w(0x54 + 0xC) } else { self.popup.yes_width },
                no_width: if yesno { w(0xA0 + 0xC) } else { self.popup.no_width },
                text: if cap != 0 {
                    Caption::Id(cap)
                } else {
                    Caption::Text(z.name(a, rec.get(0x10).copied().unwrap_or(0) as usize).unwrap_or_default().to_vec())
                },
            };
            return Some(true);
        }
        // C2D::GetZAnimCmdType(0): GetUICommandType(0), the count of types (232)
        let rel = ty as i32 - 232;
        let a = z.cur_anim?;
        let name = |z: &Zanim| z.name(a, arg as usize).map(<[u8]>::to_vec);
        let valve_text = |z: &mut Zanim| {
            let nm = z.name(a, arg as usize).map(<[u8]>::to_vec);
            match nm.filter(|n| !n.is_empty()) {
                Some(n) => {
                    let v = z.valve_create(&n, 1);
                    z.valves[v].value.to_string().into_bytes()
                }
                None => b"0".to_vec(),
            }
        };
        match (&self.menu.objs[o].kind, rel) {
            (Kind::Text, 1) => {
                self.captions[o] = Some(if string_id != 0 {
                    Caption::Id(string_id)
                } else {
                    Caption::Text(name(z).unwrap_or_default())
                });
                Some(true)
            }
            (Kind::Text, 2) | (Kind::Button, 2) => {
                self.captions[o] = Some(Caption::Text(valve_text(z)));
                Some(true)
            }
            (Kind::Button, 1) => {
                if let Some(t) = name(z) {
                    self.captions[o] = Some(Caption::Text(t));
                }
                Some(true)
            }
            // CTeleType: Continue (236) taken; the scrolls and Finish (the typing, which only its
            // Tick runs) fall through to CRenderableString's, which takes Caption and Valve
            (Kind::Other("TELETYPE"), 1) => {
                // SetStringId(id) (the table's text, untranslated) or SetString(name, true)
                let text = if string_id != 0 {
                    self.tables.string(string_id as i32).to_vec()
                } else {
                    self.translate(&name(z).unwrap_or_default())
                };
                self.captions[o] = Some(if string_id != 0 {
                    Caption::Id(string_id)
                } else {
                    Caption::Text(name(z).unwrap_or_default())
                });
                if let Some(Some((t, _))) = self.ttys.get_mut(o) {
                    t.set_string(&text);
                }
                Some(true)
            }
            (Kind::Other("TELETYPE"), 2) => {
                let text = valve_text(z);
                let tx = self.translate(&text);
                if let Some(Some((t, _))) = self.ttys.get_mut(o) {
                    t.set_string(&tx);
                }
                self.captions[o] = Some(Caption::Text(text));
                Some(true)
            }
            // Continue: the #P pause ended
            (Kind::Other("TELETYPE"), 4) => {
                if let Some(Some((t, _))) = self.ttys.get_mut(o) {
                    t.pause = 0.0;
                }
                Some(true)
            }
            // finish: typed out at once (Tick(100000) while any is left), then CRenderableString's
            // (which does not take it: on to RunUICommand)
            (Kind::Other("TELETYPE"), 7) => {
                if let Some(Some((t, f))) = self.ttys.get_mut(o) {
                    let mut n = 0;
                    t.finish(f, &mut || n += 1);
                    self.tty_events += n;
                }
                None
            }
            // the scrolls (CTeleType's cases 2 and 3, not taken): a line on while the typed-out
            // text outgrows the window, a line back while any is scrolled past
            (Kind::Other("TELETYPE"), 5 | 6) => {
                if let Some(Some((t, _))) = self.ttys.get_mut(o) {
                    t.scroll_cmd(rel == 5);
                }
                None
            }
            (Kind::Other("TELETYPE"), _) => None,
            // (lane n7) CUIListBox::TickZAnimCmd: C2DCmdType(0) + 1..11; anything else not taken
            (Kind::Other("LISTBOX"), _) => self.listbox_command(z, o, rel, rec),
            (Kind::Text | Kind::Button | Kind::Image | Kind::Background { .. } | Kind::Fader, _) => None,
            (k, _) => {
                let k = format!("{k:?}");
                z.refused.get_or_insert(format!("a 2D command {ty} to a {k}"));
                Some(true)
            }
        }
    }
    fn ui_command(&mut self, z: &mut Zanim, verb: Option<&[u8]>, arg: Option<&[u8]>) -> Option<bool> {
        let a = z.cur_anim?;
        let Some(verb) = verb else { return None };
        // ArgText: INPUT_STRING is the anim's string argument
        let text: Option<Vec<u8>> = match arg {
            Some(b"INPUT_STRING") => z.arg_str(a).map(<[u8]>::to_vec),
            x => x.map(<[u8]>::to_vec),
        };
        let t = text.clone().unwrap_or_default();
        let v = verb.to_ascii_uppercase();
        // the card handlers past the presence tests, on a port with no card: not modelled
        if matches!(&v[..], b"MC_EXISTS" | b"MC_MKDIR" | b"MC_CHDIR" | b"ISMEMCARDSAVEOK" | b"MC_CHANGED" | b"SAVECONFIG" | b"LOADCONFIG")
            && !self.card.inserted.get(self.card.port).copied().unwrap_or(false)
        {
            z.refused.get_or_insert(format!("{} on memory card port {} (none there)", String::from_utf8_lossy(verb), self.card.port));
            return Some(true);
        }
        Some(match &v[..] {
            b"SUSPENDMENUINPUT" => {
                self.suspend = atof(&t);
                true
            }
            b"ACTIVATEBUTTON" => {
                self.stack.push(6, &t);
                true
            }
            b"ENABLEBUTTON" => {
                self.stack.push(7, &t);
                true
            }
            b"DISABLEBUTTON" => {
                self.stack.push(8, &t);
                true
            }
            b"SWITCHMENU" => {
                if t == b"PREVIOUS_SCREEN" {
                    self.stack.back();
                    if let Some(s) = &mut self.sound {
                        s.back();
                    }
                } else if self.stack.history.last().is_some_and(|p| p.eq_ignore_ascii_case(&t)) {
                    self.stack.back();
                } else {
                    self.stack.push(2, &t);
                }
                true
            }
            b"FLUSHMENUHISTORY" => {
                self.stack.history.clear();
                true
            }
            b"GETNUMSAVEDGAMES" => {
                // no SaveGame<n> on the card
                let v = z.valve_create(arg.unwrap_or_default(), 2);
                z.set_valve(v, 0);
                true
            }
            // state the front end's frames do not show (career stats, aim assist, streams,
            // the mission's memory, the options' store)
            // (lane snd5) the sound's: UIStoreOptions' playback mode and tuners, UIVagStreaming,
            // Fade/StopAllSounds
            b"STOREOPTIONS" => {
                if let Some(s) = &mut self.sound {
                    s.store_options(z, &self.uivars);
                }
                true
            }
            b"VAGSTREAMING" => {
                if let Some(s) = &mut self.sound {
                    if t == b"ON" {
                        s.vag_streaming(true);
                    } else if t == b"OFF" {
                        s.vag_streaming(false);
                    }
                }
                true
            }
            b"FADEALLSOUNDS" => {
                if let Some(s) = &mut self.sound {
                    s.game.fade_out_all();
                }
                true
            }
            b"STOPALLSOUNDS" => {
                if let Some(s) = &mut self.sound {
                    s.game.stop_all_sounds();
                }
                true
            }
            b"CLEARCAREERSTATS" | b"AUTOAIM" | b"CLEANUPMISSIONMEMORY" | b"REBOOTIOP" | b"SETCONTROLLERCONFIG" => true,
            // (lane ai31) CCareerStats::SetUIVars (fts_mission.cpp, OVL1 0x2A3BC0): SPCareerStats a temporary list of
            // the thirteen numbers as strings (a CRdrEditor's push(0), addstringnode x13, pop), the valve
            // sp_career_kills -- GetByName, not made -- set to the kills
            b"SETCAREERSTATSUIVARS" => {
                let Some((list, kills)) = self.career.clone() else {
                    z.refused.get_or_insert("SetCareerStatsUIVars: the career (CCareerStats) not given".into());
                    return Some(true);
                };
                self.uivars.add(b"SPCareerStats", Some(crate::equip::UiValue::List(list)), crate::equip::UIVL_TEMPORARY);
                if let Some(v) = z.valve_by_name(b"sp_career_kills") {
                    z.set_valve(v, kills);
                }
                true
            }
            // (lane ai31) OnIsMissionSuccessful (zanim_menu.cpp): theMission.m_state == MISSION_SUCCESS
            b"ISMISSIONSUCCESSFUL" => match self.mission_success {
                Some(b) => b,
                None => {
                    z.refused.get_or_insert("IsMissionSuccessful: the mission's state not given".into());
                    true
                }
            },
            // (lane ai31) OnCloseAndSwitch offline: SetDefaultMenu(argument), Pop(0), Switch(menu state) -- the front end
            // again on that screen; OnReplayMission offline: Pop(1) -- the mission again
            b"CLOSEANDSWITCH" => {
                self.leave = Some(Outcome::CloseAndSwitch(t.clone()));
                true
            }
            b"REPLAYMISSION" => {
                self.leave = Some(Outcome::Replay);
                true
            }
            b"MC_CHANGED" => {
                // HasChanged(1, &slot): an unchanged card
                let v = z.valve_create(b"mc_changed_slot", 1);
                if let Some(x) = self.card.changed_slot {
                    z.set_valve(v, x);
                }
                false
            }
            b"MC_EXISTS" => t == b".." || self.card.dirs.contains(&t),
            b"MC_CHPORT" => {
                // atoi(argument): a port of 0 or more selected
                let p = atof(&t) as i32;
                if p >= 0 {
                    self.card.port = p as usize;
                }
                true
            }
            b"MC_CHDIR" | b"MC_CHSLOT" | b"MC_CREATEICONFILES" | b"SAVECONFIG" => true,
            b"ISMEMCARDSAVEOK" => {
                // GetCardStatus: 0 on the card the port writes
                let v = z.valve_create(b"memcard_error_code", 2);
                z.set_valve(v, 0);
                true
            }
            b"SETMISSION" => {
                // UISetMission: a string UI variable of the name stands for it; strcpy(database)
                // and theMission.PreOpen (fts_mission.cpp)
                let t = self.uivars.string(&t).map(<[u8]>::to_vec).unwrap_or(t);
                self.mission = Some(t.clone());
                self.pre_open(z, &t);
                true
            }
            b"MC_MKDIR" => {
                self.card.dirs.push(t);
                true
            }
            b"ISMEMCARDINSERTED" | b"ISMEMCARDFORMATTED" => self.card.inserted.get(self.card.port).copied().unwrap_or(false),
            b"ISSPACEFORSAVEGAMEFILE" => true,
            b"DOALLSELCHARSHAVELOCKEDEQUIP1" | b"DOALLSELCHARSHAVELOCKEDEQUIP2" | b"DOALLSELCHARSHAVELOCKEDEQUIP3" => {
                let equip = (v[v.len() - 1] - b'1') as usize;
                match self.loadouts.sel_chars_have_locked_equip(z, equip) {
                    Some(r) => r,
                    None => {
                        z.refused.get_or_insert("SelCharsHaveLockedEquip with no UiCharSet valve (the game faults)".into());
                        true
                    }
                }
            }
            b"DOALLSELCHARSHAVEEQUIP1" | b"DOALLSELCHARSHAVEEQUIP2" | b"DOALLSELCHARSHAVEEQUIP3" => {
                let equip = (v[v.len() - 1] - b'1') as usize;
                self.loadouts.sel_chars_have_equip(z, equip, &t, &self.weapons)
            }
            b"ISCONTROLLERCONNECTED" => {
                // atoi(argument): NUM_PADS is 1
                let port = atof(&t) as i32;
                port == 0 && self.pad_connected
            }
            b"CHOOSEPRIMARY" | b"CHOOSESECONDARY" | b"CHOOSEEQUIP1" | b"CHOOSEEQUIP2" | b"CHOOSEEQUIP3" => {
                let what = match &v[..] {
                    b"CHOOSEPRIMARY" => 0,
                    b"CHOOSESECONDARY" => 1,
                    x => (x[x.len() - 1] - b'1') as usize + 2,
                };
                let mut k = crate::equip::Choose { z: &mut *z, weapons: &self.weapons, vars: &mut self.uivars };
                match self.loadouts.choose(&mut k, what, &t) {
                    Ok(r) => r,
                    Err(e) => {
                        z.refused.get_or_insert(e);
                        true
                    }
                }
            }
            b"DOALLSELCHARSHAVEWEAPON" => self.loadouts.sel_chars_have_weapon(z, &t, &self.weapons),
            b"CANCHARACTERSSELECTUIWEAPON" => self.loadouts.can_characters_select_ui_weapon(z),
            b"COMPAREVALUES" => {
                // UICompareValues over its parsed record (UICompareValuesCmd: the two names'
                // indices at 0x10/0x12, each a UI variable's when 0x11/0x13, case at 0x14, the
                // formatting at 0x15)
                let r = z.ui_rec.clone();
                let b = |o: usize| r.get(o).copied().unwrap_or(0);
                let val = |z: &Zanim, i: u8, uivar: u8, vars: &crate::equip::UiVars| -> Option<Vec<u8>> {
                    let mut x = z.name(a, i as usize)?.to_vec();
                    if x == b"INPUT_STRING" {
                        x = z.arg_str(a)?.to_vec();
                    }
                    if uivar == 1 {
                        if let Some(s) = vars.string(&x) {
                            x = s.to_vec();
                        }
                    }
                    Some(x)
                };
                // (Add(name, 0, UIVAR_SESSION) makes a variable that is not there: not kept here)
                let (x, y) = (val(z, b(0x10), b(0x11), &self.uivars), val(z, b(0x12), b(0x13), &self.uivars));
                // (lane n8) after formatting: C2DString::Format's copy ($~ ends it), SetString(buf, true)
                // (a `_` name the table's string)
                let (x, y) = match (x, y) {
                    (Some(x), Some(y)) if b(0x15) != 0 => (
                        Some(crate::menu::translate(&self.tables, &crate::uivar::dollar(&x))),
                        Some(crate::menu::translate(&self.tables, &crate::uivar::dollar(&y))),
                    ),
                    xy => xy,
                };
                match (x, y) {
                    (Some(x), Some(y)) if b(0x14) != 0 => x.eq_ignore_ascii_case(&y),
                    (Some(x), Some(y)) => x == y,
                    _ => false,
                }
            }
            b"UPDATESELITEMVALVES" => match self.loadouts.update_sel_item_valves(z) {
                Ok(r) => r,
                Err(e) => {
                    z.refused.get_or_insert(e);
                    true
                }
            },
            b"POPUPDIALOG" => {
                // CMenuStack::PopUpDialog: an entry 3, the POPUP node up
                self.stack.push(3, &t);
                let top = self.menu.top;
                if let Some(p) = self.menu.find_child(top, b"POPUP", true) {
                    self.menu.nodes[p].active = true;
                    if let Some(s) = &mut self.sound {
                        s.metal();
                    }
                }
                true
            }
            b"KILLPOPUP" => {
                if let Some(p) = self.menu.popup {
                    self.menu.nodes[p].active = false;
                }
                true
            }
            _ => return self.lan_command(z, &v, arg, &t),
        })
    }
}

impl Scene {
    /// `CMission::PreOpen(database)` as far as the front end reads it: mission.rdr's `UiVars` and
    /// `Valves` (CValve::Create(name, value, type): the value set even on a valve that is there),
    /// the custom character types out of `UiVehicles` and vehicles.rdr, `DBNAME`. Not modelled:
    /// the loading screen's assets, the extra string tables, the mission's own settings (Read), the
    /// map visibilities, the zooms, the reverbs -- none of them a valve or a UI variable.
    pub(crate) fn pre_open(&mut self, z: &mut Zanim, db: &[u8]) {
        if db.is_empty() {
            return;
        }
        // (lane n8) no mission.rdr (dlgCreateGame's SetMission(NONE)): zrdr_read answers null and every
        // reader finds nothing -- no UI variables, no valves, no custom types (the default names still
        // emptied), DBNAME the name
        let rdr = match self.mission_rdr.as_mut().and_then(|f| f(db, b"mission.rdr")) {
            Some(r) => r,
            None => crate::lan::array(vec![]),
        };
        if let Some(vars) = gamez::rdr::findtag(&rdr, b"UiVars").and_then(|f| f.value()) {
            self.uivars.add_specs(vars);
        }
        if let Some(vs) = gamez::rdr::findtag(&rdr, b"Valves").and_then(|f| f.value()) {
            for v in vs.items() {
                let name = crate::design::findstring(v, b"NAME").unwrap_or_default().to_vec();
                let has = |tag: &[u8]| gamez::rdr::findtag(v, tag).is_some();
                let ty = if has(b"PERSIST") { 3 } else if has(b"PERM") { 1 } else { 2 };
                let mut value = [0i32];
                gamez::rdr::find_int(v, b"VALUE", &mut value);
                let i = z.valve_create(&name, ty);
                z.set_valve(i, value[0]);
            }
        }
        // CloseVehicleRdr / OpenVehicleRdr, then CreateCustomCharTypes(m_vehicle_rdr, rdr) -- or, networked
        // (`theNetwork.m_bNetwork`), CreateCustomCharTypes(rdr): each type fetched through chartype.rdr
        let vehicles = self.mission_rdr.as_mut().and_then(|f| f(db, b"vehicles.rdr"));
        if self.weapons.list.is_empty() {
            z.refused.get_or_insert("the custom character types with no weapon list (zweapon.rdr)".into());
        }
        let made = if self.lan.network {
            // RdrFetch_CharacterType's CRdrArchive::FindRdr("chartype.rdr", 0): the mission's readerm.zar's
            let chartype = self.mission_rdr.as_mut().and_then(|f| f(db, b"chartype.rdr"));
            self.loadouts.create_custom_net(&rdr, chartype.as_ref(), &*self.char_weapons, &self.weapons, &mut self.uivars)
        } else {
            self.loadouts.create_custom(&rdr, vehicles.as_ref(), &*self.char_weapons, &self.weapons, &mut self.uivars)
        };
        if let Err(e) = made {
            z.refused.get_or_insert(e);
        }
        self.uivars.set_str(b"DBNAME", db, crate::equip::UIVL_TEMPORARY);
    }
}

/// `CMultiMissionList::Read(rdr)` over an empty list: the missions of the rdr's first item, the
/// multiplayer ones (a `MULTIPLAYER` tag) that are their name's newest counted (`IsNewestVersion`:
/// the mission `Find(name)` answers -- the first of the highest `VERSION`, names compared with
/// strcmp). No rdr: 0.
pub fn num_multi_missions(rdr: Option<&gamez::rdr::Value>) -> i32 {
    let Some(list) = rdr.and_then(|r| r.item(0)) else { return 0 };
    let ms: Vec<(Vec<u8>, i32, bool)> = list
        .items()
        .iter()
        .map(|m| {
            let name = gamez::rdr::find_string(m, b"NAME").flatten().unwrap_or(b"").to_vec();
            let mut v = [0i32];
            gamez::rdr::find_int(m, b"VERSION", &mut v);
            (name, v[0], gamez::rdr::findtag(m, b"MULTIPLAYER").is_some())
        })
        .collect();
    let newest = |name: &[u8]| {
        let mut best: Option<usize> = None;
        for (i, m) in ms.iter().enumerate() {
            if m.0 == name && best.is_none_or(|b| m.1 > ms[b].1) {
                best = Some(i);
            }
        }
        best
    };
    ms.iter().enumerate().filter(|(i, m)| m.2 && newest(&m.0) == Some(*i)).count() as i32
}

/// `atof`'s prefix.
fn atof(s: &[u8]) -> f32 {
    let t: String = s
        .iter()
        .map(|&c| c as char)
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-' || *c == '+')
        .collect();
    t.parse::<f64>().unwrap_or(0.0) as f32
}

impl Frontend {
    pub fn new(
        zar: Vec<SetData>,
        designs: Box<dyn FnMut(&[u8], &crate::equip::UiVars) -> Option<Design>>,
        models: Box<dyn FnMut(&[u8]) -> Option<gamez::node::Node>>,
    ) -> Frontend {
        let mut menu = Menu::new();
        menu.nodes.push(crate::menu::Node::new_named(b"ui"));
        let world = menu.nodes.len() - 1;
        Frontend {
            z: Zanim::new(),
            s: Scene {
                menu,
                design: Design::default(),
                world,
                stack: MenuStack::new(),
                card: Card { dirs: vec![], port: 0, inserted: [true, false], changed_slot: None },
                fade_steps: -1,
                reader: vec![],
                suspend: 0.0,
                fader_trans: 128.0,
                captions: vec![],
                film: (false, false, false),
                mission: None,
                mission_rdr: None,
                uivars: crate::equip::UiVars::default(),
                career: None,
                mission_success: None,
                leave: None,
                weapons: crate::equip::Weapons::default(),
                char_weapons: Box::new(|_| None),
                loadouts: crate::equip::Loadouts::new(),
                tables: crate::loc::Tables::default(),
                fonts: Box::new(|_| None),
                ttys: vec![],
                tty_events: 0,
                pad_connected: true,
                sound: None,
                lan: Default::default(),
                popup: Popup {
                    valve: None,
                    choice: 0,
                    cancellable: false,
                    keep: false,
                    yes_width: 0,
                    no_width: 0,
                    text: Caption::Text(vec![]),
                    look: Default::default(),
                },
            },
            zar,
            sets: vec![],
            screens: vec![],
            frame: 0,
            outcome: None,
            designs,
            models,
            model_nodes: vec![],
        }
    }

    /// `CGameMenu::Clear`'s scripts: the sets stopped and unloaded.
    fn clear(&mut self) {
        // (lane n9) m_900: the pad's suspension ends with the menu
        self.s.suspend = 0.0;
        for n in std::mem::take(&mut self.sets) {
            self.z.unload_set(&mut self.s, &n);
        }
        // (lane n14) zUIScheduler.ClearFreeList(true): the stopped scripts' tasks erased
        self.z.drop_removed();
    }

    /// `SwitchMenu(name)` past its fade: the menu cleared and the design loaded (`LoadDesign`,
    /// `LoadFromDesign`: the nodes, the models, the scripts started, ONSTART run, the focus).
    pub fn load(&mut self, name: &[u8]) {
        self.clear();
        // CGameMenu::Clear's CleanPopup: the dialog deleted, GetPopUp makes a fresh one (its
        // text white, its buttons unshown)
        self.s.popup.look = Default::default();
        self.s.fader_trans = 128.0;
        let Some(d) = (self.designs)(name, &self.s.uivars) else {
            self.z.refused.get_or_insert(format!("the design {:?}", String::from_utf8_lossy(name)));
            return;
        };
        self.s.reader = name.to_vec();
        self.screens.push((self.frame, name.to_vec()));
        let world = self.s.world;
        let mut menu = Menu::load_from_design(&d, &|_| true);
        // the world's node (outside the walk) and the models PrepModels makes, by their names
        menu.nodes.push(crate::menu::Node::new_named(b"ui"));
        let w = menu.nodes.len() - 1;
        let _ = world;
        self.model_nodes.clear();
        for m in &d.models {
            if m.use_model_uivar {
                self.z.refused.get_or_insert("a model named by a UI variable".into());
                continue;
            }
            let Some(tree) = (self.models)(&m.model) else { continue };
            let n = add_tree(&mut menu, w, &tree, &mut self.model_nodes);
            menu.nodes[n].name = m.name.clone();
            menu.set_position(n, 320.0 + m.azimuth, m.elev, 320.0 - m.distance);
            // SetRotation(rot): the design's x, y, z (all three ROTZ's, as LoadFromRdr leaves them)
            crate::menu::set_rotate(&mut menu.nodes[n].matrix, [m.rot_x; 3]);
        }
        self.s.world = w;
        self.s.captions = vec![None; menu.objs.len()];
        // the TELETYPEs (CTtySpec::CreateDisplayObj: LoadSpec, its font the spec's or the menu's)
        self.s.ttys = vec![None; menu.objs.len()];
        for (o, ob) in menu.objs.iter().enumerate() {
            if ob.kind != Kind::Other("TELETYPE") {
                continue;
            }
            let Some(name) = ob.obj.as_ref().map(|x| x.name.clone()) else { continue };
            let Some((_, spec)) = d.ttys.iter().find(|t| t.0 == name) else { continue };
            let face = spec.font.clone().unwrap_or(d.font.clone());
            let Some(font) = (self.s.fonts)(&face) else {
                self.z.refused.get_or_insert(format!("the teletype {:?}'s font {:?}", String::from_utf8_lossy(&name), String::from_utf8_lossy(&face)));
                continue;
            };
            let s = &self.s;
            let t = crate::tty::Tty::load(spec, &|x| s.translate(x));
            self.s.ttys[o] = Some((t, font));
        }
        // LoadFromDesign's focus ran inside load_from_design, after the scripts here: the
        // ONACTIVATE actions it set off wait until the scripts are up
        let early = std::mem::take(&mut menu.activated);
        // (lane n12) every other object's spec variable: each LoadSpec's GetUIVar (CDlgObjSpec's inline, zui_2d.cpp:
        // `theUIVarManager.Add(name, value, longevity)` -- text, teletype, wrapped text, image, button, handler button,
        // radio strip, check box, slider, progress bar), in the objects' order; a scrolling text's LoadSpec is empty
        // and the map control's reads none. dlgNetLogin's SOP1-5/TAUNT1-5 texts make the blather's ten PERSISTENT
        // variables (MPLOCALSOP1-5, MPTAUNTMSG1-5) so.
        for ob in &menu.objs {
            let Some(x) = ob.obj.as_ref() else { continue };
            if matches!(x.type_name(), "LISTBOX" | "SCROLLINGTEXT" | "MAPCONTROL") {
                continue;
            }
            if let Some(v) = &x.var {
                self.s.uivars.add_ci(&v.name, v.value.clone().map(crate::lan::spec_value), v.longevity);
            }
        }
        // (lane n7) each list box's spec variable (GetUIVar: Add) watched and applied (its event-46
        // runs find no script started yet)
        for k in 0..menu.lists.len() {
            let o = menu.lists[k].obj;
            let Some((name, value, l)) = menu.objs[o].obj.as_ref().and_then(|x| x.raw.as_ref()).and_then(crate::lan::spec_var) else { continue };
            let i = self.s.uivars.add_ci(&name, value, l);
            let rows = crate::listbox::rows(&self.s.uivars.vars[i].1);
            menu.lists[k].update(rows.as_deref());
        }
        self.s.menu = menu;
        let has_anims = !d.actions.is_empty();
        self.s.design = d;
        if has_anims {
            for lib in self.s.design.scripts.clone() {
                self.z.load_set(&self.zar, &lib);
                if let Some(si) = self.z.set_index(&lib, false) {
                    self.sets.push(lib.clone());
                    self.z.start_set(&mut self.s, si);
                }
            }
            self.run_event(0, None);
        } else {
            self.s.fader_trans = 0.0;
        }
        self.s.menu.activated = early;
        self.run_activated();
        // the film background: CMPEG::Run opens it and answers 1; the port's libmpeg ends every
        // film at once (sceMpegIsEnd), so TickMPEG finds it done on the next frame
        let ty = self.s.design.background_type;
        self.s.film = (false, false, false);
        if ty == 1 || ty == 2 {
            self.s.film = (true, true, ty == 2);
            // (lane snd5) the film's sound: initPssAudio and startPss's reset
            if let Some(snd) = &mut self.s.sound {
                snd.movie_start();
            }
        }
        if self.s.film.0 && !self.s.film.1 {
            self.run_event(3, None);
        }
    }

    /// The ONACTIVATE actions of the buttons made active.
    pub(crate) fn run_activated_pub(&mut self) {
        self.run_activated();
    }

    fn run_activated(&mut self) {
        for o in std::mem::take(&mut self.s.menu.activated) {
            // (lane n7) a list box's SetActive
            if let Some(l) = self.s.menu.lists.iter_mut().find(|l| l.obj == o) {
                let runs = l.set_active();
                self.run_runs(runs);
                continue;
            }
            let acts = button_actions(&self.s.menu, o);
            for a in acts.iter().filter(|a| a.event && a.code == 2) {
                self.run_action(a);
            }
        }
    }

    fn run_action(&mut self, a: &Action) {
        let Some(name) = &a.animation else { return };
        if let Some(an) = self.z.get_anim(name) {
            let args = a.argument.as_ref().map(|s| vec![Arg::Str(s.clone())]);
            self.z.activate(&mut self.s, an, args);
        }
    }

    /// `RunEventAnim(event, arg)`.
    pub fn run_event(&mut self, event: u8, arg: Option<&[u8]>) -> bool {
        let mut ran = false;
        for a in self.s.design.actions.clone().iter().filter(|a| a.event && a.code == event) {
            let Some(name) = &a.animation else { continue };
            if let Some(an) = self.z.get_anim(name) {
                let args = arg
                    .map(<[u8]>::to_vec)
                    .or(a.argument.clone())
                    .map(|s| vec![Arg::Str(s)]);
                self.z.activate(&mut self.s, an, args);
                ran = true;
            }
        }
        ran
    }

    /// `SwitchMenu(name)`.
    fn switch_menu(&mut self, name: &[u8]) {
        if self.s.fade_steps <= -1 {
            self.s.fade_steps = 3;
            self.s.reader = name.to_vec();
            return;
        }
        if self.s.fade_steps > 0 {
            if self.s.fader_trans == 128.0 || name == b"REBOOT" {
                let b = self.s.menu.back;
                self.s.menu.nodes[b].active = false;
                self.s.fade_steps -= 1;
            }
            return;
        }
        let b = self.s.menu.back;
        self.s.menu.nodes[b].active = true;
        self.s.fade_steps = -1;
        if name == b"LOAD_SCREEN" {
            self.screens.push((self.frame, name.to_vec()));
            self.outcome = Some(self.deploy());
            return;
        }
        if matches!(name, b"POP_TO_MENU_STATE" | b"MENU_SCREEN" | b"SHUTDOWN" | b"REBOOT") {
            self.screens.push((self.frame, name.to_vec()));
            self.outcome = Some(Outcome::State(name.to_vec()));
            return;
        }
        self.load(name);
    }

    /// `CMenuState::Tick`'s menu part: `CGameMenu::Tick(dT)` with the pad read this frame (each
    /// button's KEY_STATE, [`pad`]), then the frame's UI walk as far as the scripts see it. `dt`
    /// is the frame's time in seconds (the game measures it; 1/60 on a steady console). Once the
    /// menus leave the front end every later call answers the same outcome and does nothing.
    pub fn tick(&mut self, dt: f32, pad: &Pad) -> Outcome {
        if let Some(o) = &self.outcome {
            return o.clone();
        }
        // (lane n8) the network's update before the menus: its net time
        for a in std::mem::take(&mut self.s.lan.answers) {
            match a {
                crate::lan::NetAnswer::Time(t) => self.s.lan.net_time = t,
                crate::lan::NetAnswer::GameInfo(i) => self.s.lan_game_info(&mut self.z, &i),
                crate::lan::NetAnswer::GameSignal(p) => self.s.lan_game_signal(&mut self.z, &p),
                crate::lan::NetAnswer::InfoRequest(a, b, valid) => self.s.lan_info_request(&self.z, (a, b), valid),
                crate::lan::NetAnswer::ClientConnects { client, flags } => self.s.lan_client_connects(&mut self.z, client, flags),
                crate::lan::NetAnswer::ClientJoins { client, valid } => self.s.lan_client_joins(&mut self.z, client, valid),
                crate::lan::NetAnswer::Object { class, client, index, field, data } => self.s.lan_object(&mut self.z, class, client, index, field, &data),
                crate::lan::NetAnswer::MyClient(c) => self.s.lan.personas.my_client = c as i32,
                crate::lan::NetAnswer::Free { index } => {
                    if self.s.lan.objects.remove(&index).is_some_and(|o| o.0 == 1 || o.0 == 4) {
                        self.z.refused.get_or_insert("a game or persona object freed".into());
                    }
                }
                a => self.s.lan.answers.push(a),
            }
        }
        // (lane n12) what the update's callbacks handed the network: DME's object pass reads it in the same update
        self.s.lan.sent_in_update = self.s.lan.sent.len();
        // (lane n9) the lobby's events the callbacks raised
        for (e, arg) in std::mem::take(&mut self.s.lan.events) {
            self.run_event(e, arg.as_deref());
        }
        self.tick_menu(dt, pad);
        self.render();
        self.frame += 1;
        if let Some(o) = self.s.leave.take() {
            self.outcome = Some(o);
        }
        if let Some(o) = &self.outcome {
            return o.clone();
        }
        match &self.z.refused {
            Some(r) => Outcome::Refused(r.clone()),
            None => Outcome::Continue,
        }
    }

    /// `SetDynamicLOD((int)(1.0f / zVid.procTime))`, zVid_Swap's after every frame: the frame
    /// rate against frameRateLimits (40, 38, 36, 34) picks lodLevel from lodLevelLimits (1, 25,
    /// 50, 75, 100) -- the image's tables (OVL1 0x3E1380, 0x3E13A0). `proc_time` is the frame's
    /// processing time in seconds (the host's measure: no script reads the valve, so a caller with
    /// no clock may skip it). The particles' spawn and age factors it sets are not front-end state.
    pub fn dynamic_lod(&mut self, proc_time: f32) {
        const RATES: [i32; 4] = [40, 38, 36, 34];
        const LODS: [i32; 5] = [1, 25, 50, 75, 100];
        // (int)(1.0f / t): C's truncation. The port is compiled for x86, whose cvttss2si answers
        // 0x80000000 for anything out of range -- 1/0's +inf among them (lane n7: under PLAT_VCLOCK
        // a LAN record's frame measures 0 and the port keeps lodLevel 100; MIPS's cvt.w.s would
        // saturate to 1, but a console never measures 0)
        let r = 1.0f32 / proc_time;
        let rate = if r.is_nan() || !(-2147483648.0..2147483648.0).contains(&r) { i32::MIN } else { r as i32 };
        let i = RATES.iter().position(|&x| rate >= x).unwrap_or(4);
        let v = self.z.valve_create(b"lodLevel", 1);
        self.z.set_valve(v, LODS[i]);
    }

    /// The outcome DEPLOY leaves: the mission and the custom types' weapons.
    fn deploy(&self) -> Outcome {
        let sel = self.s.loadouts.selected(&self.z, b"UiCharSet");
        let loadout = self
            .s
            .loadouts
            .custom
            .iter()
            .enumerate()
            .filter_map(|(i, c)| {
                let w = c.as_ref()?;
                Some(Loadout {
                    index: i,
                    base: self.s.loadouts.def_names[i].clone(),
                    selected: sel.contains(&i),
                    weapons: w
                        .iter()
                        .map(|x| (x.id, self.s.weapons.get(x.id).map_or(vec![], |w| w.name.clone())))
                        .collect(),
                })
            })
            .collect();
        Outcome::Deploy { mission: self.s.mission.clone(), loadout }
    }

    /// The frame's UI walk (`RenderUiNode(backplane)`, `DrawForeplane`) as far as the scripts see
    /// it: each drawn object's transparency `C2DVisual::Render` sets (the fader's is what the fade
    /// waits on).
    pub fn render(&mut self) {
        let m = &self.s.menu;
        let mut draws = m.walk(m.back);
        draws.extend(m.walk(m.fore));
        let fader_obj = m.fader.and_then(|f| m.nodes[f].visual);
        for d in draws {
            if let Some(t) = d.trans {
                if Some(d.obj) == fader_obj {
                    self.s.fader_trans = t;
                }
            }
        }
    }

    fn tick_menu(&mut self, dt: f32, pad: &Pad) {
        // CGameMenu::TickMPEG (the port's films done at once): ONMPEGEND, then looped or ended
        if self.s.film.0 && self.s.film.1 {
            // (lane snd5) stopPss's reset and uninitPssAudio, before ONMPEGEND
            if let Some(snd) = &mut self.s.sound {
                snd.movie_stop();
            }
            self.run_event(3, None);
            self.s.film.1 = self.s.film.2;
        }
        // CMenuState::Tick: CSnd::PostTick(dT) and TickGroupVolTemp(dT), before the menu's tick
        if let Some(snd) = &mut self.s.sound {
            snd.tick(dt);
        }
        let fader = self.s.menu.fader;
        let mut opacity = fader.map_or(0.99, |f| self.s.menu.nodes[f].opacity);
        if self.s.fade_steps >= 0 && self.s.fader_trans == 128.0 {
            let r = self.s.reader.clone();
            self.switch_menu(&r);
            return;
        }
        if self.s.suspend > 0.0 {
            self.s.suspend -= dt;
        } else if self.s.fade_steps < 0 && !self.skb_pad() {
            self.handle_pad(pad);
        }
        let dt = dt.min(0.05);
        self.z.sched_tick(&mut self.s, dt);
        // a `finish` command's ON_TTY_DONE (the game runs it inside the command's tick)
        for _ in 0..std::mem::take(&mut self.s.tty_events) {
            self.run_event(21, None);
        }
        self.run_activated();
        if self.s.fade_steps >= 0 {
            opacity += 2.0 * dt;
            if !(opacity < 0.99) {
                opacity = 0.99;
                self.s.fader_trans = 128.0;
            }
            if let Some(f) = self.s.menu.fader {
                self.s.menu.nodes[f].opacity = opacity;
            }
        }
        while self.s.stack.count > 0 {
            let (id, arg) = self.s.stack.top().clone();
            match id {
                2 => {
                    let r = self.s.reader.clone();
                    self.s.stack.history.push(r);
                    self.switch_menu(&arg);
                    self.s.stack.handle();
                    return;
                }
                5 => self.switch_menu(&arg),
                6 => {
                    if self.s.menu.make_button_active(&arg)
                        && let Some(snd) = &mut self.s.sound
                    {
                        snd.select();
                    }
                    self.run_activated();
                }
                7 | 8 => {
                    let top = self.s.menu.top;
                    if let Some(n) = self.s.menu.find_child(top, &arg, true) {
                        if let Some(o) = self.s.menu.nodes[n].visual {
                            self.s.menu.set_can_input(o, id == 7);
                        }
                    }
                }
                _ => {}
            }
            self.s.stack.handle();
        }
        // (lane n7) SkbTick
        self.skb_tick();
        // the pop-up's tick, the objects' (m_6d4: the teletypes' typing, each ON_TTY_DONE run
        // as it is raised) and the buttons' ticks: the pulses, the pressed state's end
        for o in 0..self.s.ttys.len() {
            let mut n = 0;
            let mut noise = 0;
            if let Some(Some((t, f))) = self.s.ttys.get_mut(o) {
                let before = t.noise;
                t.tick(dt, f, &mut || n += 1);
                noise = t.noise - before;
            }
            if let Some(s) = &mut self.s.sound {
                for _ in 0..noise {
                    s.count();
                }
            }
            for _ in 0..n {
                self.run_event(21, None);
            }
        }
        for o in self.s.menu.buttons.clone() {
            // (lane n7) CRadioStrip::Tick: the choice LoadSpec set shown once, then C2DButton's
            if let Some(r) = self.s.menu.radios.iter().position(|r| r.strip == o && r.fresh) {
                self.s.menu.radios[r].fresh = false;
                self.radio_show(r);
                self.radio_press(r);
            }
            if let Some(l) = self.s.menu.lists.iter_mut().find(|l| l.obj == o) {
                let runs = l.tick(dt);
                self.run_runs(runs);
            }
            self.s.menu.tick_button(o, dt);
        }
        // GetMenuStack()->GetPopUp()->Tick(dT): its buttons (ticked first in the game; nothing
        // the objects' ticks read)
        self.s.popup.look.tick(dt);
    }

    /// `HandlePad`.
    fn handle_pad(&mut self, pad: &Pad) {
        if let Some(p) = self.s.menu.popup {
            if self.s.menu.nodes[p].active {
                // CPopUpDialog::HandlePad
                let pu = &mut self.s.popup;
                let mut kill = false;
                // (lane snd5) PlaySelectionSound: each arm taken plays it
                let mut sel = 0;
                if pad[pad::CROSS] == 1 {
                    if let Some(v) = pu.valve {
                        self.z.set_valve(v, pu.choice as i32);
                        pu.look.buttons[if pu.choice == 1 { 0 } else { 1 }].press();
                    }
                    kill = !pu.keep;
                    sel += 1;
                }
                if pu.cancellable && pad[pad::TRIANGLE] == 1 {
                    if let Some(v) = pu.valve {
                        self.z.set_valve(v, 66);
                    }
                    kill |= !pu.keep;
                    sel += 1;
                }
                if pad[pad::LEFT] == 1 || pad[pad::RIGHT] == 1 {
                    if pu.choice == 1 {
                        if pu.no_width > 0 {
                            pu.choice = 2;
                            pu.look.buttons[0].set_normal();
                            pu.look.buttons[1].set_active();
                            sel += 1;
                        }
                    } else if pu.yes_width > 0 {
                        pu.choice = 1;
                        pu.look.buttons[0].set_active();
                        pu.look.buttons[1].set_normal();
                        sel += 1;
                    }
                }
                if let Some(s) = &mut self.s.sound {
                    for _ in 0..sel {
                        s.select();
                    }
                }
                if kill {
                    let top = self.s.menu.top;
                    if let Some(n) = self.s.menu.find_child(top, b"POPUP", true) {
                        self.s.menu.nodes[n].active = false;
                    }
                }
                return;
            }
        }
        // m_buttons.HandlePad(pad, m_activeButton): the active control's
        let m = &self.s.menu;
        if let Some(&o) = m.buttons.get(m.active_button) {
            if m.can_input[o] {
                match &m.objs[o].kind {
                    Kind::Button => {
                        let acts = button_actions(m, o);
                        if pad[pad::CROSS] == 1 {
                            self.s.menu.set_pressed(o);
                        }
                        for a in acts.iter().filter(|a| !a.event) {
                            if a.state == pad[a.code as usize & 15] {
                                self.run_action(a);
                                return;
                            }
                        }
                    }
                    Kind::Text | Kind::Image => {}
                    // (lane n7) CRadioStrip::HandlePad: left, right and cross move the choice
                    Kind::Other("RADIOSTRIP") => {
                        if let Some(r) = self.s.menu.radios.iter().position(|r| r.strip == o) {
                            let n = self.s.menu.radios[r].boxes.len();
                            let c = self.s.menu.radios[r].choice;
                            let moved = if pad[pad::LEFT] == 1 {
                                Some(if c == 0 { n.saturating_sub(1) } else { c - 1 })
                            } else if pad[pad::RIGHT] == 1 || pad[pad::CROSS] == 1 {
                                Some(if c + 1 >= n { 0 } else { c + 1 })
                            } else {
                                None
                            };
                            if let Some(c) = moved {
                                self.s.menu.radios[r].choice = c;
                                self.radio_show(r);
                                self.radio_press(r);
                                if let Some(snd) = &mut self.s.sound {
                                    snd.select();
                                }
                                return;
                            }
                        }
                    }
                    // (lane n7) CUIListBox::HandlePad
                    Kind::Other("LISTBOX") => {
                        if let Some(l) = self.s.menu.lists.iter_mut().find(|l| l.obj == o) {
                            match l.handle_pad(pad) {
                                Ok((taken, runs, sound)) => {
                                    if sound && let Some(snd) = &mut self.s.sound {
                                        snd.select();
                                    }
                                    self.run_runs(runs);
                                    if taken {
                                        return;
                                    }
                                }
                                Err(e) => {
                                    self.z.refused.get_or_insert(e);
                                    return;
                                }
                            }
                        }
                    }
                    k => {
                        if pad.iter().any(|&s| s == 1) {
                            let k = format!("{k:?}");
                            self.z.refused.get_or_insert(format!("the input of a {k}"));
                        }
                    }
                }
            }
        }
        for a in self.s.design.actions.clone().iter().filter(|a| !a.event) {
            if a.state == pad[a.code as usize & 15] {
                let Some(name) = &a.animation else { return };
                let Some(an) = self.z.get_anim(name) else { return };
                let args = a.argument.as_ref().map(|s| vec![Arg::Str(s.clone())]);
                self.z.activate(&mut self.s, an, args);
                return;
            }
        }
        // (lane snd5) MakeNext/PrevButtonActive(true): the selection sound when the active one moved
        // onto a button that takes input
        let moved = if pad[pad::DOWN] == 1 {
            Some(self.s.menu.make_next_button_active())
        } else if pad[pad::UP] == 1 {
            Some(self.s.menu.make_prev_button_active())
        } else {
            None
        };
        if let Some(changed) = moved {
            let m = &self.s.menu;
            if changed
                && m.buttons.iter().any(|&b| m.can_input[b])
                && let Some(snd) = &mut self.s.sound
            {
                snd.select();
            }
            self.run_activated();
        }
    }
}

impl Frontend {
    /// The front end over the disc: RUN/UIZANIM.ZAR's sets, the dialogs through the front end's
    /// reader archives (each design's libraries loaded into the ui world's engine, for its
    /// models), each mission's mission.rdr out of its package's readerm.zar. `open` gives a fresh
    /// view of the disc (two are kept: the menu's and the missions').
    pub fn from_disc(open: &dyn Fn() -> Option<gamez::files::Files>) -> Option<Frontend> {
        Self::from_disc_with(open, "RUN/UIZANIM.ZAR", &[], &[])
    }

    /// (lane ai31) The stats screen's front end, as `CExitState::Init` sets it up after the mission: the reader
    /// archive `run/ui/readerx.zar` added (after the front end's), the screen's anims `run/extzanim.zar` (not
    /// UIZANIM's: its scripts fade dlgExitState in), the UIX table loaded. The stats' UI variables
    /// (func_001F21B0's `Stat*`, `TimeInGame`) are the caller's (`s.uivars`); the screen is `CExitMenu`'s
    /// dlgExitState.rdr, drawn 2D only (Draw2dOnly).
    pub fn exit_from_disc(open: &dyn Fn() -> Option<gamez::files::Files>) -> Option<Frontend> {
        Self::from_disc_with(open, "RUN/EXTZANIM.ZAR", &[("readerx.zar", "run/ui")], &["UIX"])
    }

    fn from_disc_with(open: &dyn Fn() -> Option<gamez::files::Files>, zanim: &str, archives: &[(&str, &str)], extra_tables: &[&str]) -> Option<Frontend> {
        use crate::assets::RdrArchives;
        let mut files = open()?;
        let sets = crate::zanim::load(&mut files, zanim)?;
        let mut arch = RdrArchives::front_end(&mut files);
        for (n, p) in archives {
            arch.add(&mut files, n, p);
        }
        let mut eng = gamez::world::Engine::new();
        eng.load_world(&mut files, "ui")??;
        let shared = std::rc::Rc::new(std::cell::RefCell::new((eng, files)));
        let sh = shared.clone();
        let designs = Box::new(move |n: &[u8], vars: &crate::equip::UiVars| {
            // a library named through a UI variable: `Add(name, 0, UIVL_TEMPORARY)`'s string
            let uivar = |v: &[u8]| Some(vars.string(v).map(<[u8]>::to_vec));
            let d = arch.read(&String::from_utf8_lossy(n)).and_then(|r| Design::load_with(&r, &uivar))?;
            let (eng, files) = &mut *sh.borrow_mut();
            for l in &d.libraries {
                eng.lib_ref(files, l);
            }
            Some(d)
        });
        let models = Box::new(move |n: &[u8]| {
            let (eng, _) = &*shared.borrow();
            eng.assets.find_model(n).map(|(l, m)| eng.assets.libs[l].models[m].node.clone())
        });
        let mut fe = Frontend::new(sets, designs, models);
        let mut files2 = open()?;
        let zdbs: Vec<String> = files2.disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).filter(|p| p.ends_with(".zdb")).collect();
        fe.s.mission_rdr = Some(Box::new(move |db: &[u8], name: &[u8]| {
            // the map's package mounted (CPackage), its readerm.zar's mission.rdr
            let db = String::from_utf8_lossy(db).to_ascii_lowercase();
            let dir = if db.starts_with("mp") { "run/mp" } else { "run/sp" };
            let game = zdbs.iter().find(|p| p.ends_with(&format!("/{db}.zdb")))?;
            files2.mount(Some(game))?;
            let z = gamez::zar::Zar::open(&files2.open(&format!("{dir}/{db}/readerm.zar"))?, 0, 1)?;
            gamez::rdr::create(z.fetch(z.root.find(name)?)?)
        }));
        // CZWeapon::Init's zweapon.rdr (RUN/ZWEAPON.ZAR) and CCharacterType::Open's character.rdr
        let mut files3 = open()?;
        let wz = gamez::zar::Zar::open(&files3.disc_file("run/zweapon.zar")?, 0, 1)?;
        let weapons = crate::equip::Weapons::read(&gamez::rdr::create(wz.fetch(wz.root.find(b"zweapon.rdr")?)?)?);
        let chars = gamez::chars::Characters::open(
            &gamez::chars::read_rdr(&mut files3, b"character.rdr")?,
            &mut gamez::chars::BodyIds::default(),
        );
        let w2 = weapons.clone();
        fe.s.char_weapons = Box::new(move |n: &[u8]| chars.find(n).map(|i| crate::equip::type_weapons(&chars.types[i], &w2)));
        fe.s.weapons = weapons;
        // zVid_Init's lodLevel (Create("lodLevel", 1, VALVE_PERM)), ahead of the mission's valves;
        // every zVid_Swap rates it from the frame's time after (Frontend::dynamic_lod)
        let i = fe.z.valve_create(b"lodLevel", 1);
        fe.z.set_valve(i, 1);
        // (lane n8) CMission::Init's `new CZNetGame`: its constructor's Initialize (valves, UI variables)
        fe.s.net_game_initialize(&mut fe.z);
        // CMission::Init's CValve::Open("global_valves.rdr", VALVE_PERM): each record's name, value
        // and type (PERM, TEMP, PERSIST; else the caller's)
        if let Some(g) = gamez::chars::read_rdr(&mut files3, b"global_valves.rdr") {
            fe.open_valves(&g, 1);
        }
        // and the valves CMission::Init makes after it
        for n in [&b"UiCharLocked"[..], b"mission_complete", b"mission_failure", b"mission_abort", b"mission_timeout", b"nofade"] {
            fe.z.valve_create(n, 1);
        }
        // CMission::Init's missionlist.rdr (data_00441650.Read): NumMultiMissions
        let missions = gamez::chars::read_rdr(&mut files3, b"missionlist.rdr");
        let i = fe.z.valve_create(b"NumMultiMissions", 1);
        fe.z.set_valve(i, num_multi_missions(missions.as_ref()));
        fe.s.lan.missions = crate::lan::MissionList::read(missions.as_ref());
        // COurGame::StartEngine's two after theMission.Init
        for (n, v) in [(&b"R_NAME_SIZE"[..], 31), (b"MAX_CHAT_TEXT_LENGTH", 99)] {
            let i = fe.z.valve_create(n, 1);
            fe.z.set_valve(i, v);
        }
        // CMenuState::Init's last: NETCNF_REQUIRED (TEMP) from theNetwork's m_bNetCnfRequired --
        // CZNetwork's constructor's 1, written by nothing the run reaches before the menu
        let i = fe.z.valve_create(b"NETCNF_REQUIRED", 2);
        fe.z.set_valve(i, 1);
        // CMission::Init's HudC table (start-up's, never unloaded: the equipment screen's character
        // names, _60884_WARDOG_MSG ...), CMenuState::Init's UIMn; the faces out of fonts.rdr over
        // the font library
        fe.s.tables.load(&mut files3, "HudC", 0);
        fe.s.tables.load(&mut files3, "UIMn", 0);
        for t in extra_tables {
            fe.s.tables.load(&mut files3, t, 0);
        }
        let fonts_rdr = crate::assets::RdrArchives::front_end(&mut files3).read("fonts.rdr")?;
        let libs = crate::assets::TexLibs::font_library(&mut files3);
        let mut cache: Vec<(Vec<u8>, Option<std::rc::Rc<crate::font::Font>>)> = vec![];
        fe.s.fonts = Box::new(move |n: &[u8]| {
            if let Some(c) = cache.iter().find(|c| c.0 == n) {
                return c.1.clone();
            }
            let f = crate::font::Font::load(&fonts_rdr, n, &|t| libs.font_tex(t)).map(std::rc::Rc::new);
            cache.push((n.to_vec(), f.clone()));
            f
        });
        Some(fe)
    }

    /// `CValve::Parse(rdr, type)`: the file's `valves` list made into valves.
    pub fn open_valves(&mut self, rdr: &gamez::rdr::Value, ty: u8) {
        let Some(list) = gamez::rdr::findtag(rdr, b"valves").and_then(|f| f.value()) else { return };
        for it in list.items() {
            let name = crate::design::findstring(it, b"name").unwrap_or_default().to_vec();
            let mut v = [0i32];
            gamez::rdr::find_int(it, b"value", &mut v);
            let t = match crate::design::findstring(it, b"type") {
                Some(t) if t.eq_ignore_ascii_case(b"PERM") => 1,
                Some(t) if t.eq_ignore_ascii_case(b"TEMP") => 2,
                Some(t) if t.eq_ignore_ascii_case(b"PERSIST") => 3,
                _ => ty,
            };
            let i = self.z.valve_create(&name, t);
            self.z.set_valve(i, v[0]);
        }
    }

    /// The menu as the frame draws it: each object's caption a script set written into its spec
    /// (`SetStringId(id)`: the table's string; `SetString(name, true)`: the name, translated at
    /// draw as the spec's own).
    pub fn drawn_menu(&self, tables: &crate::loc::Tables) -> Menu {
        let mut m = self.s.menu.clone();
        for (o, c) in self.s.captions.iter().enumerate() {
            let Some(c) = c else { continue };
            let text = match c {
                Caption::Text(t) => t.clone(),
                Caption::Id(i) => tables.string(*i as i32).to_vec(),
            };
            if let Some(obj) = m.objs[o].obj.as_mut() {
                match &mut obj.spec {
                    Spec::Text { caption, .. } | Spec::Button { caption, .. } => *caption = text,
                    _ => {}
                }
            }
        }
        m
    }
}

/// The port's `PLAT_ZANIM_TRACE=4` record, frame by frame.
pub mod record {
    /// One menu frame of the port's: the commands CmdTick ran (`anim seq pc type done`, the
    /// registered name dropped), the valves changed, the screens loaded (and how many commands
    /// came before the load), the frame's time, pad and field.
    #[derive(Default, Debug, Clone)]
    pub struct Frame {
        pub cmds: Vec<String>,
        pub valves: Vec<(String, u16)>,
        pub screens: Vec<String>,
        pub after_screen: usize,
        pub dt: f32,
        pub pad: [u8; 16],
        pub field: u32,
        /// `zVid.procTime` at the frame's end (records from port_trace's procTime field on).
        pub proc_time: Option<f32>,
        /// `[fe] U slot longevity type name=value`: the UI variable slots that changed (as text).
        pub uivars: Vec<String>,
        /// `[fe] D database UiCharSet` and the `[fe] L` lines after it: the load's game state
        /// (CLoadState::Init), as text.
        pub load: Vec<String>,
        /// (lane n7) The `[zanim] ANIM UI Verb(arg) -> done|waiting` lines (the network's answers
        /// the replay takes), and the `[net]` lines.
        pub ui: Vec<String>,
        pub net: Vec<String>,
    }

    /// C's `%a` of a double.
    pub fn hexf(s: &str) -> f32 {
        let neg = s.starts_with('-');
        let s = s.trim_start_matches('-').trim_start_matches("0x");
        let (m, e) = s.split_once('p').unwrap_or((s, "0"));
        let (i, f) = m.split_once('.').unwrap_or((m, ""));
        let mut v = u64::from_str_radix(i, 16).unwrap_or(0) as f64;
        let mut scale = 1.0 / 16.0;
        for c in f.chars() {
            v += c.to_digit(16).unwrap_or(0) as f64 * scale;
            scale /= 16.0;
        }
        let v = v * 2f64.powi(e.parse().unwrap_or(0));
        (if neg { -v } else { v }) as f32
    }

    /// The front end run over the record from the frame `screen` loaded in: the valves as they
    /// stood before it, the screen loaded, then each frame ticked with the port's time and pad
    /// (`mc_changed_slot` -- what HasChanged leaves in a slot it does not write -- copied from the
    /// record). `each` sees the front end after every frame. The frame the screen loaded in, or
    /// `None` where the record never loads it.
    pub fn replay(
        fe: &mut super::Frontend,
        frames: &[Frame],
        screen: &str,
        mut each: impl FnMut(&mut super::Frontend, usize, &Frame) -> bool,
    ) -> Option<usize> {
        let k = frames.iter().position(|f| f.screens.iter().any(|s| s == screen))?;
        let mut vs = std::collections::BTreeMap::new();
        for f in &frames[..k] {
            for (n, v) in &f.valves {
                vs.insert(n.clone(), *v);
            }
        }
        for (n, v) in &vs {
            let i = fe.z.valve_create(n.as_bytes(), 2);
            fe.z.valves[i].value = *v;
        }
        fe.frame = k;
        for (i, f) in frames.iter().enumerate().skip(k) {
            if i == k {
                fe.load(screen.as_bytes());
                fe.render();
                fe.frame += 1;
            } else {
                fe.tick(f.dt, &f.pad);
            }
            if let Some((_, v)) = f.valves.iter().find(|(n, _)| n == "mc_changed_slot") {
                let x = fe.z.valve_create(b"mc_changed_slot", 1);
                fe.z.valves[x].value = *v;
            }
            if !each(fe, i, f) {
                break;
            }
        }
        Some(k)
    }

    pub fn parse(log: &str) -> Vec<Frame> {
        let mut out = vec![];
        let mut cur = Frame::default();
        for l in log.lines() {
            if let Some(r) = l.strip_prefix("[fe] C ") {
                let w: Vec<&str> = r.split(' ').collect();
                let n = w.len();
                if n >= 6 {
                    cur.cmds.push(format!("{} {}", w[..n - 2].join(" "), w[n - 1]));
                }
            } else if let Some(r) = l.strip_prefix("[fe] V ") {
                if let Some((n, v)) = r.rsplit_once(' ') {
                    cur.valves.push((n.to_string(), v.parse::<i32>().unwrap_or(0) as u16));
                }
            } else if let Some(r) = l.strip_prefix("[fe] U ") {
                cur.uivars.push(r.to_string());
            } else if let Some(r) = l.strip_prefix("[zanim] ") {
                if r.contains(" UI ") {
                    cur.ui.push(r.to_string());
                }
            } else if let Some(r) = l.strip_prefix("[net] ") {
                cur.net.push(r.to_string());
            } else if l.starts_with("[fe] D ") || l.starts_with("[fe] L ") {
                cur.load.push(l[5..].to_string());
            } else if let Some(r) = l.strip_prefix("[ui] screen ") {
                cur.screens.push(r.split(' ').next().unwrap_or("").to_string());
                cur.after_screen = cur.cmds.len();
            } else if let Some(r) = l.strip_prefix("[fe] F ") {
                let w: Vec<&str> = r.split(' ').collect();
                if w.len() < 4 {
                    continue;
                }
                cur.field = w[1].parse().unwrap_or(0);
                cur.dt = hexf(w[2]);
                for (i, c) in w[3].chars().enumerate().take(16) {
                    cur.pad[i] = c.to_digit(16).unwrap_or(0) as u8;
                }
                cur.proc_time = w.get(6).map(|x| hexf(x));
                out.push(std::mem::take(&mut cur));
            }
        }
        // the load's lines follow the last menu frame: kept on it
        if let Some(last) = out.last_mut() {
            last.load.append(&mut cur.load);
        }
        out
    }
}

/// A model's tree as menu nodes (names; the instance's own matrices are the renderer's).
fn add_tree(menu: &mut Menu, parent: NodeId, t: &gamez::node::Node, out: &mut Vec<(NodeId, gamez::node::Node)>) -> NodeId {
    menu.nodes.push(crate::menu::Node::new_named(&t.name));
    let n = menu.nodes.len() - 1;
    // the instance's node: its own matrix (CreateInstance copies the model's)
    menu.nodes[n].matrix = t.matrix();
    menu.add_child(parent, n);
    let mut plain = t.clone();
    plain.children.clear();
    out.push((n, plain));
    for c in &t.children {
        add_tree(menu, n, c, out);
    }
    n
}

fn button_actions(m: &Menu, o: usize) -> Vec<Action> {
    match m.objs[o].obj.as_ref().map(|x| &x.spec) {
        Some(Spec::Button { actions, .. }) => actions.clone(),
        // (lane n7) a CButtonSpec subclass's (RADIOSTRIP, CHECKBOX)
        Some(Spec::Other(_)) => match m.objs[o].obj.as_ref().and_then(|x| x.button.as_deref()) {
            Some(Spec::Button { actions, .. }) => actions.clone(),
            _ => vec![],
        },
        _ => vec![],
    }
}
