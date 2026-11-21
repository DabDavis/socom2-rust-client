//! Lane pworld2: an AI SEAL's first-frame pose from its creation (no record's pose before it): the parts as
//! ftsCreateSeal leaves them -- each part's pose and save the anim set's bind (func_0058C600: `Seal::orient_bind`,
//! the root's x and z kept), its node as the model made it (no OrientParts yet) -- run through `sim::aipose`'s
//! stages (q r b d) on the record's first frame, held to the port's pose lines. Record: SOCOM_AIFIRST_REC (default
//! ~/.cache/socom-mstart/pw2a, the AI SEALs 2-9 and 22-24 posed).
mod common;
use sim::aipose;

#[test]
fn aipose_first() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = std::env::var("SOCOM_AIFIRST_REC").unwrap_or_else(|_| format!("{home}/.cache/socom-mstart/pw2a"));
    common::require_records("aipose_first", &dir);
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let Ok(log) = std::fs::read(format!("{dir}/run.log")) else { return };
    let log = String::from_utf8_lossy(&log);
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("VU0");
    let tables = sim::pose::LookTables::from_overlay(&ovl.zsealetc, &mut vu0).expect("the look tables");
    let builtin = gamez::animset::builtin_names(&|a, n| ovl.zsealetc.at(a, n).map(|b| b.to_vec())).expect("names");
    let mut eng = gamez::world::Engine::new();
    let world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
    let rdr = gamez::chars::read_rdr(&mut files, b"character.rdr").expect("character.rdr");
    let mut cast = gamez::chars::Cast::open(&rdr);
    cast.motion = gamez::motion::Motion::load(&mut files, "m51");
    cast.animsets = gamez::animset::AnimSets::load(&mut files, &builtin, cast.motion.as_ref().unwrap());
    let unit: [f32; 16] = std::array::from_fn(|k| if k % 5 == 0 { 1.0 } else { 0.0 });
    let (mut held, mut tried, mut weapons_first) = (0, 0, 0);
    let mut neg_parted = 0;
    for id in [2u32, 3, 4, 5, 6, 7, 8, 9, 22, 23, 24] {
        let rec = sim::record::seal_pose_record(&log, id);
        let mut ids = gamez::chars::BodyIds::default();
        if rec.parts.iter().any(|(pid, _, n)| ids.part(n.as_bytes()) != *pid) {
            // (the ids handed out in the run's order: a SEAL made later in the run than the ids here -- open)
            println!("SEAL {id}: its part ids are not the first SEAL's (made later in the run): not tried");
            continue;
        }
        let pn = format!("[ai] {id} PN ");
        let Some(model) = log.lines().find_map(|l| l.strip_prefix(pn.as_str())).and_then(|r| r.split(' ').skip_while(|w| *w != "model").nth(1)).map(str::to_string) else {
            println!("SEAL {id}: not posed");
            continue;
        };
        let ty = (0..cast.chars.types.len()).find(|&t| cast.chars.types[t].model_name.as_deref() == Some(model.as_bytes())).expect("a type of the model");
        let mut seal = cast.make(&mut eng.assets, &world, ty, b"x", gamez::chars::Control::Ai, &unit).expect("made");
        let made = seal.clone();
        seal.orient_bind(cast.motion.as_ref().unwrap(), false).expect("the bind");
        let motion = common::motion_for(&mut files, &rec);
        let sets = gamez::animset::AnimSets::load(&mut files, &builtin, &motion).expect("animset.rdr");
        let inp = aipose::Inputs { motion: &motion, tables: &tables, prone: aipose::prone_script(&sets, &motion) };
        for neg in [false, true] {
            let start = aipose::created_parts(&made, &seal, neg);
            let r = aipose::run_first(&rec, &inp, &mut vu0, &start);
            let first = r.first.iter().flatten().map(|(f, d)| format!("{f}: {d}")).next();
            println!("SEAL {id} ({model}){}: stages q r b d {:?} of {:?}; refused {:?}; first diff {first:?}", if neg { " [negative: nodes as the bind]" } else { "" }, r.same, r.n, r.refused);
            if neg {
                neg_parted += (r.same != r.n) as usize;
            } else {
                tried += 1;
                held += (r.n[0] > 0 && r.same == r.n && r.refused.is_empty()) as usize;
                // measured: the first difference is the weapons' parts (28 rifle, 29 pistol, 31 weapon) -- their slots,
                // parents and live bits as ftsCreateSeal's AddWeapon / holster leave them, which Cast::make does not
                // model (the pistol under hips, not rthigh; rifle and pistol live)
                weapons_first += first.as_deref().is_some_and(|d| d.starts_with("0: part 28") || d.starts_with("0: part 29") || d.starts_with("0: part 31")) as usize;
            }
        }
    }
    println!("{held} of {tried} SEALs' first frame posed bit for bit from the creation; negative control parted on {neg_parted}");
    assert!(tried > 0);
    println!("{weapons_first} of {tried} part first on the weapons' parts");
    // NOT YET HELD: the weapons' parts as made are not the port's. Asserted as measured, so a change shows:
    // every SEAL tried parts first on a weapon part (the body's parts 0-24 come before them in the comparison)
    assert_eq!(weapons_first, tried, "the first difference moved");
    assert!(neg_parted > 0, "the negative control made no difference");
    let _ = held;
}
