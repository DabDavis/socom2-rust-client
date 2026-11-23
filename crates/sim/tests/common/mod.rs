//! What the record tests share (lane S8).

#[allow(dead_code)]
pub mod chars;

/// The records a test runs over must exist: none of them found FAILS the test (the records are
/// game-derived and live outside the repository, ~/.cache/socom-sim -- see each test's header for
/// how they are made), unless SIM_ALLOW_SKIP=1 lets it pass as a skip.
pub fn require_records(test: &str, recs: &str) {
    let found = recs.split(':').filter(|d| gamez::runlog::exists(format!("{d}/run.log"))).count();
    if found == 0 {
        if std::env::var("SIM_ALLOW_SKIP").as_deref() == Ok("1") {
            println!("SKIP: {test}: none of its records ({recs}) exist (SIM_ALLOW_SKIP=1)");
            return;
        }
        panic!("{test}: none of its records exist ({recs}); make them (socom-port tools/sim_record.sh, see the test's header) or set SIM_ALLOW_SKIP=1");
    }
}

/// The motion archives with the body's parts added as the record names them (lane S6's
/// `pose_record`, shared since lane S18).
#[allow(dead_code)]
pub fn motion_for(files: &mut gamez::files::Files, rec: &sim::record::Record) -> gamez::motion::Motion {
    motion_with(files, rec, true)
}

/// `weapons` false: the negative control -- the weapon's and pistol's parts not filed for BodyAddAnim.
#[allow(dead_code)]
pub fn motion_with(files: &mut gamez::files::Files, rec: &sim::record::Record, weapons: bool) -> gamez::motion::Motion {
    let mut motion = gamez::motion::Motion::load(files, "m51").expect("the motion archives");
    // the body's parts as the record names them, the ids handed out as Seal::make does
    let mut ids = gamez::chars::BodyIds::default();
    let mut named: Vec<(i32, Vec<u8>)> = vec![];
    for (id, _, name) in &rec.parts {
        // (lane aibody20) a part the record names "-" has no node (the Informant's rifle and pistol: an unarmed
        // type's AddWeapon parts): filed below under the slot's own name
        if name == "-" {
            continue;
        }
        let got = ids.part(name.as_bytes());
        assert_eq!(got, *id, "the part {name}'s id");
        named.push((*id, name.as_bytes().to_vec()));
    }
    // AddWeapon's rifle and pistol, NewBodyPart's launcher (not filed) and the weapon's part: each
    // part filed with its node made under its name
    for n in [&b"rifle"[..], b"pistol", b"launcher", b"weapon"] {
        let id = ids.part(n);
        if weapons && n != b"launcher" && !named.iter().any(|(i, _)| *i == id) {
            named.push((id, n.to_vec()));
        }
    }
    motion.add_body_named(&named, &mut ids);
    motion
}


/// Lane combat5: a `[rand]` caller (the port's return address) by its function's symbol, from the record's
/// `callers.txt` (`<hex address> <symbol>` per line, addr2line on the build that made the record) -- a record made
/// by a later build has its callers elsewhere; without the file, the address the older records' build had.
#[allow(dead_code)]
pub fn caller(dir: &str, symbol: &str, default: &str) -> String {
    std::fs::read_to_string(format!("{dir}/callers.txt"))
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.split_once(' ').filter(|(_, s)| *s == symbol).map(|(a, _)| a.to_string())))
        .unwrap_or_else(|| default.to_string())
}
