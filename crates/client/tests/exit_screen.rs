//! (lane ai31) The stats screen after the mission (CExitState: dlgExitState.rdr under run/extzanim.zar, `CExitMenu`
//! drawn 2D only) held to cb-die-1's exit-screen leaves, and its numbers held to the port's own ratings.
//!
//! 1. `sim::sealstats::exit_stats` (func_001F21B0 and its four ratings, CCareerStats::AddMission) on the inputs the
//!    port printed at func_001F21B0's entry (`[st] X` / `S`, socom-port modules/port_trace_stats.cpp, record
//!    ai31-die-1: cb-die-1's pad and PLAT_CB_PLAYER_WEAK=1 -- which needs PLAT_CB_TRACE=1, its hook --, PLAT_ST_TRACE=1, SIM=2;
//!    its screen is cb-die-1's, frame 8853) -- every UI variable it sets against
//!    the `[st] U` lines, the career's thirteen words against `[st] C`.
//! 2. The screen: `ui::fe::Frontend::exit_from_disc` with those variables and that career (SetCareerStatsUIVars),
//!    ticked and walked by `client::front` with its packets tapped -- each frame's C2DString / C2DBitmap draws
//!    (`[hd] s r` / `[hd] b m`, port_trace_hud.cpp) against cb-die-1's, frame by frame (a frame starts at its
//!    db_back.tif). The dT: the virtual clock's field (1/60 s) by default, `EXIT_DT` to try another.
//! Records: `EXIT_LEAVES` (default ~/.cache/socom-combat/cb-die-1), `EXIT_STATS` (default
//! ~/.cache/socom-combat/ai31-die-1). Controls `EXIT_NEG=1`: m_18 2 (60 / 48 overall), the Stat* variables not set (every number leaf), Shot without
//! its other-side count.
use sim::sealstats::{self, Career, ExitIn, ObjCount, ObjCounts, SealStats, StatSeal, Stats, Var};

fn hexf(s: &str) -> f32 {
    if let Some(r) = s.strip_prefix("0x").or_else(|| s.strip_prefix("-0x")) {
        // %a
        let neg = s.starts_with('-');
        let (m, e) = r.split_once('p').unwrap();
        let (i, f) = m.split_once('.').unwrap_or((m, ""));
        let mut v = i.parse::<u64>().unwrap() as f64;
        let mut scale = 1.0 / 16.0;
        for c in f.chars() {
            v += c.to_digit(16).unwrap() as f64 * scale;
            scale /= 16.0;
        }
        let v = v * 2f64.powi(e.parse().unwrap());
        (if neg { -v } else { v }) as f32
    } else {
        s.parse().unwrap()
    }
}

fn home(p: &str) -> String {
    format!("{}/{p}", std::env::var("HOME").unwrap())
}

struct StatRec {
    input: Stats,
    counts: ObjCounts,
    timer: f32,
    m18: u8,
    alarm: Option<u16>,
    vars: Vec<(String, Var)>,
    career: [i32; 13],
}

fn stat_record(log: &str) -> Option<StatRec> {
    let mut r = StatRec {
        input: Stats::default(),
        counts: ObjCounts::default(),
        timer: 0.0,
        m18: 0,
        alarm: None,
        vars: vec![],
        career: [0; 13],
    };
    let mut player = None;
    let mut seen = false;
    for l in log.lines() {
        let w: Vec<&str> = l.split_ascii_whitespace().collect();
        match (w.first(), w.get(1)) {
            (Some(&"[st]"), Some(&"X")) => {
                seen = true;
                r.timer = hexf(w[2]);
                r.m18 = w[4].parse().unwrap();
                let oc = |k: usize| ObjCount {
                    fraction: hexf(w[6 + 3 * k]),
                    complete: w[7 + 3 * k].parse().unwrap(),
                    total: w[8 + 3 * k].parse().unwrap(),
                };
                r.counts = ObjCounts {
                    primary: oc(0),
                    secondary: oc(1),
                    third: oc(2),
                };
                let a: i32 = w[16].parse().unwrap();
                r.alarm = (a >= 0).then_some(a as u16);
                player = Some(w[18].parse::<u32>().unwrap());
            }
            (Some(&"[st]"), Some(&"S")) => {
                let mut st = SealStats::default();
                for c in 0..30 {
                    st.count[c] = w[13 + c].parse().unwrap();
                }
                st.score = w[11].parse().unwrap();
                r.input.seals.push(StatSeal {
                    id: w[3].parse().unwrap(),
                    team: u32::from_str_radix(w[5], 16).unwrap(),
                    alive: w[7] == "1",
                    health: hexf(w[9]),
                    stats: st,
                    squad19: false,
                });
            }
            (Some(&"[st]"), Some(&"U")) => {
                let (n, v) = l[7..].split_once('=').unwrap();
                let v = match v.parse::<i32>() {
                    Ok(i) if !v.starts_with(' ') => Var::Int(i),
                    _ => Var::Str(v.as_bytes().to_vec()),
                };
                r.vars.push((n.to_string(), v));
            }
            (Some(&"[st]"), Some(&"C")) => {
                for k in 0..13 {
                    r.career[k] = w[2 + k].parse().unwrap();
                }
            }
            _ => {}
        }
    }
    r.input.player = player.and_then(|p| r.input.seals.iter().position(|s| s.id == p));
    seen.then_some(r)
}

