//! The viewer's front-end mode: the menus as `ui::fe` runs them (from the boot screen,
//! dlgIntroScreen -- the memory card prompts, the cinematics, the main menu; `$FE_START` another
//! screen, e.g. dlgMenu.rdr) and as `client::front`
//! draws them (the CMenuState::Tick frame: the backplane, the ui world with the 3D roller, the
//! foreplane, held to the port's recorded fields by `client/examples/fe_draw`). The GS is the CPU
//! model (`gs.rasterize`): the picture is GS memory's read-out of the displayed buffer.
//!
//! Input: the PS2 pad the menus read (`ui::fe::pad`). A key or a pad button down this frame is the
//! button held; `CPad`'s states are made from the last frame's (1 pressed, 2 held, 3 released).
//! Keyboard: the arrows the d-pad, Enter / X the cross, Backspace / T the triangle, C the circle,
//! S the square, F1 start. A gamepad (`crate::pad`, the kernel's evdev codes): by position --
//! south cross, east circle, west square, north triangle, start, the d-pad or the hat.
//!
//! DEPLOY (`Outcome::Deploy`, the briefing's equipment past its fade) hands its mission (`m51`, ...)
//! to the map mode.

use client::front::Front;
use client::pipeline::Pipeline;
use ui::fe::{Frontend, Outcome, Pad};

pub struct FrontEnd {
    pub fe: Frontend,
    pub front: Front,
    pub pipe: Pipeline,
    seen: usize,
    prev: [bool; 16],
    pub outcome: Outcome,
    /// Seconds run.
    pub t: f32,
    /// (lane snd5) The sound (`VIEW_SOUND=play` / `VIEW_SOUND_WAV=path`): the menus' own calls mixed.
    pub audio: Option<crate::sound::Audio>,
}

impl FrontEnd {
    /// The front end over the disc at `iso`, the first screen loaded (CMenuState::Init's frame).
    pub fn new(iso: &std::path::Path) -> Result<FrontEnd, String> {
        let start = std::env::var("FE_START").unwrap_or_else(|_| "dlgIntroScreen.rdr".into());
        Self::new_with(iso, std::env::var_os("FE_EXIT").is_some(), &start, &mut |_| {})
    }

    /// (lane ai31) The front end on `start`: the stats screen's (`exit`: CExitState::Init's archives, anims and table)
    /// or the menus'; `setup` gives it what the caller carries (the valves, the stats) before the first load.
    pub fn new_with(iso: &std::path::Path, exit: bool, start: &str, setup: &mut dyn FnMut(&mut Frontend)) -> Result<FrontEnd, String> {
        let open = || iso::Iso::open(iso).ok().map(gamez::files::Files::new);
        let mut disc = iso::Iso::open(iso).map_err(|e| format!("the disc at {}: {e}", iso.display()))?;
        let ovl = overlay::overlays(&mut disc).map_err(|e| format!("the overlays: {e}"))?;
        let mut pipe = Pipeline::new(&ovl)?;
        pipe.gs.rasterize = true;
        let mut front = Front::new(gamez::files::Files::new(disc), &mut pipe, &ovl)?;
        if exit {
            // (CExitState::Init's GetStringTables()->Load("UIX"): the stats screen's labels)
            let mut f = iso::Iso::open(iso).map(gamez::files::Files::new).map_err(|e| e.to_string())?;
            front.tables.load(&mut f, "UIX", 0);
        }
        // (lane ai31) FE_EXIT=1: the stats screen's front end (CExitState::Init's archives, anims and table)
        let mut fe = if exit { Frontend::exit_from_disc(&open) } else { Frontend::from_disc(&open) }.ok_or("the front end's data")?;
        setup(&mut fe);
        // (lane snd5) the start-up's sound (CSnd::Init, the tuners, CMenuState::Init's banks) before
        // the first screen
        let audio = crate::sound::Audio::from_env(iso);
        if let Some(a) = &audio {
            fe.s.sound = a.sounds(iso).map(Box::new);
        }
        let mut s = FrontEnd {
            fe,
            front,
            pipe,
            seen: 0,
            prev: [false; 16],
            outcome: Outcome::Continue,
            t: 0.0,
            audio,
        };
        // CMenuState::Init's frame: the screen loaded and its scripts ticked in the same frame,
        // nothing drawn and no swap (CGame::Tick runs the queued switch's Init, not the state's
        // Tick) -- the double buffer's parity then follows the port's from boot
        s.fe.load(start.as_bytes());
        s.fe.render();
        s.outcome = s.fe.tick(1.0 / 60.0, &[0; 16]);
        if let Some(a) = &mut s.audio {
            a.advance(1.0 / 60.0);
        }
        Ok(s)
    }

