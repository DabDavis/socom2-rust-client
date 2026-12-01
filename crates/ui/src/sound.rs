//! (lane snd5) The front end's sound: the menu state's calls into the game's sound code
//! (`snd::game`, CSnd/CSndInstance) -- CSnd::Init and the system tuners at start-up, CMenuState::Init's
//! sounds (uisounds.rdr's TELETYPE/BACK/SELECTION, the HUDUI, SMUS and UIVOICE banks), each frame's
//! CSnd::PostTick and TickGroupVolTemp, the scripts' SOUND commands (zAnimSoundTick), the back sound
//! (UISwitchMenu's PREVIOUS_SCREEN), the pop-up's ".METAL", the teletypes' typing noise
//! (PlayCountSound), UIStoreOptions' playback mode and tuners, UIVagStreaming, Fade/StopAllSounds.
//!
//! The commands go to `game.iop` (989SND's server); `game.field` is the caller's clock.

use std::collections::HashMap;

use snd::game::Game;

use crate::exec::Zanim;

/// An anim's sound reference (`_zanim_sound`: GetSoundRef's, made at its first use, the sound
/// looked up by name then and kept).
#[derive(Clone, Debug, Default)]
struct Ref {
    sound: Option<usize>,
    inst: Option<usize>,
    fade: f32,
    stop_on_exit: bool,
}

/// (lane snd6) A walk's sound call made in a task at or past CSnd::PostTick's priority (11): run
/// after the frame's PostTick, as the scheduler orders them.
#[derive(Clone, Debug)]
pub enum Late {
    /// zAnimSoundTick: the anim, the command, its place
    Zanim { a: usize, pc: usize, place: Option<[f32; 3]> },
    /// CTSound's play: the name, the place, the id, sitrep, flat
    Ai { task: (usize, usize), name: Vec<u8>, at: Option<[f32; 3]>, id: u32, sitrep: bool, flat: bool },
}

pub struct Sounds {
    pub game: Game,
    /// (lane snd6) the walk's calls due after PostTick
    pub late: Vec<Late>,
    /// (lane snd6) CTSound's `m_inst` by its command (the anim, the command's offset)
    pub task_insts: HashMap<(usize, usize), usize>,
    refs: HashMap<(Vec<u8>, usize), Ref>,
    /// The menu state's TtySoundString, BackSoundString and SELECTION (uisounds.rdr).
    pub tty: Option<Vec<u8>>,
    pub back: Option<Vec<u8>>,
    pub selection_name: Option<Vec<u8>>,
    /// The count sound (UiLoadCountSound: the teletype's name) and the selection sound, looked up
    /// by CMenuState::Init.
    pub count_sound: Option<usize>,
    pub selection: Option<usize>,
    /// SOUND commands this side did not carry out whole (a node's place), counted.
    pub refused: u32,
    /// A film's sound open (audioDecCreate's) and the reverb depth it saved (func_00341A20).
    movie: Option<i32>,
}

/// `zrdr_findstring(SOUNDS, tag)` of uisounds.rdr.
fn ui_string(rdr: Option<&gamez::rdr::Value>, tag: &[u8]) -> Option<Vec<u8>> {
    let r = rdr?;
    let s = gamez::rdr::findtag(r, b"SOUNDS")?.value()?;
    gamez::rdr::find_string(s, tag).flatten().map(<[u8]>::to_vec)
}

impl Sounds {
    /// The sound system made over `iop` with the disc's tables (nothing sent yet).
    pub fn new(iop: Box<dyn snd::game::Iop + Send>, files: &mut gamez::files::Files) -> Sounds {
        let game = Game::from_disc(iop, files);
        let ui = crate::assets::RdrArchives::front_end(files).read("uisounds.rdr");
        Sounds {
            game,
            late: Vec::new(),
            task_insts: HashMap::new(),
            refs: HashMap::new(),
            tty: ui_string(ui.as_ref(), b"TELETYPE"),
            back: ui_string(ui.as_ref(), b"BACK"),
            selection_name: ui_string(ui.as_ref(), b"SELECTION"),
            count_sound: None,
            selection: None,
            refused: 0,
            movie: None,
        }
    }

    /// The start-up's sound, as the port's boot makes it in one field: CSnd::Init, InitSystemTuners
    /// (the variables' defaults: sound 1, music 0.74, dialog 1, headset 0.75), then CMenuState::Init's
    /// LoadSounds("sounds.rdr", HUDUI / SMUS / UIVOICE) and its count and selection sounds.
    pub fn boot(&mut self) {
        self.game.init();
        self.game.tuners(1.0, 0.74, 1.0, Some(0.75));
        self.menu_init();
    }