#[test]
fn exit_stats_record() {
    let dir = std::env::var("EXIT_STATS").unwrap_or_else(|_| home(".cache/socom-combat/ai31-die-1"));
    if !gamez::runlog::exists(format!("{dir}/run.log")) {
        eprintln!("no record at {dir}: skipped");
        return;
    }
    let log = String::from_utf8_lossy(&gamez::runlog::read(format!("{dir}/run.log")).unwrap()).into_owned();
    let r = stat_record(&log).expect("no [st] X line");
    let mut career = Career::default();
    let out = sealstats::exit_stats(
        // control EXIT_NEG=1: a single-player game's m_18 (2: the career taken up, the overall raised to 60)
        &ExitIn {
            stats: &r.input,
            counts: r.counts,
            timer: r.timer,
            m18: if std::env::var_os("EXIT_NEG").is_some() { 2 } else { r.m18 },
            alarm: r.alarm,
        },
        &mut career,
    );
    let mut bad = 0;
    for (n, v) in &r.vars {
        let ours = out.get(n);
        if ours != Some(v) {
            bad += 1;
            println!("{n}: ours {ours:?} record {v:?}");
        }
    }
    println!(
        "{} UI variables, {bad} differ; {} SEALs, timer {}",
        r.vars.len(),
        r.input.seals.len(),
        r.timer
    );
    assert!(r.vars.len() >= 20);
    assert_eq!(bad, 0);
    assert_eq!(career.words(), r.career, "the career's words");
}

/// A record frame's menu leaves: (string? , the words compared, a label).
type Leaves = Vec<(Vec<u32>, String)>;

fn rec_leaves(log: &str) -> Vec<Leaves> {
    let mut frames: Vec<Leaves> = vec![];
    let mut on = false;
    for l in log.lines() {
        if l.starts_with("[ui] screen") {
            on = l.contains("dlgExitState.rdr");
            continue;
        }
        if !on || !l.starts_with("[hd] ") {
            continue;
        }
        let mut it = l[5..].split_ascii_whitespace();
        let Some(kind) = it.next() else { continue };
        if !matches!(kind, "s" | "b") || !(l.starts_with("[hd] s r") || l.starts_with("[hd] b m")) {
            continue;
        }
        let Some(leaf) = ui::hud::parse(kind, &mut it, l) else {
            panic!("unparsed {l}")
        };
        let (w, label) = match leaf {
            ui::hud::Leaf::Str {
                on,
                pos,
                scale,
                color,
                text,
                ..
            } => {
                if !on {
                    continue;
                }
                let mut w = vec![0, pos[0].to_bits(), pos[1].to_bits(), scale.to_bits()];
                w.extend(color.iter().map(|c| c.to_bits()));
                w.extend(text.iter().map(|&b| b as u32));
                (w, format!("string {:?}", String::from_utf8_lossy(&text)))
            }
            ui::hud::Leaf::Bitmap {
                on,
                x,
                y,
                w: bw,
                h,
                rgb,
                texture,
                ..
            } => {
                if !on {
                    continue;
                }
                if texture.as_deref() == Some("db_back.tif") {
                    frames.push(vec![]);
                }
                let mut w = vec![1, x as u32, y as u32, bw as u32, h as u32];
                w.extend(rgb.as_flattened().iter().map(|c| c.to_bits()));
                w.extend(texture.clone().unwrap_or_default().to_ascii_lowercase().bytes().map(u32::from));
                (w, format!("bitmap {texture:?} {x} {y} {bw} {h}"))
            }
            _ => continue,
        };
        if let Some(f) = frames.last_mut() {
            f.push((w, label));
        }
    }
    frames
}

