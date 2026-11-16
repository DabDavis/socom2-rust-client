//! The blend machine (lane S4, `sim::machine`, `sim::mrun`) held to the port's records made with the
//! machine's lines (socom-port `tools/sim_record.sh` after its lane S4 commit: `[sim] k<phase>`,
//! `[sim] T`). SOCOM_MACHINE_RECS, default ~/.cache/socom-sim/s4-{walk,turn,move,stance,slope}1 and
//! s4-wall2-1.
use sim::{machine, mrun, record};

#[test]
fn machine_records() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_MACHINE_RECS").unwrap_or_else(|_| {
        ["s4-walk1", "s4-turn1", "s4-move1", "s4-stance1", "s4-slope1", "s4-wall2-1"]
            .map(|r| format!("{home}/.cache/socom-sim/{r}"))
            .join(":")
    });
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with("/m51.zdb"))
        .expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut eng = gamez::world::Engine::new();
    let world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
    let mats = sim::material::Materials::load(&mut files, "m51", world.default_material.as_deref()).expect("materials");
    let motion = gamez::motion::Motion::load(&mut files, "m51").expect("the motion archives");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let builtin = gamez::animset::builtin_names(&|a, n| ovl.zsealetc.at(a, n).map(|b| b.to_vec())).expect("names");
    let sets = gamez::animset::AnimSets::load(&mut files, &builtin, &motion).expect("animset.rdr");
    let (ease, water) = machine::dynamics(&mut files).expect("dynamics.rdr");
    // the slacks: OVL1 data 0x3F3428 and 0x3F3420
    let rd = |a: u32| f32::from_le_bytes(ovl.ftscore.at(a, 4).expect("OVL1").try_into().unwrap());
    let (slack, slack_t) = (rd(0x3F3428), rd(0x3F3420));
    println!("ease {ease:?} water {water:?} slack {slack} {slack_t}");
    for dir in recs.split(':') {
        let Ok(log) = std::fs::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let rec = record::parse_with_di(&String::from_utf8_lossy(&log));
        // the player's set (character.rdr's SEAL types: "Seal anim set" first)
        let set = sets.find(b"Seal anim set").expect("the SEALs' anim set");
        let csl = rec.types["CrouchStrafeLeft"];
        assert_eq!(
            rec.slack.map(|s| (s.0.to_bits(), s.1.to_bits())),
            Some((slack.to_bits(), slack_t.to_bits())),
            "{dir}: the slacks"
        );
        assert_eq!(
            rec.ease.map(|e| e.map(f32::to_bits)),
            Some(ease.map(f32::to_bits)),
            "{dir}: the easing rates"
        );
        let cx = machine::Ctx {
            motion: &motion,
            sets: &sets,
            set,
            moves: sets.move_blends(set, &motion, csl),
            types: rec.types.clone(),
            slack,
            slack_t,
            ease,
            water,
            picks: Default::default(),
        };
        println!("{dir}: set {set} {:?}", String::from_utf8_lossy(sets.names()[set]));
        let mut col = sim::collide::Collide::new(&world, &eng.assets);
        col.materials = Some(&mats);
        let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
        let free = mrun::run(&rec, &cx, false, Some((&mut col, &mut vu0)));
        println!("{dir} free: {free:?}");
        let rs = mrun::run(&rec, &cx, true, Some((&mut col, &mut vu0)));
        println!(
            "{dir} resynced: {:?}",
            (
                rs.frames,
                rs.ticked,
                rs.a_same,
                rs.b_same,
                rs.vel_same,
                rs.cuts_same,
                rs.resyncs,
                &rs.refused,
                &rs.first_a_diff,
                &rs.first_b_diff,
                &rs.first_vel_diff,
                rs.stretches.iter().filter(|s| s.1 > 0).collect::<Vec<_>>()
            )
        );
    }
}
