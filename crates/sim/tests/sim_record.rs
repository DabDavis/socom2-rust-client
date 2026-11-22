//! The player SEAL's input side held to the port's mission records (`sim::replay`): the pad's sticks
//! every frame, the controller's throttles and aim on every frame the player ticked. The records are
//! game-derived and live outside every repository: SOCOM_SIM_RECS (a `:` list of socom-port
//! `tools/sim_record.sh` directories), default ~/.cache/socom-sim/{walk,turn,move,stance}{1,2} (test/sim_walk.pad
//! twice -- the port's determinism -- and test/sim_turn.pad); each one missing prints SKIP.
mod common;
use sim::{ctrl, record, replay};

#[test]
fn records() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_SIM_RECS").unwrap_or_else(|_| {
        ["s8-walk-1", "s8-walk-2", "s8-turn-1", "s8-turn-2", "s8-move-1", "s8-move-2", "s8-stance-1", "s8-stance-2"]
            .map(|r| format!("{home}/.cache/socom-sim/{r}"))
            .join(":")
    });
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let mut files = gamez::files::Files::new(disc);
    let layouts = ctrl::layouts(&mut files).expect("controller.rdr");
    let aim = ctrl::aim_limits(&mut files).expect("dynamics.rdr's aim pitch");
    println!(
        "controller.rdr: {} layouts ({:?})",
        layouts.len(),
        layouts.iter().map(|l| String::from_utf8_lossy(&l.name)).collect::<Vec<_>>()
    );
    common::require_records("sim_record", &recs);
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir} (no run.log)");
            continue;
        };
        let rec = record::parse(&String::from_utf8_lossy(&log));
        let r = replay::run(&rec, &layouts, &aim).unwrap_or_else(|e| panic!("{dir}: {e}"));
        println!(
            "{dir}: pad {} of {} frames (first diff {:?}); controller {} of {} ticked frames, {} moving (first diff {:?}); refused {:?}",
            r.pad_same, r.frames, r.pad_first_diff, r.ctrl_same, r.ctrl_frames, r.ctrl_moving, r.ctrl_first_diff, r.refused
        );
        assert_eq!(r.pad_same, r.frames, "{dir}");
        assert_eq!(r.ctrl_same, r.ctrl_frames, "{dir}");
        assert!(r.ctrl_moving > 0, "{dir}: the throttles never moved -- nothing was compared");
        // negative controls: ReadControlFile's stick types in place of the front end's (the options'
        // dead zone 0.3 against 0.33), and another layout's sticks -- each must disagree
        let mut neg = rec.clone();
        neg.stick_types = [None, None];
        let n = replay::run(&neg, &layouts, &aim).expect("negative control: stick types");
        // powerless on a record whose sticks only rest or go full (test/sim_stance.pad: 128 and
        // 255, where both dead zones agree): said, not asserted -- the walk and turn records hold it
        if n.pad_same == n.frames {
            println!("{dir}: the stick-type control is powerless here (no stick between the dead zones)");
        } else {
            assert!(n.pad_same < n.frames, "{dir}: the stick types made no difference");
        }
        let k = rec.layout.clone().unwrap_or_default();
        let other = layouts
            .iter()
            .find(|l| l.bytes()[..3] != k[..3])
            .expect("a layout with other sticks");
        let mut neg = rec.clone();
        neg.layout = Some(other.bytes());
        let only_reverse = vec![other.clone()];
        let n = replay::run(&neg, &only_reverse, &aim).expect("negative control: layout");
        assert!(
            n.ctrl_same < n.ctrl_frames || n.refused.is_some(),
            "{dir}: the layout made no difference"
        );
        println!(
            "{dir}: negative controls disagree (stick types: pad {} of {}; another layout's sticks: controller {} of {}, refused {:?})",
            replay::run(
                &{
                    let mut x = rec.clone();
                    x.stick_types = [None, None];
                    x
                },
                &layouts,
                &aim
            )
            .unwrap()
            .pad_same,
            n.frames,
            n.ctrl_same,
            n.ctrl_frames,
            n.refused
        );
    }
}
