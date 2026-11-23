//! Lane loop2: the mission played again (the exit screen's ReplayMission offline: theGame.Pop(1), CCoreState::OnPop(1),
//! CMission::ReOpen_Load's LoadVehicles) held to the port record loop2-replay-1 (port test/sim_combat_replay.pad:
//! cb-die-1's pad, then the exit screen's cross; `PLAT_CB_PLAYER_WEAK=1 PLAT_CB_TRACE=1 PLAT_ST_TRACE=1
//! PLAT_RAND_TRACE=1 PLAT_ZANIM_TRACE=4 SIM=1`): the stream is NOT seeded again -- the record's only `[rand] seed`
//! lines are zsys_init's two at boot -- so the replay's LoadVehicles draws (RandomDraw, the record's caller 828e229)
//! go on from the stream as the first mission left it: srand(the last seed) stepped over every draw the record made
//! since (the first mission's, the exit screen's), then `sim::mstart::load_vehicles`, its draws and each SEAL's place
//! against the replay's first world frame's `[ms] N`. Negative control: the stream seeded again as a first start is
//! (srand(seed), srand(rand())) -- what the Rust viewer's replay did before lane loop2.
//! SOCOM_REPLAY_REC (default ~/.cache/socom-combat/loop2-replay-1), REPLAY_SITE (828e229).

#[test]
fn replay_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let rec = std::env::var("SOCOM_REPLAY_REC").unwrap_or_else(|_| format!("{home}/.cache/socom-combat/loop2-replay-1"));
    let site = std::env::var("REPLAY_SITE").unwrap_or_else(|_| "828e229".into());
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let Ok(log) = gamez::runlog::read(format!("{rec}/run.log")) else {
        assert!(std::env::var("SIM_ALLOW_SKIP").as_deref() == Ok("1"), "replay_record: no {rec}/run.log");
        return;
    };
    let mut seeds: Vec<u32> = vec![];
    let mut draws: Vec<(u32, bool)> = vec![];
    let mut replay_at: Option<usize> = None;
    let mut n_lines: Vec<(String, [f32; 16])> = vec![];
    for l in log.split(|&b| b == b'\n') {
        if let Some(r) = l.strip_prefix(b"[rand] ") {
            let r = std::str::from_utf8(r).unwrap_or("");
            if let Some(s) = r.strip_prefix("seed ") {
                seeds.push(s.trim().parse().unwrap());
                draws.clear();
                continue;
            }
            let mut t = r.split(' ');
            let (Some(caller), Some(v)) = (t.next(), t.next()) else { continue };
            draws.push((v.trim().parse().unwrap(), caller == site));
            continue;
        }
        if replay_at.is_none() {
            if l.windows(26).any(|w| w == b"UI ReplayMission(NA) -> do") {
                replay_at = Some(draws.len());
            }
            continue;
        }
        if let Some(r) = l.strip_prefix(b"[ms] N ") {
            let r = String::from_utf8_lossy(r);
            let t: Vec<&str> = r.split(' ').collect();
            if n_lines.iter().any(|(n, _)| n == t[0]) {
                break;
            }
            n_lines.push((t[0].to_string(), std::array::from_fn(|k| f32::from_bits(u32::from_str_radix(t[2 + k], 16).unwrap()))));
        }
    }
    drop(log);
    let replay_at = replay_at.expect("the exit screen's ReplayMission");
    println!("{rec}: seeds {seeds:?}; {} draws since the last seed, the replay at draw {replay_at}; {} N lines after it", draws.len(), n_lines.len());
    assert_eq!(seeds.len(), 2, "zsys_init's two seeds and no other (the replay seeds nothing)");
    let seed = *seeds.last().unwrap();
    let first = (replay_at..draws.len()).find(|&i| draws[i].1).expect("the replay's LoadVehicles draw");
    let last = (first..draws.len()).take_while(|&i| i - first < 4096).filter(|&i| draws[i].1).last().unwrap();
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
    let probe = {
        let mut l = sim::ai::Lcg::srand(0);
        let mut r = Rec { lcg: &mut l, got: vec![], next_r: false };
        sim::mstart::load_vehicles(&entries, &maps, 0, &mut r, &|_| true);
        r.got.iter().position(|d| d.1).expect("our Randomize draw")
    };
    let start = first - probe;
    // the stream carried: srand(seed), every draw the record made since (the first mission's, the exit screen's)
    let mut lcg = sim::ai::Lcg::srand(seed);
    let mut pre_same = 0;
    for d in &draws[..start] {
        pre_same += (lcg.rand() as u32 == d.0) as usize;
    }
    assert_eq!(pre_same, start, "the LCG from the seed against the record's draws up to the replay's LoadVehicles");
    println!("the replay's LoadVehicles: its first draw the record's {start} since the seed ({} after the cross)", start - replay_at);
    for ctl in [false, true] {
        let mut l2 = if ctl {
            let mut l = sim::ai::Lcg::srand(37);
            let s2 = l.rand() as u32;
            sim::ai::Lcg::srand(s2)
        } else {
            lcg.clone()
        };
        let mut r = Rec { lcg: &mut l2, got: vec![], next_r: false };
        let out = sim::mstart::load_vehicles(&entries, &maps, 0, &mut r, &|_| true);
        let rec_vals: Vec<(u32, bool)> = draws[start..=last].to_vec();
        let same = r.got.iter().zip(&rec_vals).take_while(|(a, b)| a == b).count();
        let placed: Vec<&sim::mstart::Placed> = out.iter().filter_map(|o| if let sim::mstart::Outcome::Placed(p) = o { Some(p) } else { None }).collect();
        let (mut pos_same, mut turn_same) = (0, 0);
        for (name, m) in &n_lines {
            let Some(p) = placed.iter().find(|p| p.name == name.as_bytes()) else { continue };
            let mm = sim::throw::node_matrix(&p.quat, p.pos);
            if mm[12].to_bits() == m[12].to_bits() && mm[14].to_bits() == m[14].to_bits() {
                pos_same += 1;
            }
            if (0..12).all(|k| (mm[k] - m[k]).abs() < 1e-6) {
                turn_same += 1;
            }
        }
        println!(
            "{}: {} SEALs placed; draws {same} of the record's {} equal in order (ours {}); N lines {}: x, z equal {pos_same}, the turn (within 1e-6) {turn_same}",
            if ctl { "negative control (the stream seeded again)" } else { "the replay's LoadVehicles" },
            placed.len(),
            rec_vals.len(),
            r.got.len(),
            n_lines.len()
        );
        if !ctl {
            assert!(same >= rec_vals.len(), "the draws inside the replay's LoadVehicles");
            assert_eq!(pos_same, n_lines.len(), "every SEAL's x and z");
            assert_eq!(turn_same, n_lines.len(), "every SEAL's turn");
        } else {
            assert!(same < rec_vals.len(), "the negative control made no difference");
        }
    }
}
