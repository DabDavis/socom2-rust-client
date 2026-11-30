//! Lane n3 (N3 step 2): the remote SEAL computed on the receiving side from what `net::recv` takes in, held to the
//! receiving instance's SIM=2 `[sim] S` line for that SEAL every frame (its id is its SealState object's index).
//!
//! Per frame: the targets off the object as it stands after the frame's zNetUpdate (the `[net]` lines before the
//! `[sim] F` line), `CRemoteCtrl::PreTick`'s ease and slerp, the body's step. Held exactly: x and z (run free from
//! the SEAL's creation) and the quaternion. Taken from the record, and why: the body's velocity (its animation's:
//! the SEAL machine of a remote body is not run here) and the height (the altitude's collision), the top blend
//! PreTick tests (the ladder's), the frame's dT.

use net::recv::{Event, Feed};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut ents: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    ents.sort();
    for p in ents {
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        if p.is_dir() && name != "mc" {
            files(&p, out);
        } else if name == "run.log" {
            out.push(p);
        }
    }
}

fn software_key() -> Option<net::crypt::KeyPair> {
    let mut disc = oracle::disc()?;
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).ok()?;
    net::crypt::KeyPair::software(|va, n| ovl.zsealetc.at(va, n).map(|s| s.to_vec()))
}

fn hx(s: &str) -> f32 {
    // C's %a of a float promoted to double
    let neg = s.starts_with('-');
    let s = s.trim_start_matches('-').trim_start_matches("0x");
    let (mant, exp) = s.split_once('p').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let (int, frac) = mant.split_once('.').unwrap_or((mant, ""));
    let mut v = u64::from_str_radix(int, 16).unwrap() as f64;
    let mut scale = 1.0 / 16.0;
    for c in frac.chars() {
        v += c.to_digit(16).unwrap() as f64 * scale;
        scale /= 16.0;
    }
    let v = v * 2f64.powi(exp);
    (if neg { -v } else { v }) as f32
}

/// dynamics.rdr's turn_maxrate, through FROSTFIRE's package (MP2).
fn turn_rate() -> Option<f32> {
    let disc = oracle::disc()?;
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/mp2.zdb"))?;
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game))?;
    sim::body::turn_max_rate(&mut files)
}

struct S {
    id: u16,
    pos: [f32; 3],
    vel: [f32; 3],
    quat: [f32; 4],
    st: i32,
    top: i32,
}

fn s_line(l: &str) -> Option<S> {
    let w: Vec<&str> = l.split(' ').collect();
    if w.len() < 22 || w[1] != "S" || w[4] != "pos" {
        return None;
    }
    Some(S {
        id: w[2].parse().ok()?,
        pos: [hx(w[5]), hx(w[6]), hx(w[7])],
        vel: [hx(w[9]), hx(w[10]), hx(w[11])],
        quat: [hx(w[13]), hx(w[14]), hx(w[15]), hx(w[16])],
        st: w[18].parse().ok()?,
        top: w[20].parse().ok()?,
    })
}

#[derive(Default)]
struct Tally {
    frames: usize,
    xz: usize,
    quat: usize,
    first_xz: Option<String>,
    first_quat: Option<String>,
    teleports: usize,
    eased: usize,
    /// per-frame x z differences in one axis only (a wall the body's collision stopped it at)
    one_axis: usize,
    /// the first frame after a round's restart (a `state major 5` line): re-seeded, not compared
    restarts: usize,
    /// per-frame x z differences in both axes on a frame the height changed (a slope or a step: the collision's)
    sloped: usize,
    /// the rest: both axes, the height unchanged
    flat_both: usize,
    /// frames the free run held from the SEAL's first, and the field it first differed at
    free: usize,
    free_until: Option<u32>,
}

struct Remote {
    /// The record's last frame, and this side's run free from the SEAL's first.
    rec: lan::remote::Body,
    free: lan::remote::Body,
    top: i32,
    st: i32,
}

