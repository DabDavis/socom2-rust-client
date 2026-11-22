//! Lane pworld7: the draws LoadVehicle makes for each SEAL (`sim::mstart::PLAYER_DRAWS` / `AI_DRAWS`, `made`) held to
//! a mission record: every draw from LoadVehicles' first to the last SEAL's InitAiBrain against the `[rand]` lines --
//! the value AND its call site (the callers symbolised in the record's port binary: SetDefaultLookParams' look timer
//! 82ed7c5, SetScanTimer's Period 82edc82, SEAL_AI_PARAMS' SetTimes 851342a/8513452 under 81fbce5, CBlink 83c7e95,
//! RandomIndex 8281979) -- each AI's look before and after InitAiBrain's ClearLook against its `[ai] N l O` line
//! (ra 82ee4c8: CSealCtrl::ClearLook), and each SEAL's first blink (`m_nextT`) against its first pose line where the
//! record has them (pw2a). Negative control: lane pworld6's reading (the sixth draw a second look-timer Rfloat
//! before the scan timer) -- the scan timers then differ.
//! SOCOM_MSTART_REC: the record (default ~/.cache/socom-mstart/rec25a; pw2a has the pose lines).
use sim::goal::{Look, LookConsts};

fn site(t: &[&str]) -> &'static str {
    match (t[0], t[1], t[2]) {
        (_, "82ed7c5", _) => "look",
        (_, "82edc82", _) => "scan",
        (_, "851342a", "81fbce5") => "trig1",
        (_, "8513452", "81fbce5") => "trig2",
        (_, "83c7e95", _) => "blink",
        (_, "8281979", _) => "randidx",
        _ => "other",
    }
}

/// A pose line's (`P<tag> f ... lk <3 looks of 10> <m_org> <m_nextT>`) blink time.
fn blink_of(t: &[&str]) -> Option<f32> {
    let a = t.iter().position(|x| *x == "lk")? + 1;
    sim::record::hexf(t.get(a + 31)?)
}

