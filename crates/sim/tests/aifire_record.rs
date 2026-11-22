//! Lane ai16: an AI SEAL's round (`sim::aifire`) held to the port's record ai16-die-1 (cb-die-1's pad and
//! PLAT_CB_PLAYER_WEAK=1, with socom-port branch ai's `[cb] Af` / `Ap` / `Am` and `[ai] <id> Fp` lines; SOCOM_AIFIRE_RECS
//! overrides, colon-separated). Every `[cb] Am` line (CAiTarget::ModifyAimDir) must give its vector out, its noise and
//! its wide count from the `[rand]` draws before it; every `[cb] Ap` (CSealCtrlAi::PerturbAimVector) its vector in from
//! the fire frame's choice (the aim point turned into the body's frame, or m_aim_dir) and the following `[cb] Af`
//! (CZKit::Fire)'s fire position; and the Af line's direction must be the vector out turned by m_quat (VU0).
//! And every `[ai] <id> Fw` line (func_0055F0A0 hooked: its inputs at entry, its outputs) its answer, flags, look, aim
//! point (CAi::LeadTargetG under flag 2), distance and spread (the weapon's AI accuracy, the difficulty row, the Navy SEAL's
//! 1.5 -- from the AI's At lines --, GetAccuracyFactor). ai16-shoot-1 (sim_combat_shoot.pad, no WEAK) predates the Fw hook.
//! Negative controls: the wide count ignored (every shot by the accuracy), no turn back, the aim point never taken, the
//! lead dropped.
mod common;

use sim::aifire::{self, AimTarget};

fn recs() -> Vec<String> {
    let h = std::env::var("HOME").unwrap();
    std::env::var("SOCOM_AIFIRE_RECS")
        .unwrap_or_else(|_| format!("{h}/.cache/socom-combat/ai16-die-1:{h}/.cache/socom-combat/ai16-shoot-1"))
        .split(':')
        .map(str::to_string)
        .collect()
}

fn hexf(s: &str) -> f32 {
    sim::record::hexf(s).unwrap_or_else(|| panic!("hex float {s}"))
}

