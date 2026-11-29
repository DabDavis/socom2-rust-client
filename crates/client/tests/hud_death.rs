//! Lane ai31: the HUD on the player's death (`client::huddeath`, `Hud::dead_tick` / `flash` / `tick_flashes`) held to
//! the port's record of it, cb-die-1 (`SOCOM_CB_DIE` overrides): from the frame the owner's `m_socom2_e1_4` drops
//! (`[hd] T n 1 0`) to the exit screen, every frame's letterbox bars (CHUD's m_letterbox, the record's objects
//! 0x1a100 / 0x1a180 -- the host's layout), the six piggyback lines (m_piggyback_text, 0x19d38 + 0x98 i) and the
//! flashes (the heap's full-screen untextured bitmaps, in m_FlashFXVector's order) leaf for leaf.
//!
//! The inputs are the game's, not the record's leaves: each frame's dT is the `[sim] F` line's printed before its
//! `[hd] F` (the scheduler's tick precedes the HUD's in CCoreState::Tick: the first flash's alpha, 640 dT, settles
//! it); the flashes are this side's death camera's (`sim::deathcam` run from the first `[cb] Dc` entry, each
//! return held to the record's -- deathcam_record's -- its Flash events handed to CHUD::Flash between the frames
//! the record has them between); "KILLED BY" is HudC's string 0xec4f; the name the killer's display name -- the
//! killer's entity id (`kr`) less 2 indexes vehicles.rdr's entries (LoadVehicles makes the player, id 2, then each
//! entry: CEntity's nextEntityId). Negative controls: the owner-died arm left out (the clock never starts: the
//! lines keep Load's alpha), the flashes ticked with the next frame's dT.

use client::hud::Hud;
use sim::deathcam::{DcIn, DeathCam, DeathK, Ev};
use std::collections::BTreeMap;
use std::io::BufRead;
use ui::hud::Leaf;

fn hexf(s: &str) -> f32 {
    sim::record::hexf(s).unwrap()
}

/// The fields a leaf's packet is built from (hud_record's `same`).
fn same(a: &Leaf, b: &Leaf) -> Result<(), String> {
    const F: u32 = 0x4C;
    let bits = |x: &[f32]| x.iter().map(|f| f.to_bits()).collect::<Vec<_>>();
    match (a, b) {
        (
            Leaf::Bitmap {
                on,
                flags,
                x,
                y,
                w,
                h,
                prim,
                rgb,
                uv,
                texture,
                ..
            },
            Leaf::Bitmap {
                on: on2,
                flags: f2,
                x: x2,
                y: y2,
                w: w2,
                h: h2,
                prim: p2,
                rgb: r2,
                uv: u2,
                texture: t2,
                ..
            },
        ) => {
            let l = (
                *on,
                flags & F,
                x,
                y,
                w,
                h,
                prim,
                bits(rgb.as_flattened()),
                bits(uv.as_flattened()),
                texture,
            );
            let r = (
                *on2,
                f2 & F,
                x2,
                y2,
                w2,
                h2,
                p2,
                bits(r2.as_flattened()),
                bits(u2.as_flattened()),
                t2,
            );
            if !*on && !*on2 {
                return Ok(());
            }
            if l != r {
                Err(format!("bitmap ours {l:?} record {r:?}"))
            } else {
                Ok(())
            }
        }
        (
            Leaf::Str {
                on,
                flags,
                num_chars,
                font,
                pos,
                scale,
                scale2,
                off,
                color,
                centered,
                right,
                bright,
                first_char,
                charwidth,
                text,
                ..
            },
            Leaf::Str {
                on: on2,
                flags: f2,
                num_chars: n2,
                font: fo2,
                pos: p2,
                scale: s2,
                scale2: ss2,
                off: o2,
                color: c2,
                centered: ce2,
                right: ri2,
                bright: b2,
                first_char: fc2,
                charwidth: cw2,
                text: t2,
                ..
            },
        ) => {
            if !*on && !*on2 {
                return Ok(());
            }
            let l = format!(
                "{:?}",
                (
                    (*on, flags & F, num_chars, font, pos, [scale, scale2], off, color),
                    (
                        centered,
                        right,
                        bright,
                        first_char,
                        charwidth.to_bits(),
                        String::from_utf8_lossy(text)
                    )
                )
            );
            let r = format!(
                "{:?}",
                (
                    (*on2, f2 & F, n2, fo2, p2, [s2, ss2], o2, c2),
                    (ce2, ri2, b2, fc2, cw2.to_bits(), String::from_utf8_lossy(t2))
                )
            );
            if l != r {
                Err(format!("string ours {l} record {r}"))
            } else {
                Ok(())
            }
        }
        _ => Err(format!("kinds differ: ours {a:?} record {b:?}")),
    }
}

