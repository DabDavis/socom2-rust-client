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
