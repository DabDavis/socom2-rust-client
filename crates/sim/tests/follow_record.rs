//! Lane S12: the follow state ([`sim::follow`]) held to the port's `[ai] F` / `f` / `s` lines (socom-port
//! lane S12's trace: `PLAT_AI_TRACE=1 PLAT_RAND_TRACE=1 PLAT_DI_TRACE=1 SIM=2 tools/sim_record.sh OUT
//! test/sim_ai_meet5.pad`). SOCOM_FOLLOW_RECS (default ~/.cache/socom-ai/s12-meet{C,D}). Records missing
//! fail unless SIM_ALLOW_SKIP=1.
use sim::{ai, follow};

#[test]
fn follow_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_FOLLOW_RECS")
        .unwrap_or_else(|_| ["s12-meetC", "s12-meetD"].map(|r| format!("{home}/.cache/socom-ai/{r}")).join(":"));
    let Some(mut disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
    let c = follow::Consts::new(&ovl.zsealetc).expect("the follow's tunings");
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            assert!(
                std::env::var("SIM_ALLOW_SKIP").is_ok(),
                "{dir}: no run.log (SIM_ALLOW_SKIP=1 to skip)"
            );
            println!("SKIP: {dir}");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        let rec = ai::parse(&log);
        let (mut lines, mut dist_same, mut dist_neg, mut started_not) = (0, 0, 0, 0);
        let mut dist_diff: Option<String> = None;
        let (mut steps, mut steps_same, mut flags_same) = (0, 0, 0);
        let mut refused: std::collections::BTreeMap<&str, usize> = Default::default();
        let mut first_diff: Option<String> = None;
        let (mut speeds, mut speed_same, mut speed_slow) = (0, 0, 0);
        let mut speed_diff: Option<String> = None;
        let (mut disp, mut disp_stop_k) = (0, 0);
        for f in &rec.frames {
            for (id, sf) in &f.seals {
                for &(t, _before, after) in &sf.speeds {
                    speeds += 1;
                    if follow::speed_factor(&c, t, false).to_bits() == after.to_bits() {
                        speed_same += 1;
                    } else if follow::speed_factor(&c, t, true).to_bits() == after.to_bits() {
                        speed_slow += 1;
                    } else {
                        speed_diff.get_or_insert(format!("f{} seal {id}: t {t} -> {after}", f.n));
                    }
                }
                if let Some((has, creep, hold, _)) = sf.follow_disp {
                    disp += 1;
                    // a creep without walking and no goal: CSealCtrlAi::CreepTick stops (its k line's bits 0 0)
                    if has && !creep && !hold && sf.creeps == 0 && sf.ai_creeps > 0 {
                        disp_stop_k += 1;
                    }
                }
                let Some(fl) = &sf.follow else { continue };
                // the start (m_76 still set) and a tick that returned before its goal (CheckMaster, the
                // point-out) leave m_f8 / m_114 as they were: counted apart
                if fl.fl[1] != 0 {
                    started_not += 1;
                    continue;
                }
                lines += 1;
                // m_114: CPnt3D::Normalize's length of the goal point less the follower's place
                let d = [fl.goal[0] - fl.spos[0], fl.goal[1] - fl.spos[1], fl.goal[2] - fl.spos[2]];
                if follow::length(d).to_bits() == fl.dist_goal.to_bits() {
                    dist_same += 1;
                } else {
                    dist_diff.get_or_insert(format!("f{} seal {id}: ours {}, the port's {:?}", f.n, follow::length(d), fl));
                }
                // negative control: the follower's height dropped from the distance
                if follow::length([d[0], 0.0, d[2]]).to_bits() == fl.dist_goal.to_bits() && d[1] != 0.0 {
                    dist_neg += 1;
                }
                let master_ai = f.seals.get(&fl.master).is_some_and(|m| m.p.is_some());
                match follow::step_machine(&c, fl, !master_ai, true) {
                    Ok(s) => {
                        steps += 1;
                        if s.step == fl.step_out {
                            steps_same += 1;
                        }
                        if s.creep == fl.creep() && s.hold == fl.hold() {
                            flags_same += 1;
                        } else {
                            first_diff.get_or_insert(format!("f{} seal {id}: ours {s:?}, the port's {fl:?}", f.n));
                        }
                    }
                    Err(e) => *refused.entry(e).or_default() += 1,
                }
            }
        }
        println!(
            "{dir}: {lines} follow ticks past the start ({started_not} at it): goal distance {dist_same} first other {dist_diff:?} (negative control, flat: {dist_neg}); step machine {steps} decided, step {steps_same}, flags {flags_same}, refused {refused:?} first {first_diff:?}"
        );
        println!(
            "{dir}: {speeds} speed factors: {speed_same} unclamped-to-1, {speed_slow} at the 0.12 gate, first other {speed_diff:?}; {disp} dispatches, {disp_stop_k} creeps that stopped"
        );
        assert!(lines > 0, "{dir}: no [ai] F lines (a record before socom-port lane S12)");
        assert_eq!(dist_same, lines, "{dir}: the goal distance");
        assert_eq!(flags_same, steps, "{dir}: the follow's flags");
        assert!(speed_diff.is_none(), "{dir}: the speed factor");
    }
}