#[test]
fn remote_seal_held() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dirs = std::env::var("NET_RECORDS").unwrap_or(format!("{home}/.cache/socom-netjoin:{home}/.cache/socom-netkill2"));
    let mut paths = Vec::new();
    for d in dirs.split(':') {
        files(Path::new(d), &mut paths);
    }
    paths.retain(|p| std::fs::read(p).map(|b| b.windows(8).any(|w| w == b"[sim] S ")).unwrap_or(false));
    if paths.is_empty() {
        println!("SKIP: no SIM=2 records");
        return;
    }
    let Some(key) = software_key() else {
        println!("SKIP: no disc (the software key pair is OVL2's)");
        return;
    };
    let Some(rate) = turn_rate() else {
        println!("SKIP: no disc (dynamics.rdr)");
        return;
    };
    let mut total = Tally::default();
    for path in &paths {
        let text = String::from_utf8_lossy(&std::fs::read(path).unwrap()).into_owned();
        let mut feed = Feed::new(key.clone());
        let mut ease = lan::remote::Ease::default();
        let mut remotes: BTreeMap<u16, Remote> = BTreeMap::new();
        let mut tallies: BTreeMap<u16, Tally> = BTreeMap::new();
        let (mut dt, mut field) = (0f32, 0u32);
        let mut restart = std::collections::BTreeSet::new();
        for line in text.lines() {
            if line.starts_with("[net] ") && line.contains(" state major 5 ") {
                restart = remotes.keys().copied().collect();
            }
            if line.starts_with("[net] ") {
                if let Some((_, evs)) = feed.line(line) {
                    for e in evs {
                        if let Event::Free { index } = e {
                            remotes.remove(&index);
                        }
                    }
                }
                continue;
            }
            if let Some(r) = line.strip_prefix("[sim] F ") {
                let w: Vec<&str> = r.split(' ').collect();
                field = w[1].parse().unwrap();
                dt = hx(w[2]);
                continue;
            }
            let Some(s) = line.starts_with("[sim] S ").then(|| s_line(line)).flatten() else { continue };
            let Some(o) = feed.rx.objects.get(&s.id).filter(|o| o.class == 0) else { continue };
            let tg = lan::remote::Target::of(&o.data);
            let t = tallies.entry(s.id).or_default();
            let Some(r) = remotes.get_mut(&s.id) else {
                // the SEAL made (CreateRemoteSeal, then Slot3C's teleport to the targets): first seen here
                let b = lan::remote::Body { pos: s.pos, quat: s.quat };
                remotes.insert(s.id, Remote { rec: b, free: b, top: s.top, st: s.st });
                continue;
            };
            t.frames += 1;
            let e = ease.take(feed.rx.now, dt);
            let dead = r.st == 8;
            let ladder = r.top == 8 || r.top == 9;
            let run = |mut b: lan::remote::Body, t: &mut Tally| {
                if !dead {
                    match lan::remote::pre_tick(&mut b, &tg, e, ladder) {
                        lan::remote::Move::Teleport => t.teleports += 1,
                        lan::remote::Move::Ease { t: k, .. } if k != 1.0 => t.eased += 1,
                        _ => {}
                    }
                }
                lan::remote::turn(&mut b, &tg, rate, dt, s.top, s.st, dead);
                if !dead {
                    lan::remote::step(&mut b, &s.vel, dt);
                }
                b
            };
            // per frame: from the record's last frame
            let b = run(r.rec, t);
            if restart.remove(&s.id) {
                // the round's restart (major state 5) places every SEAL itself, at its spawn: not the network's
                t.restarts += 1;
                r.rec = lan::remote::Body { pos: s.pos, quat: s.quat };
                r.free = r.rec;
                r.top = s.top;
                r.st = s.st;
                continue;
            }
            if b.pos[0] == s.pos[0] && b.pos[2] == s.pos[2] {
                t.xz += 1;
            } else {
                if b.pos[0] == s.pos[0] || b.pos[2] == s.pos[2] {
                    t.one_axis += 1;
                } else if s.pos[1] != r.rec.pos[1] {
                    t.sloped += 1;
                } else {
                    t.flat_both += 1;
                }
                if t.first_xz.is_none() {
                    t.first_xz = Some(format!(
                        "field {field}: x z {} {} record {} {} (target {:?}, before {:?}, vel {:?}, throttles {:?}, dead {dead})",
                        b.pos[0], b.pos[2], s.pos[0], s.pos[2], tg.pos, r.rec.pos, s.vel, tg.throttle
                    ));
                }
            }
            if b.quat == s.quat {
                t.quat += 1;
            } else if t.first_quat.is_none() {
                t.first_quat = Some(format!("field {field}: quat {:?} record {:?} (target {:?}, before {:?}, throttles {:?})", b.quat, s.quat, tg.quat, r.rec.quat, tg.throttle));
            }
            // run free (x, z and the quaternion; the height is the altitude's, taken) until the first difference
            let mut ignore = Tally::default();
            let f = run(r.free, &mut ignore);
            if t.free_until.is_none() {
                if f.pos[0] == s.pos[0] && f.pos[2] == s.pos[2] && f.quat == s.quat {
                    t.free += 1;
                } else {
                    t.free_until = Some(field);
                }
            }
            r.free = lan::remote::Body { pos: [f.pos[0], s.pos[1], f.pos[2]], quat: f.quat };
            r.rec = lan::remote::Body { pos: s.pos, quat: s.quat };
            r.top = s.top;
            r.st = s.st;
        }
        for (id, t) in &tallies {
            println!(
                "{} SEAL {id}: {} frames ({} round restarts); per frame x z {} equal ({} differ in one axis, {} in both with the height changing, {} else), quat {} equal ({} eased, {} teleports); run free {} frames, to field {:?}",
                path.display(),
                t.frames,
                t.restarts,
                t.xz,
                t.one_axis,
                t.sloped,
                t.flat_both,
                t.quat,
                t.eased,
                t.teleports,
                t.free,
                t.free_until
            );
            if let Some(f) = &t.first_xz {
                println!("  first x z: {f}");
            }
            if let Some(f) = &t.first_quat {
                println!("  first quat: {f}");
            }
            total.frames += t.frames;
            total.xz += t.xz;
            total.quat += t.quat;
            total.restarts += t.restarts;
        }
    }
    println!("ALL: {} files, {} remote frames, x z {} equal, quat {} equal", paths.len(), total.frames, total.xz, total.quat);
    assert!(total.frames > 0);
    // the quaternion has no collision: every frame but the restarts
    assert_eq!(total.quat + total.restarts, total.frames, "a remote SEAL's quaternion differs");
}