fn our_leaves(pks: &[ui::menu::Packet]) -> Leaves {
    let mut v = vec![];
    for p in pks {
        match p {
            ui::menu::Packet::Text { s, .. } | ui::menu::Packet::Tty { s, .. } => {
                let mut w = vec![0, s.posx.to_bits(), s.posy.to_bits(), s.scale.to_bits()];
                w.extend(s.color.iter().map(|c| c.to_bits()));
                w.extend(s.text.iter().map(|&b| b as u32));
                v.push((w, format!("string {:?}", String::from_utf8_lossy(&s.text))));
            }
            ui::menu::Packet::Bitmap { b, texture, .. } => {
                let mut w = vec![1, b.x as u32, b.y as u32, b.w as u32, b.h as u32];
                w.extend(b.rgb.as_flattened().iter().map(|c| c.to_bits()));
                let t = texture.clone().unwrap_or_default().to_ascii_lowercase();
                w.extend(t.iter().map(|&c| c as u32));
                v.push((
                    w,
                    format!("bitmap {:?} {} {} {} {}", String::from_utf8_lossy(&t), b.x, b.y, b.w, b.h),
                ));
            }
            ui::menu::Packet::Scissor(_) => {}
        }
    }
    v
}

#[test]
fn exit_screen_record() {
    let ldir = std::env::var("EXIT_LEAVES").unwrap_or_else(|_| home(".cache/socom-combat/cb-die-1"));
    let sdir = std::env::var("EXIT_STATS").unwrap_or_else(|_| home(".cache/socom-combat/ai31-die-1"));
    if !gamez::runlog::exists(format!("{ldir}/run.log")) || !gamez::runlog::exists(format!("{sdir}/run.log")) {
        eprintln!("no records: skipped");
        return;
    }
    let st = stat_record(&String::from_utf8_lossy(&gamez::runlog::read(format!("{sdir}/run.log")).unwrap())).expect("[st] lines");
    let rec = {
        let full = gamez::runlog::read(format!("{ldir}/run.log")).unwrap();
        // (the exit screen is the record's tail)
        let at = full
            .windows(29)
            .rposition(|w| w == b"[ui] screen dlgExitState.rdr ")
            .expect("the exit screen");
        rec_leaves(&String::from_utf8_lossy(&full[at..]))
    };
    // the virtual clock's frame: two NTSC fields (1001 / 30000 s: the fader's step, 2.847 a frame); the Init frame's
    // tick 1/60 (its first step, 1.422)
    let dt: f32 = std::env::var("EXIT_DT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1001.0 / 30000.0);
    let mut disc = oracle::disc().expect("the disc");
    let ovl = overlay::overlays(&mut disc).expect("the overlays");
    let mut pipe = client::pipeline::Pipeline::new(&ovl).unwrap();
    // EXIT_PNG=FILE: the frame EXIT_PNG_AT (default 200) drawn and written (game-derived: keep it out of the repository)
    let png = std::env::var("EXIT_PNG").ok();
    let png_at: usize = std::env::var("EXIT_PNG_AT").ok().and_then(|s| s.parse().ok()).unwrap_or(200);
    pipe.gs.rasterize = png.is_some();
    let mut front = client::front::Front::new(gamez::files::Files::new(disc), &mut pipe, &ovl).expect("the front end's state");
    // (CExitState::Init's GetStringTables()->Load("UIX"): the screen's labels)
    front.tables.load(&mut gamez::files::Files::new(oracle::disc().unwrap()), "UIX", 0);
    let mut fe = ui::fe::Frontend::exit_from_disc(&|| oracle::disc().map(gamez::files::Files::new)).expect("the front end");
    // control EXIT_NEG=1: the Stat* variables not set (func_001F21B0 not run)
    for (n, v) in st.vars.iter().filter(|_| std::env::var_os("EXIT_NEG").is_none()) {
        let val = match v {
            Var::Int(i) => ui::equip::UiValue::Int(*i),
            Var::Str(s) => ui::equip::UiValue::Str(s.clone()),
        };
        fe.s.uivars.add(n.as_bytes(), Some(val), ui::equip::UIVL_TEMPORARY);
    }
    let career = st.career;
    let c = Career {
        missions: career[0],
        avg: career[1..6].try_into().unwrap(),
        sum: career[6..13].try_into().unwrap(),
    };
    fe.s.career = Some((c.ui_strings().into_iter().map(String::into_bytes).collect(), c.kills()));
    // (cb-die-1's mission failed: the screen's MISSION FAILURE)
    fe.s.mission_success = Some(false);
    // (the menus' valves the run left: dlgSelectRank's Lieutenant -- ForGameCompleteScreen 2, the screen's "Rank:
    // Lieutenant" -- and the briefing's CurrentMission 51, its "SEEDING CHAOS"; cb-die-1 prints no valve, so these
    // are the test's inputs, read off its screen)
    for (n, v) in [(&b"ForGameCompleteScreen"[..], 2), (b"CurrentMission", 51)] {
        let i = fe.z.valve_create(n, 1);
        fe.z.set_valve(i, v);
    }
    fe.load(b"dlgExitState.rdr");
    fe.render();
    let _ = fe.tick(1.0 / 60.0, &[0; 16]);
    let mut seen = 0;
    let (mut total, mut bad, mut frames_bad, mut fader) = (0usize, 0usize, 0usize, 0usize);
    for (k, want) in rec.iter().enumerate() {
        if k > 0 {
            if let ui::fe::Outcome::Refused(r) = fe.tick(dt, &[0; 16]) {
                panic!("frame {k}: refused {r}");
            }
        }
        while seen < fe.screens.len() {
            let name = fe.screens[seen].1.clone();
            front.screen(&name, &fe.s.design, &mut pipe).unwrap();
            seen += 1;
        }
        let menu = fe.drawn_menu(&front.tables);
        front.sync_models(&menu, &fe.model_nodes);
        front.draw.tap = Some(vec![]);
        front.frame(&menu, &fe.s.design, &client::front::Live::of(&fe), true, &mut pipe);
        let ours = our_leaves(&front.draw.tap.take().unwrap());
        if let Some(path) = png.as_ref().filter(|_| k == png_at) {
            pipe.settle();
            let mut z = pipe.zvid.clone();
            z.swap(true, false);
            let r = gs::display::rect(&z.privr).expect("the display");
            let rgb = gs::display::read_rgb(&pipe.gs.mem, &r);
            let mut e = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path).unwrap()), r.w, r.h);
            e.set_color(png::ColorType::Rgb);
            e.write_header().unwrap().write_image_data(&rgb).unwrap();
            println!("wrote {path}");
        }
        let n = want.len().max(ours.len());
        let mut fb = 0;
        for i in 0..n {
            let (a, b) = (ours.get(i), want.get(i));
            // the fader's alpha while it fades: the frame's dT is the virtual clock's two fields plus a microsecond per
            // clock read (socom-port stubs.c; hw.c's T0 counts it), which the record does not print: the drift grows ~5e-5 a frame, 2e-3 by the fade's end -- within 1e-2, counted apart
            let near = match (a, b) {
                (Some(x), Some(y)) if x.0[0] == 1 && y.0[0] == 1 && x.0.len() == y.0.len() => {
                    x.0.iter()
                        .zip(&y.0)
                        .enumerate()
                        .all(|(j, (p, q))| p == q || ((5..13).contains(&j) && (f32::from_bits(*p) - f32::from_bits(*q)).abs() < 1e-2))
                }
                _ => false,
            };
            if near && a.map(|x| &x.0) != b.map(|x| &x.0) {
                fader += 1;
                continue;
            }
            if a.map(|x| &x.0) != b.map(|x| &x.0) {
                fb += 1;
                if frames_bad < 3 && fb <= 4 {
                    println!(
                        "frame {k} leaf {i}: ours {:?} record {:?}",
                        a.map(|x| (&x.1, &x.0)),
                        b.map(|x| (&x.1, &x.0))
                    );
                }
            }
        }
        total += n;
        bad += fb;
        frames_bad += (fb > 0) as usize;
    }
    println!(
        "{} frames, {total} leaves, {bad} differ, {frames_bad} frames differ; {fader} fader alphas within 1e-2",
        rec.len()
    );
    assert!(rec.len() > 500);
    assert_eq!(bad, 0);
}

