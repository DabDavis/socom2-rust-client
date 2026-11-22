//! Lane ai14: the SEALs' down probes meet the posed bodies (`Collide::set_chars`, `common::chars`' bodies) -- every
//! down probe of the PostTick batch (`[di] B` lines of type 1: CZSealBody's altitude probes, one GetIntersectBatch for
//! every SEAL) whose word carries bit 17 (m_altitude_characters: func_005B0840's SetAltitudeCharacters, CollidePlayers
//! met a prone or dead SEAL upright) walked against the world and the bodies, its character hits held to the line's.
//!
//! The bodies the batch meets are THIS frame's: each SEAL's parts after its PrePostTick (the d stage: OrientParts and
//! the tilt) at the frame's end place (`[sim] S`) -- though the batch's lines come before the player's `e` line, where
//! hitbox_record takes the last frame's bodies for other rays. Negative control: the last frame's bodies (s36-refuseC's
//! bravo1 over bravo2's prone `lcalf` at 4005-4007 parts from it).
//!
//! The asker's own body is its set's ignored node; a SEAL `common::chars::names` does not name (s36-refuse's walker 23,
//! Path1: no Xg line, no own probe before) is named from its probes here -- the ignored node of a type-1 line whose tail
//! is the SEAL's place at the frame's end, x and z.
//!
//! SOCOM_PROBE_RECS (':'-separated) overrides the records: s36-refuseC (socom-port lane S36: the teammates and walker
//! 23 posed; ai2's `s36-refuse seal 4 @4005`). s17-meet and s21-meet (ai2's other body hits) pose no SEAL but the
//! player: their bodies cannot be built (ai_brain feeds those hits from the record).
mod common;
use common::chars::{self, Bodies, Disc, Opts};

#[test]
fn probe_bodies_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_PROBE_RECS").unwrap_or_else(|_| format!("{home}/.cache/socom-ai/s36-refuseC"));
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    common::require_records("probe_bodies_record", &recs);
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let (mut probes, mut with, mut same, mut ctl_same, mut hits, mut unposed) = (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
    for dir in recs.split(':') {
        let mut files = gamez::files::Files::new(oracle::disc().unwrap());
        files.mount(Some(&game)).expect("the package");
        let log = gamez::runlog::read(format!("{dir}/run.log")).expect("run.log");
        let log = String::from_utf8_lossy(&log);
        let mut d2 = oracle::disc().unwrap();
        let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
        let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
        let frs = chars::frames(&log);
        let mut eng = gamez::world::Engine::new();
        let world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
        let mats = sim::material::Materials::load(&mut files, "m51", world.default_material.as_deref()).expect("materials");
        let mut bodies = Bodies::load(Disc { files: &mut files, ovl: &ovl, vu0: &mut vu0 }, &mut eng.assets, &world, &mats, &log, &frs).expect("the bodies");
        // the unnamed SEALs named from their own down probes
        for f in &frs {
            for d in f.di.iter().filter(|d| d.kind == b'B' && d.set.ty() == 1) {
                let Some(n) = &d.set.ignore else { continue };
                if bodies.names.values().any(|v| v == n) {
                    continue;
                }
                if let Some((&id, _)) = f.seals.iter().find(|(id, (p, _))| {
                    bodies.seals.contains_key(id) && !bodies.names.contains_key(id) && p[0].to_bits() == d.set.tail[0].to_bits() && p[2].to_bits() == d.set.tail[2].to_bits()
                }) {
                    println!("{dir}: SEAL {id} named {} by its down probe at {}", String::from_utf8_lossy(n), f.n);
                    bodies.names.insert(id, n.clone());
                    if let Some(s) = bodies.seals.get_mut(&id) {
                        s.node.name = n.clone();
                    }
                }
            }
        }
        let mut col = sim::collide::Collide::new(&world, &eng.assets);
        col.materials = Some(&mats);
        let mut first: Option<(usize, String)> = None;
        for (fi, f) in frs.iter().enumerate() {
            let ks: Vec<usize> = (0..f.di.len()).filter(|&k| f.di[k].kind == b'B' && f.di[k].set.ty() == 1 && f.di[k].set.alt_chars()).collect();
            if ks.is_empty() || fi == 0 {
                continue;
            }
            let (Some(now), Some(before)) = (bodies.nodes(f, Opts::default()).expect("bodies"), bodies.nodes(&frs[fi - 1], Opts::default()).expect("bodies")) else {
                first.get_or_insert((f.n, "a body unposed".into()));
                unposed += ks.len();
                continue;
            };
            for k in ks {
                probes += 1;
                let d = &f.di[k];
                col.set_chars(vec![]);
                let world_only: Vec<_> = bodies.walk_line(&mut col, &mut vu0, f, k, true).iter().map(chars::key).collect();
                let theirs: Vec<_> = d.hits.iter().map(chars::key).filter(|x| !world_only.contains(x)).collect();
                let mut res = [false; 2];
                for (i, nodes) in [&now, &before].into_iter().enumerate() {
                    col.set_chars(nodes.clone());
                    let ours: Vec<_> = bodies.walk_line(&mut col, &mut vu0, f, k, true).iter().map(chars::key).filter(|x| !world_only.contains(x)).collect();
                    let (mut a, mut b) = (ours.clone(), theirs.clone());
                    a.sort();
                    b.sort();
                    res[i] = a == b;
                    if i == 0 && !res[0] {
                        first.get_or_insert((f.n, format!("{:?}: ours {:?}, the port's {:?}", d.set.ignore.as_ref().map(|n| String::from_utf8_lossy(n).into_owned()), ours, theirs)));
                    }
                }
                if !theirs.is_empty() {
                    with += 1;
                    hits += theirs.len();
                }
                same += res[0] as usize;
                ctl_same += res[1] as usize;
            }
        }
        col.set_chars(vec![]);
        println!("{dir}: first differing {first:?}");
    }
    println!(
        "the down probes with m_altitude_characters: {probes}, {with} with body hits ({hits} hits); this frame's bodies {same}/{probes}; negative control (the last frame's bodies) {ctl_same}/{probes}; probes on frames a body is unposed (skipped) {unposed}"
    );
    assert!(with > 0, "no probe met a body");
    assert_eq!(same, probes, "a down probe's body hits differ");
    assert!(ctl_same < probes, "the negative control (the last frame's bodies) agrees");
}
