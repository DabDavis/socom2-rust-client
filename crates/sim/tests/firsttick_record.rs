//! Lane pworld2: the SEALs' first tick held to the port's mission record -- each SEAL's height after the first
//! world frame (`[ms] N`'s y: the first tick's ground pin) against `sim::world::ground_pin` from the place
//! LoadVehicle gave it (the AI map cell's centre, `sim::mstart`). SOCOM_MSTART_REC: the record (default
//! ~/.cache/socom-mstart/rec25a). Measured: 17 of rec25a's 37 bit for bit; the other 20 lie 0.02-0.94 under the
//! ground found (the body's first Tick -- its fall and PostCheckDIDown's pin -- not run: the player chain's).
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
    let mut n_lines: Vec<(String, [f32; 16])> = vec![];
    use std::io::BufRead;
    for l in std::io::BufReader::new(f).split(b'\n') {
        let l = l.unwrap();
        let Some(r) = l.strip_prefix(b"[ms] N ") else {
            continue;
        };
        let r = String::from_utf8_lossy(r);
        let t: Vec<&str> = r.split(' ').collect();
        if n_lines.iter().any(|(n, _)| n == t[0]) {
            break;
        }
        n_lines.push((t[0].to_string(), std::array::from_fn(|k| f32::from_bits(u32::from_str_radix(t[2 + k], 16).unwrap()))));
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
    let mats = sim::material::Materials::load(&mut files, "m51", world.default_material.as_deref()).expect("materials");
    let mut col = sim::collide::Collide::new(&world, &eng.assets);
    col.materials = Some(&mats);
    let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("VU0");
    let (mut same, mut near, mut far) = (0, 0, vec![]);
    for (name, m) in &n_lines {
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
    println!("{rec}: {} SEALs; the first tick's height: {same} bit for bit, {near} within 0.01, {} not: {far:?}", n_lines.len(), far.len());
    // negative control: the cell's centre kept (no pin)
    let kept = n_lines
        .iter()
        .filter(|(_, m)| maps.location([m[12], m[13], m[14]]).and_then(|l| maps.cell_center(l)).is_some_and(|c| c[1].to_bits() == m[13].to_bits()))
        .count();
    println!("negative control (the cell's centre kept): {kept} of {} bit for bit", n_lines.len());
    assert!(kept < same, "the negative control made no difference");
    // measured on rec25a: 17 of 37 bit for bit -- the rest sit below the ground found (0.02-0.94: the body's first
    // Tick, its fall and PostCheckDIDown's pin on the slope, the player's chain -- lane pplayer's sim::play -- not run
    // here); held as a floor, not presented as matching
    assert!(same >= 17, "the first-tick height: {same} bit for bit, was 17");
}
