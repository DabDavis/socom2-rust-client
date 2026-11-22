//! Lane aibody7: the PLAYER's own sightings' first layer held to sn3-meet6A (sn5-*): CSealCtrl::UpdateViewCone (OVL2
//! 0x5C9520: the camera's matrix -- the previous frame's `[sim] Ac` (CheckDIShoot's mat: CAppCamera::Tick's after the
//! entities) --, the view range times m_zoom_range, the range at the field of view's tangent) and the base
//! SensorPreTick's _GetTargetPerception for the player (no team test: friends get rays too; no Navy near-behind arm)
//! over the player's list as its `[sn] D 2` line prints it (order, m_distSq, awake), each target's neck and m_velW
//! from the frame's AI `T` lines.
//!
//! Held: (1) the cone against every `[sn] Z` line's (the snoozer prints the player controller's cone at 0x70: its
//! height, radius, point radius, 1/height, point and direction -- the cone the player's LAST PreTick set, so the Ac of
//! two frames back), bit for bit; (2) the perception against the `[sn] P b` line of the frame (target_pretick, after
//! the entities' PreTicks): a perceived target has a requested (state 3) request of viewer 2 toward it, an
//! unperceived one none. The base SensorPreTick ends its walk at the first target past m_visrange (the list runs
//! nearest first). Negative control (`PSIGHT_NEG=1`): the cone's direction taken as row 2 un-negated -- must part.
//! Measured: cone 199/199, perception 16,168/16,168 (targets with no AI T line that frame -- no neck -- skipped); the
//! control parts 10,473. FED: the view range and the field of view's tangent (the Z line's height and radius / height: the constructor's
//! SetViewRange(1000) and SetViewFOV(80 deg)), the zoom (the D line's IsZoomed 0 throughout: m_zoom_range 1).
mod common;
use sim::sense;
use std::collections::{HashMap, HashSet};

fn f(x: &str) -> Option<f32> {
    match x.trim_start_matches('-') {
        "inf" => Some(if x.starts_with('-') { f32::NEG_INFINITY } else { f32::INFINITY }),
        "nan" => Some(f32::NAN),
        _ => sim::record::hexf(x),
    }
}

