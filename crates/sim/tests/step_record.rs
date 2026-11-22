//! The step after the move (lane S3, `sim::step`: func_005483D0) held to the port's records made with
//! PLAT_DI_TRACE=1 (socom-port `tools/sim_record.sh`). SOCOM_STEP_RECS, default
//! ~/.cache/socom-sim/s8-{walk,turn,move,stance,slope,wall2}-1 (lane S8, the newlib rand; earlier fix-*).
mod common;
use sim::{body, collide, material, record, step};

#[test]
fn step_records() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_STEP_RECS").unwrap_or_else(|_| {
        ["s8-walk-1", "s8-turn-1", "s8-move-1", "s8-stance-1", "s8-slope-1", "s8-wall2-1"].map(|r| format!("{home}/.cache/socom-sim/{r}")).join(":")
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
    let dy = step::dynamics(&mut files).expect("dynamics.rdr");
    let mut eng = gamez::world::Engine::new();
    let world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
    let mats = material::Materials::load(&mut files, "m51", world.default_material.as_deref()).expect("materials");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let mut vu0 = body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
    println!("dynamics {dy:?}");
    common::require_records("step_record", &recs);
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let rec = record::parse_with_di(&String::from_utf8_lossy(&log));
        let mut col = collide::Collide::new(&world, &eng.assets);
        col.materials = Some(&mats);
        let r = step::run(&rec, &dy, &mats, &mut col, &mut vu0, std::env::var("STEP_HITS").as_deref() == Ok("record"));
        println!("{dir}: {r:#?}");
        let c = step::run_chain(&rec, &dy, &mats, &mut col, &mut vu0, false);
        println!("{dir} chained: {c:#?}");
        let ticked = c.frames - c.held_same;
        assert_eq!(c.f40_same, c.frames, "{dir}: m_f40 (Tick's gates)");
        assert!(c.refused.is_empty(), "{dir}: refused {:?}", c.refused);
        assert_eq!(c.cnp_same + c.foot_pins, ticked, "{dir}: ComputeNextPosition's m_f44");
        assert_eq!(c.pos_same, ticked, "{dir}: the step onto the node");
        assert_eq!(c.y_same + c.y_other_path, ticked, "{dir}: the height");
        assert_eq!(c.alt_same, ticked, "{dir}: m_alt");
        assert_eq!(c.held_1100_same, ticked, "{dir}: m_1100");
        assert_eq!(r.batch_diff, 0, "{dir}: the probes' hits");
        // negative control: the probes' hits thrown away -- every frame a wall changed the step differs
        let n = step::run_chain(&rec, &dy, &mats, &mut col, &mut vu0, true);
        println!("{dir}: negative control (no probe hits): the step onto the node {} of {} (walls met on {})", n.pos_same, ticked, r.changed);
        assert_eq!(n.pos_same + r.changed, ticked, "{dir}: the walls made no difference");
    }
}
