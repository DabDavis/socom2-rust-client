//! Lane S29: the AI's own rand draws -- AttackTick's (the bulk: two a sensing AI a frame), computed
//! ([`sim::airand::check`]): every draw line of the record stepped from its seed (each the LCG's next), every
//! `[ai] <id> At` line's path ours, its rolls drawn from the stream at their place and the trigger words after
//! the tick ours, carried tick to tick. Records: socom-port lane S29's (`[ai] At/Ar/Aw`;
//! `RUN_TIMEOUT=7200 PLAT_FPE_TRAP=1 PLAT_AI_TRACE=1 PLAT_RAND_TRACE=1 PLAT_DI_TRACE=1 PLAT_PT_TRACE=1 SIM=2
//! tools/sim_record.sh ~/.cache/socom-ai/s29-meet{C,D} test/sim_ai_meet6.pad`). SOCOM_AIRAND_RECS (default
//! ~/.cache/socom-ai/s29-meet{C,D}). Lane S32: the firing path's gate computed ([`sim::airand::check_gate`]:
//! the push and its 0.25 chance, func_005658D0, the aim's dot, the timer's reach, func_00565D30's 0.5 chance;
//! six negative controls) and the constructor's two rolls at each SEAL's making (one control). Lane S34: the
//! grenade callout's block and chance (the `At` line's `co` group, held to `m_770` after and to func_00565110's
//! `Ag` lines) and func_00565D30's case (the `Aw` line's `wi er va ds nv`: the times, the mode and the draws)
//! computed on s34-refuse{C,D} (socom-port lane S34: `RUN_TIMEOUT=7200 PLAT_FPE_TRAP=1 PLAT_AI_TRACE=1
//! PLAT_RAND_TRACE=1 PLAT_DI_TRACE=1 PLAT_PT_TRACE=1 SIM=2 PLAT_POSE_TRACE=2 PLAT_POSE_IDS=3,4,5,6,7
//! tools/sim_record.sh ~/.cache/socom-ai/s34-refuse{C,D} test/sim_ai_refuse.pad`); three controls; the
//! mission lane's API ([`sim::airand::frame_draws`]) held to the report's census. Lane S36: s36-refuse{C,D}
//! (socom-port lane S36: the same flags with `PLAT_POSE_IDS=3,4,5,6,7,23 ... test/sim_ai_refuse2.pad`; its `At` lines
//! carry `st` -- the stack's kinds and flags -- and `am`, the item in hand's ammunition) and s36-hold{C,D} (lane S36:
//! test/sim_ai_refuse.pad again with `PLAT_AI_TRACE=1 PLAT_RAND_TRACE=1 SIM=2`, in s34-refuse{C,D}'s place here: the
//! same run with the new groups -- its HOLD on top and its stopped spray, s34's two fed draws, computed): walker 23 first sees
//! teammate 4 with its own target lost and its alertness GENERAL, the react test's 0.25 chance drawn and refused
//! (asserted: a refusal held somewhere); the HOLD on top (func_00607830's broken hold, func_005658D0's flags) and the
//! spray's ammunition (func_005659E0) computed where the record has the groups, each with a control.
use sim::airand::{self, Neg};

