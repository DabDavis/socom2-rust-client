//! Lane S29: the AI's own rand draws -- AttackTick's (the bulk: two a sensing AI a frame), computed
//! ([`sim::airand::check`]): every draw line of the record stepped from its seed (each the LCG's next), every
//! `[ai] <id> At` line's path ours, its rolls drawn from the stream at their place and the trigger words after
//! the tick ours, carried tick to tick. Records: socom-port lane S29's (`[ai] At/Ar/Aw`;
//! `RUN_TIMEOUT=7200 PLAT_FPE_TRAP=1 PLAT_AI_TRACE=1 PLAT_RAND_TRACE=1 PLAT_DI_TRACE=1 PLAT_PT_TRACE=1 SIM=2
//! tools/sim_record.sh ~/.cache/socom-ai/s29-meet{C,D} test/sim_ai_meet6.pad`). SOCOM_AIRAND_RECS (default
//! ~/.cache/socom-ai/s29-meet{C,D}).
use sim::airand::{self, Neg};

#[test]
fn airand_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_AIRAND_RECS")
        .unwrap_or_else(|_| ["s29-meetC", "s29-meetD"].map(|r| format!("{home}/.cache/socom-ai/{r}")).join(":"));
    let Some(mut disc) = oracle::disc() else {
        assert!(std::env::var("SIM_ALLOW_SKIP").is_ok(), "no disc (SIM_ALLOW_SKIP=1 to skip)");
        println!("SKIP: no disc");
        return;
    };
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
    let lk = sim::goal::LookConsts::new(&ovl.zsealetc).expect("the look's constants");
    let mut failed = Vec::new();
    let mut parted = std::collections::BTreeMap::<&str, bool>::new();
    for dir in recs.split(':') {
        let Ok(log) = std::fs::read(format!("{dir}/run.log")) else {
            assert!(std::env::var("SIM_ALLOW_SKIP").is_ok(), "{dir}: no run.log (SIM_ALLOW_SKIP=1 to skip)");
            println!("SKIP: {dir}");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        let r = airand::check(&log, Neg::default());
        let busy = r.per_frame.iter().filter(|(_, c)| c.ours + c.fed > 0).count();
        println!(
            "{dir}: draws {} (off the LCG {}) | At ticks {} paths {:?} | draws ours {} fed {} (frames with any {busy}) | nd {}/{} first {:?} | words after {}/{} first {:?} | words fed {} first {:?} (first ticks: the constructor's times {}, other {}) | firing: reached {} d30 {} empty magazine {} | refused {} first {:?}",
            r.draws, r.stream_broken, r.ticks, r.paths, r.count.ours, r.count.fed, r.nd_same, r.ticks - r.refused, r.nd_first_diff,
            r.words_same, r.ticks - r.refused, r.words_first_diff, r.words_fed, r.words_fed_first, r.words_init, r.words_init_other, r.fire_reached, r.fire_d30, r.fire_empty,
            r.refused, r.refused_first
        );
        if r.ticks == 0 {
            failed.push(format!("{dir}: no At lines"));
        }
        if r.words_init_other != 0 {
            failed.push(format!("{dir}: {} SEALs' first words not the constructor's times", r.words_init_other));
        }
        if r.stream_broken != 0 {
            failed.push(format!("{dir}: {} draws off the LCG", r.stream_broken));
        }
        if r.nd_same != r.ticks - r.refused || r.words_same != r.ticks - r.refused {
            failed.push(format!("{dir}: nd {}/{} words {}/{}", r.nd_same, r.ticks - r.refused, r.words_same, r.ticks - r.refused));
        }
        // the look's draws (sim::goal's SetDefaultLookParams and kin) on the same record
        let lc = airand::look_draws(&sim::goal::parse(&log), &lk);
        println!(
            "{dir}: the look's draws: outermost calls that drew {} (ours {}), draws ours {} fed {} first {:?}",
            lc.calls, lc.calls_same, lc.count.ours, lc.count.fed, lc.first_diff
        );
        if lc.calls_same != lc.calls {
            failed.push(format!("{dir}: the look's draws {}/{}", lc.calls_same, lc.calls));
        }
        // the census: the AI's draws of the record, by caller kind
        println!(
            "{dir}: census -- of {} draws: AttackTick's ours {} fed {}; the look's ours {} fed {}",
            r.draws, r.count.ours, r.count.fed, lc.count.ours, lc.count.fed
        );
        for (what, neg, ran) in [
            ("the target's held bit not read (the firing path let go)", Neg { held_ignored: true, ..Default::default() }, r.paths.get("Fire").copied().unwrap_or(0)),
            ("the trigger timer not run down", Neg { no_rundown: true, ..Default::default() }, r.fire_reached),
            ("the rolls one draw ahead", Neg { draw_behind: true, ..Default::default() }, r.count.ours as usize),
        ] {
            if ran == 0 {
                continue;
            }
            let n = airand::check(&log, neg);
            let p = n.nd_same != n.ticks - n.refused || n.words_same != n.ticks - n.refused;
            println!(
                "{dir}: negative control ({what}): nd {}/{} first {:?} | words {}/{} first {:?}",
                n.nd_same, n.ticks - n.refused, n.nd_first_diff, n.words_same, n.ticks - n.refused, n.words_first_diff
            );
            *parted.entry(what).or_default() |= p;
        }
    }
    for (what, p) in &parted {
        println!("negative control ({what}): parts {p}");
        if !p {
            failed.push(format!("the negative control ({what}) agrees everywhere"));
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
