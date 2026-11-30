//! Lane n4 (N3 continued): the remote SEAL's BODY computed on the receiving side -- `lan::seal::Remote`, the SEAL
//! CreateRemoteSeal makes, ticked every frame by `sim::play::Player` (the blend machine choosing and stepping the
//! anims, Tick_0's velocity, ComputeNextPosition, the step against the walls, the ground probe and the altitude)
//! with CRemoteCtrl's part the network's: IncrementalUpdateRemoteSeal's fields, the Push Blend messages, PreTick's
//! ease and slerp. Run free from the SEAL's creation on the receiving instance's frames and held to its SIM=2
//! `[sim] S` line for that SEAL every frame: x z, the height, m_velW, m_quat, m_state, the top blend's type and its
//! fraction. Nothing is taken from the S lines. The frame's dT is the instance's own clock (`lan::seal::frame_time`
//! of the F line's field count: the fields are the console's vertical blanks); the frames whose T0 read counted one
//! H-blank more (the port's per-read clock cost) take the record's dT, counted.
//!
//! The maps: ~/.cache/socom-netjoin's records are VIGILANCE (MP51: the only MP map with ground under both spawns),
//! ~/.cache/socom-netkill2's FROSTFIRE (MP2). Each record's run ends at the round's restart (major state 5:
//! RemoteRespawn / ReCreate, not written) or at the first refusal, said.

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

struct S {
    id: u16,
    pos: [f32; 3],
    vel: [f32; 3],
    quat: [f32; 4],
    st: i32,
    top: i32,
    tfrac: f32,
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
        tfrac: hx(w[21]),
    })
}

/// The record's map (the reference directories' own, see the header).
fn map_of(p: &Path) -> Option<&'static str> {
    let s = p.to_string_lossy();
    if s.contains("socom-netkill2") {
        Some("mp2")
    } else if s.contains("socom-netjoin") {
        Some("mp51")
    } else {
        None
    }
}

const KEYS: [&str; 7] = ["x z", "y", "velW", "quat", "st", "top", "tfrac"];

#[derive(Default)]
struct Run {
    frames: usize,
    /// frames held whole (every key) from the SEAL's creation to its first difference
    held: usize,
    first: BTreeMap<&'static str, String>,
    end: Option<String>,
}