/// The record's `[st] E` events replayed through `sim::sealstats` from zeroed counters (each SEAL as the X/S lines
/// list it) -- every counter and score against the `[st] S` lines at func_001F21B0's entry. The 0x20 counter
/// (seal_ai.cpp's `m_count[16] += 2 / 3`, a direct write with no call) and the kit's round tallies are taken from
/// the record and said. Control EXIT_NEG=1: Shot without its other-side count (the player's 0x0a).
#[test]
fn stat_events_record() {
    let dir = std::env::var("EXIT_STATS").unwrap_or_else(|_| home(".cache/socom-combat/ai31-die-1"));
    if !gamez::runlog::exists(format!("{dir}/run.log")) {
        eprintln!("no record at {dir}: skipped");
        return;
    }
    let log = String::from_utf8_lossy(&gamez::runlog::read(format!("{dir}/run.log")).unwrap()).into_owned();
    let r = stat_record(&log).expect("no [st] X line");
    let mut st = r.input.clone();
    for s in &mut st.seals {
        s.stats = SealStats::default();
    }
    let ix = |st: &Stats, id: &str| -> usize {
        let id: u32 = id.parse().unwrap();
        st.seals
            .iter()
            .position(|s| s.id == id)
            .unwrap_or_else(|| panic!("SEAL {id} not in the list"))
    };
    let mut n = 0;
    let neg = std::env::var_os("EXIT_NEG").is_some();
    for l in log.lines().filter(|l| l.starts_with("[st] E ")) {
        let w: Vec<&str> = l.split_ascii_whitespace().collect();
        n += 1;
        let o = ix(&st, w[3]);
        match w[2] {
            "Shot" => {
                if neg {
                    st.seals[o].stats.count[4] += 1;
                } else {
                    st.shot(o)
                }
            }
            "Hit" => {
                let (a, b) = (st.seals[ix(&st, w[4])].team, st.seals[ix(&st, w[5])].team);
                st.seals[o].stats.hit(a, b)
            }
            "WasHit" => st.seals[o].stats.was_hit(),
            "Kill" => st.kill(o),
            "Death" => st.death(o),
            "HeadShot" => st.seals[o].stats.head_shot(),
            "Seen" => st.seals[o].stats.times_seen(w[5].parse().unwrap()),
            "A2" => st.seals[o].stats.count[17] += w[5].parse::<u16>().unwrap(),
            "C2" => st.seals[o].stats.count[18] += w[5].parse::<u16>().unwrap(),
            "D3" | "DC" | "DT" => {
                let s = &mut st.seals[o].stats;
                s.count[match w[2] {
                    "D3" => 12,
                    "DC" => 10,
                    _ => 11,
                }] += 1;
                s.score -= 2;
            }
            e => panic!("event {e}"),
        }
    }
    let mut bad = 0;
    for (a, b) in st.seals.iter_mut().zip(&r.input.seals) {
        // untraced: 0x20 (a direct write) and CZKit::Fire's tallies 0x2a / 0x2e / 0x30 (IncrGrenadesUsed /
        // IncrPrimaryRoundsFired / IncrSecondaryRoundsFired, not hooked) -- each said, taken from the record; the
        // rounds' must equal the Shot events here (one projectile a fire)
        for (k, what) in [(16, "0x20 (the direct write)"), (21, "0x2a"), (23, "0x2e"), (24, "0x30")] {
            if a.stats.count[k] != b.stats.count[k] {
                println!("SEAL {}: {what} {} from the record", b.id, b.stats.count[k]);
                a.stats.count[k] = b.stats.count[k];
            }
        }
        assert_eq!(
            b.stats.count[23] + b.stats.count[24] + b.stats.count[21],
            b.stats.count[4],
            "SEAL {}: rounds vs shots",
            b.id
        );
        if a.stats.count != b.stats.count || a.stats.score != b.stats.score {
            bad += 1;
            println!(
                "SEAL {}: ours {:?} {} record {:?} {}",
                b.id, a.stats.count, a.stats.score, b.stats.count, b.stats.score
            );
        }
    }
    println!("{n} events, {} SEALs, {bad} differ", st.seals.len());
    assert!(n > 0);
    assert_eq!(bad, 0);
}
