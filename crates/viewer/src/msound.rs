//! (lane snd6) The mission's sound in `--play`: the game's own sound code (`ui::sound::Sounds` over
//! `snd::game`) driven by the mission as it runs -- the walk's SOUND commands and the AI tasks' sounds
//! (handed to it by the walk: `client::mzanim::Mission::sound`), CSnd::PostTick each frame (the
//! listener the world camera, the room's reverb, the voices, the jukebox's plays, the positions'
//! tick, the music depth), the films' pause and movie sound (UIPlayMPEG's cinematic state) and the
//! mission cameras' (PlayCamera / CleanupCamera). Everything here observes the simulation: it draws
//! nothing from its stream and changes none of its state.
//!
//! `VIEW_SND_PORT=<file>`: the port's calls to compare with -- a record's `[sim] F` and `[snd]`
//! lines (socom-port `PLAT_SND_TRACE=1` with the stand-in server, PLAT_SND off: a sim record's own
//! switches) -- the commands then go to the stand-in (`snd::game::StandIn`: every result the port's)
//! and each call is compared by the record frame it falls in (frame, command, words, result); the
//! report at the end of the run. Else the live server of the viewer's sound (`VIEW_SOUND=play`,
//! `VIEW_SOUND_WAV`).
use snd::trace::Rec;

pub struct MissionSound {
    /// The port's calls by record frame, and the mission's start (its calls between the front
    /// end's dlgLoad and the first frame).
    port: Option<(Vec<(usize, Rec)>, Vec<Rec>)>,
    /// Our mission's start, compared once.
    start: Vec<Rec>,
    pub audio: Option<crate::sound::Audio>,
    /// mission.rdr's elevation (max, min).
    elevation: (f32, f32),
    films: usize,
    cams: usize,
    cleanups: usize,
    /// PlayCamera's saved music volume (`m_socom2_3b8`).
    cam_vol: Option<i32>,
    /// The jukebox's voices (its own: `None`) as this side's instances.
    jb: std::collections::HashMap<Option<(usize, usize, usize)>, usize>,
    pub frame: usize,
    prev_cam: Option<[f32; 16]>,
    /// (lane snd7) The message pop-ups' opens and closes already sounded.
    popup_opens: usize,
    popup_closes: usize,
    /// The first difference already said (frames compared so far).
    said: bool,
}

/// The differing frames the report details.
const SHOW_FRAMES: usize = 12;

fn port_calls(text: &str) -> (Vec<(usize, Rec)>, Vec<Rec>) {
    let mut out = vec![];
    let mut start = vec![];
    let mut frame: Option<usize> = None;
    let mut in_load = false;
    let mut last: Option<Rec> = None;
    for l in text.lines() {
        if let Some(r) = l.strip_prefix("[sim] F ") {
            frame = r.split(' ').next().and_then(|x| x.parse().ok());
            continue;
        }
        if l.starts_with("[ui] screen dlgLoad") {
            in_load = true;
            start.clear();
            continue;
        }
        if !l.starts_with("[snd] ") {
            continue;
        }
        let kind = l.split(' ').nth(2);
        if kind == Some("V") {
            continue;
        }
        let rs = if kind == Some("R") {
            // the line before, repeated
            let n: usize = l.split(' ').nth(3).and_then(|x| x.trim().parse().ok()).unwrap_or(0);
            let Some(r) = last.clone() else { continue };
            vec![r; n]
        } else {
            let Ok(rs) = snd::trace::parse(&format!("{l}\n")) else { continue };
            last = rs.last().cloned();
            rs
        };
        for r in rs {
            if matches!(r, Rec::Mix { .. } | Rec::Cmd { no: 54 | 56, .. }) {
                continue;
            }
            match frame {
                Some(f) => out.push((f, r)),
                None if in_load => start.push(r),
                None => {}
            }
        }
    }
    (out, start)
}

/// (lane snd7) The SEALs' footfalls since the last drain (`sim::play::Steps`), the player's (census 0) and the
/// followers' (their census places) in census order -- the scheduler's entity order, each SEAL's PrePostTick.
pub fn falls<'a>(player: &mut sim::play::Player, others: impl Iterator<Item = (usize, &'a mut sim::play::Player)>) -> Vec<sim::play::Footfall> {
    let mut v: Vec<(usize, sim::play::Footfall)> = std::mem::take(&mut player.steps.falls).into_iter().map(|f| (0, f)).collect();
    for (c, p) in others {
        v.extend(std::mem::take(&mut p.steps.falls).into_iter().map(|f| (c, f)));
    }
    v.sort_by_key(|f| f.0);
    v.into_iter().map(|f| f.1).collect()
}

