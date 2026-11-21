//! Lane pworld2: the SEALs' first tick held to the port's mission record -- each SEAL's height after the first
//! world frame (`[ms] N`'s y) against `sim::world::first_tick_y`: the first tick's ground probe (func_005B0840, queued
//! in PrePostTick before its OrientParts) off the root part's node AS MADE (the model's skel_root: no OrientParts has
//! run yet -- the port's pose lines show it, (0, 11.67, 0.533434) in the SEAL's frame, record pw2a below) and its
//! answer (func_005B0420: the hit SealProcessAltitude takes within 1 of the probe, plus its material's
//! FOOT_STEP_OFFSET), from the place LoadVehicle gave the SEAL (`sim::mstart`: the AI map cell's centre).
//! SOCOM_MSTART_REC: the record (default ~/.cache/socom-mstart/rec25a; pw2a -- socom-port mstart 26e12b7's build,
//! `PLAT_AI_TRACE=1 PLAT_SIM_TRACE=1 PLAT_DI_TRACE=1 PLAT_POSE_TRACE=2 PLAT_POSE_IDS=2,3,4,5,6,7,8,9,22,23,24
//! PLAT_RAND_TRACE=2 PAD=test/mstart_region.pad PLAT_GS_RECORD_EXIT=1 tools/mstart_record.sh
//! ~/.cache/socom-mstart/pw2a 5500:1` -- is the same run to its first world frame: every `[ms] N` line equal, with
//! the probes' `[di] B` and the pose lines). Negative controls: the cell's centre kept; the root posed by the bind
//! (OrientParts' creation pose) in place of the node as made; the PS2's lowest-hit rule (the highest within 6.5,
//! lane pworld2's first guess, `ground_pin`).
mod common;

#[test]
fn firsttick_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let rec = std::env::var("SOCOM_MSTART_REC").unwrap_or_else(|_| format!("{home}/.cache/socom-mstart/rec25a"));
    common::require_records("firsttick_record", &rec);
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let Ok(f) = std::fs::File::open(format!("{rec}/run.log")) else { return };
    // the first world frame's N lines (the SEALs' node matrices after the first tick)
    let mut n_lines: Vec<(String, String, [f32; 16])> = vec![];
    use std::io::BufRead;
    for l in std::io::BufReader::new(f).split(b'\n') {
        let l = l.unwrap();
        let Some(r) = l.strip_prefix(b"[ms] N ") else {
            continue;
        };
        let r = String::from_utf8_lossy(r);
        let t: Vec<&str> = r.split(' ').collect();
        if n_lines.iter().any(|(n, _, _)| n == t[0]) {
            break;
        }
        n_lines.push((t[0].to_string(), t[1].to_string(), std::array::from_fn(|k| f32::from_bits(u32::from_str_radix(t[2 + k], 16).unwrap()))));
    }
    assert!(!n_lines.is_empty(), "no [ms] N lines");
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let maps = sim::aimap::AiMaps::load(&mut files, "m51", &ovl.zsealetc).expect("aimaps.mps");
    let mut eng = gamez::world::Engine::new();
    let world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
    // each model's root part as made (cast.make: the model's skel_root node, no OrientParts) and as the bind poses it
    let mut made: std::collections::HashMap<String, ([f32; 3], [f32; 3])> = Default::default();
    {
        let rdr = gamez::chars::read_rdr(&mut files, b"character.rdr").expect("character.rdr");
        let mut cast = gamez::chars::Cast::open(&rdr);
        cast.motion = gamez::motion::Motion::load(&mut files, "m51");
        let builtin = gamez::animset::builtin_names(&|a, n| ovl.zsealetc.at(a, n).map(|b| b.to_vec())).expect("names");
        cast.animsets = gamez::animset::AnimSets::load(&mut files, &builtin, cast.motion.as_ref().unwrap());
        let unit: [f32; 16] = std::array::from_fn(|k| if k % 5 == 0 { 1.0 } else { 0.0 });
        for ty in 0..cast.chars.types.len() {
            let Some(model) = cast.chars.types[ty].model_name.as_ref().map(|n| String::from_utf8_lossy(n).into_owned()) else { continue };
            if made.contains_key(&model) {
                continue;
            }
            let Some(mut seal) = cast.make(&mut eng.assets, &world, ty, b"x", gamez::chars::Control::Ai, &unit) else { continue };
            let as_made = sim::world::root_of(&seal.node).expect("skel_root");
            seal.orient_bind(cast.motion.as_ref().unwrap(), true);
            let bound = sim::world::root_of(&seal.node).expect("skel_root");
            made.insert(model, (as_made, bound));
        }
    }
    let mats = sim::material::Materials::load(&mut files, "m51", world.default_material.as_deref()).expect("materials");
    let mut col = sim::collide::Collide::new(&world, &eng.assets);
    col.materials = Some(&mats);
    let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("VU0");
    let (mut same, mut near, mut far) = (0, 0, vec![]);
    for (name, _, m) in &n_lines {
        let loc = maps.location([m[12], m[13], m[14]]).expect("the SEAL's cell");
        let c = maps.cell_center(loc).expect("the cell's centre");
        let start = [m[12], c[1], m[14]];
        let y = sim::world::ground_pin(&mut col, &mut vu0, start);
        match y {
            Some(y) if y.to_bits() == m[13].to_bits() => same += 1,
            Some(y) if (y - m[13]).abs() < 0.01 => near += 1,
            _ => far.push(format!("{name}: start {} ours {y:?} the record's {}", c[1], m[13])),
        }
    }
    let dy = sim::step::dynamics(&mut files).expect("dynamics.rdr");
    let mut run = |bind: bool| {
        let (mut same, mut far) = (0, vec![]);
        for (name, model, m) in &n_lines {
            let loc = maps.location([m[12], m[13], m[14]]).expect("the SEAL's cell");
            let c = maps.cell_center(loc).expect("the cell's centre");
            let rot = [[m[0], m[1], m[2]], [m[4], m[5], m[6]], [m[8], m[9], m[10]]];
            let r = made.get(model).map(|x| if bind { x.1 } else { x.0 });
            let y = r.ok_or("the model not made").and_then(|r| sim::world::first_tick_y(&mut col, &mut vu0, &mats, dy.ground_touch, [m[12], c[1], m[14]], rot, r, 0));
            match y {
                Ok(Some(y)) if y.to_bits() == m[13].to_bits() => same += 1,
                _ => far.push(format!("{name}: ours {y:?} the record's {}", m[13])),
            }
        }
        (same, far)
    };
    let (psame, pfar) = run(false);
    println!("{rec}: {} SEALs; the first tick's probe: {psame} bit for bit; not: {pfar:?}", n_lines.len());
    let (bsame, _) = run(true);
    println!("negative control (the root as the bind poses it): {bsame} of {}", n_lines.len());
    println!("negative control (ground_pin: the highest within 6.5): {same} bit for bit, {near} within 0.01, {} not", far.len());
    // negative control: the cell's centre kept (no pin)
    let kept = n_lines
        .iter()
        .filter(|(_, _, m)| maps.location([m[12], m[13], m[14]]).and_then(|l| maps.cell_center(l)).is_some_and(|c| c[1].to_bits() == m[13].to_bits()))
        .count();
    println!("negative control (the cell's centre kept): {kept} of {} bit for bit", n_lines.len());
    assert_eq!(psame, n_lines.len(), "the first tick's height");
    assert!(bsame < psame && same < psame && kept < psame, "a negative control made no difference");
}
