//! Lane S19: the game clock and the AI's own target ([`sim::target`]) held to socom-port lane S19's lines: the
//! clock (the frames' dT summed) on every `p` line, m_time_lost_sight ours from the U and W lines, PreTick's look
//! at the target (AI_LOOK 7: SetLookPosW at the entity or its last place, or ClearLook) and AttackTick's shoot
//! direction (the target list's vector for the target's entity, SensorPreTick's copy). SOCOM_TARGET_RECS
//! (default ~/.cache/socom-ai/s19-meet{C,D}; made by `RUN_TIMEOUT=7200 PLAT_FPE_TRAP=1 PLAT_AI_TRACE=1
//! PLAT_RAND_TRACE=1 PLAT_DI_TRACE=1 PLAT_PT_TRACE=1 SIM=2 tools/sim_record.sh OUT test/sim_ai_meet5.pad`),
//! SOCOM_AI_IDS (default 3,4,5,6,7,8,9,23). Negative controls: the clock run on paused frames, func_0060A6A0
//! stamping only a new target, PreTick's look lost after 3 s, the
//! shoot direction from the list's entry instead of the target's copy.
mod common;
use sim::target;

#[test]
fn ai_target() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_TARGET_RECS")
        .unwrap_or_else(|_| ["s19-meetC", "s19-meetD"].map(|r| format!("{home}/.cache/socom-ai/{r}")).join(":"));
    common::require_records("ai_target", &recs);
    let ids: Vec<u32> = std::env::var("SOCOM_AI_IDS")
        .unwrap_or_else(|_| "3,4,5,6,7,8,9,23".into())
        .split(',')
        .filter_map(|x| x.parse().ok())
        .collect();
    let mut failed = Vec::new();
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else { continue };
        let log = String::from_utf8_lossy(&log);
        let clock = target::Clock::from_log(&log);
        let ev = target::parse(&log);
        let clock_every = target::Clock::from_log_with(&log, true);
        for &id in &ids {
            let r = target::check(&ev, &clock, id, target::Neg::default());
            println!(
                "{dir} seal {id}: clock {}/{} first {:?} | the target's writers {}/{} (their entries the list's {}/{}) first {:?} | at PreTick {}/{} first {:?} | PreTick's look {}/{} (the entity {}, its last place {}, clear {}) first {:?} | shoot {}/{} first {:?}",
                r.clock_same, r.p_lines, r.clock_first_diff, r.write_same, r.writes, r.args_listed, r.args, r.write_first_diff,
                r.p_target_same, r.p_target, r.p_first_diff, r.look_same, r.looks, r.look_pos, r.look_last, r.look_clear,
                r.look_first_diff, r.shoot_same, r.shoots, r.shoot_first_diff
            );
            let n1 = target::check(&ev, &clock_every, id, target::Neg { clock_every_frame: true, ..Default::default() });
            let n2 = target::check(&ev, &clock, id, target::Neg { copy_new_only: true, ..Default::default() });
            let n3 = target::check(&ev, &clock, id, target::Neg { lost_after_3: true, ..Default::default() });
            let n4 = target::check(&ev, &clock, id, target::Neg { shoot_from_list: true, ..Default::default() });
            println!(
                "{dir} seal {id} negative controls: the clock on paused frames {}/{} (writers {}/{}) | the copy stamping a new target only: writers {}/{} | lost after 3 s: looks {}/{} | the shoot from the list's entry, not the copy: {}/{}",
                n1.clock_same, n1.p_lines, n1.write_same, n1.writes, n2.write_same, n2.writes, n3.look_same, n3.looks, n4.shoot_same, n4.shoots
            );
            if r.clock_same != r.p_lines || r.write_same != r.writes || r.p_target_same != r.p_target || r.look_same != r.looks || r.shoot_same != r.shoots {
                failed.push(format!("{dir} seal {id}"));
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