impl MissionSound {
    /// The mission's sound for mission `db` when asked (`VIEW_SND_PORT`, `VIEW_SOUND`,
    /// `VIEW_SOUND_WAV`): booted as the front end leaves it (CSnd::Init, the tuners, the menus'
    /// banks), the mission's start sent (`Sounds::mission_start`) and CMission::Start's tail; handed
    /// to the walk.
    pub fn attach(iso: &std::path::Path, db: &str, mission: Option<gamez::rdr::Value>, mz: &mut client::mzanim::Mission) -> Option<MissionSound> {
        let port = std::env::var_os("VIEW_SND_PORT").map(|p| {
            let t = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("VIEW_SND_PORT {}: {e}", std::path::Path::new(&p).display()));
            port_calls(&t)
        });
        let audio = if port.is_none() { crate::sound::Audio::from_env(iso) } else { None };
        if port.is_none() && audio.is_none() {
            return None;
        }
        let mut files = iso::Iso::open(iso).ok().map(gamez::files::Files::new)?;
        let iop: Box<dyn snd::game::Iop + Send> = match &audio {
            Some(a) => Box::new(a.server.clone()),
            None => Box::new(snd::game::StandIn::default()),
        };
        let mut s = ui::sound::Sounds::new(iop, &mut files);
        s.boot();
        // the menus' frames are not run here: what their PostTicks leave set
        s.game.menus_ticked();
        s.game.logging = port.is_some();
        let from = s.game.log.len();
        s.mission_start(db);
        s.mission_begin(mission.as_ref());
        let start = s.game.log[from..].to_vec();
        s.game.log.clear();
        let mut elevation = (127.0f32, -127.0f32);
        if let Some(e) = mission.as_ref().and_then(|m| gamez::rdr::findtag(m, b"elevation")).and_then(|f| f.value()) {
            let mut v = [0f32];
            if gamez::rdr::find_real(e, b"max", &mut v) {
                elevation.0 = v[0];
            }
            if gamez::rdr::find_real(e, b"min", &mut v) {
                elevation.1 = v[0];
            }
        }
        eprintln!("[msnd] mission.rdr {}: reverbs indoor {:?} outdoor {:?}", mission.is_some(), s.game.reverbs_in, s.game.reverbs_out);
        mz.sound = Some(Box::new(s));
        eprintln!("[msnd] the mission's sound ({}): elevation {elevation:?}", if port.is_some() { "held to VIEW_SND_PORT, the stand-in server" } else { "the live server" });
        Some(MissionSound { port, start, audio, elevation, films: 0, cams: 0, cleanups: 0, cam_vol: None, jb: Default::default(), frame: 0, prev_cam: None, said: false, popup_opens: 0, popup_closes: 0 })
    }

    /// (lane snd7) The camera node as the mission's start left it (AttachTo's): what frame 0's PostTick reads.
    pub fn first_listener(&mut self, m: [f32; 16]) {
        self.prev_cam = Some(m);
    }

    /// The record frame `k` begins: the calls made from here are its.
    pub fn begin(&mut self, k: usize, mz: &mut client::mzanim::Mission) {
        self.frame = k;
        if let Some(s) = mz.sound.as_deref_mut() {
            s.game.field = k as u32;
        }
    }

    /// After the frame's walk: the mission cameras' PlayCamera / CleanupCamera (`mzfree::Film`'s
    /// counts), CSnd::PostTick (the jukebox's plays drained into it), then a film pushed by the walk
    /// (UIPlayMPEG's cinematic state: CCinematicState::Init's PauseAllSounds and WaitForCDRead, the
    /// film's movie sound opened and closed -- the port's film ends at once -- and its exit's
    /// ResumeAllSounds).
    pub fn after_walk(&mut self, mz: &mut client::mzanim::Mission, listener: [f32; 16], cam: Option<&sim::camera::Camera>, dt: f32, falls: &[sim::play::Footfall], mats: Option<&sim::material::Materials>, popups: Option<&client::popup::Popups>) {
        let Some(mut s) = mz.sound.take() else { return };
        let g = &mut s.game;
        // a message pop-up the walk opened (hudOpenPopup's OpeningSound: `Play(1, 0, 255)`, a one-shot, flat)
        if let Some(pp) = popups {
            while self.popup_opens < pp.opened.len() {
                self.popup_opens += 1;
                if let Some(snd) = pp.common.open_sound.as_deref().and_then(|n| g.by_name(n)) {
                    g.play_as(snd, true, 1.0, -1, 0, None, 255);
                }
            }
        }
        // the SEALs' footfalls (HandleFootfallSound, PrePostTick's: before PostTick): the material's sound for the
        // gait, played flat for the player looking through its own eyes, else at the foot (PlaySound3D, the
        // listener the last PostTick's)
        // LANE SWITCH (snd7, delete): MSND_FALL_LISTENER=cur|prev the listener the falls hear
        let alt = std::env::var("MSND_FALL_LISTENER").ok();
        let saved = g.listener;
        match alt.as_deref() {
            Some("cur") => g.set_listener(Some(std::array::from_fn(|r| std::array::from_fn(|k| listener[r * 4 + k])))),
            Some("prev") => {
                if let Some(c) = self.prev_cam {
                    g.set_listener(Some(std::array::from_fn(|r| std::array::from_fn(|k| c[r * 4 + k]))));
                }
            }
            _ => {}
        }
        if let Some(m) = mats {
            for f in falls {
                if f.material >= m.list.len() {
                    continue;
                }
                let Some(snd) = m.ex(f.material).sounds[f.gait as usize].as_deref().and_then(|n| g.by_name(n)) else { continue };
                if std::env::var_os("MSND_FALL_DBG").is_some() {
                    let d = |c: &[f32; 16]| ((f.pos[0] - c[12]).powi(2) + (f.pos[1] - c[13]).powi(2) + (f.pos[2] - c[14]).powi(2)).sqrt();
                    eprintln!("[msnd] fall frame {} {f:?} snd {snd} cur {:?} d {} prev {:?} d {:?} calc {:?}", self.frame, &listener[12..15], d(&listener), self.prev_cam.map(|c| [c[12], c[13], c[14]]), self.prev_cam.map(|c| d(&c)), g.calc_vol_pan(snd, f.pos, 1.0));
                }
                if f.flat {
                    g.play(snd, 1.0, -1, 0, None, 255);
                } else {
                    g.play_3d(snd, f.pos, 1.0, 0, None, 255);
                }
            }
        }
        if alt.is_some() {
            g.set_listener(saved);
        }
        // the mission cameras
        if let Some(f) = mz.film.as_ref() {
            while self.cams < f.played.len() {
                self.cams += 1;
                // PlayCamera: EndGroupVolTemp, the music volume kept (768 at most), the camera's music
                // (the jukebox's: its events), the dialogue voices paused
                g.end_group_vol_temp();
                let v = g.get_master_volume(1);
                self.cam_vol = Some(v);
                if v > 768 {
                    g.set_master_volume(1, 768);
                }
                g.pause_mode(snd::game::MODE_DIALOG);
            }
        }
        // CSnd::PostTick
        // the camera node as PostTick (11.0) reads it: a film's camera as the walk (3.0) placed it this frame, else
        // the world camera's last tick (the frame before's: CAppCamera's tick comes after the sound's)
        let film = mz.film.as_ref().is_some_and(|f| !f.dynamics);
        let prev = self.prev_cam.replace(listener);
        let listener = if film { listener } else { prev.unwrap_or(listener) };
        let world = snd::game::World {
            listener: Some(std::array::from_fn(|r| std::array::from_fn(|k| listener[r * 4 + k]))),
            room: cam.map_or(0, |c| c.above_flag27 as i32),
            inside: cam.is_some_and(|c| c.inside) || mz.player_inside,
            elevation: self.elevation,
        };
        let events = mz.jukebox.as_mut().map(|j| j.drain_events()).unwrap_or_default();
        let jb = &mut self.jb;
        g.post_tick_world(dt, &world, &mut |g| {
            for e in &events {
                use client::jukebox::JbEvent;
                match e {
                    JbEvent::Play(k, name) => {
                        let Some(snd) = g.by_name(name.as_bytes()) else { continue };
                        if let Some(old) = jb.remove(k) {
                            g.release(old);
                        }
                        if let Some(i) = g.play_as(snd, false, 1.0, -1, 0, None, 255) {
                            jb.insert(*k, i);
                        }
                    }
                    JbEvent::Release(k) => {
                        if let Some(i) = jb.remove(k) {
                            g.release(i);
                        }
                    }
                    JbEvent::Stop(k) => {
                        if let Some(i) = jb.remove(k) {
                            g.stop(i);
                            g.release(i);
                        }
                    }
                    JbEvent::FadeOut(k) => {
                        if let Some(&i) = jb.get(k) {
                            g.fade_out(i, 2.0);
                        }
                    }
                }
            }
        });
        // the walk's calls in tasks past PostTick's priority
        for l in std::mem::take(&mut s.late) {
            match l {
                ui::sound::Late::Zanim { a, pc, place } => s.zanim_sound_placed(&mut mz.z, a, pc, Some(place)),
                ui::sound::Late::Ai { task, name, at, id, sitrep, flat } => s.ai_sound(task, &name, at, id, sitrep, flat),
            }
        }
        // HudTick's CleanupCamera (after the frame's tasks): the music volume put back, the jukebox's
        // music (its events), the dialogue voices continued
        let cleanups = mz.film.as_ref().map_or(0, |f| f.cleanups);
        while self.cleanups < cleanups {
            self.cleanups += 1;
            if let Some(v) = self.cam_vol.take() {
                s.game.set_master_volume(1, v);
            }
            s.game.resume_mode(snd::game::MODE_DIALOG);
        }
        // a film the walk pushed
        let films = mz.mpeg.as_ref().map_or(0, |m| m.films.len());
        while self.films < films {
            self.films += 1;
            s.game.pause_all();
            if s.game.max_vags != 0 && s.game.initialized {
                s.game.stop_all_streams();
            }
            s.game.headset_flush();
            s.movie_start();
            s.movie_stop();
            s.game.resume_all();
        }
        mz.sound = Some(s);
        if let Some(a) = &mut self.audio {
            a.advance(dt);
        }
    }

    /// (lane snd7) After the frame's HUD tick (hudTickScorePopup, CHUD::Tick's last call: paused frames too): a message
    /// pop-up closed plays its ClosingSound (`Play(1, 0, 255)`).
    pub fn after_hud(&mut self, mz: &mut client::mzanim::Mission, popups: Option<&client::popup::Popups>) {
        let (Some(pp), Some(s)) = (popups, mz.sound.as_deref_mut()) else { return };
        while self.popup_closes < pp.closes {
            self.popup_closes += 1;
            if let Some(snd) = pp.common.close_sound.as_deref().and_then(|n| s.game.by_name(n)) {
                s.game.play_as(snd, true, 1.0, -1, 0, None, 255);
            }
        }
    }

    /// The comparison with the port's calls (VIEW_SND_PORT), up to the frames run: the report.
    pub fn report(&mut self, mz: &client::mzanim::Mission, frames: usize, last: bool) -> Option<String> {
        let (port, pstart) = self.port.as_ref()?;
        let s = mz.sound.as_deref()?;
        let k = |fr: usize, r: &Rec| (fr, snd::game::key(r).map(|(_, n, w)| (n, w)), snd::game::result(r));
        let kk = |r: &Rec| (snd::game::key(r).map(|(_, n, w)| (n, w)), snd::game::result(r));
        let ours: Vec<(usize, &Rec)> = s.game.log.iter().filter(|r| !matches!(r, Rec::Cmd { no: 54 | 56, .. })).map(|r| (r.field() as usize, r)).collect();
        let port: Vec<&(usize, Rec)> = port.iter().filter(|(f, _)| *f < frames).collect();
        let n = port.len().max(ours.len());
        let mut eq = 0;
        let mut first = None;
        for i in 0..n {
            match (port.get(i), ours.get(i)) {
                (Some((pf, pr)), Some((of, or))) if k(*pf, pr) == k(*of, or) => eq += 1,
                _ => {
                    first = Some(i);
                    break;
                }
            }
        }
        if !last && (first.is_none() || self.said) {
            return None;
        }
        use std::fmt::Write;
        let mut t = String::new();
        let se = pstart.iter().zip(&self.start).take_while(|(a, b)| kk(a) == kk(b)).count();
        let _ = writeln!(t, "[msnd] the mission's start: {} port calls, {} ours, {se} lead equal", pstart.len(), self.start.len());
        if se < pstart.len().max(self.start.len()) {
            let _ = writeln!(t, "[msnd]   start port {:?}\n[msnd]   start rust {:?}", pstart.get(se), self.start.get(se));
        }
        let _ = writeln!(t, "[msnd] frames 0..{frames}: {} port calls, {} ours, {eq} lead equal (frame, command, words, result)", port.len(), ours.len());
        if let Some(i) = first {
            self.said = true;
            let _ = writeln!(t, "[msnd] first difference at call {i}:");
            for j in i.saturating_sub(3)..(i + 4).min(n) {
                let _ = writeln!(t, "[msnd]   {j:5} port {:?}", port.get(j).map(|(f, r)| (f, r)));
                let _ = writeln!(t, "[msnd]   {j:5} rust {:?}", ours.get(j));
            }
        }
        // MSND_DUMP=path: ours, a line a call (frame, command, words, result)
        if last && let Some(path) = std::env::var_os("MSND_DUMP") {
            let text: String = ours.iter().map(|(f, r)| format!("{f} {:?}\n", kk(r))).collect();
            let _ = std::fs::write(path, text);
        }
        // frame by frame: each frame's calls in order (their longest common run), the frames equal whole
        if last {
            let mut by: std::collections::BTreeMap<usize, (Vec<_>, Vec<_>)> = Default::default();
            for (f, r) in &port {
                by.entry(*f).or_default().0.push(kk(r));
            }
            for (f, r) in &ours {
                by.entry(*f).or_default().1.push(kk(r));
            }
            let (mut fe, mut common, mut shown) = (0usize, 0usize, 0usize);
            for (f, (p, o)) in &by {
                let mut d = vec![vec![0usize; o.len() + 1]; p.len() + 1];
                for i in (0..p.len()).rev() {
                    for j in (0..o.len()).rev() {
                        d[i][j] = if p[i] == o[j] { d[i + 1][j + 1] + 1 } else { d[i + 1][j].max(d[i][j + 1]) };
                    }
                }
                common += d[0][0];
                if p == o {
                    fe += 1;
                } else if shown < SHOW_FRAMES {
                    shown += 1;
                    let (mut i, mut j) = (0, 0);
                    let mut miss = vec![];
                    while i < p.len() || j < o.len() {
                        if i < p.len() && j < o.len() && p[i] == o[j] {
                            i += 1;
                            j += 1;
                        } else if j >= o.len() || (i < p.len() && d[i + 1][j] >= d[i][j + 1]) {
                            miss.push(format!("-port {:?}", p[i]));
                            i += 1;
                        } else {
                            miss.push(format!("+rust {:?}", o[j]));
                            j += 1;
                        }
                    }
                    let _ = writeln!(t, "[msnd] frame {f}: {} port, {} ours: {}", p.len(), o.len(), miss.iter().take(6).cloned().collect::<Vec<_>>().join("; "));
                }
            }
            let _ = writeln!(t, "[msnd] frames whole equal: {fe} of {} with calls; calls in common (per frame, in order): {common} of {} port / {} ours", by.len(), port.len(), ours.len());
        }
        let mut kinds: std::collections::BTreeMap<i32, (usize, usize)> = Default::default();
        for (_, r) in &port {
            if let Some((_, no, _)) = snd::game::key(r) {
                kinds.entry(no).or_default().0 += 1;
            }
        }
        for (_, r) in &ours {
            if let Some((_, no, _)) = snd::game::key(r) {
                kinds.entry(no).or_default().1 += 1;
            }
        }
        let _ = writeln!(t, "[msnd] by command (port/rust): {}", kinds.iter().map(|(k, (p, o))| format!("{k}:{p}/{o}")).collect::<Vec<_>>().join(" "));
        if !s.game.refused.is_empty() || s.refused > 0 {
            let _ = writeln!(t, "[msnd] refused: {:?}, SOUND commands {}", s.game.refused, s.refused);
        }
        Some(t)
    }
}