#[test]
fn remote_body_held() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dirs = std::env::var("NET_RECORDS").unwrap_or(format!("{home}/.cache/socom-netjoin:{home}/.cache/socom-netkill2"));
    let mut paths = Vec::new();
    for d in dirs.split(':') {
        files(Path::new(d), &mut paths);
    }
    paths.retain(|p| map_of(p).is_some() && std::fs::read(p).map(|b| b.windows(8).any(|w| w == b"[sim] S ")).unwrap_or(false));
    if paths.is_empty() {
        println!("SKIP: no SIM=2 LAN records");
        return;
    }
    let Some(mut d0) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let ovl = overlay::overlays_cached(&mut d0, overlay::cache_dir().as_deref()).expect("the overlays");
    let key = net::crypt::KeyPair::software(|va, n| ovl.zsealetc.at(va, n).map(|s| s.to_vec())).expect("the software key pair");
    let mut worlds: BTreeMap<&str, (gamez::files::Files, gamez::world::Engine, gamez::world::World)> = BTreeMap::new();
    let (mut total, mut total_held, mut refusals, mut dt_ours, mut dt_taken) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut lines = vec![];
    for path in &paths {
        let db = map_of(path).unwrap();
        if !worlds.contains_key(db) {
            let disc = oracle::disc().unwrap();
            let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with(&format!("/{db}.zdb"))).expect("the map's package");
            let mut files = gamez::files::Files::new(disc);
            files.mount(Some(&game)).expect("the package");
            let mut eng = gamez::world::Engine::new();
            let world = eng.load_world(&mut files, db).flatten().expect("LoadWorld");
            worlds.insert(db, (files, eng, world));
        }
        let (files, eng, world) = worlds.get_mut(db).unwrap();
        let text = String::from_utf8_lossy(&std::fs::read(path).unwrap()).into_owned();
        let mut feed = Feed::new(key.clone());
        let mut ease = lan::remote::Ease::default();
        let mut remotes: BTreeMap<u16, lan::seal::Remote> = BTreeMap::new();
        let mut runs: BTreeMap<u16, Run> = BTreeMap::new();
        let (mut dt, mut field, mut last_field) = (0f32, 0u32, None::<u32>);
        let mut restarted = false;
        for line in text.lines() {
            if line.starts_with("[net] ") {
                if line.contains(" state major 5 ") {
                    restarted = true;
                }
                if let Some((_, evs)) = feed.line(line) {
                    // the major state the GameState object carries (m_18's bits 3-6)
                    let major = feed.rx.objects.values().find(|o| o.class == 4).map(|o| (o.data[0x18] >> 3) & 15).unwrap_or(0);
                    for e in evs {
                        match e {
                            Event::Free { index } => {
                                remotes.remove(&index);
                            }
                            Event::Msg(net::app::Msg::PushBlend(m)) if major == 3 => {
                                if let Some(r) = remotes.get_mut(&m.m_0).filter(|r| r.refused.is_none()) {
                                    if let Err(e) = r.push_blend(&m) {
                                        runs.entry(m.m_0).or_default().end.get_or_insert(format!("{field}: refused: {e}"));
                                        r.refused = Some(e);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                continue;
            }
            if let Some(r) = line.strip_prefix("[sim] F ") {
                let w: Vec<&str> = r.split(' ').collect();
                field = w[1].parse().unwrap();
                let rec = hx(w[2]);
                // the console's own clock: the fields since the last frame (the record's first frame follows frames it
                // does not print: taken)
                let ours = last_field.map(|l| lan::seal::frame_time(field - l)).filter(|t| t.to_bits() == rec.to_bits());
                if !remotes.is_empty() {
                    if ours.is_some() {
                        dt_ours += 1;
                    } else {
                        dt_taken += 1;
                    }
                }
                dt = ours.unwrap_or(rec);
                last_field = Some(field);
                continue;
            }
            let Some(s) = line.starts_with("[sim] S ").then(|| s_line(line)).flatten() else { continue };
            let Some(o) = feed.rx.objects.get(&s.id).filter(|o| o.class == 0) else { continue };
            let run = runs.entry(s.id).or_default();
            if run.end.is_some() {
                continue;
            }
            if restarted {
                run.end = Some(format!("{field}: the round's restart (major state 5: RemoteRespawn / ReCreate, not written)"));
                continue;
            }
            if !remotes.contains_key(&s.id) {
                match lan::seal::Remote::make(files, &ovl, &mut eng.assets, world, db, s.id, &o.data) {
                    Ok(r) => {
                        remotes.insert(s.id, r);
                    }
                    Err(e) => {
                        run.end = Some(format!("{field}: not made: {e}"));
                        refusals += 1;
                        continue;
                    }
                }
            }
            let r = remotes.get_mut(&s.id).unwrap();
            let e = ease.take(feed.rx.now, dt);
            if r.refused.is_some() {
                refusals += 1;
                continue;
            }
            if let Err(err) = r.frame(world, &eng.assets, &o.data, e, dt) {
                run.end = Some(format!("{field}: refused: {err}"));
                r.refused = Some(err);
                refusals += 1;
                continue;
            }
            run.frames += 1;
            let p = &r.player;
            let top = p.body.stack.top().map_or((-1, 0.0), |t| (t.anim_type as i32, t.tfrac));
            let b = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
            let same = [
                p.pos[0].to_bits() == s.pos[0].to_bits() && p.pos[2].to_bits() == s.pos[2].to_bits(),
                p.pos[1].to_bits() == s.pos[1].to_bits(),
                b(&p.vel_w) == b(&s.vel),
                b(&p.quat.0) == b(&s.quat),
                p.body.stack.state as i32 == s.st,
                top.0 == s.top,
                top.0 == s.top && top.1.to_bits() == s.tfrac.to_bits(),
            ];
            let whole = same.iter().all(|&x| x);
            if whole && run.first.is_empty() {
                run.held += 1;
            }
            for (k, ok) in KEYS.iter().zip(same) {
                if !ok && !run.first.contains_key(k) {
                    let what = match *k {
                        "x z" | "y" => format!("{:?} record {:?}", p.pos, s.pos),
                        "velW" => format!("{:?} record {:?}", p.vel_w, s.vel),
                        "quat" => format!("{:?} record {:?}", p.quat.0, s.quat),
                        "st" => format!("{} record {}", p.body.stack.state, s.st),
                        _ => format!("{top:?} record {} {}", s.top, s.tfrac),
                    };
                    run.first.insert(k, format!("{field}: {what}"));
                }
            }
        }
        for (id, run) in &runs {
            let first = run.first.iter().map(|(k, v)| (v.split(':').next().unwrap().parse::<u32>().unwrap_or(0), *k)).min();
            let line = format!(
                "{} SEAL {id}: {} frames, held whole {}; first divergence {}{}",
                path.display(),
                run.frames,
                run.held,
                first.map_or("none".to_string(), |(f, k)| format!("{f} ({k}: {})", run.first[k])),
                run.end.as_ref().map_or(String::new(), |e| format!("; ended {e}"))
            );
            println!("{line}");
            for (k, v) in &run.first {
                println!("    first {k}: {v}");
            }
            lines.push(line);
            total += run.frames;
            total_held += run.held;
        }
    }
    let recs = lines.len();
    println!("ALL: {recs} remote SEALs in {} records, {total} remote frames ticked, {total_held} held whole from the creation; dT ours {dt_ours}, taken {dt_taken} (frames with a remote SEAL); refusals {refusals}", paths.len());
    assert!(total > 0);
    assert_eq!(refusals, 0, "a remote SEAL's body refused a frame");
    // the run-free hold as this lane left it (ref-quiet both sides and ref-combat's host whole, the kill joiner to the
    // round's restart; ref-combat's joiner to 10851, the kill host to 13088: 26,201 frames)
    assert!(total_held >= 26_201, "the remote SEALs' bodies held whole for {total_held} frames (lane n4: 26,201)");
}