    /// One frame: the pad (the buttons down now), the menu's tick, the frame drawn.
    pub fn step(&mut self, dt: f32, down: [bool; 16]) -> &Outcome {
        let mut st: Pad = [0; 16];
        for i in 0..16 {
            st[i] = match (self.prev[i], down[i]) {
                (false, true) => 1,
                (true, true) => 2,
                (true, false) => 3,
                _ => 0,
            };
        }
        self.prev = down;
        if matches!(self.outcome, Outcome::Continue) {
            self.outcome = self.fe.tick(dt, &st);
            // (lane snd5) DEPLOY: the mission's start (the load state's and CMission::Open's sound)
            if let (Outcome::Deploy { mission: Some(db), .. }, Some(snd)) = (&self.outcome, &mut self.fe.s.sound) {
                snd.mission_start(&String::from_utf8_lossy(db).to_ascii_lowercase());
            }
        }
        if let Some(a) = &mut self.audio {
            a.advance(dt);
        }
        self.t += dt;
        self.draw();
        &self.outcome
    }

    /// The frame drawn again from the menu as it stands (no tick): CMenuState::Tick's drawing.
    pub fn draw(&mut self) {
        while self.seen < self.fe.screens.len() {
            let name = self.fe.screens[self.seen].1.clone();
            if let Err(e) = self.front.screen(&name, &self.fe.s.design, &mut self.pipe) {
                eprintln!("[fe] {}: {e}", String::from_utf8_lossy(&name));
            }
            eprintln!("[fe] {:7.2} s: {}", self.t, String::from_utf8_lossy(&name));
            self.seen += 1;
        }
        let menu = self.fe.drawn_menu(&self.front.tables);
        self.front.sync_models(&menu, &self.fe.model_nodes);
        self.front.frame(&menu, &self.fe.s.design, &client::front::Live::of(&self.fe), true, &mut self.pipe);
    }

    /// The displayed picture: the buffer this frame drew (the next swap shows it), as RGB.
    pub fn picture(&self) -> Option<(gs::display::DisplayRect, Vec<u8>)> {
        let mut z = self.pipe.zvid.clone();
        z.swap(true, false);
        let r = gs::display::rect(&z.privr)?;
        let rgb = gs::display::read_rgb(&self.pipe.gs.mem, &r);
        Some((r, rgb))
    }

    /// (lane ai31) The stats screen after a mission (CExitState::Init): the menus' valves carried in (theGame's are
    /// global: CurrentMission, ForGameCompleteScreen ...), func_001F21B0's UI variables and valves, the career for
    /// SetCareerStatsUIVars, the mission's success for IsMissionSuccessful.
    pub fn exit(
        iso: &std::path::Path,
        valves: &[ui::exec::Valve],
        stats: &sim::sealstats::ExitOut,
        career: &sim::sealstats::Career,
        success: bool,
    ) -> Result<FrontEnd, String> {
        Self::new_with(iso, true, "dlgExitState.rdr", &mut |fe| {
            carry_valves(fe, valves);
            for (n, v) in &stats.vars {
                let val = match v {
                    sim::sealstats::Var::Int(i) => ui::equip::UiValue::Int(*i),
                    sim::sealstats::Var::Str(s) => ui::equip::UiValue::Str(s.clone()),
                };
                fe.s.uivars.add(n.as_bytes(), Some(val), ui::equip::UIVL_TEMPORARY);
            }
            for (n, v) in &stats.valves {
                let i = fe.z.valve_create(n.as_bytes(), 1);
                fe.z.set_valve(i, *v);
            }
            fe.s.career = Some((career.ui_strings().into_iter().map(String::into_bytes).collect(), career.kills()));
            fe.s.mission_success = Some(success);
        })
    }

    pub fn screen_name(&self) -> String {
        String::from_utf8_lossy(&self.fe.s.reader).trim_end_matches(".rdr").to_string()
    }
}

/// (lane ai31) Valves carried from one front end to the next (theGame's valves outlive the states): each made if
/// missing, its value set.
pub fn carry_valves(fe: &mut Frontend, valves: &[ui::exec::Valve]) {
    for v in valves {
        let i = fe.z.valve_create(&v.name, v.ty);
        fe.z.set_valve(i, v.value as i32);
    }
}