#[test]
fn player_sight_records() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_PSIGHT_RECS").unwrap_or_else(|_| format!("{home}/.cache/socom-sense/sn3-meet6A:{home}/.cache/socom-sense/sn5-meet6A:{home}/.cache/socom-sense/sn5-shoot"));
    common::require_records("player_sight_record", &recs);
    let Some(mut d2) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let k = sense::PlayerConeK::new(&ovl.zsealetc).expect("UpdateViewCone's statics");
    assert_eq!((k.range_scale, k.point_radius, k.zoom_scale), (1.0, 25.0, 1.0), "UpdateViewCone's statics");
    let neg = std::env::var("PSIGHT_NEG").is_ok();
    let (mut cone_ok, mut cone_n, mut perc_ok, mut perc_n, mut skipped) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut miss: Vec<String> = vec![];
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        let mut frame = 0usize;
        // the camera's matrices: the last Ac and the one before it (the frame's player PreTick reads the last)
        let (mut cam, mut cam_prev): (Option<[f32; 16]>, Option<[f32; 16]>) = (None, None);
        let mut cam_frame = 0usize;
        let (mut visrange, mut fovtan): (Option<f32>, Option<f32>) = (None, None);
        let mut list: Vec<(u32, f32, bool)> = vec![];
        let mut far: Option<f32> = None;
        let mut necks: HashMap<u32, sense::Target> = HashMap::new();
        for line in log.lines() {
            if let Some(r) = line.strip_prefix("[sim] F ") {
                frame = r.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(frame);
                necks.clear();
                list.clear();
                continue;
            }
            if let Some(r) = line.strip_prefix("[sim] Ac ") {
                let t: Vec<&str> = r.split_whitespace().collect();
                let m: Option<Vec<f32>> = t.get(3..19).map(|s| s.iter().map(|x| f(x)).collect::<Option<Vec<f32>>>()).flatten();
                if let Some(m) = m {
                    cam_prev = cam;
                    cam = Some(m.try_into().unwrap());
                    cam_frame = frame;
                }
                continue;
            }
            if line.starts_with("[sn] Z ") {
                let Some((p, _)) = sim::snooze::parse(line).into_iter().next() else { continue };
                visrange.get_or_insert(p.cone.height);
                fovtan.get_or_insert(p.cone.radius / p.cone.height);
                // the cone the player's PreTick of the frame before set, from the camera of the frame before that (each
                // frame's Ac is its end): the Ac before the last
                let m = if cam_frame + 1 == frame { cam_prev } else { None };
                let Some(m) = m else {
                    skipped += 1;
                    continue;
                };
                let c = sense::view_cone_player(&k, &m, visrange.unwrap(), fovtan.unwrap(), 1.0);
                cone_n += 1;
                let same = |a: f32, b: f32| a.to_bits() == b.to_bits();
                let ok = same(c.height, p.cone.height)
                    && same(c.radius, p.cone.radius)
                    && same(c.point_radius, p.cone.point_radius)
                    && same(c.inv_height, p.cone.inv_height)
                    && (0..3).all(|i| same(c.pos[i], p.cone.pos[i]) && same(c.dir[i], p.cone.dir[i]));
                if ok {
                    cone_ok += 1;
                } else if miss.len() < 12 {
                    miss.push(format!("{dir} f{frame} Z cone {:?} ours {:?}", p.cone, c));
                }
                continue;
            }
            if let Some(r) = line.strip_prefix("[sn] D 2 ") {
                for g in r.split('|').skip(1) {
                    let t: Vec<&str> = g.split_whitespace().collect();
                    if let (Some(id), Some(d), Some(aw)) = (t.first().and_then(|x| x.parse().ok()), t.get(1).and_then(|x| f(x)), t.get(3)) {
                        list.push((id, d, *aw == "1"));
                    }
                }
                continue;
            }
            if line.starts_with("[ai] ") && line.contains(" T cone ") {
                if let Some(s) = sense::senses(line).into_iter().next() {
                    far = s.far.or(far);
                    for tg in s.targets {
                        necks.entry(tg.id).or_insert(tg);
                    }
                }
                continue;
            }
            let Some(r) = line.strip_prefix("[sn] P b ") else { continue };
            let (Some(vr), Some(ft)) = (visrange, fovtan) else { continue };
            if list.is_empty() {
                continue;
            }
            let m = if cam_frame + 1 == frame { cam } else { None };
            let Some(mut m) = m else {
                skipped += 1;
                continue;
            };
            if neg {
                m[8] = -m[8];
                m[9] = -m[9];
                m[10] = -m[10];
            }
            let asked: HashSet<u32> = r
                .split('|')
                .skip(1)
                .filter_map(|g| {
                    let t: Vec<&str> = g.split_whitespace().collect();
                    (t.get(1) == Some(&"3") && t.get(5) == Some(&"2")).then(|| t.get(6)?.parse().ok()).flatten()
                })
                .collect();
            let cone = sense::view_cone_player(&k, &m, vr, ft, 1.0);
            let s = sense::Sense { frame, id: 2, cone, visrange: vr, team: 0, navy: false, far: None, targets: vec![] };
            for &(id, d, awake) in &list {
                if !(d <= vr * vr) {
                    break;
                }
                let Some(tg) = necks.get(&id) else {
                    skipped += 1;
                    continue;
                };
                // the camera's plane: the Z/T lines' `far` (the world camera's m_mid_plane)
                let s = sense::Sense { far, ..s.clone() };
                let t = sense::Target { dist_sq: d, ..tg.clone() };
                let Ok(p) = sense::perceives_player(&s, &t, !awake) else {
                    skipped += 1;
                    continue;
                };
                perc_n += 1;
                if p == asked.contains(&id) {
                    perc_ok += 1;
                } else if miss.len() < 24 {
                    miss.push(format!("{dir} f{frame} 2->{id}: perceived {p}, asked {} d {:.0} in {:?}", asked.contains(&id), d.sqrt(), cone.contains(t.neck)));
                }
            }
        }
    }
    for m in &miss {
        println!("  {m}");
    }
    println!("player sight: cone {cone_ok}/{cone_n}, perception {perc_ok}/{perc_n} (skipped {skipped}){}", if neg { " NEG" } else { "" });
    if neg {
        assert!(perc_ok < perc_n, "the control must part");
    } else {
        assert!(cone_n > 0 && perc_n > 0);
        assert_eq!(cone_ok, cone_n, "the cone");
        assert_eq!(perc_ok, perc_n, "the perception");
    }
}