/// UpdateDeathCamState's record line: the state, the followed SEAL and its state, dT (deathcam_record's parse).
fn dc_parse(t: &[&str]) -> (DeathCam, Option<u32>, i32, f32) {
    let at = |tag: &str| t.iter().position(|x| *x == tag).unwrap() + 1;
    let id = |s: &str| s.parse::<i32>().ok().filter(|&v| v >= 0).map(|v| v as u32);
    let (fd, rb, bc) = (at("fd"), at("rb"), at("bc"));
    let c = DeathCam {
        state: t[at("st")].parse().unwrap(),
        time: hexf(t[at("t")]),
        timer: hexf(t[at("tm")]),
        flashcounter: t[at("fc")].parse().unwrap(),
        fade_out: hexf(t[fd]),
        faded: hexf(t[fd + 1]),
        fade_in: hexf(t[fd + 2]),
        next_rumble_time: hexf(t[rb]),
        next_rumble_time_scaler: hexf(t[rb + 1]),
        rumble_counter: t[rb + 2].parse().unwrap(),
        rumble_timer: hexf(t[rb + 3]),
        rumble_time: hexf(t[rb + 4]),
        rumble_time_scaler: hexf(t[rb + 5]),
        rumble_power: hexf(t[rb + 6]),
        rumble_power_scaler: hexf(t[rb + 7]),
        allow_control: t[at("al")] == "1",
        auto: t[at("au")] == "1",
        killed: id(t[at("kd")]),
        killer: id(t[at("kr")]),
        delta_rot: 0.0,
        delta_aim: 0.0,
    };
    (c, id(t[bc]), t[bc + 1].parse().unwrap(), hexf(t[at("dT")]))
}

/// One HUD frame of the record from the death on.
#[derive(Default)]
struct Frame {
    /// the `[sim] F` dT printed before its `[hd] F` (and the one after, the control's)
    dt: f32,
    dt_next: Option<f32>,
    /// `[hd] T`: data_00408F08 before and after (port_trace_hud.cpp: the HUD owner's m_socom2_e1_4 as CHUD::Tick
    /// leaves it)
    alive: Option<(bool, bool)>,
    /// CHUD::Off from SetupSpectatingText's call (`[hd] N n 0`)
    offs: usize,
    /// our death camera's Flash and Follow events since the last frame's leaves
    flashes: Vec<Ev>,
    leaves: Vec<((u8, u64), Leaf)>,
}

struct Rec {
    frames: BTreeMap<u32, Frame>,
    killer: Option<u32>,
    dc_lines: usize,
    dc_same: usize,
    /// the first HUD frame after our death camera stopped (past the end fade: the exit screen's SetDeathState(1)
    /// and state 7, not written -- deathcam_record stops there too)
    dc_stop: Option<u32>,
    /// the HUD frame before which the end fade's task called EndMission (ours)
    end_mission: Option<u32>,
    /// the HUD frame the record's exit screen (`[ui] screen dlgExitState.rdr (frame F)`, F the `[hd] F` line's
    /// field) came up on
    exit_screen: Option<u32>,
}

