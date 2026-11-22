//! Lane ai21: FireWhenReady's aim on the AI body -- func_0060FA90's `SetAimPointW(m_aimPointW, NULL, false)`
//! (`sim::aim::Aim::ai_aim_at`: UpdateAimDir from the body's place, turn and m_curr_aimpos, CalcAimGoal in the stance's
//! limits) and func_0060F9B0's dot (`Aim::dot`, func_005DEE90) -- held to the port's records ai17-die-1 / ai17-shoot-1
//! (see aiattack_record.rs's header for how they were made).
//!
//! For every `[ai] <id> Fr` line where FireWhenReady reaches the aim (the facing passed or not asked, CanFire, the
//! line of fire under 0x800000, flag 0x400000 without 0x100000): the body as its last `[ai] <id> a..e` line left it
//! (pos, quat, state, the `ws` group's m_curr_aimpt / m_curr_aimpos) and the Fr line's own m_aimPointW and m_aim_dir
//! (`am`, which SetAimPointW does not move) give **the goal after bit for bit** (`ag`), the point valid after (`apv`),
//! **the dot after** (`ad` = am . ag) and then **the whole answer** of `sim::aifire::fire_when_ready` with
//! SetAimPointW's answer ours (no longer fed from the record: aiattack_record's `aim_fed`).
//!
//! Negative controls (AIAIM_NEG): 1 the body's turn not undone (the goal in the world's frame), 2 the aim point's own
//! x and z kept (`aim::set_control(1)`), 3 m_curr_aimpos ignored (the aim from the body's feet).
mod common;

use sim::aifire::{FireParams, ReadyIn};
use std::collections::HashMap;
use std::io::BufRead;

fn recs() -> String {
    let h = std::env::var("HOME").unwrap();
    std::env::var("SOCOM_AIAIM_RECS")
        .unwrap_or_else(|_| format!("{h}/.cache/socom-combat/ai17-die-1:{h}/.cache/socom-combat/ai17-shoot-1"))
}

fn hexf(s: &str) -> f32 {
    sim::record::hexf(s).unwrap_or_else(|| panic!("hex float {s}"))
}

