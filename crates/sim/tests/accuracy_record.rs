//! Lane combat4: the player's aim perturbation (`sim::accuracy`) held to the port's record cb-shoot-4 (cb-shoot-3's pad
//! with `[cb] A` / `[cb] P`: socom-port branch combat's modules/port_trace_combat.cpp; SOCOM_CB_ACC overrides). Every
//! `[cb] A` line (the player's CZKit::SetCurAccuracy: the camera's scrZ and aspect, the zoom class, the two depths, the
//! kit's reticle) must give its factors and offsets bit for bit with zVid's 640 x 448; every `[cb] P` line
//! (CSealCtrl::PerturbAimVector: the factors, the vector in and out) its vector out from the two `[rand]` draws before
//! it; and each player round's ray (`[di] B 50002 40 player`, the next frame's) must lie along the perturbed vector turned
//! by the player's quaternion (CQuat::Apply on VU0) and launched (`Round::launch`: the rifle's muzzle velocity plus
//! the player's velW, normalised).
//! The carrier is m_velW as CZKit's fire frame passes it: the body's tick has written it by then, so it is the
//! phase line after the P line's (lane combat5: cb-shoot-4's two rays fired while the flinch moves the player,
//! frames 1601 and 1642, were OPEN with the line before's); control: the line before breaks both.
//! Negative controls: the draws swapped, the screen's sides swapped, no turn back.
mod common;

fn rec() -> String {
    let h = std::env::var("HOME").unwrap();
    std::env::var("SOCOM_CB_ACC").unwrap_or_else(|_| format!("{h}/.cache/socom-combat/cb-shoot-4"))
}

fn hexf(s: &str) -> f32 {
    sim::record::hexf(s).unwrap_or_else(|| panic!("hex float {s}"))
}

