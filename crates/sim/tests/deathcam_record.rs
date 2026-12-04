//! Lane combat5: the death camera's state machine (`sim::deathcam`: CAppCamera::UpdateDeathCamState offline) held to
//! the port's record of the player's death, cb-die-1 (socom-port branch combat: test/sim_combat_die.pad with
//! `PLAT_CB_PLAYER_WEAK=1` -- the player's armour zeroed and its health halved at its first hit, NOT the game, so
//! walker 6's pistol kills it; `[cb] Dc` UpdateDeathCamState's entry and return, port_trace_cam.cpp). SOCOM_CB_DIE
//! overrides. From the first entry on, each return must follow from ours: every field (the state, the time, the
//! timer, the flash counter, the fades, the rumble's eight, the control and the killed and killer ids) bit for bit,
//! the inputs (the followed SEAL and its state, the killer as state 1 found it) the record's.
//! Negative controls: the timer not run down, the flash's held half left out.

mod common;

use sim::deathcam::{DcIn, DeathCam, DeathK};

fn hexf(s: &str) -> f32 {
    sim::record::hexf(s).unwrap()
}

fn parse(t: &[&str]) -> (DeathCam, Option<u32>, i32, f32) {
    let at = |tag: &str| t.iter().position(|x| *x == tag).unwrap() + 1;
    let id = |s: &str| s.parse::<i32>().ok().filter(|&v| v >= 0).map(|v| v as u32);
    let fd = at("fd");
    let rb = at("rb");
    let bc = at("bc");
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

#[derive(Clone, Copy, PartialEq)]
enum Ctl {
    None,
    NoRunDown,
    NoHeldHalf,
}

fn key(c: &DeathCam) -> String {
    format!(
        "st {} t {:08x} tm {:08x} fc {} fd {:08x} {:08x} {:08x} rb {:08x} {:08x} {} {:08x} {:08x} {:08x} {:08x} {:08x} al {} kd {:?} kr {:?}",
        c.state,
        c.time.to_bits(),
        c.timer.to_bits(),
        c.flashcounter,
        c.fade_out.to_bits(),
        c.faded.to_bits(),
        c.fade_in.to_bits(),
        c.next_rumble_time.to_bits(),
        c.next_rumble_time_scaler.to_bits(),
        c.rumble_counter,
        c.rumble_timer.to_bits(),
        c.rumble_time.to_bits(),
        c.rumble_time_scaler.to_bits(),
        c.rumble_power.to_bits(),
        c.rumble_power_scaler.to_bits(),
        c.allow_control as u8,
        c.killed,
        c.killer
    )
}

fn run(lines: &[(DeathCam, Option<u32>, i32, f32, DeathCam)], k: &DeathK, ctl: Ctl, verbose: bool) -> (usize, Vec<String>, Vec<sim::deathcam::Ev>) {
    let mut ours = lines[0].0.clone();
    let mut same = 0;
    let mut states = vec![];
    let mut evs = vec![];
    for (n, (before, bc, bc_state, dt, after)) in lines.iter().enumerate() {
        // past the end fade (FadeToEndMission, the control taken away) the exit screen's tick sets the state again
        // (SetDeathState(1)) and the stick's state 7 follows: not written -- the run ends there
        if n > 0 && !ours.allow_control && before.state == 1 && before.time == 0.0 && ours.state == 6 {
            if verbose {
                println!("  line {n}: after the end fade, SetDeathState(1) again (then state {}): the run ends", after.state);
            }
            break;
        }
        if n > 0 && key(&ours) != key(before) {
            if verbose {
                println!("  line {n}: entry differs\n    ours {}\n    rec  {}", key(&ours), key(before));
            }
            break;
        }
        // state 1 reads the killed SEAL's m_lastHitBy: the record's answer (the return's killer)
        let i = DcIn { bc: *bc, bc_state: *bc_state, last_hit_by: after.killer, controller: true, stick: [0.0; 2], fwdlook_x: 0.0, online: false, bc_is_player: true };
        let mut c = ours.clone();
        let t0 = c.timer;
        match c.update(k, &i, *dt) {
            Ok(e) => evs.extend(e),
            Err(e) => {
                println!("  line {n}: refused {e}");
                break;
            }
        }
        match ctl {
            Ctl::NoRunDown if t0 > 0.0 && c.timer == t0 - dt => c.timer = t0,
            Ctl::NoHeldHalf if c.flashcounter == ours.flashcounter + 1 && c.timer == c.fade_out + 0.5 * c.faded => c.timer = c.fade_out,
            _ => {}
        }
        if key(&c) != key(after) {
            if verbose {
                println!("  line {n}: return differs\n    ours {}\n    rec  {}", key(&c), key(after));
            }
            break;
        }
        if states.last() != Some(&format!("{}", c.state)) {
            states.push(format!("{}", c.state));
        }
        ours = c;
        same += 1;
    }
    (same, states, evs)
}

#[test]
fn deathcam_record() {
    let rec = std::env::var("SOCOM_CB_DIE").unwrap_or_else(|_| format!("{}/.cache/socom-combat/cb-die-1", std::env::var("HOME").unwrap()));
    let log = format!("{rec}/run.log");
    common::require_records("deathcam_record", &rec);
    if !gamez::runlog::exists(&log) {
        return;
    }
    let r = gamez::runlog::open(&log).expect("the record");
    let mut lines = vec![];
    let mut pending: Option<(DeathCam, Option<u32>, i32, f32)> = None;
    use std::io::BufRead;
    for l in r.split(b'\n') {
        let l = l.unwrap();
        if !l.starts_with(b"[cb] Dc ") {
            continue;
        }
        let l = String::from_utf8_lossy(&l);
        let t: Vec<&str> = l.split_whitespace().collect();
        let p = parse(&t);
        if t[2] == "b" {
            pending = Some(p);
        } else {
            let (b, bc, st, dt) = pending.take().expect("an entry before the return");
            lines.push((b, bc, st, dt, p.0));
        }
    }
    let Some(mut d) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let ovl = overlay::overlays_cached(&mut d, overlay::cache_dir().as_deref()).expect("the overlays");
    let k = DeathK::read(&|a| ovl.ftscore.at(a, 4).map(|b| f32::from_le_bytes(b.try_into().unwrap()))).expect("the statics");
    println!("statics {k:?}; {} UpdateDeathCamState calls", lines.len());
    assert!(!lines.is_empty(), "no [cb] Dc line: the record has no death camera");
    let (same, states, evs) = run(&lines, &k, Ctl::None, true);
    println!("UpdateDeathCamState: {same} of {} returns bit for bit; states {states:?}", lines.len());
    let mut kinds: Vec<String> = evs.iter().map(|e| format!("{e:?}")).collect();
    kinds.dedup();
    println!("  effects in order: {kinds:?}");
    for (ctl, name) in [(Ctl::NoRunDown, "the timer not run down"), (Ctl::NoHeldHalf, "the flash's held half left out")] {
        let (s, _, _) = run(&lines, &k, ctl, false);
        println!("  control ({name}): {s} of {}", lines.len());
        assert!(s < lines.len(), "the control ({name}) must break a line");
    }
    // every call to the end fade's and past it while the death camera ran
    let end = lines.iter().skip(1).position(|l| l.0.state == 1 && l.0.time == 0.0 && !l.0.allow_control).map_or(lines.len(), |p| p + 1);
    assert_eq!(same, end, "the death camera differs from the record");
    assert!(evs.iter().any(|e| matches!(e, sim::deathcam::Ev::FadeToEndMission(_))), "the end fade");
}