fn after<'a>(t: &'a [&'a str], tag: &str) -> &'a [&'a str] {
    let i = t.iter().position(|w| *w == tag).unwrap_or_else(|| panic!("no {tag}"));
    &t[i + 1..]
}

fn v3(t: &[&str]) -> [f32; 3] {
    [hexf(t[0]), hexf(t[1]), hexf(t[2])]
}

fn bits(p: [f32; 3]) -> [u32; 3] {
    p.map(f32::to_bits)
}

struct Ap {
    id: u32,
    vin: [f32; 3],
    out: [f32; 3],
    q: [f32; 4],
    apv: bool,
    st: u32,
    zm: f32,
    ap: [f32; 3],
    ad: [f32; 3],
}

#[derive(Default, Debug)]
struct Count {
    am: usize,
    am_same: usize,
    am_wide: usize,
    am_neg: usize,
    ap: usize,
    ap_in: usize,
    ap_point: usize,
    ap_neg: usize,
    af: usize,
    af_same: usize,
    af_neg: usize,
    by_id: std::collections::BTreeMap<u32, usize>,
    wo: usize,
    wo_same: usize,
    wo_neg: usize,
    wo_aim: usize,
}

#[test]
fn aifire_record() {
    let ovl = {
        let Some(mut d) = oracle::disc() else {
            println!("SKIP: no disc");
            return;
        };
        overlay::overlays_cached(&mut d, overlay::cache_dir().as_deref()).expect("the overlays")
    };
    let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("VU0");
    // func_0055F0A0's row: data_0064FE60[difficulty][0] (OVL2, eight floats a row)
    let row = |d: u32| f32::from_le_bytes(ovl.zsealetc.at(0x0064_FE60 + d * 32, 4).unwrap().try_into().unwrap());
    let mut total = Count::default();
    for dir in recs() {
        let log = format!("{dir}/run.log");
        common::require_records("aifire_record", &dir);
        if !gamez::runlog::exists(&log) {
            continue;
        }
        let r = gamez::runlog::open(&log).expect("the record");
        use std::io::BufRead;
        let mut c = Count::default();
        let mut draws: Vec<i32> = vec![];
        let mut last_am: Option<[f32; 3]> = None;
        let mut pending: Option<Ap> = None;
        let mut navy: std::collections::HashMap<u32, bool> = Default::default();
        for l in r.split(b'\n') {
            let l = l.unwrap();
            if let Some(v) = l.strip_prefix(b"[rand] ") {
                let v = String::from_utf8_lossy(v);
                let mut w = v.split_whitespace();
                w.next();
                draws.push(w.next().unwrap().parse().unwrap());
                if draws.len() > 64 {
                    draws.drain(..32);
                }
                continue;
            }
            if l.starts_with(b"[ai] ") && l.windows(4).any(|w| w == b" At ") {
                let s = String::from_utf8_lossy(&l).into_owned();
                let t: Vec<&str> = s.split_whitespace().collect();
                navy.insert(t[1].parse::<u32>().unwrap(), after(&t, "nv")[0] == "1");
                continue;
            }
            if l.starts_with(b"[ai] ") && l.windows(4).any(|w| w == b" Fw ") {
                let s = String::from_utf8_lossy(&l).into_owned();
                let t: Vec<&str> = s.split_whitespace().collect();
                let id: u32 = t[1].parse().unwrap();
                let (i, o) = t.split_at(t.iter().position(|w| *w == "->").unwrap());
                let fl = u32::from_str_radix(after(i, "fl")[0], 16).unwrap();
                let mut fpar = aifire::FireParams {
                    flags: fl,
                    target_pos: v3(after(i, "tp")),
                    target_vel: v3(after(i, "tv")),
                    ..Default::default()
                };
                if fl & 0x40C0000 != 0 {
                    continue;
                }
                let s4 = after(i, "s4")[0] == "1";
                let dif: u32 = after(i, "dif")[0].parse().unwrap();
                let Some(&nv) = navy.get(&id) else { continue };
                let si = aifire::SpreadIn {
                    weapon_acc: if s4 { 1.0 } else { hexf(after(o, "wa")[0]) },
                    row: row(dif),
                    navy: nv,
                    target_down: false,
                    acc_factor: hexf(after(i, "af")[0]),
                };
                let from = v3(after(i, "fr"));
                let fv = v3(after(i, "fv"));
                let mv = hexf(after(i, "mv")[0]);
                c.wo += 1;
                let mut a = fpar;
                let ok = aifire::work_out(&mut a, from, fv, mv, Some(&si));
                let want_ok = o[1] == "1";
                let aim_same = ok == Ok(want_ok)
                    && a.flags == u32::from_str_radix(after(o, "fl")[0], 16).unwrap()
                    && bits(a.look_dir_w) == bits(v3(after(o, "lk")))
                    && bits(a.aim_point_w) == bits(v3(after(o, "ap")))
                    && a.dist.to_bits() == hexf(after(o, "di")[0]).to_bits();
                if aim_same {
                    c.wo_aim += 1;
                }
                let same = aim_same && a.spread.to_bits() == hexf(after(o, "sp")[0]).to_bits();
                if same {
                    c.wo_same += 1;
                } else if c.wo - c.wo_same <= 5 {
                    println!("work_out differs: {ok:?} {:x} {:?} {:?} {} {} | {s}", a.flags, a.look_dir_w, a.aim_point_w, a.dist, a.spread);
                }
                // control: not led (flag 2 dropped)
                fpar.flags &= !2;
                let mut b = fpar;
                let _ = aifire::work_out(&mut b, from, fv, mv, Some(&si));
                if bits(b.aim_point_w) != bits(v3(after(o, "ap"))) {
                    c.wo_neg += 1;
                }
                continue;
            }
            if !l.starts_with(b"[cb] A") {
                continue;
            }
            let s = String::from_utf8_lossy(&l).into_owned();
            let t: Vec<&str> = s.split_whitespace().collect();
            match t[1] {
                "Am" => {
                    let acc = hexf(after(&t, "acc")[0]);
                    let tg = after(&t, "dsq");
                    let fl = u32::from_str_radix(after(&t, "fl")[0], 16).unwrap();
                    let n40: i32 = after(&t, "n40")[0].parse().unwrap();
                    let n44: i32 = after(&t, "n44")[0].parse().unwrap();
                    let vin = v3(after(&t, "v"));
                    let out = v3(after(&t, "->"));
                    let noise = v3(after(&t, "noise"));
                    let i40 = t.iter().rposition(|w| *w == "n40").unwrap();
                    let n40_after: i32 = t[i40 + 1].parse().unwrap();
                    let nd: usize = after(&t, "nd")[0].parse().unwrap();
                    let mine = &draws[draws.len() - nd..];
                    let tgt = AimTarget { dist_sq: hexf(tg[0]), dist: hexf(after(&t, "dist")[0]), flags: fl, n40, n44, noise: [0.0; 3] };
                    c.am += 1;
                    if n40 > 0 {
                        c.am_wide += 1;
                    }
                    let mut k = 0;
                    let mut d = || {
                        let v = mine[k];
                        k += 1;
                        v
                    };
                    let mut a = tgt;
                    let got = aifire::modify_aim_dir(&mut a, vin, acc, &mut d);
                    if bits(got) == bits(out) && bits(a.noise) == bits(noise) && a.n40 == n40_after && k == nd {
                        c.am_same += 1;
                    } else if c.am - c.am_same <= 5 {
                        println!("Am differs: {got:?} {:?} n40 {} draws {k} | {out:?} {noise:?} {n40_after} {nd}: {s}", a.noise, a.n40);
                    }
                    // control: the wide count ignored
                    let mut k = 0;
                    let mut d = || {
                        let v = mine.get(k).copied().unwrap_or(0);
                        k += 1;
                        v
                    };
                    let mut b = AimTarget { n40: 0, ..tgt };
                    if bits(aifire::modify_aim_dir(&mut b, vin, acc, &mut d)) != bits(out) {
                        c.am_neg += 1;
                    }
                    last_am = Some(out);
                }
                "Ap" => {
                    let out = v3(after(&t, "->"));
                    assert_eq!(last_am.take().map(bits), Some(bits(out)), "Ap's out is its ModifyAimDir's: {s}");
                    let q = after(&t, "q");
                    pending = Some(Ap {
                        id: t[2].parse().unwrap(),
                        vin: v3(after(&t, "v")),
                        out,
                        q: [hexf(q[0]), hexf(q[1]), hexf(q[2]), hexf(q[3])],
                        apv: after(&t, "apv")[0] == "1",
                        st: after(&t, "st")[0].parse().unwrap(),
                        zm: hexf(after(&t, "zm")[0]),
                        ap: v3(after(&t, "ap")),
                        ad: v3(after(&t, "ad")),
                    });
                }
                "Af" => {
                    let id: u32 = t[2].parse().unwrap();
                    let Some(p) = pending.take() else {
                        continue;
                    };
                    assert_eq!(p.id, id, "{s}");
                    let fp = v3(after(&t, "fp"));
                    let d = v3(after(&t, "d"));
                    *c.by_id.entry(id).or_default() += 1;
                    c.ap += 1;
                    c.af += 1;
                    let quat = sim::body::Quat(p.q);
                    let src = aifire::dir_src(p.apv, p.zm, p.st, p.ap, p.ad, false).unwrap();
                    if matches!(src, aifire::DirSrc::Point(_)) {
                        c.ap_point += 1;
                    }
                    // the vector in: the fire frame's choice (no draws: the noise is checked on the Am line)
                    let mut none = || panic!("no draw expected");
                    let mut tg = AimTarget { dist_sq: 1.0, flags: 0, n40: 0, ..Default::default() };
                    let (local, _) = aifire::fire_dir(&mut vu0, &quat, src, fp, &mut tg, 1.0, &mut none).unwrap();
                    if bits(local) == bits(p.vin) {
                        c.ap_in += 1;
                    } else if c.ap - c.ap_in <= 5 {
                        println!("Ap in differs: {local:?} vs {:?} ({src:?}): {s}", p.vin);
                    }
                    let neg = aifire::DirSrc::DirM(p.ad);
                    let mut tg = AimTarget { dist_sq: 1.0, ..Default::default() };
                    if src != neg && bits(aifire::fire_dir(&mut vu0, &quat, neg, fp, &mut tg, 1.0, &mut none).unwrap().0) != bits(p.vin) {
                        c.ap_neg += 1;
                    }
                    // the direction: the vector out turned back by m_quat
                    let w = vu0.apply(&quat, p.out).unwrap();
                    if bits(w) == bits(d) {
                        c.af_same += 1;
                    } else if c.af - c.af_same <= 5 {
                        println!("Af differs: {w:?} vs {d:?}: {s}");
                    }
                    if bits(p.out) != bits(d) {
                        c.af_neg += 1;
                    }
                }
                _ => {}
            }
        }
        println!("{dir}: {c:?}");
        total.am += c.am;
        total.am_same += c.am_same;
        total.am_wide += c.am_wide;
        total.am_neg += c.am_neg;
        total.ap += c.ap;
        total.ap_in += c.ap_in;
        total.ap_point += c.ap_point;
        total.ap_neg += c.ap_neg;
        total.af += c.af;
        total.af_same += c.af_same;
        total.af_neg += c.af_neg;
        total.wo += c.wo;
        total.wo_same += c.wo_same;
        total.wo_neg += c.wo_neg;
        total.wo_aim += c.wo_aim;
    }
    println!(
        "ModifyAimDir {}/{} bit for bit ({} wide; control the wide count ignored breaks {}); the vector in {}/{} ({} from the aim point; control m_aim_dir always breaks {}); the round's direction {}/{} (control no turn back breaks {})",
        total.am_same, total.am, total.am_wide, total.am_neg, total.ap_in, total.ap, total.ap_point, total.ap_neg, total.af_same, total.af, total.af_neg
    );
    println!("func_0055F0A0 (the lead, the look, the aim point, the distance, the flags) {}/{}, with the spread {} (control not led breaks {})", total.wo_aim, total.wo, total.wo_same, total.wo_neg);
    assert_eq!(total.wo_same, total.wo);
    assert_eq!(total.am_same, total.am);
    assert_eq!(total.ap_in, total.ap);
    assert_eq!(total.af_same, total.af);
}