fn after<'a>(t: &'a [&'a str], tag: &str) -> &'a [&'a str] {
    let i = t.iter().position(|w| *w == tag).unwrap_or_else(|| panic!("no {tag}"));
    &t[i + 1..]
}

fn bits(p: [f32; 3]) -> [u32; 3] {
    p.map(f32::to_bits)
}

#[test]
fn accuracy_record() {
    let dir = rec();
    let log = format!("{dir}/run.log");
    common::require_records("accuracy_record", &dir);
    if !gamez::runlog::exists(&log) {
        return;
    }
    let r = gamez::runlog::open(&log).expect("the record");
    use std::io::BufRead;
    let (mut a_n, mut a_same, mut a_neg, mut a_with) = (0, 0, 0, 0);
    let (mut p_n, mut p_same, mut p_neg) = (0, 0, 0);
    let mut callers: std::collections::BTreeMap<String, usize> = Default::default();
    let mut draws: Vec<(String, i32)> = vec![];
    let mut zcs: std::collections::BTreeSet<i32> = Default::default();
    // the perturbed vectors waiting for their ray (the next frame's [di] B): (frame, out)
    let mut fired: Vec<(u32, [f32; 3])> = vec![];
    let mut frame = 0u32;
    let mut quat = [0.0f32; 4];
    let mut vel = [0.0f32; 3];
    let mut rays: Vec<(u32, [f32; 3], [f32; 3])> = vec![];
    let mut outs: Vec<(u32, [f32; 3], [f32; 4], [f32; 3], [f32; 3])> = vec![];
    let mut pending: Option<(u32, [f32; 3], [f32; 4], [f32; 3])> = None;
    for l in r.split(b'\n') {
        let l = l.unwrap();
        if let Some(v) = l.strip_prefix(b"[rand] ") {
            let v = String::from_utf8_lossy(v);
            let mut w = v.split_whitespace();
            if let (Some(c), Some(x)) = (w.next(), w.next().and_then(|x| x.parse().ok())) {
                draws.push((c.to_string(), x));
                if draws.len() > 8 {
                    draws.remove(0);
                }
            }
            continue;
        }
        if !(l.starts_with(b"[cb] ") || l.starts_with(b"[sim] F ") || (l.len() > 8 && l.starts_with(b"[sim] ") && (b'a'..=b'e').contains(&l[6]) && l[7] == b' ') || l.starts_with(b"[di] B 50002 40 player ")) {
            continue;
        }
        let l = String::from_utf8_lossy(&l);
        let t: Vec<&str> = l.split_whitespace().collect();
        if l.starts_with("[sim] F ") {
            frame = t[2].parse().unwrap();
        } else if l.starts_with("[sim] ") && t[1].len() == 1 {
            // (the phase line last before the P line: the body as it fires)
            let q = after(&t, "quat");
            quat = [hexf(q[0]), hexf(q[1]), hexf(q[2]), hexf(q[3])];
            let v = after(&t, "velW");
            vel = [hexf(v[0]), hexf(v[1]), hexf(v[2])];
            // the carrier: m_velW as CZKit's fire frame passes it (seal_kit.cpp: Fire(index, &fp, &v, &m_velW)) --
            // the body's tick has written it by then, so it is the phase line AFTER the P line's
            if let Some((f, w, q, before)) = pending.take() {
                outs.push((f, w, q, vel, before));
            }
        } else if l.starts_with("[di] B ") {
            let d = sim::collide::parse_di(&l, false).expect("a di line");
            rays.push((frame, d.set.tail, d.set.tip));
        } else if l.starts_with("[cb] A ") {
            let i = sim::accuracy::AccIn {
                scr_z: hexf(after(&t, "scrz")[0]),
                aspect: hexf(after(&t, "asp")[0]),
                zoom_class: after(&t, "zc")[0].parse().unwrap(),
                za: hexf(after(&t, "za")[0]),
                zb: hexf(after(&t, "zb")[0]),
                eb8: after(&t, "eb8")[0] == "1",
                ret: [hexf(after(&t, "ret")[0]), hexf(after(&t, "ret")[1])],
                size: hexf(after(&t, "ret")[2]),
                sniper: [hexf(after(&t, "sn")[0]), hexf(after(&t, "sn")[1])],
                screen: (640, 448),
            };
            zcs.insert(i.zoom_class as i32);
            let a = after(&t, "->");
            let want = (
                [hexf(a[1]), hexf(a[2])].map(f32::to_bits),
                [hexf(a[4]), hexf(a[5]), hexf(a[6])].map(f32::to_bits),
            );
            a_n += 1;
            let got = sim::accuracy::set_cur_accuracy(&i).expect("SetCurAccuracy");
            let key = |o: &sim::accuracy::AccOut| (o.ret.map(f32::to_bits), [o.acc.x, o.acc.y, o.acc.factor].map(f32::to_bits));
            if key(&got) == want {
                a_same += 1;
            } else if a_n - a_same <= 5 {
                println!("  A frame {frame}: {got:?} want {want:x?} in {i:?}");
            }
            // control: the screen's sides swapped (the factor by fovx's angle, not fovy's) -- every line with a size
            let mut c = i;
            c.screen = (448, 640);
            if i.size != 0.0 {
                a_with += 1;
                a_neg += (key(&sim::accuracy::set_cur_accuracy(&c).unwrap()) != want) as usize;
            }
        } else if l.starts_with("[cb] P ") {
            if t[2] != "2" {
                continue;
            }
            let ac = after(&t, "acc");
            let acc = sim::accuracy::Accuracy { x: hexf(ac[0]), y: hexf(ac[1]), factor: hexf(ac[2]) };
            let v = after(&t, "v");
            let vin = [hexf(v[0]), hexf(v[1]), hexf(v[2])];
            let o = after(&t, "->");
            let want = [hexf(o[0]), hexf(o[1]), hexf(o[2])];
            let d: Vec<(String, i32)> = draws[draws.len() - 2..].to_vec();
            for (c, _) in &d {
                *callers.entry(c.clone()).or_default() += 1;
            }
            p_n += 1;
            let mut q = d.iter().map(|x| x.1);
            let got = sim::accuracy::perturb(&acc, vin, &mut || q.next().unwrap());
            if bits(got) == bits(want) {
                p_same += 1;
            } else if p_n - p_same <= 5 {
                println!("  P frame {frame}: {got:?} want {want:?} (acc {acc:?}, draws {d:?})");
            }
            let mut q = d.iter().rev().map(|x| x.1);
            let swapped = sim::accuracy::perturb(&acc, vin, &mut || q.next().unwrap());
            p_neg += (bits(swapped) != bits(want)) as usize;
            fired.push((frame, want));
            assert!(pending.is_none());
            pending = Some((frame, want, quat, vel));
        }
    }
    println!("SetCurAccuracy: {a_same} of {a_n} bit for bit (zoom classes {zcs:?}); control (the screen's sides swapped) {a_neg} of the {a_with} with a size");
    println!("PerturbAimVector: {p_same} of {p_n} bit for bit; the draws' callers {callers:?}; control (draws swapped) {p_neg}");
    // the rays: each perturbed vector turned by the frame's quaternion, the ray the next frame registers
    let ovl = {
        let Some(mut d) = oracle::disc() else {
            println!("SKIP the rays: no disc");
            return;
        };
        overlay::overlays_cached(&mut d, overlay::cache_dir().as_deref()).expect("the overlays")
    };
    let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("VU0");
    // the rifle's muzzle velocity (item 62, ZWepReader's by the world's scale): Round::launch's velocity
    let disc = oracle::disc().unwrap();
    let mut files = gamez::files::Files::new(disc);
    let scale = f32::from_le_bytes(ovl.ftscore.at(0x3DFE10, 4).unwrap().try_into().unwrap());
    let wz = gamez::zar::Zar::open(&files.disc_file("run/zweapon.zar").expect("ZWEAPON.ZAR"), 0, 1).expect("ZWEAPON.ZAR");
    let wr = gamez::rdr::create(wz.fetch(wz.root.find(b"zweapon.rdr").unwrap()).unwrap()).unwrap();
    let k = sim::damage::WeaponK::read(&wr, 62, scale).expect("item 62");
    let rk = sim::round::RoundK { muzzle: k.muzzle, max_range: k.max_range, pierce: k.pierce, arming_distance: 0.0, explosion_radius: 0.0, launcher: false };
    let (mut r_n, mut r_same, mut r_neg, mut r_moving, mut r_open) = (0, 0, 0, 0, 0);
    let mut r_before = 0;
    for (f, out, q, vel, before) in &outs {
        let Some((_, tail, tip)) = rays.iter().find(|r| r.0 == f + 1) else { continue };
        r_n += 1;
        let w = vu0.apply(&sim::body::Quat(*q), *out).expect("Apply");
        let round = sim::round::Round::launch(&rk, *tail, w, *vel).expect("launch");
        let n = sim::accuracy::normalize([round.tip[0] - tail[0], round.tip[1] - tail[1], round.tip[2] - tail[2]]);
        let d = sim::accuracy::normalize([tip[0] - tail[0], tip[1] - tail[1], tip[2] - tail[2]]);
        let close = |a: [f32; 3]| (0..3).all(|i| (a[i] - d[i]).abs() < 1e-5);
        let moving = vel.iter().any(|&x| x != 0.0);
        r_moving += moving as usize;
        if moving && vel != before {
            // control: the carrier the phase line BEFORE the P line shows (what combat4 took)
            let b = sim::round::Round::launch(&rk, *tail, w, *before).expect("launch");
            r_before += 1;
            r_open += !close(sim::accuracy::normalize([b.tip[0] - tail[0], b.tip[1] - tail[1], b.tip[2] - tail[2]])) as usize;
        }
        if close(n) {
            r_same += 1;
        } else if r_n - r_same <= 5 {
            let m = [w[0] * rk.muzzle, w[1] * rk.muzzle, w[2] * rk.muzzle];
            let s = d[0] * m[0] + d[1] * m[1] + d[2] * m[2];
            let c = [d[0] * s - m[0], d[1] * s - m[1], d[2] * s - m[2]];
            println!("  ray frame {}: ours {n:?} the record's {d:?} (the carrier it implies ~{c:?}, muzzle {}, velW {vel:?})", f + 1, rk.muzzle);
        }
        let ctl = sim::round::Round::launch(&rk, *tail, *out, *vel).expect("launch");
        r_neg += !close(sim::accuracy::normalize([ctl.tip[0] - tail[0], ctl.tip[1] - tail[1], ctl.tip[2] - tail[2]])) as usize;
    }
    println!("the rays: {r_same} of {r_n} along the turned vector (1e-5; {r_moving} fired moving); control (not turned) {r_neg}, (the carrier before the fire) {r_open} of {r_before}");
    assert!(a_n > 0 && p_n > 0);
    assert_eq!(a_same, a_n, "SetCurAccuracy");
    assert_eq!(p_same, p_n, "PerturbAimVector");
    assert_eq!(p_neg, p_n, "the draws swapped must break every vector");
    assert!(a_with > 0 && a_neg == a_with, "the swapped screen must break every factor");
    // (a round fired while the player's flinch moves it -- cb-shoot-4 frames 1601 and 1642: the carrier is m_velW as the
    // body's tick left it before the kit fired, the phase line after the P line's; the one before breaks both)
    assert_eq!(r_same, r_n, "the rays");
    assert!(r_before > 0 && r_open == r_before, "the carrier before the fire must break every moving ray");
    assert!(r_same > 0);
    assert_eq!(r_neg, r_n, "not turned must break every ray");
}
