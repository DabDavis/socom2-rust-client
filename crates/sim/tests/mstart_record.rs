//! Lane pworld: the mission's start without a record (`sim::mstart`: CMission::LoadVehicles' SEALs -- vehicles.rdr,
//! Randomize on newlib's LCG, the filter, the start's AI-map name to its cell's centre, GetDirQuat) held to the port's
//! mission record: the LCG's draws inside LoadVehicles against the `[rand]` lines (every draw is traced: the stream
//! from the record's last seed, the draws before LoadVehicles counted -- the front end's, not this module's), and each
//! SEAL's place and turn against the first world frame's `[ms] N` (the node's matrix after the first tick).
//! SOCOM_MSTART_REC: the record (default ~/.cache/socom-mstart/rec25a). MSTART_RANDOMIZE_SITE: the RandomIndex call
//! site in the record's binary (default rec25a's 8281979: socom-port mstart at the build that made it).
use sim::record::hexf;

#[test]
fn mstart_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let rec = std::env::var("SOCOM_MSTART_REC").unwrap_or_else(|_| format!("{home}/.cache/socom-mstart/rec25a"));
    let site = std::env::var("MSTART_RANDOMIZE_SITE").unwrap_or_else(|_| "8281979".into());
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let Ok(log) = gamez::runlog::read(format!("{rec}/run.log")) else {
        assert!(std::env::var("SIM_ALLOW_SKIP").as_deref() == Ok("1"), "mstart_record: no {rec}/run.log");
        return;
    };
    // the record: the draws (value, is it RandomIndex's) since the last seed before the first N line, and the N lines
    let mut seed: Option<u32> = None;
    let mut draws: Vec<(u32, bool)> = vec![];
    let mut n_lines: Vec<(String, [f32; 16])> = vec![];
    for l in log.split(|&b| b == b'\n') {
        let l = String::from_utf8_lossy(l);
        if let Some(r) = l.strip_prefix("[ms] N ") {
            let t: Vec<&str> = r.split(' ').collect();
            if n_lines.iter().any(|(n, _)| n == t[0]) {
                break;
            }
            n_lines.push((t[0].to_string(), std::array::from_fn(|k| f32::from_bits(u32::from_str_radix(t[2 + k], 16).unwrap()))));
            continue;
        }
        if !n_lines.is_empty() {
            continue;
        }
        if let Some(r) = l.strip_prefix("[rand] seed ") {
            seed = r.trim().parse().ok();
            draws.clear();
        } else if let Some(r) = l.strip_prefix("[rand] ") {
            let t: Vec<&str> = r.split(' ').collect();
            if let Some(w) = t.iter().position(|x| *x == "w0") {
                draws.push((t[w + 1].parse().unwrap(), t.contains(&site.as_str())));
            }
        }
    }
    drop(log);
    let seed = seed.expect("a seed");
    let first = draws.iter().position(|d| d.1).expect("a Randomize draw");
    let last = draws.iter().rposition(|d| d.1).unwrap();
    println!("{rec}: seed {seed}, {} draws before LoadVehicles' first Randomize, {} Randomize draws, {} N lines", first, draws.iter().filter(|d| d.1).count(), n_lines.len());
    // the mission's files
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let maps = sim::aimap::AiMaps::load(&mut files, "m51", &ovl.zsealetc).expect("aimaps.mps");
    let z = files.open("run/sp/m51/readerm.zar").and_then(|f| gamez::zar::Zar::open(&f, 0, 1)).expect("readerm.zar");
    let v = z.root.find(b"vehicles.rdr").and_then(|k| z.fetch(k)).and_then(gamez::rdr::create).expect("vehicles.rdr");
    let entries = sim::mstart::read_vehicles(&v);
    struct Rec<'a> {
        lcg: &'a mut sim::ai::Lcg,
        got: Vec<(u32, bool)>,
        next_r: bool,
    }
    impl sim::mstart::Rand for Rec<'_> {
        fn rand(&mut self) -> i32 {
            let v = self.lcg.rand();
            self.got.push((v as u32, std::mem::take(&mut self.next_r)));
            v
        }
        fn randomize(&mut self) {
            self.next_r = true;
        }
    }
    // where LoadVehicles' draws start: our first Randomize draw's offset into ours put on the record's first
    let probe = {
        let mut l = sim::ai::Lcg::srand(0);
        let mut r = Rec { lcg: &mut l, got: vec![], next_r: false };
        sim::mstart::load_vehicles(&entries, &maps, 0, &mut r, &|_| true);
        r.got.iter().position(|d| d.1).expect("our Randomize draw")
    };
    let start = first.checked_sub(probe).expect("LoadVehicles' start before the record's draws");
    // the stream from the seed to LoadVehicles: srand(seed), the record's draws before it counted (not this module's)
    let mut lcg = sim::ai::Lcg::srand(seed);
    let mut pre_same = 0;
    for d in &draws[..start] {
        pre_same += (lcg.rand() as u32 == d.0) as usize;
    }
    assert_eq!(pre_same, start, "the LCG from the seed against the record's draws before LoadVehicles");
    println!("LoadVehicles' first draw: the record's {start} since the seed");
    for ctl in [false, true] {
        let mut l2 = lcg.clone();
        let mut r = Rec { lcg: &mut l2, got: vec![], next_r: false };
        // negative control: the respawn's draw made even for one start (RandomIndex(0) drawing)
        let ents: Vec<sim::mstart::Entry> = if ctl {
            entries.iter().cloned().map(|mut e| {
                if e.start.len() == 1 {
                    e.start.push(e.start[0].clone());
                }
                e
            }).collect()
        } else {
            entries.clone()
        };
        let out = sim::mstart::load_vehicles(&ents, &maps, 0, &mut r, &|_| true);
        let rec_vals: Vec<(u32, bool)> = draws[start..=last].to_vec();
        let same = r.got.iter().zip(&rec_vals).take_while(|(a, b)| a == b).count();
        let placed: Vec<&sim::mstart::Placed> = out.iter().filter_map(|o| if let sim::mstart::Outcome::Placed(p) = o { Some(p) } else { None }).collect();
        let mut pos_same = 0;
        let mut quat_same = 0;
        let mut ys = vec![];
        let mut near_same = 0;
        for (name, m) in &n_lines {
            let Some(p) = placed.iter().find(|p| p.name == name.as_bytes()) else { continue };
            let mm = sim::throw::node_matrix(&p.quat, p.pos);
            if mm[12].to_bits() == m[12].to_bits() && mm[14].to_bits() == m[14].to_bits() {
                pos_same += 1;
            }
            if (0..12).all(|k| mm[k].to_bits() == m[k].to_bits() || (mm[k] == 0.0 && m[k] == 0.0)) {
                quat_same += 1;
            } else if (0..12).all(|k| (mm[k] - m[k]).abs() < 1e-6) {
                near_same += 1;
            }
            ys.push((name.clone(), p.pos[1], m[13]));
        }
        println!(
            "{}: {} entries, {} SEALs placed ({:?} others); draws (value, a Randomize's) {} of the record's {} from LoadVehicles' first to its last Randomize equal in order (ours {}); N lines {}: x, z equal {pos_same}, the turn equal {quat_same} (within 1e-6: {near_same})",
            if ctl { "negative control (one start drawn as two)" } else { "LoadVehicles" },
            entries.len(),
            placed.len(),
            out.iter().filter(|o| !matches!(o, sim::mstart::Outcome::Placed(_))).collect::<Vec<_>>(),
            same,
            rec_vals.len(),
            r.got.len(),
            n_lines.len()
        );
        if !ctl {
            println!("  the height: the cell's centre against the first tick's (the ground pin): {:?}", &ys[..ys.len().min(6)]);
            assert!(same >= rec_vals.len(), "the draws inside LoadVehicles");
            assert_eq!(pos_same, n_lines.len(), "every SEAL's x and z");
            // the turn: bit for bit where the first tick leaves m_quat as TeleportTo set it (32 of rec25a's 37); the
            // five facing NW (dir 7: GetDirQuat's w comes out negative) come back from the first tick with the
            // rotation re-derived (its last bits differ: the AI's first turn, not written here) -- held as a rotation
            assert!(quat_same + near_same == n_lines.len(), "every SEAL's turn");
        } else {
            assert!(same < rec_vals.len() || pos_same < n_lines.len(), "the negative control made no difference");
        }
    }
}