    /// CMenuState::Init's sounds.
    pub fn menu_init(&mut self) {
        for b in ["HUDUI", "SMUS", "UIVOICE"] {
            self.game.load_sounds("sounds.rdr", b);
        }
        self.selection = self.selection_name.as_deref().and_then(|n| self.game.by_name(n));
        self.count_sound = self.tty.as_deref().and_then(|n| self.game.by_name(n));
    }

    /// CMenuState::Tick's `CSnd::PostTick(dT)` and `CSnd::TickGroupVolTemp(dT)` (no listener in
    /// the menus: no music depth).
    pub fn tick(&mut self, dt: f32) {
        self.game.post_tick(dt, &mut |_| {});
        self.game.tick_group_vol_temp(dt);
    }

    /// A sound by name played as `PlaySound(oneShot, 0, 0xFF)` (one-shot given) or
    /// `PlaySound(0, 0xFF)` (its own).
    fn play_named(&mut self, name: Option<&[u8]>, oneshot: Option<bool>) {
        let Some(s) = name.and_then(|n| self.game.by_name(n)) else { return };
        self.play_sound(s, oneshot);
    }

    fn play_sound(&mut self, s: usize, oneshot: Option<bool>) {
        match oneshot {
            Some(o) => self.game.play_as(s, o, 1.0, -1, 0, None, 255),
            None => self.game.play(s, 1.0, -1, 0, None, 255),
        };
    }

    /// A film started (playpss.cpp: initPssAudio's audioDecCreate -- the reverb saved and set to 0
    /// (func_00341A00), EndGroupVolTemp, InitMovieSound -- then startPss's audioDecReset).
    pub fn movie_start(&mut self) {
        self.movie = Some(self.game.reverb_depth);
        self.game.auto_reverb(2, 0, 240, 3);
        self.game.end_group_vol_temp();
        self.game.send(59, &[24576, 0, 0x366, 0, 2, 2]);
        self.game.send(61, &[]);
    }

    /// The film ended (stopPss's audioDecReset, uninitPssAudio's audioDecDelete: the reverb put
    /// back, CloseMovieSound). Nothing when no film's sound is open.
    pub fn movie_stop(&mut self) {
        if let Some(d) = self.movie.take() {
            self.game.send(61, &[]);
            self.game.auto_reverb(2, d, 240, 3);
            self.game.send(60, &[]);
        }
    }

    /// The mission's start as the port's sim_combat_shoot makes it after DEPLOY: the load state's
    /// UnloadAllSounds, then CMission::Open's CSnd::Close, UnloadAllSounds and the mission's sounds
    /// (func_00344450), then CSnd::Open (six stream voices, the headset's stream).
    pub fn mission_start(&mut self, db: &str) {
        self.game.unload_all();
        self.game.close();
        self.game.unload_all();
        self.game.mission_sounds(db);
        self.count_sound = None;
        self.selection = None;
        self.refs.clear();
        self.game.open();
    }

    /// UISwitchMenu's PREVIOUS_SCREEN: the back sound.
    pub fn back(&mut self) {
        let b = self.back.clone();
        self.play_named(b.as_deref(), None);
    }

    /// CMenuStack::PopUpDialog's ".METAL".
    pub fn metal(&mut self) {
        self.play_named(Some(b".METAL"), Some(true));
    }

    /// PlayCountSound (a teletype's typing, a counter's step).
    pub fn count(&mut self) {
        if let Some(s) = self.count_sound {
            self.play_sound(s, Some(true));
        }
    }

    /// PlaySelectionSound.
    pub fn select(&mut self) {
        if let Some(s) = self.selection {
            self.play_sound(s, Some(true));
        }
    }

    /// UIStoreOptions' sound part: STEREO_CONTROLLER's playback mode, then RefreshSystemTuners
    /// (the sound, music and dialog volumes: the UI variables', their defaults when none).
    pub fn store_options(&mut self, z: &mut Zanim, vars: &crate::equip::UiVars) {
        let v = z.valve_create(b"STEREO_CONTROLLER", 2);
        match z.valves[v].value {
            1 => self.game.set_playback_mode(2),
            2 => self.game.set_playback_mode(0),
            0 => self.game.set_playback_mode(1),
            _ => {}
        }
        let real = |n: &[u8], d: f32| match vars.find(n) {
            Some(crate::equip::UiValue::Real(r)) => *r,
            _ => d,
        };
        let (s, m, d) = (real(b"SOUND_VOLUME", 1.0), real(b"MUSIC_VOLUME", 0.74), real(b"DIALOG_VOLUME", 1.0));
        self.game.tuners(s, m, d, None);
    }

    /// UIVagStreaming(ON/OFF).
    pub fn vag_streaming(&mut self, on: bool) {
        if on {
            self.game.vag_enabled = true;
            self.game.ui_open();
        } else {
            self.game.close();
            self.game.vag_enabled = false;
        }
    }

