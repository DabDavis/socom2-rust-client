//! Lane sense: the snoozer ([`sim::snooze`]: CSealCtrlAi::PreTick(float, void *)'s pass) against
//! socom-port lane sense's `[sn] Z` (the pass's inputs: the player's targets with each AI's bits, its
//! visibility and place, the player's view cone, the leader, the mission's limits) and `[sn] S` (every
//! SetSnoozing the pass makes, its bit before and after) lines: `PLAT_SN_TRACE=1 PLAT_AI_TRACE=1 SIM=2
//! tools/sim_record.sh OUT test/sim_ai_meet5.pad`. Also checked: the record's ContainsPoint on every
//! target against `sense::Cone::contains`.
//! SOCOM_SNOOZE_RECS (default ~/.cache/socom-sense/sn-meet{C,D}).
mod common;
use sim::snooze;

fn recs() -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    std::env::var("SOCOM_SNOOZE_RECS").unwrap_or_else(|_| ["sn-meetC", "sn-meetD"].map(|r| format!("{home}/.cache/socom-sense/{r}")).join(":"))
}

#[test]
fn snooze_record() {
    let recs = recs();
    common::require_records("snooze_record", &recs);
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir} (no run.log)");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        let passes = snooze::parse(&log);
        let (mut agree, mut calls, mut wakes, mut dozes, mut cones) = (0usize, 0usize, 0usize, 0usize, 0usize);
        let (mut neg_leader, mut neg_wake) = (0usize, 0usize);
        let mut first: Option<String> = None;
        for (p, rec) in &passes {
            for (t, &c) in p.targets.iter().zip(&p.contains) {
                if t.ty == 2 {
                    cones += 1;
                    if p.cone.contains(t.pos).0 != c && first.is_none() {
                        first = Some(format!("frame {}: ContainsPoint of {} differs", p.frame, t.id));
                    }
                }
            }
            let mut q = p.clone();
            let ours = snooze::pass(&mut q);
            let want: Vec<(u32, bool)> = rec.iter().map(|r| (r.0, r.1)).collect();
            // the bits after, as SetSnoozing left them
            let bits_ok = rec.iter().all(|r| q.targets.iter().find(|t| t.id == r.0).map(|t| t.snoozing) == Some(r.3));
            calls += want.len();
            wakes += want.iter().filter(|x| !x.1).count();
            dozes += want.iter().filter(|x| x.1).count();
            if ours == want && bits_ok {
                agree += 1;
            } else if first.is_none() {
                first = Some(format!("frame {}: ours {ours:?}, record {rec:?}", p.frame));
            }
            // negative controls: no leader band; the wake radius ignored
            let mut q = p.clone();
            q.leader = None;
            if snooze::pass(&mut q) != want {
                neg_leader += 1;
            }
            let mut q = p.clone();
            q.player = [q.player[0] + 1.0e5, q.player[1], q.player[2]];
            q.leader = q.leader.map(|l| [l[0] + 1.0e5, l[1], l[2]]);
            if snooze::pass(&mut q) != want {
                neg_wake += 1;
            }
        }
        println!(
            "{dir}: {agree}/{} passes agree ({calls} SetSnoozing: {wakes} wakes, {dozes} dozes), {cones} cone tests; controls: no leader {neg_leader}, the party moved far {neg_wake} differ; first: {first:?}",
            passes.len()
        );
        assert!(!passes.is_empty(), "{dir}: no [sn] Z lines");
        assert_eq!(agree, passes.len(), "{dir}: {first:?}");
        assert!(first.is_none(), "{first:?}");
    }
}