/// Lane aibody7: the player's SensorTick (the base's, its PostTick) carried on its own outputs: each (2, target) slot's
/// visibility and flags from the record's start (the constructor's zeros) through every frame -- the base
/// SensorPreTick's fade and OnSetTargetVisible(false, fresh) for a target within m_visrange not asked (the `P b`
/// line's state-3 requests of viewer 2), and at the frame's end (`P B`) each registered request of viewer 2 (the `P a`
/// line: state 4, its age and ends) taken: OUR world's hits (Collide::batch, character hits off), func_0060B120's line
/// left, func_0060AA20 with the player's m_aiParams (AI_PARAMS()'s visual_sens 1; the perception's reach
/// max(data_00650A48, visual_range) -- SetViewRange(1000)'s, the Z cone's height), the line visibility over the AI
/// maps, blended by the age, OnSetTargetVisible(seen, the ray: not fresh). Held: every `[sn] Z` line's m_visibility of
/// each target (bit for bit) and every `[sim] Aa` line's flags' 0x200 (CheckDIShoot's assist, the camera's tick after
/// the PostTicks). FED (no V line of the player's own): the target's speed, light and stance -- func_0060AA20's factors
/// 1, 3, 4 off an AI's `V` line on the same target in the same frame (a take without one leaves that pair unknown until
/// the next Z line re-seeds it). Control `PTAKE_NEG=1`: the age doubled.
///
/// OPEN (a measurement, not held): sn3-meet6A + sn5-*: Z 1,637/1,841, Aa 0x200 92,688/92,713, 1,132 of 5,188 takes fed.
/// The first partings are the record's visibility an exact 2x ours -- `PTAKE_SENS=2` (visual_sens 2) meets them bit for
/// bit (1,646/1,841) -- yet nothing writes the player's m_aiParams.visual_sens (AI_PARAMS()'s 1.0; the AIs' V lines'
/// ages equal the P a lines', and every player take lands in its frame). Live (viewer `tlist.rs`): the snoozer's pass is
/// taken only where it is the same for every visibility (0 or positive), m_targetSum refused from the first enemy take.
#[test]
fn player_take_records() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_PSIGHT_RECS").unwrap_or_else(|_| format!("{home}/.cache/socom-sense/sn3-meet6A:{home}/.cache/socom-sense/sn5-meet6A:{home}/.cache/socom-sense/sn5-shoot"));
    common::require_records("player_sight_record", &recs);
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut eng = gamez::world::Engine::new();
    let world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
    let mats = sim::material::Materials::load(&mut files, "m51", world.default_material.as_deref()).expect("materials.rdr");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let maps = sim::aimap::AiMaps::load(&mut files, "m51", &ovl.zsealetc).expect("aimaps.mps");
    let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
    let consts = sim::vis::Consts::new(&ovl.zsealetc).expect("SensorTick's constants");
    let w = sim::vis::weights();
    let mut col = sim::collide::Collide::new(&world, &eng.assets);
    col.materials = Some(&mats);
    let neg = std::env::var("PTAKE_NEG").is_ok();
    // [Z vis, Aa 0x200, takes, takes unfed]
    let mut n = [[0usize; 2]; 2];
    let (mut takes, mut unfed) = (0usize, 0usize);
    let mut miss: Vec<String> = vec![];
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else { continue };
        let log = String::from_utf8_lossy(&log);
        let mut frame = 0usize;
        let mut dt = 0f32;
        let mut visrange: Option<f32> = None;
        let mut list: Vec<(u32, f32)> = vec![];
        let mut slots: HashMap<u32, sim::rayframe::Slot> = HashMap::new();
        let mut unknown: HashSet<u32> = HashSet::new();
        let mut regs: Vec<(u32, f32, [f32; 3], [f32; 3])> = vec![];
        let mut fed: HashMap<u32, (f32, f32, Option<u32>)> = HashMap::new();
        for line in log.lines() {
            if let Some(r) = line.strip_prefix("[sim] F ") {
                let t: Vec<&str> = r.split_whitespace().collect();
                frame = t.first().and_then(|x| x.parse().ok()).unwrap_or(frame);
                dt = t.get(2).and_then(|x| f(x)).unwrap_or(dt);
                list.clear();
                regs.clear();
                fed.clear();
                continue;
            }
            if line.starts_with("[sn] Z ") {
                let Some((p, _)) = sim::snooze::parse(line).into_iter().next() else { continue };
                visrange.get_or_insert(p.cone.height);
                for tg in &p.targets {
                    if tg.ty != 2 {
                        continue;
                    }
                    let ours = slots.get(&tg.id).map_or(0.0, |s| s.vis);
                    if unknown.remove(&tg.id) {
                        slots.entry(tg.id).or_default().vis = tg.visibility;
                        continue;
                    }
                    n[0][1] += 1;
                    if ours.to_bits() == tg.visibility.to_bits() {
                        n[0][0] += 1;
                    } else {
                        if miss.len() < 16 {
                            miss.push(format!("{dir} f{frame} Z 2->{}: vis {} ours {}", tg.id, tg.visibility, ours));
                        }
                        slots.entry(tg.id).or_default().vis = tg.visibility;
                    }
                }
                continue;
            }
            if let Some(r) = line.strip_prefix("[sn] D 2 ") {
                for g in r.split('|').skip(1) {
                    let t: Vec<&str> = g.split_whitespace().collect();
                    if let (Some(id), Some(d)) = (t.first().and_then(|x| x.parse().ok()), t.get(1).and_then(|x| f(x))) {
                        list.push((id, d));
                    }
                }
                continue;
            }
            if line.starts_with("[ai] ") && line.split_whitespace().nth(2) == Some("V") {
                if let Some(c) = sim::vis::calls(line).into_iter().next()
                    && let Some((p, _, _)) = c.perc.as_ref()
                {
                    let stance = match p.factor[4] {
                        x if x == 0.0 => Some(2),
                        x if x == 0.5 => Some(1),
                        _ => Some(0),
                    };
                    fed.entry(c.target).or_insert((p.factor[1], p.factor[3], stance));
                }
                continue;
            }
            if let Some(r) = line.strip_prefix("[sim] Aa n ") {
                for x in r.split_whitespace().skip(1) {
                    let Some((id, fl)) = x.split_once(':') else { break };
                    let (Ok(id), Ok(fl)) = (id.parse::<u32>(), u32::from_str_radix(fl, 16)) else { break };
                    if unknown.contains(&id) {
                        continue;
                    }
                    let ours = slots.get(&id).map_or(0, |s| s.flags);
                    n[1][1] += 1;
                    if ours & 0x200 == fl & 0x200 {
                        n[1][0] += 1;
                    } else if miss.len() < 16 {
                        miss.push(format!("{dir} f{frame} Aa 2->{id}: flags {fl:x} ours {ours:x}"));
                    }
                }
                continue;
            }
            let Some(vr) = visrange else { continue };
            let groups = |r: &str| -> Vec<Vec<String>> { r.split('|').skip(1).map(|g| g.split_whitespace().map(str::to_string).collect()).collect() };
            if let Some(r) = line.strip_prefix("[sn] P b ") {
                // the base SensorPreTick's walk (nearest first, ended past m_visrange): an unasked target fades
                let asked: HashSet<u32> = groups(r).iter().filter(|t| t.get(1).map(String::as_str) == Some("3") && t.get(5).map(String::as_str) == Some("2")).filter_map(|t| t.get(6)?.parse().ok()).collect();
                for &(id, d) in &list {
                    if !(d <= vr * vr) {
                        break;
                    }
                    if asked.contains(&id) {
                        continue;
                    }
                    let sl = slots.entry(id).or_default();
                    let (a, v) = sense::fade(sl.vis, dt);
                    sl.aware = a;
                    sl.vis = v;
                    sl.flags = sim::seen::on_visible_base(sl.flags, true, false);
                }
                continue;
            }
            if let Some(r) = line.strip_prefix("[sn] P a ") {
                for t in groups(r) {
                    if t.get(1).map(String::as_str) != Some("4") || t.get(5).map(String::as_str) != Some("2") {
                        continue;
                    }
                    let g = |i: usize| t.get(i).and_then(|x| f(x));
                    let (Some(id), Some(age)) = (t.get(6).and_then(|x| x.parse().ok()), g(4)) else { continue };
                    let (Some(a), Some(b), Some(c), Some(x), Some(y), Some(z)) = (g(8), g(9), g(10), g(11), g(12), g(13)) else { continue };
                    regs.push((id, age, [a, b, c], [x, y, z]));
                }
                continue;
            }
            if !line.starts_with("[sn] P B ") {
                continue;
            }
            // the player's SensorTick: each registered request taken
            for &(id, age, tail, tip) in &regs {
                let Some(&(_, d)) = list.iter().find(|x| x.0 == id) else { continue };
                takes += 1;
                let Some(&(speed, light, stance)) = fed.get(&id) else {
                    unfed += 1;
                    unknown.insert(id);
                    continue;
                };
                let sl = slots.entry(id).or_default();
                let mut pool = sim::dipool::Pool::default();
                let mut slot = 0;
                pool.request(&mut slot, tail, tip, 2, id, id);
                pool.reqs[slot - 1].state = 4;
                pool.reqs[slot - 1].index = 0;
                pool.reqs[slot - 1].age = if neg { age * 2.0 } else { age };
                sl.ray = slot;
                let mut set = vec![sim::collide::Set { word0: 2, tail, tip, buf: sim::dipool::HITS, mask: u32::MAX, ignore: None, hits: vec![] }];
                col.batch(&mut vu0, &mut set, &[std::ptr::null()]);
                let hits: Vec<sim::vis::Hit> = set[0].hits.iter().map(|h| sim::vis::Hit { pos: h.pos, material: h.material() as i32, node: String::from_utf8_lossy(&h.node).into_owned(), seal: 0, under: false }).collect();
                let max = if consts.min_range > vr { consts.min_range } else { vr };
                let mut inp = |a: [f32; 3], b: [f32; 3]| -> Result<sim::sight::Inputs, String> {
                    let line = sim::sight::line_visibility(&maps, a, b, 1).map_err(|e| e.to_string())?;
                    Ok(sim::sight::Inputs { left: 0.0, range: d.sqrt(), item190: false, max, inv: 1.0 / max, speed, vis: 0.0, stance, light, line, fog: 0.0, fog_vis: 0.0, flags: 0, sens: std::env::var("PTAKE_SENS").ok().and_then(|x| x.parse().ok()).unwrap_or(sim::sense::PLAYER_VISUAL_SENS) })
                };
                match sim::rayframe::take(&mut pool, sl, &|_| Some(hits.clone()), &mats, &mut inp, &w, &consts, false) {
                    Ok(Some(Some(a))) => sl.flags = sim::seen::on_visible_base(sl.flags, false, a.seen),
                    r => {
                        if miss.len() < 16 {
                            miss.push(format!("{dir} f{frame} take 2->{id}: {r:?}"));
                        }
                        unknown.insert(id);
                    }
                }
            }
        }
    }
    for m in &miss {
        println!("  {m}");
    }
    println!(
        "player take: Z visibility {}/{}, Aa 0x200 {}/{}; takes {takes} ({unfed} unfed: no AI V line on the target that frame){}",
        n[0][0], n[0][1], n[1][0], n[1][1], if neg { " NEG" } else { "" }
    );
    if neg {
        assert!(n[0][0] < n[0][1], "the control must part");
    } else {
        assert!(n[0][1] > 0 && n[1][1] > 0);
    }
}
