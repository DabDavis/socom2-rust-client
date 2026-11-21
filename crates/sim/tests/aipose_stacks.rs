//! Lane pworld4: an AI SEAL's first frame's blend stacks (`ka`..`kd`) from its creation with no record
//! (`sim::aipose::first_stacks`: BindAnimSet's type-1 blend, the AI's weapon anim kind, the anim step) held
//! bit for bit to the port's `[ai] <id> k<phase>` lines on pw2a. The AI's one input -- the weapon anim kind
//! func_005605A0 draws (its `rand()`) -- is the record's `kb` weapon id, and the weighted script GetScript
//! draws for it (PickVariant's `rand()`) the record's `kb` script. Negative controls: the kind not
//! taken; the anim step not run.
mod common;

#[test]
fn aipose_stacks() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = std::env::var("SOCOM_AIFIRST_REC").unwrap_or_else(|_| format!("{home}/.cache/socom-mstart/pw2a"));
    common::require_records("aipose_stacks", &dir);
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
    let builtin = gamez::animset::builtin_names(&|a, n| ovl.zsealetc.at(a, n).map(|b| b.to_vec())).expect("names");
    let rdr = gamez::chars::read_rdr(&mut files, b"character.rdr").expect("character.rdr");
    let mut cast = gamez::chars::Cast::open(&rdr);
    let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("VU0");
    let tables = sim::pose::LookTables::from_overlay(&ovl.zsealetc, &mut vu0).expect("the look tables");
    let mut eng = gamez::world::Engine::new();
    let world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
    cast.motion = gamez::motion::Motion::load(&mut files, "m51");
    cast.animsets = gamez::animset::AnimSets::load(&mut files, &builtin, cast.motion.as_ref().unwrap());
    let w = files
        .disc_file("run/zweapon.zar")
        .and_then(|f| gamez::zar::Zar::open(&f, 0, 1))
        .and_then(|z| z.root.find(b"zweapon.rdr").and_then(|k| z.fetch(k)).and_then(gamez::rdr::create))
        .map(|r| ui::equip::Weapons::read(&r))
        .expect("zweapon.rdr");
    cast.weapons = w.list.iter().map(|x| (x.name.clone(), x.id, x.model.clone())).collect();
    let gear = sim::pose::gear_of(&cast.chars);
    let unit: [f32; 16] = std::array::from_fn(|k| if k % 5 == 0 { 1.0 } else { 0.0 });
    let (mut posed, mut look_neg) = (0, 0);
    // the first world frame's trees (`[ms] N <name>` then its `[ms] T <depth> <name> <active> <16 words>`), in
    // LoadVehicles' order: the player (SEAL 2) first
    let mut trees: Vec<Vec<(String, [u32; 16])>> = vec![];
    for l in log.lines() {
        if l.starts_with("[ms] N player") && !trees.is_empty() {
            break;
        }
        if l.starts_with("[ms] N ") {
            trees.push(vec![]);
        } else if let Some(r) = l.strip_prefix("[ms] T ") {
            let w: Vec<&str> = r.split(' ').collect();
            if let (Some(t), true) = (trees.last_mut(), w.len() >= 19) {
                t.push((w[1].to_string(), std::array::from_fn(|i| u32::from_str_radix(w[3 + i], 16).unwrap_or(0))));
            }
        }
    }
    let (mut t_same, mut t_n, mut t_seals) = (0, 0, 0);
    let rd = |a: u32| f32::from_le_bytes(ovl.ftscore.at(a, 4).expect("OVL1").try_into().unwrap());
    let (ease, water) = sim::machine::dynamics(&mut files).expect("dynamics.rdr");
    let dy = sim::step::dynamics(&mut files).expect("dynamics.rdr");
    let (mut held, mut tried, mut neg, mut kinds) = (0, 0, 0, 0);
    for id in [2u32, 3, 4, 5, 6, 7, 8, 9, 22, 23, 24] {
        let rec = sim::record::seal_pose_record(&log, id);
        let mut ids = gamez::chars::BodyIds::default();
        if rec.parts.iter().any(|(pid, _, n)| ids.part(n.as_bytes()) != *pid) {
            println!("SEAL {id}: its part ids are not the first SEAL's: not tried");
            continue;
        }
        let pn = format!("[ai] {id} PN ");
        let Some(model) = log.lines().find_map(|l| l.strip_prefix(pn.as_str())).and_then(|r| r.split(' ').skip_while(|w| *w != "model").nth(1)).map(str::to_string) else {
            println!("SEAL {id}: not posed");
            continue;
        };
        let Some(k) = rec.frames.iter().position(|f| f.pose('q').is_some() && f.machine[1].is_some()) else { continue };
        let f = &rec.frames[k];
        let ty = (0..cast.chars.types.len()).find(|&t| cast.chars.types[t].model_name.as_deref() == Some(model.as_bytes())).expect("a type");
        let motion = common::motion_for(&mut files, &rec);
        let mut sets = gamez::animset::AnimSets::load(&mut files, &builtin, &motion).expect("animset.rdr");
        let types = sim::kit::item_variants(&mut sets, &ovl.zsealetc).expect("the statics");
        let set = sets.find(&cast.chars.types[ty].anim_sets[0]).expect("the type's anim set");
        let cx = sim::machine::Ctx {
            motion: &motion,
            sets: &sets,
            set,
            moves: sets.move_blends(set, &motion, types["CrouchStrafeLeft"]),
            types: types.clone(),
            slack: rd(0x3F3428),
            slack_t: rd(0x3F3420),
            ease,
            water,
            step_height: dy.step_height,
            picks: Default::default(),
            draws: Default::default(),
        };
        let dt = f.phases[0].as_ref().and_then(|a| a.mv.as_ref()).map_or(f.dt, |m| m.m_2e0);
        let weapon = f.machine[1].as_ref().map(|b| b.weapon_id);
        // the navy SEALs' kind 1 scripts are weighted: GetScript's PickVariant draw (its rand()) -- the record's
        // pick, as the machine's tests take it
        if let Some(kb) = &f.machine[1] {
            for b in &kb.stack.blends {
                if let Some(s) = b.anims[0].script {
                    cx.picks.borrow_mut().push((b.anims[0].id, s));
                }
            }
        }
        tried += 1;
        let ks = sim::aipose::first_stacks(&cx, dt, weapon);
        let mut same = 0;
        match &ks {
            Ok(ks) => {
                for p in 0..4 {
                    let Some(r) = &f.machine[p] else { continue };
                    // (f68/f6c before SealAnim: the constructor writes neither -- the port's host heap word)
                    let mut ours = ks[p].clone();
                    if p == 0 {
                        ours.f68 = r.f68;
                        ours.f6c = r.f6c;
                    }
                    match ours.diff(r) {
                        None => same += 1,
                        Some(d) => println!("SEAL {id} k{}: {d}", ['a', 'b', 'c', 'd'][p]),
                    }
                }
            }
            Err(e) => println!("SEAL {id}: refused {e}"),
        }
        println!("SEAL {id} ({model}, weapon kind {weapon:?}): {same} of 4 stacks bit for bit");
        held += (same == 4) as usize;
        // negative controls: the kind never taken (a SEAL whose kind changes), the anim step not run
        let nk = sim::aipose::first_stacks(&cx, dt, None).ok().map(|k| k[1].diff(f.machine[1].as_ref().unwrap()).is_some()).unwrap_or(true);
        let ns = sim::aipose::first_stacks(&cx, 0.0, weapon).ok().map(|k| k[1].diff(f.machine[1].as_ref().unwrap()).is_some()).unwrap_or(true);
        if weapon != Some(0) {
            neg += nk as usize;
            kinds += 1;
        }
        neg += ns as usize;
        // the whole first frame computed (sim::aipose::first_frame) and posed from the creation: the parts after
        // Tick (b) and PrePostTick (d) against the record's lines. The AI's inputs: the kind (above) and the look
        // ScanTick set (the q line's m_look and lq group, where the AI set one)
        let q = f.pose('q').unwrap();
        let look = (!q.looks[0].done).then(|| (q.looks[0].clone(), q.look_q.unwrap().0, q.look_q.unwrap().1));
        let quat = f.phases[0].as_ref().unwrap().quat;
        let pos = f.phases[0].as_ref().unwrap().pos;
        let mut seal = cast.make(&mut eng.assets, &world, ty, b"x", gamez::chars::Control::Ai, &unit).expect("made");
        let made = seal.clone();
        seal.orient_bind(cast.motion.as_ref().unwrap(), false).expect("the bind");
        let kit: Vec<Option<[f32; 16]>> = made.kit.iter().map(|n| n.as_ref().map(|n| n.matrix())).collect();
        let inp = sim::aipose::Inputs { motion: &motion, tables: &tables, prone: sim::aipose::prone_script(&sets, &motion) };
        for neg_look in [false, true] {
            if neg_look && look.is_none() {
                continue;
            }
            let ai = sim::aipose::AiFirst { weapon, look: if neg_look { None } else { look.clone() } };
            let fr = match sim::aipose::first_frame(&cx, dt, pos, quat, &ai) {
                Ok(fr) => fr,
                Err(e) => {
                    println!("SEAL {id}: the first frame refused: {e}");
                    continue;
                }
            };
            let mut start = sim::aipose::created_parts(&made, &seal, false);
            sim::aipose::kit_first_frame(&mut start, &made.items, &kit, gear).expect("the kit's first frame");
            let r = sim::aipose::run_first_free(&fr, &types, &inp, &mut vu0, &start);
            let (Some(pb), Some(pd)) = (r.parts_b.get(&fr.n), r.parts_d.get(&fr.n)) else {
                println!("SEAL {id}: not posed: refused {:?}", r.refused);
                continue;
            };
            let db = pb.diff(f.pose('b').unwrap());
            let dd = pd.diff(f.pose('d').unwrap());
            if neg_look {
                look_neg += (db.is_some() || dd.is_some()) as usize;
            } else {
                println!("SEAL {id}: the computed first frame posed: b {db:?}, d {dd:?}");
                posed += (db.is_none() && dd.is_none()) as usize;
                // the parts' nodes against the first world frame's tree (`[ms] T`, the port's after the frame)
                if let Some(tree) = trees.get(id as usize - 2) {
                    let (mut same, mut n) = (0, 0);
                    for p in pd.parts.iter().flatten() {
                        let Some(m) = sim::aipose::node_matrix(p) else { continue };
                        let Some((_, t)) = tree.iter().find(|(nm, _)| *nm == p.name) else { continue };
                        n += 1;
                        if m.map(f32::to_bits) == *t {
                            same += 1;
                        } else if same + 1 == n {
                            println!("SEAL {id}: node {} first differs: ours {:?}, [ms] T {:?}", p.name, m, t.map(f32::from_bits));
                        }
                    }
                    println!("SEAL {id}: {same} of {n} part nodes the [ms] T tree's bit for bit");
                    t_same += same;
                    t_n += n;
                    t_seals += (same == n && n > 0) as usize;
                }
            }
        }
    }
    println!("{held} of {tried} SEALs' first-frame stacks bit for bit from the creation; negative controls parted {neg}");
    assert!(tried > 0);
    assert_eq!(held, tried, "a first frame's stack not held");
    // each negative control parts: the anim step on every SEAL, the kind on every SEAL that takes one
    assert_eq!(neg, tried + kinds, "a negative control made no difference");
    println!("{posed} of {tried} SEALs' computed first frame posed bit for bit (b, d); the look not set parted {look_neg}");
    assert_eq!(posed, tried, "a computed first frame not posed bit for bit");
    assert!(look_neg > 0, "the look's negative control made no difference");
    println!("[ms] T: {t_seals} of {tried} SEALs' part nodes bit for bit ({t_same} of {t_n} nodes)");
    assert_eq!(t_seals, tried, "a SEAL's part nodes not the [ms] T tree's");
}
