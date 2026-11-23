//! Lane sense4: InitAiBrain's view set-up ([`sim::sense::init_view`]: SetViewFOV, SetViewRange, the difficulty's
//! scales, the Navy SEAL's overrides) from the SEAL's AI params (`sim::aware::params`: the vehicles.rdr entry merged
//! over its character type, lane aistate's reader) held to the records: each AI SEAL's first `[ai] <id> T` line's
//! `vr <value> <goal>` and its cone's radius (`m_fovtan * m_visrange.Get()`, UpdateViewCone) and height, and its first
//! `W 1` line's target_delay (`sx`'s seventh word). The entry is found by the SEAL's first `a` place against every
//! entry's start cells (as aware_record). The camera's reach is the world's m_mid_plane (LoadWorld's: `play::
//! world_mid_plane`), which the T lines' `far` must equal. Control: the field of view unscaled (data_0064FFE8 1).
//! Records: SOCOM_VIEW_RECS (default sn3-meet6A, sn2-meet6E, sn-meetC), read through gamez::runlog.
mod common;
use std::collections::BTreeMap;

#[test]
fn view_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_VIEW_RECS").unwrap_or_else(|_| {
        ["sn3-meet6A", "sn2-meet6E", "sn-meetC"].map(|r| format!("{home}/.cache/socom-sense/{r}")).join(":")
    });
    common::require_records("view_record", &recs);
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut eng = gamez::world::Engine::new();
    let world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
    let mid = sim::play::world_mid_plane(&world).expect("the world's camera key");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let vc = sim::sense::ViewConsts::new(&ovl.zsealetc).expect("the view constants");
    let ac = sim::aitask::Consts::new(&ovl.zsealetc).expect("the AI constants").with_difficulty(None);
    let table = ac.difficulty_table.expect("data_0064FE60");
    let row = table[ac.difficulty as usize];
    println!("mid plane {mid}; {vc:?}; difficulty {} row {row:?}", ac.difficulty);
    let maps = sim::aimap::AiMaps::load(&mut files, "m51", &ovl.zsealetc).expect("aimaps.mps");
    let crdr = gamez::chars::read_rdr(&mut files, b"character.rdr").expect("character.rdr");
    let chars = gamez::chars::Characters::open(&crdr, &mut gamez::chars::BodyIds::default());
    let z = files.open("run/sp/m51/readerm.zar").and_then(|f| gamez::zar::Zar::open(&f, 0, 1)).expect("readerm.zar");
    let v = z.root.find(b"vehicles.rdr").and_then(|k| z.fetch(k)).and_then(gamez::rdr::create).expect("vehicles.rdr");
    let entries = sim::mstart::read_vehicles(&v);
    let mut starts: Vec<([f32; 3], usize)> = vec![];
    for (i, e) in entries.iter().enumerate() {
        if sim::aware::params(e, &chars).is_none() {
            continue;
        }
        for s in &e.start {
            if let Some(c) = maps.location_named(&s.name).and_then(|l| maps.cell_center(l)) {
                starts.push((c, i));
            }
        }
    }
    let far = sim::sense::view_far(Some(mid));
    let (mut held, mut seals, mut refused, mut ctl_diff, mut delays) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let (mut sens_held, mut sens_ctl) = (0usize, 0usize);
    let mut bad = vec![];
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let text = String::from_utf8_lossy(&log);
        let mut first: BTreeMap<u32, [f32; 3]> = Default::default();
        // id -> (vr value, goal, cone height, radius, far, team, navy)
        let mut tline: BTreeMap<u32, (f32, f32, f32, f32, f32, u32, bool)> = Default::default();
        let mut wdelay: BTreeMap<u32, f32> = Default::default();
        // (lane aibody24) the first V line's sens per viewer: m_aiParams.visual_sens in the SensorTick (halved in a group)
        let mut vsens: BTreeMap<u32, f32> = Default::default();
        let mut started = false;
        let h = |s: &str| sim::record::hexf(s);
        for l in text.lines() {
            if l.starts_with("[sim] F ") {
                started = true;
            }
            let Some(r) = l.strip_prefix("[ai] ") else { continue };
            let t: Vec<&str> = r.split(' ').collect();
            let Some(id) = t.first().and_then(|x| x.parse::<u32>().ok()) else { continue };
            let at = |w: &str| t.iter().position(|x| *x == w);
            match t.get(1) {
                Some(&"a") if started && t.get(2) == Some(&"pos") => {
                    if let (Some(x), Some(y), Some(zz)) = (t.get(3).and_then(|s| h(s)), t.get(4).and_then(|s| h(s)), t.get(5).and_then(|s| h(s))) {
                        first.entry(id).or_insert([x, y, zz]);
                    }
                }
                Some(&"T") if !tline.contains_key(&id) => {
                    let (Some(c), Some(vr), Some(f), Some(tm), Some(ns)) = (at("cone"), at("vr"), at("far"), at("tm"), at("ns")) else { continue };
                    let g = |i: usize| t.get(i).and_then(|s| h(s));
                    if let (Some(a), Some(b), Some(hh), Some(rr), Some(ff), Some(team)) =
                        (g(vr + 1), g(vr + 2), g(c + 5), g(c + 6), g(f + 1), t.get(tm + 1).and_then(|s| u32::from_str_radix(s, 16).ok()))
                    {
                        tline.insert(id, (a, b, hh, rr, ff, team, t.get(ns + 1) == Some(&"1")));
                    }
                }
                Some(&"V") if !vsens.contains_key(&id) => {
                    if let Some(v) = at("sens").and_then(|i| t.get(i + 1)).and_then(|s| h(s)) {
                        vsens.insert(id, v);
                    }
                }
                Some(&"W") if t.get(2) == Some(&"1") && !wdelay.contains_key(&id) => {
                    if let Some(d) = at("sx").and_then(|i| t.get(i + 7)).and_then(|s| h(s)) {
                        wdelay.insert(id, d);
                    }
                }
                _ => {}
            }
        }
        drop(text);
        drop(log);
        let mut per: BTreeMap<String, usize> = Default::default();
        for (id, (vr, goal, height, radius, rfar, team, navy)) in &tline {
            assert_eq!(*rfar, mid, "{dir}: SEAL {id}'s far is not the world's m_mid_plane");
            assert_eq!(*navy, team & 2 != 0, "{dir}: SEAL {id}: m_navyseal is not the team's bit 1");
            seals += 1;
            let Some(p) = first.get(id) else {
                refused += 1;
                continue;
            };
            let mut ents: Vec<usize> =
                starts.iter().filter(|s| ((s.0[0] - p[0]).powi(2) + (s.0[2] - p[2]).powi(2)).sqrt() < 1.0).map(|s| s.1).collect();
            ents.dedup();
            if ents.len() != 1 {
                refused += 1;
                continue;
            }
            let e = &entries[ents[0]];
            let params = sim::aware::params(e, &chars).unwrap();
            let (q, view) = sim::sense::init_view(&vc, &params, *navy, &row, ac.difficulty, far);
            let cone = view.fovtan * view.visrange;
            let ok = view.visrange.to_bits() == vr.to_bits()
                && view.visrange.to_bits() == goal.to_bits()
                && view.visrange.to_bits() == height.to_bits()
                && cone.to_bits() == radius.to_bits();
            let dl = wdelay.get(id).map(|d| d.to_bits() == q.target_delay.to_bits());
            if dl == Some(true) {
                delays += 1;
            }
            // (lane aibody24) the sightings' sens: InitAiBrain's visual_sens (the difficulty's column 4, a Navy SEAL's
            // 1.25 + 0.1 x difficulty), whole or halved (InGroup); the control the merged params' unscaled value
            let sn = vsens.get(id).map(|v| v.to_bits() == q.visual_sens.to_bits() || v.to_bits() == (q.visual_sens * 0.5).to_bits());
            match sn {
                Some(true) => sens_held += 1,
                Some(false) => bad.push(format!("{dir} {id}: sens {:?}, ours {}", vsens.get(id), q.visual_sens)),
                None => {}
            }
            if let Some(v) = vsens.get(id)
                && (v.to_bits() == params.visual_sens.to_bits() || v.to_bits() == (params.visual_sens * 0.5).to_bits())
            {
                sens_ctl += 1;
            }
            *per.entry(format!("{} navy {} vr {} r {}", String::from_utf8_lossy(&e.name), navy, view.visrange, cone)).or_default() += 1;
            if ok && dl != Some(false) {
                held += 1;
            } else {
                bad.push(format!("{dir} {id} {}: ours vr {} r {} delay {}; record vr {vr} {goal} h {height} r {radius} delay {:?}",
                    String::from_utf8_lossy(&e.name), view.visrange, cone, q.target_delay, wdelay.get(id)));
            }
            let cvc = sim::sense::ViewConsts { fov_scale: 1.0, ..vc };
            let (_, cv) = sim::sense::init_view(&cvc, &params, *navy, &row, ac.difficulty, far);
            if (cv.fovtan * cv.visrange).to_bits() != radius.to_bits() {
                ctl_diff += 1;
            }
        }
        for (k, n) in &per {
            println!("  {dir}: {n} x {k}");
        }
    }
    println!("view_record: {seals} SEALs: {held} held ({delays} with a W line's target_delay), {refused} without one entry; control (fov unscaled) {ctl_diff} differ; the sightings' sens {sens_held} held (control, the unscaled params: {sens_ctl} match)");
    assert!(sens_held > 0);
    for b in &bad {
        println!("  {b}");
    }
    assert!(bad.is_empty());
    assert!(held > 0);
}
