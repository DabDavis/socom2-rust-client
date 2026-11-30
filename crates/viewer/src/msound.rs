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
    /// The first difference already said (frames compared so far).
    said: bool,
}

fn port_calls(text: &str) -> (Vec<(usize, Rec)>, Vec<Rec>) {
    let mut out = vec![];
    let mut start = vec![];
    let mut frame: Option<usize> = None;
    let mut in_load = false;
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
        if matches!(kind, Some("V") | Some("R")) {
            continue;
        }
        let Ok(rs) = snd::trace::parse(&format!("{l}\n")) else { continue };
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

impl MissionSound {
    /// The mission's sound for mission `db` when asked (`VIEW_SND_PORT`, `VIEW_SOUND`,
    /// `VIEW_SOUND_WAV`): booted as the front end leaves it (CSnd::Init, the tuners, the menus'
    /// banks), the mission's start sent (`Sounds::mission_start`) and CMission::Start's tail; handed
    /// to the walk.
    pub fn attach(iso: &std::path::Path, db: &str, mz: &mut client::mzanim::Mission) -> Option<MissionSound> {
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
        s.game.logging = port.is_some();
        let from = s.game.log.len();
        let mission = (|| {
            let f = files.open(&format!("run/sp/{db}/readerm.zar"))?;
            let z = gamez::zar::Zar::open(&f, 0, 1)?;
            z.root.find(b"mission.rdr").and_then(|k| z.fetch(k)).and_then(gamez::rdr::create)
        })();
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
        mz.sound = Some(Box::new(s));
        eprintln!("[msnd] the mission's sound ({}): elevation {elevation:?}", if port.is_some() { "held to VIEW_SND_PORT, the stand-in server" } else { "the live server" });
        Some(MissionSound { port, start, audio, elevation, films: 0, cams: 0, cleanups: 0, cam_vol: None, jb: Default::default(), frame: 0, said: false })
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
    pub fn after_walk(&mut self, mz: &mut client::mzanim::Mission, cam: Option<&sim::camera::Camera>, dt: f32) {
        let Some(mut s) = mz.sound.take() else { return };
        let g = &mut s.game;
        // the mission cameras
        if let Some(f) = mz.film.as_ref() {
            while self.cleanups < f.cleanups {
                self.cleanups += 1;
                // CleanupCamera: the music volume put back, the jukebox's music (its events), the
                // dialogue voices continued
                if let Some(v) = self.cam_vol.take() {
                    g.set_master_volume(1, v);
                }
                g.resume_mode(snd::game::MODE_DIALOG);
            }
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
        let world = snd::game::World {
            listener: cam.map(|c| {
                let m = c.matrix;
                std::array::from_fn(|r| std::array::from_fn(|k| m[r * 4 + k]))
            }),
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
        // a film the walk pushed
        let films = mz.mpeg.as_ref().map_or(0, |m| m.films.len());
        while self.films < films {
            self.films += 1;
            s.game.pause_all();
            if s.game.max_vags != 0 && s.game.initialized {
                s.game.stop_all_streams();
            }
            s.movie_start();
            s.movie_stop();
            s.game.resume_all();
        }
        mz.sound = Some(s);
        if let Some(a) = &mut self.audio {
            a.advance(dt);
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
        let _ = writeln!(t, "[msnd] frames 0..{frames}: {} port calls, {} ours, {eq} lead equal (frame, command, words, result)", port.len(), ours.len());
        if let Some(i) = first {
            self.said = true;
            let _ = writeln!(t, "[msnd] first difference at call {i}:");
            for j in i.saturating_sub(3)..(i + 4).min(n) {
                let _ = writeln!(t, "[msnd]   {j:5} port {:?}", port.get(j).map(|(f, r)| (f, r)));
                let _ = writeln!(t, "[msnd]   {j:5} rust {:?}", ours.get(j));
            }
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