#[test]
fn airand_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_AIRAND_RECS")
        .unwrap_or_else(|_| ["s29-meetC", "s29-meetD", "s36-holdC", "s36-holdD", "s36-refuseC", "s36-refuseD"].map(|r| format!("{home}/.cache/socom-ai/{r}")).join(":"));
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
    // lane S34: SensorPreTick's own draws (the react test, its callout)
    let sk = airand::SensorConsts::new(&ovl.zsealetc).expect("the sensors' tunings");
    println!(
        "the gate: aim cone {} (LerpW of OVL2 0x650288/0x650280/0x650290); M51's regions of kind 6: {}",
        gk.cone,
        maps.maps().map(|m| m.regions.iter().filter(|r| r.kind == 6).count()).sum::<usize>()
    );
    let mut failed = Vec::new();
    let mut parted = std::collections::BTreeMap::<&str, bool>::new();
    let mut refusals = 0usize;
    // lane S38: frame_draws_from checked on the first record
    let mut state_checked = false;
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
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
        // lane S34: the callout and func_00565D30's case
        println!(
            "{dir}: the callout (lane S34) -- blocks computed {} (ran {}) as m_770 after {}/{} | chances {} answered as func_00565110 ran {}/{} | draws after it fed (func_00565110's) {} | first {:?} || func_00565D30's case {}/{} {:?} first {:?}",
            gr.callout_blocks, gr.callout_ran, gr.callout_blocks_same, gr.callout_blocks, gr.callout_chances, gr.callout_chances_same, gr.callout_chances,
            gr.callout_fed, gr.callout_first_diff, gr.d30_same, gr.d30_cases, gr.d30_by, gr.d30_first_diff
        );
        if gr.callout_blocks_same != gr.callout_blocks || gr.callout_chances_same != gr.callout_chances || gr.callout_first_diff.is_some() || gr.d30_same != gr.d30_cases {
            failed.push(format!("{dir}: the callout or func_00565D30's case parts: {gr:?}"));
        }
        // lane S34: OnSetTargetVisible's react test (its 0.25 chance: the refusal when it does not come up) and
        // SensorPreTick's callout, on a record with the W line's inputs and the At line's tga
        let sr = airand::check_sensors(&log, &sk, airand::ReactNeg::default());
        println!(
            "{dir}: SensorPreTick (lane S34) -- the react test on {} W lines {:?} (kept by the own target {}): as func_00605770 ran {}/{} first {:?} | its chances {} came up {} refused {} (by the sighted entity {:?}) | draws ours {} fed {} || the callout after AttackTick: ticks {} ran {} chances {} answered as func_00565110 ran {} | m_770 at the next At {}/{} | draws ours {} fed {} | first {:?}",
            sr.react_lines, sr.react_by, sr.react_own_blocked, sr.react_same, sr.react_lines, sr.react_first_diff, sr.react_chances, sr.react_hits, sr.react_refusals,
            sr.refusals_by_ent, sr.react_count.ours, sr.react_count.fed, sr.callout_ticks, sr.callout_ran, sr.callout_chances, sr.callout_same,
            sr.callout_m770_same, sr.callout_m770_checks, sr.callout_count.ours, sr.callout_count.fed, sr.callout_first_diff
        );
        refusals += sr.react_refusals;
        if sr.react_same != sr.react_lines || sr.callout_first_diff.is_some() || sr.callout_m770_same != sr.callout_m770_checks {
            failed.push(format!("{dir}: SensorPreTick's draws part: {sr:?}"));
        }
        for (what, rn, ran) in [
            ("the react test's own target not read (lane S34)", airand::ReactNeg { own_ignored: true, ..Default::default() }, sr.react_own_blocked),
            ("the react test's at-once arm not read (lane S34)", airand::ReactNeg { near_ignored: true, ..Default::default() }, sr.react_by.get("Callout").copied().unwrap_or(0)),
            ("SensorPreTick's callout with its react not read (lane S34)", airand::ReactNeg { callout_react_ignored: true, ..Default::default() }, sr.callout_ticks),
        ] {
            if ran == 0 {
                continue;
            }
            let n = airand::check_sensors(&log, &sk, rn);
            let p = n.react_same != n.react_lines || n.callout_first_diff.is_some() || n.callout_m770_same != n.callout_m770_checks;
            println!("{dir}: negative control ({what}): react {}/{} first {:?} | callout first {:?}", n.react_same, n.react_lines, n.react_first_diff, n.callout_first_diff);
            *parted.entry(what).or_default() |= p;
        }
        // the mission lane's API: frame_draws' totals are the report's census
        {
            let fd = airand::frame_draws(&log, Some(&gc));
            let ours: u64 = fd.iter().map(|f| f.count.ours).sum();
            let fed: u64 = fd.iter().map(|f| f.count.fed).sum();
            let ticks: usize = fd.iter().map(|f| f.ticks.len()).sum();
            println!("{dir}: frame_draws (lane S34, the mission lane's API) -- frames {} ticks with draws {ticks}: ours {ours} fed {fed}", fd.len());
            if ours != r.count.ours || fed < r.count.fed {
                failed.push(format!("{dir}: frame_draws ours {ours} fed {fed}, the report's {:?}", r.count));
            }
            // lane S38 (the mission lane's request): the stream started from a given 64-bit state -- the log cut at
            // its middle frame, the LCG's state before the tail's first draw stepped here from the seed;
            // frame_draws_from on the tail, and frame_draws on the tail behind a `[rand] state <hex>` line, give every
            // tail tick of the whole log's (its place less the draws before the cut). Control: the state one step on
            if !state_checked {
                state_checked = true;
                let mid = fd.get(fd.len() / 2).map_or(0, |f| f.frame);
                let cut = log.find(&format!("\n[sim] F {mid} ")).map_or(0, |i| i + 1);
                let (head, tail) = log.split_at(cut);
                let mut g = sim::ai::Lcg(0);
                let mut before = 0u64;
                for l in head.lines() {
                    let Some(rest) = l.strip_prefix("[rand] ") else { continue };
                    let t: Vec<&str> = rest.split_whitespace().collect();
                    if t.first() == Some(&"seed") {
                        if let Some(sd) = t.get(1).and_then(|x| x.parse::<u32>().ok()) {
                            g = sim::ai::Lcg::srand(sd);
                        }
                    } else if t.last().and_then(|x| x.parse::<i32>().ok()).is_some() {
                        g.rand();
                        before += 1;
                    }
                }
                let want: Vec<airand::TickDraws> = fd.iter().filter(|f| f.frame >= mid).flat_map(|f| f.ticks.iter().cloned()).map(|mut t| {
                    t.start -= before;
                    t
                }).collect();
                let flat = |v: Vec<airand::FrameDraws>| v.into_iter().flat_map(|f| f.ticks).collect::<Vec<_>>();
                let from = flat(airand::frame_draws_from(tail, Some(&gc), Some(g.0)));
                let lined = flat(airand::frame_draws(&format!("[rand] state {:x}\n{tail}", g.0), Some(&gc)));
                let same = |a: &[airand::TickDraws]| a.iter().zip(&want).filter(|(x, y)| x == y).count();
                let first = |a: &[airand::TickDraws]| a.iter().zip(&want).find(|(x, y)| x != y).map(|(x, _)| (x.frame, x.id));
                let rs = airand::check_gate_from(tail, Neg::default(), Some(&gc), Some(g.0));
                let rn = airand::check_gate_from(tail, Neg::default(), Some(&gc), Some({
                    let mut x = sim::ai::Lcg(g.0);
                    x.rand();
                    x.0
                }));
                println!(
                    "{dir}: frame_draws_from (lane S38) -- cut at frame {mid} after {before} draws, state {:#x}: ticks {}/{} (from), {}/{} (the state line) first {:?} {:?}; the stream broken {} | negative control (the state one step on): broken {} of {}",
                    g.0, same(&from), want.len(), same(&lined), want.len(), first(&from), first(&lined), rs.stream_broken, rn.stream_broken, rn.draws
                );
                if from.len() != want.len() || lined.len() != want.len() || same(&from) != want.len() || same(&lined) != want.len() || rs.stream_broken != 0 {
                    failed.push(format!("{dir}: frame_draws_from parts from frame_draws (first {:?} {:?}, broken {})", first(&from), first(&lined), rs.stream_broken));
                }
                *parted.entry("the stream's start state one step on (lane S38)").or_default() |= rn.stream_broken != 0;
            }
        }
        // (a refused tick -- a HOLD on top: func_00607830 reads the hold's flags, untraced -- keeps the record's
        // words and its draws fed; counted in the census, not a failure)
        if gr.push_same != gr.ticks - gr.refused || gr.chances_same != gr.chances || gr.dots_same != gr.dots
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
        // lane S36: the stack's flags (the HOLD on top, a GOTO on the stack) and the spray's ammunition, read from the
        // At line's `st` and `am` groups; their controls where they ran
        println!(
            "{dir}: lane S36 -- firing ticks the stack's flags decided {}; sprays the empty item stopped {}",
            gr.stack_flags_read, r.spray_empty
        );
        let mut s36_controls = vec![];
        if gr.stack_flags_read > 0 {
            s36_controls.push(("the stack's flags not read (lane S36)", airand::GateNeg { hold_ignored: true, ..Default::default() }));
        }
        if r.spray_empty > 0 {
            // (reported, not asserted: the stopped spray's tick may draw as the spray would -- none)
            let n = airand::check_gate(&log, Neg { gate: airand::GateNeg { ammo_ignored: true, ..Default::default() }, ..Default::default() }, Some(&gc));
            println!(
                "{dir}: negative control (the spray's ammunition not read (lane S36), reported): nd {}/{} first {:?} | words first {:?}",
                n.nd_same, n.ticks - n.refused, n.nd_first_diff, n.words_first_diff
            );
        }
        // lane S32: the gate's negative controls -- each must part somewhere (the first place reported)
        for (what, gn) in s36_controls.into_iter().chain([
            ("the hold-fire (bit 16 without 17) not read", airand::GateNeg { bit16_ignored: true, ..Default::default() }),
            ("the current state not read (the push always made)", airand::GateNeg { top_ignored: true, ..Default::default() }),
            ("every state pursuable", airand::GateNeg { pursue_always: true, ..Default::default() }),
            ("the aim cone not tested", airand::GateNeg { cone_ignored: true, ..Default::default() }),
            ("the pursuit's chance 0.5", airand::GateNeg { target_half: true, ..Default::default() }),
            ("func_00565D30's chance read the other way", airand::GateNeg { burst_inverted: true, ..Default::default() }),
            ("the callout's wait since the last grenade not read (lane S34)", airand::GateNeg { callout_wait_ignored: true, ..Default::default() }),
            ("func_00565D30's weapon kind not read (lane S34)", airand::GateNeg { d30: airand::D30Neg { kind_ignored: true, ..Default::default() }, ..Default::default() }),
            ("func_00565D30's range read as its square (lane S34)", airand::GateNeg { d30: airand::D30Neg { range_squared: true, ..Default::default() }, ..Default::default() }),
        ]) {
            let n = airand::check_gate(&log, Neg { gate: gn, ..Default::default() }, Some(&gc));
            let g = &n.gate;
            let first = [
                ("refused", g.refused_first.clone()),
                ("push", g.push_first_diff.clone()),
                ("chance", g.chance_first_diff.clone()),
                ("dot", g.dot_first_diff.clone()),
                ("reached", g.reached_first_diff.clone()),
                ("burst", g.burst_first_diff.clone()),
                ("callout", g.callout_first_diff.clone()),
                ("d30", g.d30_first_diff.clone()),
                ("nd", n.nd_first_diff.clone()),
                ("words", n.words_first_diff.clone()),
            ]
            .into_iter()
            // (lane S34: a first place the default run has too -- a refused HOLD tick -- is not the control's)
            .filter(|(k, v)| !(*k == "refused" && *v == gr.refused_first))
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
    if refusals == 0 {
        failed.push("no record held a refusal of the react test's chance (lane S36: s36-refuse{C,D})".into());
    }
    for (what, p) in &parted {
        println!("negative control ({what}): parts {p}");
        if !p {
            failed.push(format!("the negative control ({what}) agrees everywhere"));
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