#[test]
fn mstart_made() {
    let home = std::env::var("HOME").unwrap_or_default();
    let rec = std::env::var("SOCOM_MSTART_REC").unwrap_or_else(|_| format!("{home}/.cache/socom-mstart/rec25a"));
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let Ok(log) = std::fs::read_to_string(format!("{rec}/run.log")).or_else(|_| {
        gamez::runlog::read(format!("{rec}/run.log")).map(|b| String::from_utf8_lossy(&b).into_owned())
    }) else {
        assert!(std::env::var("SIM_ALLOW_SKIP").as_deref() == Ok("1"), "mstart_made: no {rec}/run.log");
        return;
    };
    // the record: draws since the last seed (value, site), the o lines' order, each id's ClearLook line, first pose line
    let mut seed = 0u32;
    let mut draws: Vec<(i32, &'static str)> = vec![];
    let mut os: Vec<u32> = vec![];
    let mut clear: std::collections::BTreeMap<u32, ([u32; 19], [u32; 19])> = Default::default();
    let mut blink: std::collections::BTreeMap<u32, f32> = Default::default();
    let mut started = false;
    let mut stop_draws = false;
    for l in log.lines() {
        if l.starts_with("[ms] N ") {
            stop_draws = true;
        }
        if let Some(r) = l.strip_prefix("[rand] seed ") {
            if !started {
                seed = r.trim().parse().unwrap();
                draws.clear();
            }
        } else if let Some(r) = l.strip_prefix("[rand] ") {
            let t: Vec<&str> = r.split(' ').collect();
            let s = site(&t);
            if s == "look" {
                started = true;
            }
            if !stop_draws {
                draws.push((t[4].parse::<i64>().unwrap() as i32, s));
            }
        } else if let Some(r) = l.strip_prefix("[ai] ") {
            let t: Vec<&str> = r.split(' ').collect();
            if t[0] == "o" && t.get(2) == Some(&"ffffffff") {
                let id: u32 = t[1].parse().unwrap();
                if !os.contains(&id) {
                    os.push(id);
                }
            } else if t.get(1) == Some(&"l") && t.get(2) == Some(&"O") && t.last() == Some(&"82ee4c8") {
                let id: u32 = t[0].parse().unwrap();
                let w = |from: usize| -> [u32; 19] { std::array::from_fn(|k| u32::from_str_radix(t[from + k], 16).unwrap()) };
                let a = t.iter().position(|x| *x == "lk").unwrap() + 1;
                let b = t.iter().rposition(|x| *x == "lk").unwrap() + 1;
                clear.entry(id).or_insert((w(a), w(b)));
            } else if t.get(1).is_some_and(|x| x.starts_with('P')) && t.get(2) == Some(&"f") {
                if let Some(b) = blink_of(&t[1..]) {
                    blink.entry(t[0].parse().unwrap()).or_insert(b);
                }
            }
        } else if let Some(r) = l.strip_prefix("[sim] ") {
            let t: Vec<&str> = r.split(' ').collect();
            if t[0].starts_with('P') && t.get(1) == Some(&"f") && let Some(b) = blink_of(&t) {
                blink.entry(2).or_insert(b);
            }
        }
    }
    drop(log);
    let first = draws.iter().position(|d| d.1 == "look").expect("a SEAL's look draw");
    // our stream: srand(seed), the record's draws before the first SEAL's skipped (the front end's, the turrets')
    let mut lcg = sim::ai::Lcg::srand(seed);
    for d in &draws[..first] {
        assert_eq!(lcg.rand(), d.0, "the LCG against the record before LoadVehicles");
    }
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let k = LookConsts::new(&ovl.zsealetc).expect("the look's constants");
    let maps = sim::aimap::AiMaps::load(&mut files, "m51", &ovl.zsealetc).expect("aimaps.mps");
    let z = files.open("run/sp/m51/readerm.zar").and_then(|f| gamez::zar::Zar::open(&f, 0, 1)).expect("readerm.zar");
    let v = z.root.find(b"vehicles.rdr").and_then(|k| z.fetch(k)).and_then(gamez::rdr::create).expect("vehicles.rdr");
    let entries = sim::mstart::read_vehicles(&v);
    struct R<'a>(&'a mut sim::ai::Lcg, Vec<i32>);
    impl sim::mstart::Rand for R<'_> {
        fn rand(&mut self) -> i32 {
            let v = self.0.rand();
            self.1.push(v);
            v
        }
    }
    let mut r = R(&mut lcg, vec![]);
    let out = sim::mstart::load_vehicles(&entries, &maps, 0, &mut r, &|_| true);
    let placed: Vec<&sim::mstart::Placed> = out.iter().filter_map(|o| if let sim::mstart::Outcome::Placed(p) = o { Some(p) } else { None }).collect();
    // our sites, in order (a Randomize's draws come before the making's)
    let mut ours: Vec<&str> = vec![];
    {
        let mut i = 0;
        for p in &placed {
            while i < r.1.len() && r.1[i] != p.draws[0] {
                ours.push("randidx");
                i += 1;
            }
            let s: &[&str] = if p.player { &["look", "scan", "blink"] } else { &["look", "scan", "trig1", "trig2", "blink", "look"] };
            ours.extend_from_slice(s);
            i += s.len();
        }
    }
    let recd = &draws[first..];
    let n = ours.len().min(recd.len());
    let same_val = r.1.iter().zip(recd).take_while(|(a, b)| **a == b.0).count();
    let same_site = ours.iter().zip(recd).take_while(|(a, b)| **a == b.1).count();
    println!("{rec_name}: {} SEALs placed ({} o lines); draws from the first SEAL's: ours {}, value equal in order {same_val}, call site equal in order {same_site} of {n}", placed.len(), os.len(), r.1.len(), rec_name = rec);
    assert_eq!(same_val, r.1.len(), "the draws' values");
    assert_eq!(same_site, ours.len(), "the draws' call sites");
    assert_eq!(os.len(), placed.len(), "one o line a SEAL");
    // the values
    let mut before_same = 0;
    let mut after_same = 0;
    let mut neg_same = 0;
    let mut blink_same = 0;
    let mut blinks = 0;
    let mask = |w: &[u32; 19]| -> Vec<u32> { w.iter().enumerate().filter(|(i, _)| ![3, 7, 8, 9, 13].contains(i)).map(|(_, x)| *x).collect() };
    for (p, id) in placed.iter().zip(&os) {
        let m = sim::mstart::made(p, &k, None).expect("made");
        if let Some(b) = blink.get(id) {
            blinks += 1;
            blink_same += (b.to_bits() == m.blink.to_bits()) as usize;
        }
        let Some((bw, aw)) = clear.get(id) else {
            assert!(p.player, "an AI with no ClearLook line");
            continue;
        };
        let before = Look::from_words(bw);
        let mine = m.look.words();
        before_same += (mask(&mine) == mask(bw) && (mine[3] & 0xffff) == (bw[3] & 0xffff)) as usize;
        let m2 = sim::mstart::made(p, &k, Some((before.flags, before.pad, before.mdir))).unwrap();
        after_same += (m2.brain.unwrap().words() == *aw) as usize;
        // negative control: pworld6's reading -- the scan timer on the making's second draw (a second look Rfloat first)
        let mut ctl = m.look;
        ctl.scan_timer[2] = 4.0 + 3.0 * (4.656_613e-10f32 * p.draws[2] as f32);
        neg_same += (mask(&ctl.words()) == mask(bw)) as usize;
    }
    let ais = clear.len();
    println!(
        "AI looks before InitAiBrain's ClearLook equal (but flags, pad, mdir): {before_same}/{ais}; after it, every word: {after_same}/{ais}; \
         first blink m_nextT equal {blink_same}/{blinks}; negative control (pworld6's sixth draw before the scan timer): {neg_same}/{ais}"
    );
    assert_eq!(before_same, ais);
    assert_eq!(after_same, ais);
    assert_eq!(blink_same, blinks);
    assert!(neg_same < ais);
}