fn after<'a>(t: &'a [&'a str], tag: &str) -> &'a [&'a str] {
    let i = t.iter().position(|w| *w == tag).unwrap_or_else(|| panic!("no {tag} in {t:?}"));
    &t[i + 1..]
}

fn p3(t: &[&str]) -> [f32; 3] {
    [hexf(t[0]), hexf(t[1]), hexf(t[2])]
}

#[derive(Clone, Copy)]
struct BodyAt {
    pos: [f32; 3],
    vel_m: [f32; 3],
    quat: [f32; 4],
    state: i32,
    aimpt: bool,
    aimpos: [f32; 3],
}

#[derive(Default, Debug)]
struct Count {
    fr: usize,
    asked: usize,
    goal_same: usize,
    valid_same: usize,
    dot_same: usize,
    ans_same: usize,
    no_body: usize,
    refused: usize,
    not_ok: usize,
    first_bad: Vec<String>,
}

fn run(log: &str, lim: &sim::aim::Limits, vu0: &mut sim::body::Vu0, neg: u32) -> Count {
    let mut c = Count::default();
    let mut bodies: HashMap<u32, BodyAt> = HashMap::new();
    let f = gamez::runlog::open(log).expect("the record");
    sim::aim::set_control(if neg == 2 { 1 } else { 0 });
    for (ln, l) in f.split(b'\n').map_while(Result::ok).enumerate() {
        let l = String::from_utf8_lossy(&l);
        let Some(r) = l.strip_prefix("[ai] ") else { continue };
        let t: Vec<&str> = r.split_whitespace().collect();
        if t.len() < 3 {
            continue;
        }
        let Ok(id) = t[0].parse::<u32>() else { continue };
        match t[1] {
            "a" | "b" | "c" | "d" | "e" if t[2] == "pos" => {
                let q = after(&t, "quat");
                let w = after(&t, "ws");
                bodies.insert(
                    id,
                    BodyAt {
                        pos: p3(after(&t, "pos")),
                        vel_m: p3(after(&t, "velM")),
                        quat: [hexf(q[0]), hexf(q[1]), hexf(q[2]), hexf(q[3])],
                        state: after(&t, "st")[0].parse().unwrap(),
                        aimpt: w[0] == "1",
                        aimpos: p3(&w[3..6]),
                    },
                );
            }
            "Fr" => {
                c.fr += 1;
                let dt = hexf(t[2]);
                let flags = u32::from_str_radix(after(&t, "fl")[0], 16).unwrap();
                let out = after(&t, "->");
                let fz = hexf(after(&t, "fz")[0]);
                let cf = after(&t, "cf")[0] == "1";
                let lf = after(&t, "lf")[0] == "1";
                // FireWhenReady's way to func_0060FA90
                if flags & 0x2000000 != 0 && fz < 0.92 || !(cf && (flags & 0x800000 == 0 || lf)) || flags & 0x100000 != 0 || flags & 0x400000 == 0 {
                    continue;
                }
                c.asked += 1;
                let Some(b) = bodies.get(&id).copied() else {
                    c.no_body += 1;
                    continue;
                };
                let ap = p3(after(&t, "ap"));
                let am = p3(after(out, "am"));
                let ag = p3(after(out, "ag"));
                let ad = hexf(after(out, "ad")[0]);
                let apv = after(out, "apv")[0] == "1";
                let body = sim::aim::Body {
                    pos_w: b.pos,
                    quat: if neg == 1 { [0.0, 0.0, 0.0, 1.0] } else { b.quat },
                    state: b.state,
                    base_state: -1,
                    vel_m: b.vel_m,
                    cam_z: None,
                    ground: None,
                };
                if b.state == 3 {
                    c.refused += 1;
                    continue;
                }
                let mut aim = sim::aim::Aim { dir: am, goal: [0.0, 0.0, -1.0], aimpt: b.aimpt, aimpos: if neg == 3 { [0.0; 3] } else { b.aimpos }, ..Default::default() };
                let ok = match aim.ai_aim_at(vu0, lim, &body, Some(ap)) {
                    Ok(v) => v,
                    Err(e) => {
                        c.refused += 1;
                        if c.first_bad.len() < 12 {
                            c.first_bad.push(format!("line {ln}: SEAL {id} refused: {e}"));
                        }
                        continue;
                    }
                };
                if !ok {
                    c.not_ok += 1;
                }
                let goal_same = aim.goal.map(f32::to_bits) == ag.map(f32::to_bits);
                c.goal_same += goal_same as usize;
                c.valid_same += (aim.point_valid == apv) as usize;
                let dot = aim.dot();
                c.dot_same += (dot.to_bits() == ad.to_bits()) as usize;
                // the whole answer, SetAimPointW's ours and the dot ours
                let mut p = FireParams { flags, timeout: hexf(after(&t, "to")[0]), delay: hexf(after(&t, "dl")[0]), ..Default::default() };
                let i = ReadyIn { facing_dot: fz, can_fire: cf, line_of_fire: lf, aim_set: ok, aim_dot: dot, weapon_state: after(out, "ws")[0].parse().unwrap() };
                let a = sim::aifire::fire_when_ready(&mut p, &i, dt);
                let ans = out[0] == "1";
                let same = a == ans
                    && p.flags == u32::from_str_radix(after(out, "fl")[0], 16).unwrap()
                    && p.timeout.to_bits() == hexf(after(out, "to")[0]).to_bits()
                    && p.delay.to_bits() == hexf(after(out, "dl")[0]).to_bits();
                c.ans_same += same as usize;
                if !(goal_same && same && dot.to_bits() == ad.to_bits()) && c.first_bad.len() < 12 {
                    c.first_bad.push(format!(
                        "line {ln}: SEAL {id} st {}: goal ours {:?} ok {ok} the record's {ag:?}; dot ours {dot:e} the record's {ad:e}; answer ours {a} the record's {ans}",
                        b.state, aim.goal
                    ));
                }
            }
            _ => {}
        }
    }
    sim::aim::set_control(0);
    c
}

#[test]
fn ai_aim_record() {
    let recs = recs();
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    common::require_records("aiaim_record", &recs);
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb"));
    let mut files = gamez::files::Files::new(disc);
    files.mount(game.as_deref()).expect("the package");
    let dy = gamez::chars::read_rdr(&mut files, b"dynamics.rdr").expect("dynamics.rdr");
    let lim = sim::aim::Limits::read(&dy);
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
    let neg: u32 = std::env::var("AIAIM_NEG").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
    let mut broke = false;
    for d in recs.split(':') {
        let log = format!("{d}/run.log");
        if !gamez::runlog::exists(&log) {
            println!("SKIP: {log}");
            continue;
        }
        let c = run(&log, &lim, &mut vu0, neg);
        println!(
            "{d}: Fr {}, func_0060FA90 asked {} (no body {}, refused {}, no goal {}): the goal {}/{}, valid {}/{}, the dot {}/{}, the answer {}/{}",
            c.fr, c.asked, c.no_body, c.refused, c.not_ok, c.goal_same, c.asked, c.valid_same, c.asked, c.dot_same, c.asked, c.ans_same, c.asked
        );
        for b in &c.first_bad {
            println!("  {b}");
        }
        if neg == 0 {
            assert!(c.asked > 0, "{d}: no Fr line reaching the aim");
            assert_eq!(c.no_body + c.refused, 0, "{d}: bodies missing or refused");
            assert_eq!(c.goal_same, c.asked, "{d}: the goal");
            assert_eq!(c.valid_same, c.asked, "{d}: the point valid");
            assert_eq!(c.dot_same, c.asked, "{d}: the dot");
            assert_eq!(c.ans_same, c.asked, "{d}: the answer");
        } else {
            broke |= c.goal_same < c.asked || c.ans_same < c.asked;
        }
    }
    assert!(neg == 0 || broke, "negative control {neg} broke nothing");
}