fn read(path: &str, k: &DeathK, from: u32, to: u32) -> Rec {
    let r = gamez::runlog::open(path).expect("the record");
    let mut frames: BTreeMap<u32, Frame> = BTreeMap::new();
    let mut cur: Option<u32> = None;
    let mut obj = (0u8, 0u64);
    let mut last_dt = 0.0f32;
    let mut pending: Vec<Ev> = vec![];
    let mut dc: Option<DeathCam> = None;
    let mut entry: Option<(DeathCam, Option<u32>, i32, f32)> = None;
    let (mut dc_lines, mut dc_same, mut dc_ok) = (0, 0, true);
    let mut killer = None;
    let mut dc_stop = None;
    // CMission's end fade (the death camera's FadeToEndMission starts its task; each scheduler pass -- a `[sim] F`
    // -- ticks it)
    let mut fade = sim::endfade::EndFade::default();
    let mut end_mission = None;
    let (mut exit_field, mut exit_screen, mut fields): (Option<u32>, Option<u32>, BTreeMap<u32, u32>) = (None, None, BTreeMap::new());
    for l in r.split(b'\n') {
        let l = l.unwrap();
        if !(l.starts_with(b"[hd] ") || l.starts_with(b"[sim] F ") || l.starts_with(b"[cb] Dc ") || l.starts_with(b"[ui] screen ")) {
            continue;
        }
        let l = String::from_utf8_lossy(&l);
        if let Some(r) = l.strip_prefix("[ui] screen ") {
            if r.starts_with("dlgExitState") {
                exit_field = r.rsplit("frame ").next().and_then(|x| x.trim_end_matches(')').parse::<u32>().ok());
            }
            continue;
        }
        if let Some(r) = l.strip_prefix("[sim] F ") {
            let t: Vec<&str> = r.split_ascii_whitespace().collect();
            last_dt = hexf(t[2]);
            match fade.tick(last_dt) {
                Some(sim::endfade::Ev::Flash { a, out, faded, fade_in }) => pending.push(Ev::Flash { a, out, faded, fade_in }),
                Some(sim::endfade::Ev::EndMission) => end_mission = cur.map(|c| c + 1),
                None => {}
            }
            if let Some(f) = cur.and_then(|c| frames.get_mut(&c))
                && f.dt_next.is_none()
            {
                f.dt_next = Some(last_dt);
            }
            continue;
        }
        if let Some(r) = l.strip_prefix("[cb] Dc ") {
            let t: Vec<&str> = l.split_whitespace().collect();
            let p = dc_parse(&t);
            if r.starts_with("b ") {
                entry = Some(p);
                continue;
            }
            let (b, bc, st, dt) = entry.take().expect("an entry before the return");
            dc_lines += 1;
            killer = killer.or(p.0.killer);
            // ours from the first entry on (deathcam_record holds every return; past the end fade the exit screen's
            // SetDeathState(1) is not written: ours stops there)
            let mut c = dc.take().unwrap_or(b.clone());
            if !dc_ok || (!c.allow_control && b.state == 1 && b.time == 0.0 && c.state == 6) {
                if dc_ok {
                    dc_stop = cur.map(|c| c + 1);
                }
                dc_ok = false;
                continue;
            }
            let i = DcIn {
                bc,
                bc_state: st,
                last_hit_by: p.0.killer,
                controller: true,
                stick: [0.0; 2],
                fwdlook_x: 0.0,
            };
            match c.update(k, &i, dt) {
                Ok(evs) => {
                    for e in evs {
                        match e {
                            Ev::FadeToEndMission(t) => fade.start(t, 0),
                            Ev::Flash { .. } | Ev::Follow { .. } => pending.push(e),
                            _ => {}
                        }
                    }
                }
                Err(e) => panic!("the death camera refused: {e}"),
            }
            if format!("{:?}", (c.state, c.timer.to_bits(), c.flashcounter))
                == format!("{:?}", (p.0.state, p.0.timer.to_bits(), p.0.flashcounter))
            {
                dc_same += 1;
            } else {
                if dc_ok {
                    dc_stop = cur.map(|c| c + 1);
                }
                dc_ok = false;
            }
            dc = Some(c);
            continue;
        }
        let r = &l[5..];
        let mut it = r.split_ascii_whitespace();
        let kind = it.next().unwrap_or("");
        let num = |it: &mut std::str::SplitAsciiWhitespace| it.next().and_then(|x| x.parse::<u32>().ok());
        match kind {
            "F" => {
                let n = num(&mut it).unwrap_or(0);
                if let Some(field) = num(&mut it) {
                    fields.insert(field, n);
                }
                cur = (n >= from && n < to).then_some(n);
                if let Some(c) = cur {
                    let f = frames.entry(c).or_default();
                    f.dt = last_dt;
                    f.flashes = std::mem::take(&mut pending);
                } else {
                    pending.clear();
                }
            }
            "T" | "N" => {
                let n = num(&mut it);
                let t: Vec<&str> = it.collect();
                if let Some(f) = n.and_then(|n| frames.get_mut(&n)) {
                    if kind == "T" {
                        f.alive = Some((t[0] == "1", t[1] == "1"));
                    } else if t[0] == "0" {
                        f.offs += 1;
                    }
                }
            }
            _ => {
                // the leaves kept from the death camera's start on (the frames before: the living HUD, hud_record's)
                let Some(c) = cur.filter(|_| dc_lines > 0 || entry.is_some()) else {
                    continue;
                };
                match ui::hud::parse(kind, &mut it, &l) {
                    Some(Leaf::Obj { space, off }) => obj = (space, off),
                    Some(Leaf::Phase(_)) | None => {}
                    Some(leaf) => frames.get_mut(&c).unwrap().leaves.push((obj, leaf)),
                }
            }
        }
    }
    if let Some(f) = exit_field {
        exit_screen = fields.get(&f).copied();
    }
    Rec {
        frames,
        killer,
        dc_lines,
        dc_same,
        dc_stop,
        end_mission,
        exit_screen,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Ctl {
    None,
    NoDiedArm,
    FlashNextDt,
}

struct Out {
    frames: usize,
    compared: usize,
    differ: usize,
    flashes: usize,
    first: Vec<String>,
}

const LETTERBOX: [u64; 2] = [0x1a100, 0x1a180];
const PIGGY: u64 = 0x19d38;

fn run(rec: &Rec, mut hud: Hud, killed_by: &[u8], name: Option<&[u8]>, ctl: Ctl) -> Out {
    let mut o = Out {
        frames: 0,
        compared: 0,
        differ: 0,
        flashes: 0,
        first: vec![],
    };
    let mut dead = false;
    // GetHUDOwner: the SEAL the game camera follows (m_bc) -- the player until the death camera's Follow moves it
    let mut owner = 2u32;
    for (&n, f) in &rec.frames {
        for e in &f.flashes {
            match *e {
                Ev::Flash { a, out, faded, fade_in } => {
                    if std::env::var_os("HUD_DEBUG").is_some() {
                        println!("frame {n}: flash {a} {out} {faded} {fade_in}");
                    }
                    hud.flash(a, [0.0; 3], out, faded, fade_in)
                }
                Ev::Follow { id, .. } => {
                    if std::env::var_os("HUD_DEBUG").is_some() {
                        println!("frame {n}: the camera follows {id}");
                    }
                    owner = id;
                }
                _ => {}
            }
        }
        let Some((before, after)) = f.alive else { continue };
        // the player's own m_socom2_e1_4: down from the first drop on (the record's `after` is the HUD OWNER's flag --
        // GetHUDOwner: the SEAL the death camera follows, the killer from its state 4)
        dead |= before && !after;
        if !dead {
            // the living HUD's CHUD::Tick: its head runs the piggyback clock (CHUD::Init's 0: the mission's first ten
            // seconds), its On() arm keeps the lines off and the letterbox out
            hud.piggy.tick_clock(f.dt);
            hud.piggy.off();
            hud.letterbox.remove();
            hud.letterbox.tick(f.dt);
            continue;
        }
        // the owner-died arm: data_00408F08 up, the owner's flag down -- the death, and again when the camera comes
        // back from the killer to the player's body (the owner the player: the clock started again)
        let just = (before && !after && ctl != Ctl::NoDiedArm).then_some(owner == 2);
        // the menu state none: SetupSpectatingText's CHUD::Off on every frame (the record's N lines say it ran)
        hud.dead_tick(f.offs > 0, killed_by, name, just, f.dt);
        hud.tick_flashes(if ctl == Ctl::FlashNextDt { f.dt_next.unwrap_or(f.dt) } else { f.dt });
        let ours = hud.leaves();
        o.frames += 1;
        let mut cmp = |what: String, l: Option<&Leaf>, r: Option<&Leaf>, o: &mut Out| {
            o.compared += 1;
            let e = match (l, r) {
                (Some(l), Some(r)) => same(l, r).err(),
                (None, None) => None,
                (l, r) => Some(format!("ours {} record {}", l.is_some(), r.is_some())),
            };
            if let Some(e) = e {
                o.differ += 1;
                if o.first.len() < 8 {
                    o.first.push(format!("frame {n} {what}: {e}"));
                }
            }
        };
        let rec_of = |off: u64| f.leaves.iter().find(|(x, _)| *x == (b'h', off)).map(|(_, l)| l);
        // the letterbox: a bar's leaf while it is on (CLetterBox::Draw), as `Hud::leaves` lists it
        for (i, off) in LETTERBOX.iter().enumerate() {
            let b = &hud.letterbox.bars[i];
            let mine = b.on.then(|| b.leaf());
            assert!(
                mine.as_ref()
                    .is_none_or(|m| ours.iter().any(|l| format!("{l:?}") == format!("{m:?}")))
            );
            cmp(format!("letterbox {i}"), mine.as_ref(), rec_of(*off), &mut o);
        }
        for i in 0..6 {
            let mine = hud.piggy.lines[i].leaf(&hud.face);
            cmp(format!("piggyback {i}"), Some(&mine), rec_of(PIGGY + 0x98 * i as u64), &mut o);
        }
        // the flashes on, in order, against the heap's full-screen untextured bitmaps
        let mine: Vec<Leaf> = hud.flashes.iter().filter(|f| f.bmp.on).map(|f| f.bmp.leaf()).collect();
        let theirs: Vec<&Leaf> = f
            .leaves
            .iter()
            .filter(|(x, l)| {
                x.0 == b'a'
                    && matches!(
                        l,
                        Leaf::Bitmap {
                            texture: None,
                            w: 640,
                            h: 448,
                            ..
                        }
                    )
            })
            .map(|(_, l)| l)
            .collect();
        o.flashes += mine.len();
        for i in 0..mine.len().max(theirs.len()) {
            cmp(format!("flash {i}"), mine.get(i), theirs.get(i).copied(), &mut o);
        }
    }
    assert!(dead, "the record's owner never died");
    o
}

#[test]
fn hud_death() {
    let rec = std::env::var("SOCOM_CB_DIE").unwrap_or_else(|_| format!("{}/.cache/socom-combat/cb-die-1", std::env::var("HOME").unwrap()));
    let log = format!("{rec}/run.log");
    if !gamez::runlog::exists(&log) {
        assert_eq!(
            std::env::var("SIM_ALLOW_SKIP").as_deref(),
            Ok("1"),
            "hud_death: no {log} (SIM_ALLOW_SKIP=1 to skip)"
        );
        println!("SKIP: no {log}");
        return;
    }
    let Some(mut disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
    let k = DeathK::read(&|a| ovl.ftscore.at(a, 4).map(|b| f32::from_le_bytes(b.try_into().unwrap()))).expect("the statics");
    // the frames: the death's (found as the record runs) to the exit screen's first (the debrief's leaves)
    let r = read(&log, &k, 0, u32::MAX);
    let death = r
        .frames
        .iter()
        .find(|(_, f)| f.alive.is_some_and(|(b, a)| b && !a))
        .map(|(&n, _)| n)
        .expect("the owner's death");
    // to the exit screen (dlgExitState's frame) or our death camera's last return, whichever first
    let screen = r.exit_screen.unwrap_or(u32::MAX);
    let end = screen.min(r.dc_stop.unwrap_or(u32::MAX));
    println!(
        "the end fade's EndMission (ours): before HUD frame {:?}; the record's exit screen at {:?}",
        r.end_mission, r.exit_screen
    );
    assert!(
        r.exit_screen.is_some() && r.end_mission == r.exit_screen,
        "the end fade's EndMission on the exit screen's frame"
    );
    // the mission's HUD frames (those CHUD::Tick ran on) to the exit screen: the living ones run the clock alone
    let rec = Rec {
        frames: r.frames.into_iter().filter(|(n, f)| *n < end && f.alive.is_some()).collect(),
        ..r
    };
    println!(
        "{log}: the death at HUD frame {death}, the exit screen at {screen}, compared to {end} (our death camera's last return); {} UpdateDeathCamState returns, ours {} of them alike (state, timer, flash count)",
        rec.dc_lines, rec.dc_same
    );

    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with("/m51.zdb"))
        .expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut eng = gamez::world::Engine::new();
    let _world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
    let assets = &eng.assets;
    let size = |n: &[u8]| {
        let id = assets.find_texture(n)?;
        let t = assets.libs[(id >> 16) as usize].texdata.get((id & 0xFFFF) as usize)?;
        Some((t.width as i32, t.height as i32))
    };
    let fonts = ui::assets::RdrArchives::front_end(&mut files).read("fonts.rdr").expect("fonts.rdr");
    let font = ui::font::Font::load(&fonts, b"font_text_01", &|_| None).expect("font_text_01");
    let mut tables = ui::loc::Tables::default();
    tables.load(&mut files, "HudC", 0);
    let killed_by = tables.string(0xec4f).to_vec();
    let z = files
        .open("run/sp/m51/readerm.zar")
        .and_then(|f| gamez::zar::Zar::open(&f, 0, 1))
        .expect("readerm.zar");
    let v = z
        .root
        .find(b"vehicles.rdr")
        .and_then(|k| z.fetch(k))
        .and_then(gamez::rdr::create)
        .expect("vehicles.rdr");
    let entries = sim::mstart::read_vehicles(&v);
    let killer = rec.killer.expect("the killer's id");
    let name = entries.get((killer as usize).wrapping_sub(2)).map(|e| e.display.clone());
    println!(
        "KILLED BY: {:?}; the killer {killer}: {:?}",
        String::from_utf8_lossy(&killed_by),
        name.as_ref().map(|n| String::from_utf8_lossy(n).into_owned())
    );
    let translate = |s: &[u8]| s.to_vec();
    let hud = Hud::init(&font, "font_text_01", &size, &translate);

    let o = run(&rec, hud.clone(), &killed_by, name.as_deref(), Ctl::None);
    for d in &o.first {
        println!("{d}");
    }
    println!(
        "{} frames dead, {} leaves compared ({} flash leaves of ours), {} differ",
        o.frames, o.compared, o.flashes, o.differ
    );
    let c1 = run(&rec, hud.clone(), &killed_by, name.as_deref(), Ctl::NoDiedArm);
    let c2 = run(&rec, hud.clone(), &killed_by, name.as_deref(), Ctl::FlashNextDt);
    println!(
        "controls: the owner-died arm left out {} differ; the flashes ticked with the next frame's dT {} differ",
        c1.differ, c2.differ
    );
    assert!(o.frames > 100 && o.flashes > 0);
    assert_eq!(o.differ, 0, "the dead HUD's leaves");
    assert!(c1.differ > 0 && c2.differ > 0, "the controls must differ");
}