    /// `CZAnim::StopSounds` (State 5 or 1: the anim stopped or done): each reference's voice -- one
    /// stopped on exit faded out or stopped, else released when done or left to finish.
    pub fn stop_anim(&mut self, z: &Zanim, a: usize) {
        let name = z.anim_name(a).map(<[u8]>::to_vec).unwrap_or_default();
        let mut keys: Vec<(Vec<u8>, usize)> = self.refs.keys().filter(|k| k.0 == name).cloned().collect();
        keys.sort_by_key(|k| k.1);
        for k in keys {
            let mut r = self.refs[&k].clone();
            if let Some(i) = r.inst.take() {
                if r.stop_on_exit {
                    if r.fade > 0.0 {
                        self.game.fade_out(i, r.fade);
                        self.game.terminate_on_finish(i);
                    } else {
                        self.game.stop(i);
                        self.game.release(i);
                    }
                } else if self.game.insts[i].handle == 0 {
                    self.game.release(i);
                } else {
                    self.game.terminate_on_finish(i);
                }
            }
            r.stop_on_exit = false;
            self.refs.insert(k, r);
        }
    }

    /// zAnimSoundTick: the anim `a`'s SOUND record at `pc` (the front end's: no node or argument
    /// placement).
    pub fn zanim_sound(&mut self, z: &mut Zanim, a: usize, pc: usize) {
        self.zanim_sound_placed(z, a, pc, None);
    }

    /// (lane snd6) zAnimSoundTick with its place made by the caller ([`zanim_sound_place`]: the
    /// offset (4), the anim's point argument (8), the node's TransformToWorld (2)); `None` the front
    /// end's (the offset alone, a node or argument refused).
    pub fn zanim_sound_placed(&mut self, z: &mut Zanim, a: usize, pc: usize, place: Option<Option<[f32; 3]>>) {
        let b = z.anims[a].seq.clone();
        let h = |o: usize| u16::from_le_bytes([b[pc + o], b[pc + o + 1]]);
        let f = |o: usize| f32::from_le_bytes(b[pc + o..pc + o + 4].try_into().unwrap());
        let flags = h(4);
        let (idx, vol, pan, pitch) = (b[pc + 6] as usize, f(8), h(0xC) as i32, h(0xE) as i32);
        let fade_off = i16::from_le_bytes([b[pc + 0x12], b[pc + 0x13]]);
        let key = (z.anim_name(a).map(<[u8]>::to_vec).unwrap_or_default(), idx);
        if std::env::var_os("MSND_ZDBG").is_some() {
            eprintln!("[msnd] zsound field {} anim {a} {:?} pc {pc} sound {:?} flags {flags:#x}", self.game.field, String::from_utf8_lossy(&key.0), z.name(a, idx).map(String::from_utf8_lossy));
        }
        let r = if flags & 1 != 0 {
            None
        } else {
            if !self.refs.contains_key(&key) {
                let name = z.name(a, idx).map(<[u8]>::to_vec);
                let sound = name.and_then(|n| self.game.by_name(&n));
                self.refs.insert(key.clone(), Ref { sound, fade: -0.1, ..Default::default() });
            }
            self.refs.get(&key).filter(|r| r.sound.is_some()).cloned()
        };
        let Some(mut r) = r else {
            if flags & 0x83 != 0 {
                // a node's sound (flag 1) or none by that name: nothing played
            }
            return;
        };
        if fade_off > 0 {
            r.fade = f(fade_off as usize);
        }
        if flags & 0x200 != 0 {
            r.stop_on_exit = true;
        }
        let mut pos = [0f32; 3];
        let mut placed = false;
        match place {
            Some(p) => {
                if let Some(p) = p {
                    placed = true;
                    pos = p;
                }
            }
            None => {
                if flags & 4 != 0 {
                    placed = true;
                    pos = [f(0x14), f(0x18), f(0x1C)];
                }
                if flags & 0xA != 0 {
                    // the anim's argument point (8), a node's origin (2): not the front end's
                    self.refused += 1;
                }
            }
        }
        if flags & 0x80 != 0 {
            let vol = if flags & 0x10 != 0 { vol } else { 1.0 };
            let pan = if flags & 0x20 != 0 { pan } else { -1 };
            let pitch = if flags & 0x40 != 0 { pitch } else { 0 };
            if let Some(i) = r.inst.take() {
                self.game.stop(i);
                self.game.release(i);
            }
            let s = r.sound.unwrap();
            if flags & 0xC00 != 0 {
                // CSndJukebox::Play: the mission's jukebox (none in the menus; in a mission the
                // walk's cue goes to the jukebox, whose plays come back through `jukebox_*`)
                if place.is_none() {
                    self.refused += 1;
                }
            } else if placed {
                r.inst = self.game.play_3d(s, pos, vol, pitch, None, 255);
            } else if self.game.sounds[s].hq || self.game.sounds[s].vq {
                // func_003428F0(sound, 255, 0, 30, 1): the vocal queue
                self.game.vocal_add(s, 255, None, 30.0, 1.0);
            } else {
                r.inst = self.game.play(s, vol, pan, pitch, None, 255);
            }
        } else if let Some(i) = r.inst {
            if flags & 0x10 != 0 {
                self.game.set_vol(i, vol);
            }
            if flags & 0x20 != 0 {
                self.game.set_pan(i, pan);
            }
            if flags & 0x40 != 0 {
                self.game.set_pitch(i, pitch);
            }
            if placed {
                self.game.insts[i].pos = pos;
            }
        }
        if flags & 0x100 != 0 {
            if let Some(i) = r.inst.take() {
                if r.fade > 0.0 {
                    self.game.fade_out(i, r.fade);
                    self.game.terminate_on_finish(i);
                } else {
                    self.game.stop(i);
                    self.game.release(i);
                }
            }
        }
        self.refs.insert(key, r);
    }
}

