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
//! ~/.cache/socom-netkill2's FROSTFIRE (MP2); ~/.cache/socom-n5 holds lane n5's replays of both with the console's
//! rand() traced (PLAT_RAND_TRACE=2 PLAT_RAND_STATE=1: `replay.log`, its callers named in `callers.txt`), where the
//! remote's draws are made from the traced stream and checked. ~/.cache/socom-n6 holds lane n6's contact record
//! (FROSTFIRE: the host runs into the joiner; contact.a/b and traced/contact, the traced replay with every SEAL's
//! CollidePlayers inputs, `[ai] C`, against which the remote's targets are checked). The round's restart is RemoteRespawn
//! (`lan::seal::Remote::respawn`); a run ends at the first refusal, said.

use net::recv::{Event, Feed};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut ents: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    ents.sort();
    for p in ents {
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        // (lane n5) ~/.cache/socom-n5's replays: replay.log (its run.log a link to the reference's)
        let n5 = p.to_string_lossy().contains("socom-n5") || p.to_string_lossy().contains("socom-n6/traced");
        if p.is_dir() && name != "mc" {
            files(&p, out);
        } else if name == if n5 { "replay.log" } else { "run.log" } {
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
    if s.contains("socom-netkill2") || s.contains("socom-n5/kill/") || s.contains("socom-n6/contact") || s.contains("socom-n6/traced/contact") {
        Some("mp2")
    } else if s.contains("socom-netjoin") || s.contains("socom-n5/ref-") {
        Some("mp51")
    } else {
        // (lane n10) a record with the front end's trace names its map at the load (`[fe] D <database> ..`)
        let b = std::fs::read(p).ok()?;
        let at = b.windows(7).position(|w| w == b"[fe] D ")?;
        let db = b[at + 7..].split(|&c| c == b' ').next()?;
        ["mp51", "mp2"].into_iter().find(|m| m.as_bytes() == db)
    }
}

const KEYS: [&str; 8] = ["x z", "y", "velW", "quat", "st", "top", "tfrac", "rand"];

type StreamRc = std::rc::Rc<std::cell::RefCell<sim::machine::Stream>>;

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
    let dirs = std::env::var("NET_RECORDS").unwrap_or(format!("{home}/.cache/socom-netjoin:{home}/.cache/socom-netkill2:{home}/.cache/socom-n5:{home}/.cache/socom-n6"));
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
    let mut restarts = 0usize;
    let mut lines = vec![];
    let (mut total_draws, mut total_draws_same) = (0usize, 0usize);
    let mut total_contacts = 0usize;
    let (mut c_checked, mut c_same, mut c_first) = (0usize, 0usize, None::<String>);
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
        let mut maps: Option<sim::aimap::AiMaps> = None;
        let mut major = 0u8;
        // (lane n5) the console's rand() where the record traces it (PLAT_RAND_TRACE=2 PLAT_RAND_STATE=1): each
        // SEAL's draws (`w<m_id + 1>`) with the state before each
        let traced = text.contains("[rand] state ");
        // (lane n5) the record's draw callers named (`<ra0> <function>` a line: ~/.cache/socom-n5/README)
        let callers: BTreeMap<String, String> = std::fs::read_to_string(path.with_file_name("callers.txt"))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| l.split_once(' ').map(|(a, f)| (a.to_string(), f.to_string())))
            .collect();
        let mut unmodelled: BTreeMap<String, usize> = BTreeMap::new();
        let mut streams: BTreeMap<u16, StreamRc> = BTreeMap::new();
        let mut state = None::<u64>;
        let mut pending: Vec<(net::app::PushBlend, String)> = vec![];
        let msg_stream: StreamRc = Default::default();
        let (mut rand_made, mut rand_same) = (0usize, 0usize);
        // (lane n6) the local SEAL as the remote's online CollidePlayers reads it: its node's place as the last frame
        // ended (the S line: entity_preposttick moves the bodies after every SEAL's ComputeNextPosition), its state and
        // m_wep_seq.Weight() after its own Tick this frame (the player's `b` line: st, ws's fifth word)
        let (mut local_now, mut local_last) = (None::<(u16, [f32; 3], i32)>, None::<(u16, [f32; 3], i32)>);
        let mut local_b = None::<(i32, f32)>;
        let mut last_c: BTreeMap<u16, (u32, Vec<String>)> = BTreeMap::new();
        for line in text.lines() {
            if let Some(r) = line.strip_prefix("[rand] ") {
                if let Some(h) = r.strip_prefix("state ") {
                    state = u64::from_str_radix(h.trim(), 16).ok();
                } else {
                    let w: Vec<&str> = r.split(' ').collect();
                    // a draw of a function the body does not model (callers.txt's names): counted, not taken
                    if let Some(f) = callers.get(w[0]).filter(|f| !f.starts_with("CAnimTypeRec::PickVariant")) {
                        if w.get(3).is_some_and(|x| *x != "w0") || !pending.is_empty() {
                            *unmodelled.entry(f.clone()).or_insert(0usize) += 1;
                        }
                        state = None;
                        continue;
                    }
                    if let (Some(who), Some(v), Some(st)) = (w.get(3).and_then(|x| x.strip_prefix('w')).and_then(|x| x.parse::<u16>().ok()), w.get(4).and_then(|x| x.parse::<i32>().ok()), state.take()) {
                        if who > 0 {
                            streams.entry(who - 1).or_default().borrow_mut().queue.push_back((st, v));
                        } else if !pending.is_empty() {
                            msg_stream.borrow_mut().queue.push_back((st, v));
                        }
                    }
                }
                continue;
            }
            // (lane n5) the Push Blends taken in, applied with the draws their handler made (the rand lines after the msg
            // line, `w0`: no SEAL ticking)
            for (m, f) in std::mem::take(&mut pending) {
                if let Some(r) = remotes.get_mut(&m.m_0).filter(|r| r.refused.is_none()) {
                    if let Err(e) = r.push_blend(&m, traced.then(|| msg_stream.clone())) {
                        runs.entry(m.m_0).or_default().end.get_or_insert(format!("{f}: refused: {e}"));
                        r.refused = Some(e);
                    }
                    let mut st = msg_stream.borrow_mut();
                    if !st.queue.is_empty() && st.first_diff.is_none() {
                        st.first_diff = Some(format!("{} draws of the record's handler not made", st.queue.len()));
                    }
                    st.queue.clear();
                    if let Some(d) = st.first_diff.take() {
                        runs.entry(m.m_0).or_default().first.entry("rand").or_insert(format!("{f}: Push Blend kind {}: {d}", m.m_4));
                    }
                    rand_made += std::mem::take(&mut st.made);
                    rand_same += std::mem::take(&mut st.same);
                }
            }
            msg_stream.borrow_mut().queue.clear();
            if line.starts_with("[net] ") {
                // (lane n5) the round's restart: st_mpexit's major states 5 / 3 -- RemoteRespawn(false) on every SEAL
                if line.contains(" state major 5 ") {
                    let maps = maps.get_or_insert_with(|| sim::aimap::AiMaps::load(files, db, &ovl.zsealetc).expect("aimaps.mps"));
                    for (id, r) in remotes.iter_mut().filter(|(_, r)| r.refused.is_none()) {
                        let Some(o) = feed.rx.objects.get(id) else { continue };
                        let team = u32::from_le_bytes(o.data[0xc..0x10].try_into().unwrap());
                        let kind = if lan::seal::opposing_side(team, false) { 2 } else { 0 };
                        let res = lan::seal::spawn_matrix(maps, kind, o.owner as u32)
                            .ok_or_else(|| format!("no spore {} of kind {kind}", o.owner))
                            .and_then(|m| r.respawn(files, &ovl, &mut eng.assets, world, db, *id, &o.data, &m));
                        if let Err(e) = res {
                            runs.entry(*id).or_default().end.get_or_insert(format!("{field}: the round's restart refused: {e}"));
                            r.refused = Some(e);
                        }
                        restarts += 1;
                    }
                }
                // (lane n5) the instance's own m_mp_major_game_state (the port's `state major` line): the host's GameState
                // object is its own, never received (lane n4 read the received object's m_18: 0 on the host, so the host's
                // Push Blends -- the joiner's flinches and death -- were never applied)
                if let Some(m) = line.split(" state major ").nth(1).and_then(|r| r.split(' ').next()).and_then(|x| x.parse::<u8>().ok()) {
                    major = m;
                }
                if let Some((_, evs)) = feed.line(line) {
                    for e in evs {
                        match e {
                            Event::Free { index } => {
                                remotes.remove(&index);
                            }
                            // (lane n5) IncrementalUpdateRemoteSeal(field) for the fields the body keeps apart
                            Event::Update { index, field: f, .. } => {
                                if let (Some(r), Some(o)) = (remotes.get_mut(&index).filter(|r| r.refused.is_none()), feed.rx.objects.get(&index)) {
                                    if let Err(e) = r.field(f, &o.data) {
                                        runs.entry(index).or_default().end.get_or_insert(format!("{field}: field {f} refused: {e}"));
                                        r.refused = Some(e);
                                    }
                                }
                            }
                            Event::Msg(net::app::Msg::PushBlend(m)) if major == 3 => {
                                let f = line.split(' ').nth(1).unwrap_or("?").to_string();
                                pending.push((m, f));
                            }
                            _ => {}
                        }
                    }
                }
                continue;
            }
            // (lane n6) a traced replay's CollidePlayers inputs (PLAT_AI_TRACE=2: `[ai] C <id> ... n <k>` then per target
            // <id> <type> <m_distSq> <active> <m_state> <weight> <node xyz> ...): the remote's, held to what the frame hands it
            if let Some(r) = line.strip_prefix("[ai] C ") {
                let w: Vec<&str> = r.split(' ').collect();
                if let (Some(id), Some(n)) = (w.first().and_then(|x| x.parse::<u16>().ok()), w.iter().position(|x| *x == "n")) {
                    let t: Vec<&str> = w[n + 2..].to_vec();
                    last_c.insert(id, (field, t.iter().map(|x| x.to_string()).collect::<Vec<_>>()));
                }
                continue;
            }
            if let Some(r) = line.strip_prefix("[sim] b pos ") {
                let w: Vec<&str> = r.split(' ').collect();
                // after `[sim] b pos`: st at 17, ws's Weight at 153 (the line's 21st and 157th words)
                if let (Some(st), Some(wt)) = (w.get(17).and_then(|x| x.parse::<i32>().ok()), w.get(153).filter(|_| w.get(146) == Some(&"ws")).map(|x| hx(x))) {
                    local_b = Some((st, wt));
                }
                continue;
            }
            if let Some(r) = line.strip_prefix("[sim] F ") {
                local_last = local_now.take().or(local_last);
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
            let Some(o) = feed.rx.objects.get(&s.id).filter(|o| o.class == 0) else {
                local_now = Some((s.id, s.pos, s.st));
                continue;
            };
            let run = runs.entry(s.id).or_default();
            if run.end.is_some() {
                continue;
            }
            if !remotes.contains_key(&s.id) {
                match lan::seal::Remote::make(files, &ovl, &mut eng.assets, world, db, s.id, &o.data) {
                    Ok(mut r) => {
                        if traced {
                            r.player.stream = Some(streams.entry(s.id).or_default().clone());
                        }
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
            // (lane n6) the online game's CollidePlayers (ComputeNextPosition's func_0054F7E0): the remote's target list
            // holds the local SEAL, m_distSq between the two m_posW as UpdateTargetList left them (the frame's start)
            let online = local_last.map(|(id, pos, st)| {
                let me = r.player.pos;
                let d = [pos[0] - me[0], pos[1] - me[1], pos[2] - me[2]];
                let (state, weight) = local_b.unwrap_or((st, 0.0));
                let other = sim::players::Other { active: true, state, weight, pos, ai: false, carries_me: false, carried_by_me: false };
                sim::play::OnlineTargets {
                    targets: vec![sim::players::Target { id: id as u32, ty: 2, dist_sq: d[0] * d[0] + d[1] * d[1] + d[2] * d[2], seal: Some(other) }],
                    check: true,
                    meet: 0.65,
                }
            });
            if let (Some((f, t)), Some(on)) = (last_c.get(&s.id).filter(|(f, _)| *f == field), &online) {
                let ours = &on.targets[0];
                let o = ours.seal.as_ref().unwrap();
                let rec = |i: usize| t.get(i).map(|x| x.as_str()).unwrap_or("");
                let same = rec(0) == ours.id.to_string()
                    && hx(rec(2)).to_bits() == ours.dist_sq.to_bits()
                    && rec(4) == o.state.to_string()
                    && hx(rec(5)).to_bits() == o.weight.to_bits()
                    && (0..3).all(|k| hx(rec(6 + k)).to_bits() == o.pos[k].to_bits());
                c_checked += 1;
                if same {
                    c_same += 1;
                } else {
                    c_first.get_or_insert(format!("{}: {f}: ours {} {} {} {} {:?} record {:?}", path.display(), ours.id, ours.dist_sq, o.state, o.weight, o.pos, &t[..t.len().min(9)]));
                }
            }
            r.player.online = online;
            if let Err(err) = r.frame(world, &eng.assets, &o.data, e, dt) {
                run.end = Some(format!("{field}: refused: {err}"));
                r.refused = Some(err);
                refusals += 1;
                continue;
            }
            run.frames += 1;
            // (lane n5) the frame's draws all made: the record's left over are draws this tick did not make
            let rand_ok = match &r.player.stream {
                None => true,
                Some(st) => {
                    let mut st = st.borrow_mut();
                    if !st.queue.is_empty() && st.first_diff.is_none() {
                        st.first_diff = Some(format!("{} draws of the record not made", st.queue.len()));
                    }
                    st.queue.clear();
                    let ok = st.first_diff.is_none();
                    if let Some(d) = st.first_diff.take() {
                        run.first.entry("rand").or_insert(format!("{field}: {d}"));
                    }
                    rand_made += std::mem::take(&mut st.made);
                    rand_same += std::mem::take(&mut st.same);
                    ok
                }
            };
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
                rand_ok,
            ];
            let whole = same.iter().all(|&x| x);
            if whole && run.first.is_empty() {
                run.held += 1;
            }
            for (k, ok) in KEYS.iter().zip(same) {
                if !ok && !run.first.contains_key(k) && *k != "rand" {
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
        let moved: usize = remotes.values().map(|r| r.player.online_moved).sum();
        if moved > 0 {
            println!("{}: the remote SEALs' online CollidePlayers moved their motion on {moved} frames", path.display());
        }
        total_contacts += moved;
        if traced {
            println!("{}: the remote SEALs' rand() draws made from the traced stream {rand_made}, equal {rand_same}; the SEALs' draws of functions not modelled {unmodelled:?}", path.display());
            total_draws += rand_made;
            total_draws_same += rand_same;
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
    println!("ALL: {recs} remote SEALs in {} records, {total} remote frames ticked, {total_held} held whole from the creation; dT ours {dt_ours}, taken {dt_taken} (frames with a remote SEAL); refusals {refusals}; round restarts {restarts}; traced draws {total_draws}, equal {total_draws_same}; online CollidePlayers moved {total_contacts}", paths.len());
    println!("the remote's CollidePlayers targets against the traced [ai] C lines: {c_same} of {c_checked} equal{}", c_first.as_ref().map_or(String::new(), |f| format!("; first {f}")));
    assert_eq!(c_checked, c_same, "the remote's CollidePlayers targets differ from the traced call's");
    assert_eq!(total_draws, total_draws_same, "a remote SEAL's draw from the traced stream differs");
    assert!(total > 0);
    assert_eq!(refusals, 0, "a remote SEAL's body refused a frame");
    // the run-free hold over the default set (n4's 26,201 on its 17 run logs, n5's 42,111): (lane n6) every instance whole
    // to its end -- ref-quiet and ref-combat both sides, the kill record both sides through the round's restart, lane
    // n6's contact record's traced replay both sides (434 frames of contact) -- but the untraced logs' joiners
    // (ref-combat 10851, contact 14065: an idle's PickVariant on the console's rand(), whole on the traced replays)
    assert!(total_held >= 68_099, "the remote SEALs' bodies held whole for {total_held} frames (lane n6: 68,099)");
    assert!(total_contacts >= 1_302, "the online CollidePlayers moved {total_contacts} frames (lane n6: 1,302)");
}
