//! Lane S29: the AI's own rand draws -- AttackTick's (the bulk: two a sensing AI a frame), computed
//! ([`sim::airand::check`]): every draw line of the record stepped from its seed (each the LCG's next), every
//! `[ai] <id> At` line's path ours, its rolls drawn from the stream at their place and the trigger words after
//! the tick ours, carried tick to tick. Records: socom-port lane S29's (`[ai] At/Ar/Aw`;
//! `RUN_TIMEOUT=7200 PLAT_FPE_TRAP=1 PLAT_AI_TRACE=1 PLAT_RAND_TRACE=1 PLAT_DI_TRACE=1 PLAT_PT_TRACE=1 SIM=2
//! tools/sim_record.sh ~/.cache/socom-ai/s29-meet{C,D} test/sim_ai_meet6.pad`). SOCOM_AIRAND_RECS (default
//! ~/.cache/socom-ai/s29-meet{C,D}). Lane S32: the firing path's gate computed ([`sim::airand::check_gate`]:
//! the push and its 0.25 chance, func_005658D0, the aim's dot, the timer's reach, func_00565D30's 0.5 chance;
//! six negative controls) and the constructor's two rolls at each SEAL's making (one control).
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
    // lane S32: the firing path's gate -- its tunings and the AI maps' regions (M51's)
    let gk = airand::GateConsts::new(&ovl.zsealetc).expect("the gate's tunings");
    let maps = {
        let mut d = oracle::disc().expect("the disc");
        let game = d.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
        let _ = &mut d;
        let mut files = gamez::files::Files::new(d);
        files.mount(Some(&game)).expect("the package");
        sim::aimap::AiMaps::load(&mut files, "m51", &ovl.zsealetc).expect("aimaps.mps")
    };
    let gc = airand::GateCtx { k: gk, maps: &maps };
    println!(
        "the gate: aim cone {} (LerpW of OVL2 0x650288/0x650280/0x650290); M51's regions of kind 6: {}",
        gk.cone,
        maps.maps().map(|m| m.regions.iter().filter(|r| r.kind == 6).count()).sum::<usize>()
    );
    let mut failed = Vec::new();
    let mut parted = std::collections::BTreeMap::<&str, bool>::new();
    for dir in recs.split(':') {
        let Ok(log) = std::fs::read(format!("{dir}/run.log")) else {
            assert!(std::env::var("SIM_ALLOW_SKIP").is_ok(), "{dir}: no run.log (SIM_ALLOW_SKIP=1 to skip)");
            println!("SKIP: {dir}");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        let r = airand::check_gate(&log, Neg::default(), Some(&gc));
        let gr = &r.gate;
        println!(
            "{dir}: the gate (lane S32) -- Fire ticks {} (the magazine empty, fed: {}) refused {} first {:?} | pushes {:?}: as the record's Q {}/{} first {:?} | the pursuit's chance drawn {} answered as pushed {}/{} first {:?} | the aim's dot {}/{} bit for bit first {:?} | reached the timer ours {} agreeing {}/{} first {:?} | func_00565D30's chance {} answered as the fire mode {}/{} first {:?} | the callout's chance (fed) {} ticks | a region of kind 6 at a push {}",
            gr.ticks, gr.empty_mag, gr.refused, gr.refused_first, gr.pushes, gr.push_same, gr.ticks - gr.refused, gr.push_first_diff,
            gr.chances, gr.chances_same, gr.chances, gr.chance_first_diff, gr.dots_same, gr.dots, gr.dot_first_diff,
            gr.reached, gr.reached_same, gr.ticks - gr.refused, gr.reached_first_diff, gr.burst_chances, gr.burst_same, gr.burst_chances,
            gr.burst_first_diff, gr.callouts, gr.in_region6
        );
        if gr.refused != 0 || gr.push_same != gr.ticks - gr.refused || gr.chances_same != gr.chances || gr.dots_same != gr.dots
            || gr.reached_same != gr.ticks - gr.refused || gr.burst_same != gr.burst_chances
        {
            failed.push(format!("{dir}: the gate parts: {gr:?}"));
        }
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
        // lane S32: the constructor's two rolls (SEAL_AI_PARAMS' CAiTrigger) computed at each SEAL's making
        println!(
            "{dir}: the constructor's rolls (lane S32) -- SEALs made and ticked {}: all six words computed {} first {:?}; no making window (fed) {} | draws ours {}",
            r.ctor_made, r.ctor_same, r.ctor_first_diff, r.ctor_missing, 2 * r.ctor_same
        );
        if r.ctor_same != r.ctor_made || r.ctor_missing != 0 || r.ctor_made == 0 {
            failed.push(format!("{dir}: the constructor's rolls {}/{} missing {} first {:?}", r.ctor_same, r.ctor_made, r.ctor_missing, r.ctor_first_diff));
        }
        {
            let n = airand::check(&log, Neg { ctor_early: true, ..Default::default() });
            println!("{dir}: negative control (the constructor's rolls one draw early): {}/{} first {:?}", n.ctor_same, n.ctor_made, n.ctor_first_diff);
            *parted.entry("the constructor's rolls one draw early").or_default() |= n.ctor_same != n.ctor_made;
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
        // lane S32: the gate's negative controls -- each must part somewhere (the first place reported)
        for (what, gn) in [
            ("the hold-fire (bit 16 without 17) not read", airand::GateNeg { bit16_ignored: true, ..Default::default() }),
            ("the current state not read (the push always made)", airand::GateNeg { top_ignored: true, ..Default::default() }),
            ("every state pursuable", airand::GateNeg { pursue_always: true, ..Default::default() }),
            ("the aim cone not tested", airand::GateNeg { cone_ignored: true, ..Default::default() }),
            ("the pursuit's chance 0.5", airand::GateNeg { target_half: true, ..Default::default() }),
            ("func_00565D30's chance read the other way", airand::GateNeg { burst_inverted: true, ..Default::default() }),
        ] {
            let n = airand::check_gate(&log, Neg { gate: gn, ..Default::default() }, Some(&gc));
            let g = &n.gate;
            let first = [
                ("refused", g.refused_first.clone()),
                ("push", g.push_first_diff.clone()),
                ("chance", g.chance_first_diff.clone()),
                ("dot", g.dot_first_diff.clone()),
                ("reached", g.reached_first_diff.clone()),
                ("burst", g.burst_first_diff.clone()),
                ("nd", n.nd_first_diff.clone()),
                ("words", n.words_first_diff.clone()),
            ]
            .into_iter()
            .filter_map(|(k, v)| v.map(|v| format!("{k}: {v}")))
            .collect::<Vec<_>>();
            println!("{dir}: negative control ({what}): {}", if first.is_empty() { "agrees everywhere".to_string() } else { first.join(" | ") });
            *parted.entry(what).or_default() |= !first.is_empty();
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
            "{dir}: census -- of {} draws: AttackTick's ours {} fed {}; the look's ours {} fed {}; the constructor's trigger ours {}",
            r.draws, r.count.ours, r.count.fed, lc.count.ours, lc.count.fed, 2 * r.ctor_same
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