/// (lane snd6) zAnimSoundTick's place (`pos`, from 0): the command's offset (flag 4), the anim's
/// point argument (8), then the node's TransformToWorld (2) -- `None` when nothing placed it. The
/// node is looked up as the game's GetNode(pos_node, false).
pub fn zanim_sound_place(z: &mut Zanim, host: &mut dyn crate::exec::Host, a: usize, pc: usize) -> Option<[f32; 3]> {
    let b = &z.anims[a].seq;
    let flags = u16::from_le_bytes([b[pc + 4], b[pc + 5]]);
    let f = |o: usize| f32::from_le_bytes(b[pc + o..pc + o + 4].try_into().unwrap());
    let (off, node) = ([f(0x14), f(0x18), f(0x1C)], b[pc + 0x10] as usize);
    let mut pos = [0f32; 3];
    let mut placed = false;
    if flags & 4 != 0 {
        placed = true;
        pos = [pos[0] + off[0], pos[1] + off[1], pos[2] + off[2]];
    }
    if flags & 8 != 0
        && let Some(g) = z.arg_pnt(a, 5)
    {
        placed = true;
        pos = [pos[0] + g[0], pos[1] + g[1], pos[2] + g[2]];
    }
    if flags & 2 != 0
        && let Some(n) = z.get_node(host, a, node, false)
        && let Some(p) = host.to_world(n, pos)
    {
        placed = true;
        pos = p;
    }
    placed.then_some(pos)
}

impl Sounds {
    /// (lane snd6) CMission::Start's tail: the listener made invalid (CSnd::m_listenerIsValid,
    /// after CSnd::Open), and CMission::Open's LoadReverbs from the mission's `mission.rdr`.
    pub fn mission_begin(&mut self, mission_rdr: Option<&gamez::rdr::Value>) {
        if let Some(r) = mission_rdr {
            self.game.load_reverbs(r);
        }
        self.game.invalidate_listener();
    }

    /// (lane snd6) CTSound::Tick's play (seal_tasks.cpp): the sound by name -- sitrep makes its mode
    /// 2 -- played flat (broadcast, or the player's) as PlaySound(0, id), else at the SEAL's place as
    /// PlaySound3D(pos, 1, 0, 0, id); the headset's queue (a sound with HQ or VQ) refused.
    pub fn ai_sound(&mut self, task: (usize, usize), name: &[u8], at: Option<[f32; 3]>, id: u32, sitrep: bool, flat: bool) {
        let Some(s) = self.game.by_name(name) else { return };
        if sitrep {
            self.game.sounds[s].mode = 2;
        }
        let snd = &self.game.sounds[s];
        let queued = snd.hq || snd.vq;
        let inst = match (flat, at) {
            (false, Some(p)) if queued => {
                self.game.vocal_add(s, id, Some(p), 30.0, 1.0);
                None
            }
            (false, Some(p)) => self.game.play_3d(s, p, 1.0, 0, None, id),
            // the broadcast with no SEAL plays as PlaySound(0, 0), never queued
            (true, Some(_)) if queued => {
                self.game.vocal_add(s, id, None, 30.0, 1.0);
                None
            }
            _ => self.game.play(s, 1.0, -1, 0, None, id),
        };
        match inst {
            Some(i) => {
                self.task_insts.insert(task, i);
            }
            None => {
                self.task_insts.remove(&task);
            }
        }
    }

    /// (lane snd6) CTSound::Begin (`end` false: `m_inst` forgotten) and End (true: its voice let finish).
    pub fn ai_sound_end(&mut self, task: (usize, usize), end: bool) {
        if let Some(i) = self.task_insts.remove(&task)
            && end
        {
            self.game.terminate_on_finish(i);
        }
    }
}