/// A scripted run, headless: `wait SECONDS`, `tap BUTTON` (cross circle triangle square up down
/// left right start), `shot` (a PNG of the frame now); frames of 1/60 s, a tap held 12 frames (as
/// the port's fe.pad). Every PNG goes to `out` (`fe_NNNNN_<screen>.png`); one more at the end.
/// The outcome the run ended in (DEPLOY: the caller hands off to the map).
pub fn script(iso: &std::path::Path, script: &str, out: &std::path::Path) -> Result<Outcome, String> {
    script_valves(iso, script, out).map(|r| r.0)
}

/// (lane pplayer11) [`script`] and the menus' valves as it ended (theGame's: the exit screen after the
/// mission reads them).
pub fn script_valves(iso: &std::path::Path, script: &str, out: &std::path::Path) -> Result<(Outcome, Vec<ui::exec::Valve>), String> {
    let mut s = FrontEnd::new(iso)?;
    let o = run_script(&mut s, script, out, "")?;
    Ok((o, s.fe.z.valves.clone()))
}

/// (lane pplayer11) [`script`] on a front end already made -- the exit screen after a headless mission
/// (`--exit-script`), the menus it switches to.
pub fn run_script(s: &mut FrontEnd, script: &str, out: &std::path::Path, tag: &str) -> Result<Outcome, String> {
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    // the frames between shots go unrasterised (each frame clears and draws its buffer whole, and
    // the menus sample no buffer they drew: the textures' transfers are what carries over); a shot
    // draws the frame again with the rasteriser on
    s.pipe.gs.rasterize = false;
    let dt = 1.0 / 60.0;
    let mut frame = 0u32;
    let save = |s: &mut FrontEnd, frame: u32| -> Result<(), String> {
        s.pipe.gs.rasterize = true;
        // the frame drawn again into the same buffer: the redraw's swap undone first, so a shot
        // leaves the double buffer's parity as the run had it
        let z = &mut s.pipe.zvid;
        std::mem::swap(&mut z.render_buf, &mut z.display_buf);
        s.draw();
        s.pipe.gs.rasterize = false;
        if std::env::var_os("FE_DEBUG").is_some() {
            eprintln!("[fe] debug: refused {:?}; the fader {}; {} menu nodes", s.fe.z.refused, s.fe.s.fader_trans, s.fe.s.menu.nodes.len());
        }
        let (r, rgb) = s.picture().ok_or("no display")?;
        let p = out.join(format!("fe{tag}_{frame:05}_{}.png", s.screen_name()));
        let rgba: Vec<u8> = rgb.chunks(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect();
        crate::save_png(&p, r.w, r.h, &rgba)?;
        eprintln!("[fe] {:7.2} s: wrote {}", s.t, p.display());
        Ok(())
    };
    let mut words = script.split_whitespace();
    while let Some(w) = words.next() {
        let mut frames = |n: u32, b: Option<usize>, s: &mut FrontEnd| {
            for k in 0..n {
                let mut down = [false; 16];
                if let Some(b) = b
                    && k < 12
                {
                    down[b] = true;
                }
                s.step(dt, down);
                frame += 1;
                if !matches!(s.outcome, Outcome::Continue) {
                    break;
                }
            }
        };
        match w {
            "wait" => {
                let secs: f32 = words.next().and_then(|x| x.parse().ok()).ok_or("wait SECONDS")?;
                frames((secs / dt).round() as u32, None, s);
            }
            "tap" => {
                let b = words.next().and_then(button).ok_or("tap BUTTON")?;
                frames(13, Some(b), s);
            }
            "shot" => save(s, frame)?,
            x => return Err(format!("the script's {x:?}?")),
        }
        match &s.outcome {
            Outcome::Continue => {}
            Outcome::Deploy { mission, .. } => {
                eprintln!("[fe] {:7.2} s: DEPLOY {:?}", s.t, mission.as_deref().map(String::from_utf8_lossy));
                break;
            }
            o => {
                eprintln!("[fe] {:7.2} s: {o:?}", s.t);
                break;
            }
        }
    }
    save(s, frame)?;
    Ok(s.outcome.clone())
}

/// A script's button name.
pub fn button(n: &str) -> Option<usize> {
    use ui::fe::pad;
    Some(match n {
        "cross" => pad::CROSS,
        "circle" => pad::CIRCLE,
        "triangle" => pad::TRIANGLE,
        "square" => pad::SQUARE,
        "up" => pad::UP,
        "down" => pad::DOWN,
        "left" => pad::LEFT,
        "right" => pad::RIGHT,
        "start" => pad::START,
        _ => return None,
    })
}
