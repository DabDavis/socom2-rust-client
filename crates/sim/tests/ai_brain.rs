//! Lane S7: the AI's PathFollowTick whole ([`sim::ai::path_follow_tick`]: the point's gates, the line
//! walk, the leg walk, RouteLegBack over the AI map's centres) driving each AI SEAL's body, held to
//! the port's records with `[ai] o` lines (socom-port lane S7's: `PLAT_AI_TRACE=1 PLAT_RAND_TRACE=1
//! PLAT_DI_TRACE=1 SIM=2 tools/sim_record.sh`). SOCOM_AI_RECS (default ~/.cache/socom-ai/s17-meet{C,D} lane S19's s19-meet{C,D} and lane S21's s21-meet{C,D}, lane S27's s27-hide{C,D},
//! lane S29's s29-meet{C,D}), SOCOM_AI_IDS (default 6,7,8,23,3,4,5). Lane S21: the place asserted on every frame, with mode 5's slide
//! (CSealCtrl::SlideTick's fudge velW, [`sim::ai::slide_tick`]) written. Lane S25: s21-meet{C,D} in the
//! defaults -- the follow's PathFollowTick only on its dispatch, the body in the air (PostCheckDIDown's turn
//! cut, Tick's m_1350 push and its run-down), CreepTick's SetAiMode(1) on StateTick's mode, OnDeath's
//! zeroed throttles. Lane S32: s30-meet in the defaults, the foot pin's step ours on its posed SEALs
//! (walkers 6, 7: `sim::aipose::foot_pins` in `Brain::pins`; control: the reach along the foot dropped) and FED
//! from the `c` line on every record without the pose trace (said per SEAL). Lane S34: s34-refuse{C,D} in the
//! defaults (test/sim_ai_refuse.pad: the fireteam sent ahead while the player hides; teammates 3-5 and walkers 6, 7
//! posed -- their foot pins ours), held to frame 2924 (`dir@STOP`: the log cut at STOP) -- at 2925 walker 23's
//! throttles part in mode 3 (y 0.8378 ours, 0.7957 the port's), at 3042 walker 7's (mode 3), at 4263 walker 6's
//! place: open, past the pad's run, stop and hiding (the fireteam's order comes at 3323). Lane S36: s35-meet in s30-meet's place (socom-port lane S35: the same run, SEALs 3-7 and 23 posed); all four found
//! and s34-refuse{C,D} held to their end -- walker 23's 2925 and walker 7's 3042 a plan copied into the path inside
//! the frame (CAiSPlan's end in StateTick: the move walks the plan's path from the SEAL's own cell, popped by
//! RouteLegBack); walker 6's place at 4263 the ground's down probe missing (func_005B0420: the SEAL put back on its
//! last ground -- the probe's hits the record's `[di]` line, fed) and its stamp at 4264 that miss's noise
//! (func_005582C0, level 4: ours, its cell GetLocation's); walker 23's stamp at 4135 the recovery's push inside
//! func_00556370 (its reset the tick's own, not a second one before it); walker 7's place at 5199 the repel asked of
//! the cell's own map (map 5: the first map's cell had been asked). Each with a negative control.
//! Lane S38: s36-refuse{C,D} held to their end -- teammate 4 prone at 3861 slides down a steep last ground
//! (HandleSliding, `ai::Ground`: the slide's y through sim::collide, m_1340 carried ours); the down probe's hits ours
//! (the record's set at our place, Collide::batch); controls: HandleSliding left out, the probe from the unstepped place.
mod common;
use sim::{ai, aimap};

/// The parsed record shared by the workers: its down probes' hits carry node pointers, null from the parse
/// (`collide::parse`'s), never dereferenced -- read-only across the threads.
struct Shared<T>(T);
unsafe impl<T> Sync for Shared<T> {}
impl<T> Shared<T> {
    fn get(&self) -> &T {
        &self.0
    }
}

/// A line into the job's output (the coordinator's threads: printed in the jobs' order).
macro_rules! outln {
    ($o:expr, $($t:tt)*) => {{
        use std::fmt::Write as _;
        writeln!($o, $($t)*).unwrap();
    }};
}

/// Lane S34: a record named `dir@STOP` is held to the frame before STOP (the log cut at its `[sim] F STOP` line).
fn split_stop(spec: &str) -> (&str, Option<usize>) {
    match spec.rsplit_once('@') {
        Some((d, s)) if s.parse::<usize>().is_ok() => (d, s.parse().ok()),
        _ => (spec, None),
    }
}
fn upto(log: &str, stop: Option<usize>) -> &str {
    let Some(n) = stop else { return log };
    match log.find(&format!("\n[sim] F {n} ")) {
        Some(i) => &log[..i + 1],
        None => log,
    }
}

#[test]
fn ai_brain_drive() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_AI_RECS").unwrap_or_else(|_| {
        [
            "s17-meetC",
            "s17-meetD",
            "s19-meetC",
            "s19-meetD",
            "s21-meetC",
            "s21-meetD",
            "s27-hideC",
            "s27-hideD",
            "s29-meetC",
            "s29-meetD",
            "s35-meet",
            "s34-refuseC",
            "s34-refuseD",
            "s36-refuseC",
            "s36-refuseD",
        ]
        .map(|r| format!("{home}/.cache/socom-ai/{r}"))
        .join(":")
    });
    let ids: Vec<u32> = std::env::var("SOCOM_AI_IDS")
        .unwrap_or_else(|_| "6,7,8,23,3,4,5".into())
        .split(',')
        .filter_map(|x| x.parse().ok())
        .collect();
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
    let rate = sim::body::turn_max_rate(&mut files).expect("dynamics.rdr");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let maps = aimap::AiMaps::load(&mut files, "m51", &ovl.zsealetc).expect("aimaps.mps");
    // lane S38: the world's ground for HandleSliding (the slide's hits sim::collide's); AI_GROUND=0 leaves it out
    let dy = sim::step::dynamics(&mut files).expect("dynamics.rdr");
    // (each worker loads its own world: the nodes are Rc's)
    // (a macro: the worker's borrows)
    macro_rules! mk_ground {
        ($world:expr, $assets:expr, $mats:expr) => {{
            let (world, assets, mats) = ($world, $assets, $mats);
            std::env::var("AI_GROUND").map_or(true, |v| v != "0").then(|| {
                let mut col = sim::collide::Collide::new(world, assets);
                col.materials = Some(mats);
                // ai2: the PERSON material (OVL1 0x3FD328's name): a down probe's body hit
                let pname: Vec<u8> = ovl
                    .ftscore
                    .at(0x3FD328, 32)
                    .expect("OVL1")
                    .iter()
                    .take_while(|&&b| b != 0)
                    .copied()
                    .collect();
                ai::Ground {
                    col: std::cell::RefCell::new(col),
                    mats,
                    dy: dy.clone(),
                    person: mats.resolve(&pname) as u32,
                }
            })
        }};
    }
    macro_rules! mk_brain {
        ($ground:expr) => {
            ai::Brain {
                maps: &maps,
                ladder_anims: ai::Brain::ladder_anims(&ovl.ftscore).expect("the climb's anims"),
                repel: std::env::var("AI_REPEL")
                    .map_or(true, |v| v != "0")
                    .then(|| ai::Brain::repel(&ovl.zsealetc).expect("the repel")),
                alert: std::env::var("AI_ALERT")
                    .map_or(true, |v| v != "0")
                    .then(|| sim::alert::Consts::new(&ovl.zsealetc).expect("the alert's constants")),
                meet: std::env::var("AI_COLLIDE")
                    .map_or(true, |v| v != "0")
                    .then(|| sim::players::meet_consts(&ovl.zsealetc).expect("0x64FCC0").0),
                tick: std::env::var("AI_TICK").map_or(true, |v| v != "0").then(|| {
                    (
                        sim::tick::TickConsts::new(&ovl.zsealetc).expect("the tick's tunings"),
                        sim::alert::Consts::new(&ovl.zsealetc).expect("the alert's constants"),
                    )
                }),
                neg: ai::Neg::default(),
                words: None,
                holds: None,
                stamps: None,
                pins: None,
                ground: $ground,
            }
        };
    }
    let c = ai::Consts::new(&ovl.zsealetc).expect("the AI's tunings");
    // lane S32: the foot pin's step ours where the record poses the SEAL (PLAT_POSE_TRACE=2): lane S30's pose
    // (sim::aipose::run, free) and func_0054EA80 on it (aipose::foot_pins, OVL1 0x3F3430's reach along the foot)
    let tables = sim::pose::LookTables::from_overlay(&ovl.zsealetc, &mut sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode"))
        .expect("the look tables");
    let builtin = gamez::animset::builtin_names(&|a, n| ovl.zsealetc.at(a, n).map(|b| b.to_vec())).expect("names");
    let along = f32::from_le_bytes(ovl.ftscore.at(0x3F3430, 4).expect("OVL1").try_into().unwrap());
    // lane S38: the gear poses a swap's end takes on the pose (SetPartAsGear: character.rdr's rifle and pistol)
    let crdr = gamez::chars::read_rdr(&mut files, b"character.rdr").expect("character.rdr");
    sim::aipose::set_gear(sim::pose::gear_of(&gamez::chars::Characters::open(
        &crdr,
        &mut gamez::chars::BodyIds::default(),
    )));
    let threads: usize = std::env::var("SOCOM_TEST_THREADS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get() / 2).max(1));
    let mut pins_parted: Option<bool> = None;
    let mut failed = Vec::new();
    let mut s25_parted: std::collections::BTreeMap<&str, bool> = Default::default();
    for spec in recs.split(':') {
        let (dir, stop) = split_stop(spec);
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir} (no run.log)");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        let log = upto(&log, stop);
        if let Some(n) = stop {
            println!("{dir}: held to frame {} (the log cut at frame {n})", n - 1);
        }
        let rec = Shared(ai::parse(&log));
        println!("{dir}: {} frames, {} [ai] o lines", rec.0.frames.len(), rec.0.occ_lines);
        // lane S17: StateTick's goal and look mode ours where the record has its `t` lines and the calls
        let grec = sim::goal::parse(&log);
        let lk = sim::goal::LookConsts::new(&ovl.zsealetc).expect("the look's constants");
        // lane S19: the anim hold's frames, ours (the sound word and the clock)
        let clock = sim::target::Clock::from_log(&log);
        let hk = sim::hold::Consts::new(&ovl.zsealetc).expect("the hold's constants");
        // the coordinator's request: the SEALs' jobs on threads (SOCOM_TEST_THREADS, default half the cores), each
        // worker with its own package, VU0 and collision; the output and failures gathered in the jobs' order
        let next = std::sync::atomic::AtomicUsize::new(0);
        let results = std::sync::Mutex::new(Vec::new());
        std::thread::scope(|sc| {
            for _ in 0..threads.min(ids.len()).max(1) {
                sc.spawn(|| {
                    let mut files = gamez::files::Files::new(oracle::disc().unwrap());
                    files.mount(Some(&game)).expect("the package");
                    let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
                    let mut eng = gamez::world::Engine::new();
                    let world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
                    let mats = sim::material::Materials::load(&mut files, "m51", world.default_material.as_deref()).expect("materials");
                    let ground = mk_ground!(&world, &eng.assets, &mats);
                    let brain = mk_brain!(ground.as_ref());
                    let rec = rec.get();
                    loop {
                        let k = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        let Some(&id) = ids.get(k) else { break };
                        let mut out = String::new();
                        let mut failed: Vec<String> = Vec::new();
                        let mut s25_parted: std::collections::BTreeMap<&str, bool> = Default::default();
                        let mut pins_parted: Option<bool> = None;
                        {
                        let hr = sim::hold::run(&log, id, &hk, &clock, sim::hold::Neg::default());
                        let holds: std::collections::BTreeSet<(usize, u32)> = hr.held_frames.iter().map(|&f| (f, id)).collect();
                        let srec = ai::seal_record(&log, id);
                        let words = sim::goal::state_tick_words(&grec, &lk, id, false);
                        let words_neg = sim::goal::state_tick_words(&grec, &lk, id, true);
                        // lane S25: the alert record ours (the stamp the move reads)
                        let tk = sim::tick::TickConsts::new(&ovl.zsealetc).expect("the tick's tunings");
                        let ak = sim::alert::Consts::new(&ovl.zsealetc).expect("the alert's constants");
                        let st = sim::alert::carry_with(&log, id, &tk, &ak, sim::alert::CarryNeg::default(), Some(&maps));
                        if st.noises > 0 {
                            // lane S36: the lost ground's noise (func_005582C0) ours, its cell GetLocation's; control: not run
                            let nn = sim::alert::carry_with(&log, id, &tk, &ak, sim::alert::CarryNeg { no_noise: true, ..Default::default() }, Some(&maps));
                            outln!(out, 
                                "{dir} seal {id}: the noise raises (lane S36) {} (cells fed {}); negative control (not run) {}/{} first {:?}",
                                st.noises, st.noise_loc_fed, nn.same, nn.checks, nn.first_diff.as_ref().map(|x| x.0)
                            );
                            if nn.same == nn.checks {
                                failed.push(format!("{dir} seal {id}: the noise's negative control agrees"));
                            }
                            if st.noise_loc_fed != 0 {
                                failed.push(format!("{dir} seal {id}: {} noise cells fed", st.noise_loc_fed));
                            }
                        }
                        if st.same != st.checks {
                            failed.push(format!("{dir} seal {id}: the stamp {}/{} first {:?}", st.same, st.checks, st.first_diff));
                        }
                        // lane S32: the pin's steps ours on a record with the SEAL's pose trace (and with the reach dropped:
                        // the control)
                        let prec = sim::record::seal_pose_record(&log, id);
                        let pins = (!prec.parts.is_empty()).then(|| {
                            let motion = common::motion_for(&mut files, &prec);
                            let sets = gamez::animset::AnimSets::load(&mut files, &builtin, &motion).expect("animset.rdr");
                            let inp = sim::aipose::Inputs { motion: &motion, tables: &tables, prone: sim::aipose::prone_script(&sets, &motion) };
                            let pr = sim::aipose::run(&prec, &inp, &mut vu0, sim::aipose::Mode::Free);
                            let p = sim::aipose::foot_pins(&prec, &pr, &mut vu0, along).expect("the foot pin");
                            let p0 = sim::aipose::foot_pins(&prec, &pr, &mut vu0, 0.0).expect("the foot pin");
                            (p.steps, p0.steps)
                        });
                        drop(prec);
                        let brain = ai::Brain {
                            words: (words.t_lines > 0).then_some(&words.ours),
                            holds: Some(&holds),
                            stamps: Some(&st.at),
                            pins: pins.as_ref().map(|p| &p.0),
                            ..brain
                        };
                        let old = ai::drive(&rec, &srec, id, &c, rate, &mut vu0, true);
                        let d = ai::drive_with(&rec, &srec, id, &c, rate, &mut vu0, true, Some(&brain));
                        outln!(out, 
                            "{dir} seal {id}: frames {} thr {} (stops taken {} {:?}) quat {} pos {} | goals ours {} (leg walk alone {}) record {} | pft {} legs {}/{} stops {} refused {:?} repelled {} teleport {}/{} | collide {}/{} (in {}, cut {}, refused {}) first {:?} | first thr {:?} quat {:?} pos {:?} leg {:?}",
                            d.frames,
                            d.thr_same,
                            d.thr_stop_taken,
                            d.thr_stop_frames,
                            d.quat_same,
                            d.pos_same,
                            d.goals_ours,
                            old.goals_ours,
                            d.goals_record,
                            d.pft,
                            d.pft_legs_same,
                            d.pft_legs_same + d.pft_legs_differ,
                            d.pft_stops,
                            d.pft_refused,
                            d.repelled,
                            d.quat_set_ours,
                            d.quat_set,
                            d.coll_same,
                            d.coll_calls,
                            d.coll_in_same,
                            d.coll_moved,
                            d.coll_refused,
                            d.coll_first_diff,
                            d.thr_first_diff,
                            d.quat_first_diff,
                            d.pos_first_diff,
                            d.pft_leg_first_diff
                        );
                        outln!(out, 
                            "{dir} seal {id}: the slide (mode 5) calls {} pushes {} starts {:?} refused {}; step {} of {} body frames moved as the record (velW fudged {})",
                            d.slides,
                            d.slide_pushes,
                            d.slide_starts,
                            d.slide_refused,
                            d.step_same,
                            d.frames - d.body_idle,
                            d.velw_fudged
                        );
                        outln!(out, 
                            "{dir} seal {id}: the air (lane S25) frames {} pushes {} take-offs fed {} m_1350 run down {} first {:?}; mode-6 PathFollowTicks the follow refused {}; the stamp ours on {} frames ({}/{} checks); SetHideLook ours {} (true {}, the record's sign {}) first {:?}; hold stops fed {}; MasterSees' mark {}/{} (fed {}, set {}) first {:?}",
                            d.air_frames, d.air_pushes, d.air_takeoffs, d.air_1350_same, d.air_1350_first_diff, d.follow_no_pft, d.stamps_ours, st.same, st.checks,
                            d.hide_ours, d.hide_true, d.hide_same, d.hide_first_diff, d.follow_hide_stops,
                            d.mark_same, d.mark_same + usize::from(d.mark_first_diff.is_some()), d.mark_fed, d.marks, d.mark_first_diff
                        );
                        // lane S27: the dive's take-off (func_0057E540: m_1350 = m_velW level) ours
                        outln!(out, 
                            "{dir} seal {id}: the take-off (lane S27) ours {} agreeing {} first {:?}; fed {}; the follow back on top unpushed (its mark kept: vacuous on these records -- trial s27-t1's teammate 3 at 3815 parted without it) {}; the foot pin's steps fed {}; dispatch creeps of their own {}; speeds set after the move {}; creep alertness moved {}",
                            d.air_takeoffs_ours, d.air_takeoff_same, d.air_takeoff_first_diff, d.air_takeoffs, d.mark_resumed, d.pins_fed, d.creep_disp_own, d.speed_after_move, d.creep_alert_moved
                        );
                        // lane S32: the foot pin -- ours where the SEAL is posed, else the c line's (fed)
                        match &pins {
                            Some(p) => {
                                outln!(out, 
                                    "{dir} seal {id}: the foot pin (lane S32) ours on {} frames, equal to the c line's step {} first {:?}; pin frames without a step of ours {} (fed {})",
                                    d.pins_ours, d.pins_same, d.pins_first_diff, d.pins_missing, d.pins_fed
                                );
                                if d.pins_same != d.pins_ours || d.pins_missing != 0 || d.pins_fed != 0 {
                                    failed.push(format!("{dir} seal {id}: the foot pin {}/{} missing {} fed {} first {:?}", d.pins_same, d.pins_ours, d.pins_missing, d.pins_fed, d.pins_first_diff));
                                }
                                if d.pins_ours > 0 {
                                    let bn = ai::Brain { pins: Some(&p.1), ..brain };
                                    let n = ai::drive_with(&rec, &srec, id, &c, rate, &mut vu0, true, Some(&bn));
                                    let parted = n.pins_same != n.pins_ours || n.pos_same != n.frames;
                                    outln!(out, 
                                        "{dir} seal {id}: negative control (the pin's reach along the foot dropped): pins {}/{} first {:?} | pos {}/{} first {:?}",
                                        n.pins_same, n.pins_ours, n.pins_first_diff.as_ref().map(|x| x.0), n.pos_same, n.frames, n.pos_first_diff.as_ref().map(|x| x.0)
                                    );
                                    *pins_parted.get_or_insert(false) |= parted;
                                }
                            }
                            None => outln!(out, 
                                "{dir} seal {id}: the foot pin (lane S32) FED from the c line on {} frames (no PLAT_POSE_TRACE=2 pose of this SEAL in the record)",
                                d.pins_fed
                            ),
                        }
                        // lane S29: RouteLegBack in a PathFollowTick (func_0056C080 zeroes m_leg_dot: the next leg's pass test off)
                        outln!(out, "{dir} seal {id}: PathFollowTicks with a RouteLegBack (lane S29) {}; on a plan copied in the frame (lane S36) {}; the ground's down probe (lane S36) missed {} (no last ground {}), not at our place {}; repels on another map {}; FollowRouteBacks before the move {} (the last point {})", d.pft_popped, d.pft_plan_copies, d.ground_misses, d.ground_miss_unplaced, d.ground_unprobed, d.repelled_other_map, d.follow_route_backs, d.follow_route_backs_empty);
                        // lane S38: HandleSliding's slide down a steep ground, the slide's speed m_1340 carried ours
                        outln!(out, 
                            "{dir} seal {id}: HandleSliding (lane S38) slides {}; m_1340 ours {} (fed {} first {:?}); refused {:?}",
                            d.ground_slides, d.m1340_same, d.m1340_fed, d.m1340_first_diff, d.ground_slide_refused
                        );
                        outln!(out, 
                            "{dir} seal {id}: the down probe's hits (lane S38) ours {} as the record's count {} first {:?}; fed {}",
                            d.probes_ours, d.probes_same, d.probe_first_diff, d.probes_fed
                        );
                        // ai2: the probe's characters (CollidePlayers' m_altitude_characters ours, the bodies' hits the record's)
                        outln!(out, 
                            "{dir} seal {id}: the down probe's characters (ai2) flag ours as the set's {} first {:?} (no collide of ours {}); body hits fed {}",
                            d.probe_chars_same, d.probe_chars_first_diff, d.probe_chars_fed, d.probe_char_hits_fed
                        );
                        if d.probe_chars_first_diff.is_some() {
                            failed.push(format!("{dir} seal {id}: the down probe's character flag first {:?}", d.probe_chars_first_diff));
                        }
                        if d.probes_same != d.probes_ours || d.probes_fed != 0 {
                            failed.push(format!("{dir} seal {id}: the down probe {}/{} first {:?} fed {}", d.probes_same, d.probes_ours, d.probe_first_diff, d.probes_fed));
                        }
                        if d.m1340_fed != 0 || d.ground_slide_refused.is_some() {
                            failed.push(format!("{dir} seal {id}: the slide's speed fed {} first {:?}, refused {:?}", d.m1340_fed, d.m1340_first_diff, d.ground_slide_refused));
                        }
                        if d.ground_miss_unplaced != 0 {
                            failed.push(format!("{dir} seal {id}: {} ground misses with no last ground", d.ground_miss_unplaced));
                        }
                        if d.air_takeoff_same != d.air_takeoffs_ours || d.air_takeoffs != 0 {
                            failed.push(format!("{dir} seal {id}: the take-off {}/{} (fed {}) first {:?}", d.air_takeoff_same, d.air_takeoffs_ours, d.air_takeoffs, d.air_takeoff_first_diff));
                        }
                        if d.mark_first_diff.is_some() {
                            failed.push(format!("{dir} seal {id}: MasterSees' mark first {:?}", d.mark_first_diff));
                        }
                        if d.hide_same != d.hide_ours {
                            failed.push(format!("{dir} seal {id}: SetHideLook {}/{} first {:?}", d.hide_same, d.hide_ours, d.hide_first_diff));
                        }
                        // lane S25's negative controls, each where its piece ran: the follow's PathFollowTick whatever its
                        // dispatch, the air's turn cut and m_1350 push left out, CreepTick's SetAiMode(1) on the entry mode,
                        // OnDeath's zeroed throttles not written
                        for (what, ran, neg) in [
                            ("the follow's PathFollowTick whatever the dispatch", d.follow_no_pft, ai::Neg { follow_pft_any: true, ..Default::default() }),
                            ("the air's turn cut and push left out", d.air_frames + d.air_pushes, ai::Neg { air_kept: true, ..Default::default() }),
                            ("CreepTick's SetAiMode(1) on the entry mode", d.creep_rest_entered, ai::Neg { creep_entry_mode: true, ..Default::default() }),
                            ("OnDeath's zeroing not written", d.deaths, ai::Neg { death_kept: true, ..Default::default() }),
                            ("SetHideLook's look test passing", d.hide_ours, ai::Neg { hide_look_any: true, ..Default::default() }),
                            ("MasterSees' mark never set", d.marks, ai::Neg { mark_unset: true, ..Default::default() }),
                            ("the take-off's velocity from velM, the dive's zeroed (lane S27)", d.air_takeoffs_ours, ai::Neg { takeoff_velm: true, ..Default::default() }),
                            ("the dispatch's creep read from the frame's first CreepTick (lane S27)", d.creep_disp_own, ai::Neg { creep_first_in: true, ..Default::default() }),
                            ("the follow's speed the frame's last set, after the move too (lane S27)", d.speed_after_move, ai::Neg { speed_last_any: true, ..Default::default() }),
                            ("SetHideLook's look test failing, its true arms lost (lane S27)", d.hide_true, ai::Neg { hide_look_never: true, ..Default::default() }),
                            ("the foot pin's step not taken (lane S27)", d.pins_fed, ai::Neg { pin_off: true, ..Default::default() }),
                            ("the base creep's alertness the p line's (lane S27)", d.creep_alert_moved, ai::Neg { creep_alert_p: true, ..Default::default() }),
                            ("RouteLegBack's m_leg_dot and m_strafe not zeroed (lane S29)", d.pft_popped, ai::Neg { last_leg_refused: true, ..Default::default() }),
                            ("a plan copied in the frame not read (lane S36)", d.pft_plan_copies, ai::Neg { plan_copy_ignored: true, ..Default::default() }),
                            ("the down probe's miss not answered (lane S36)", d.ground_misses, ai::Neg { ground_miss_kept: true, ..Default::default() }),
                            ("the repel asked of the first map (lane S36)", d.repelled_other_map, ai::Neg { repel_first_map: true, ..Default::default() }),
                            ("the alert tick's FollowRouteBack not done before the move (lane S36)", d.follow_route_backs, ai::Neg { follow_step_ignored: true, ..Default::default() }),
                            ("FollowRouteBack's empty arm leaving m_leg_dot / m_strafe (lane aibody26)", d.follow_route_backs_empty, ai::Neg { route_back_empty_kept: true, ..Default::default() }),
                            ("HandleSliding left out (lane S38)", d.ground_slides, ai::Neg { ground_slide_off: true, ..Default::default() }),
                            ("the down probe asked from the place before the step (lane S38)", d.ground_misses, ai::Neg { probe_unstepped: true, ..Default::default() }),
                            ("the down probe's characters left out (ai2)", d.probe_char_hits_fed, ai::Neg { probe_chars_ignored: true, ..Default::default() }),
                        ] {
                            if ran == 0 {
                                continue;
                            }
                            let bn = ai::Brain { neg, ..brain };
                            let n = ai::drive_with(&rec, &srec, id, &c, rate, &mut vu0, true, Some(&bn));
                            let parted = n.hide_same != n.hide_ours || n.air_takeoff_same != n.air_takeoffs_ours || n.mark_same != d.mark_same || n.pft_legs_differ != 0 || n.thr_same != n.frames || n.quat_same != n.frames || n.pos_same != n.frames || n.thr_stop_taken != 0 || (bn.neg.probe_chars_ignored && n.probes_same != n.probes_ours);
                            outln!(out, 
                                "{dir} seal {id}: negative control ({what}, ran {ran}): probes {}/{} first {:?} | SetHideLook {}/{} first {:?} | take-offs {}/{} first {:?} | legs differ {} first {:?} | thr {}/{} first {:?} stops taken {:?} | quat {} pos {} first {:?}",
                                n.probes_same, n.probes_ours, n.probe_first_diff, n.hide_same, n.hide_ours, n.hide_first_diff, n.air_takeoff_same, n.air_takeoffs_ours, n.air_takeoff_first_diff, n.pft_legs_differ, n.pft_leg_first_diff.as_ref().map(|x| x.0), n.thr_same, n.frames, n.thr_first_diff.as_ref().map(|x| x.0),
                                n.thr_stop_frames, n.quat_same, n.pos_same, n.pos_first_diff.as_ref().map(|x| x.0)
                            );
                            *s25_parted.entry(what).or_insert(false) |= parted;
                        }
                        if d.slides > 0 {
                            // lane S21's negative controls: the slide's push left off the step; its timer not run down
                            for (what, neg) in [
                                (
                                    "the push left off",
                                    ai::Neg {
                                        slide_off: true,
                                        ..Default::default()
                                    },
                                ),
                                (
                                    "the timer held at 0.4",
                                    ai::Neg {
                                        slide_timer_fixed: true,
                                        ..Default::default()
                                    },
                                ),
                            ] {
                                let bn = ai::Brain { neg, ..brain };
                                let n = ai::drive_with(&rec, &srec, id, &c, rate, &mut vu0, true, Some(&bn));
                                outln!(out, 
                                    "{dir} seal {id}: negative control (the slide's {what}): pos {}/{} first {:?}",
                                    n.pos_same, n.frames, n.pos_first_diff
                                );
                                if n.pos_same == n.frames {
                                    failed.push(format!("{dir} seal {id}: the slide's negative control ({what}) agrees"));
                                }
                            }
                            if d.slide_refused != 0 {
                                failed.push(format!("{dir} seal {id}: {} slides refused", d.slide_refused));
                            }
                        }
                        if !holds.is_empty() {
                            // and its negative control: the hold left out (the throttles ramp under the anim)
                            let bh = ai::Brain { holds: None, ..brain };
                            let n = ai::drive_with(&rec, &srec, id, &c, rate, &mut vu0, true, Some(&bh));
                            outln!(out, 
                                "{dir} seal {id}: the anim hold ours on {} frames (held {}); negative control (no hold): thr {}/{} first {:?}",
                                holds.len(), d.held, n.thr_same, n.frames, n.thr_first_diff
                            );
                        }
                        if words.t_lines > 0 {
                            // and its negative control: ClearGoal left out of the calls
                            let bn = ai::Brain { words: Some(&words_neg.ours), ..brain };
                            let n = ai::drive_with(&rec, &srec, id, &c, rate, &mut vu0, true, Some(&bn));
                            outln!(out, 
                                "{dir} seal {id}: StateTick's words ours on {} frames (goal {}/{}, look {}/{} against the t lines); negative control (ClearGoal left out): thr {} quat {}",
                                d.words_ours, words.goal_same, words.t_lines, words.look_same, words.t_lines, n.thr_same, n.quat_same
                            );
                            if words.goal_same != words.t_lines || words.look_same != words.t_lines {
                                failed.push(format!("{dir} seal {id}: StateTick's words"));
                            }
                        }
                        outln!(out, 
                            "{dir} seal {id}: follow dispatches {} stops {} refused {:?}; the alert's creeps stopped {}; mode 6/2 entered (throttles zeroed) {}; mode-4 creeps done {}; planning stops {}; alert tick (mode 6) agree {} first {:?} refused {:?}",
                            d.follow_disp, d.follow_stops, d.follow_refused, d.alert_creep_stops, d.mode_zeroed, d.creep_rest, d.planning_stops, d.alert_agree, d.alert_first_diff, d.alert_refused
                        );
                        // negative control: the first map's x origin 0.01 on -- the legs RouteLegBack sets move
                        let mut m2 = maps.clone();
                        m2.first.min[0] += 0.01;
                        let b2 = ai::Brain {
                            maps: &m2,
                            ladder_anims: brain.ladder_anims,
                            repel: brain.repel,
                            meet: brain.meet,
                            alert: brain.alert,
                            tick: brain.tick,
                            neg: ai::Neg::default(),
                            words: None,
                            holds: None,
                            stamps: None,
                            pins: None,
                            ground: brain.ground,
                        };
                        let n = ai::drive_with(&rec, &srec, id, &c, rate, &mut vu0, true, Some(&b2));
                        outln!(out, 
                            "{dir} seal {id} negative control (the map's min.x + 0.01): legs {}/{} thr {}",
                            n.pft_legs_same,
                            n.pft_legs_same + n.pft_legs_differ,
                            n.thr_same
                        );
                        // lane S17's negative control: PathFollowTick's planning stop withheld from a Navy SEAL (lane
                        // S12's test) -- teammate 4's PURSUE route at s15-meetC frame 1172 keeps last frame's turn
                        let b3 = ai::Brain {
                            maps: brain.maps,
                            ladder_anims: brain.ladder_anims,
                            repel: brain.repel,
                            meet: brain.meet,
                            alert: brain.alert,
                            tick: brain.tick,
                            neg: ai::Neg { planning_not_navy: true, ..Default::default() },
                            words: None,
                            holds: None,
                            stamps: None,
                            pins: None,
                            ground: brain.ground,
                        };
                        let n3 = ai::drive_with(&rec, &srec, id, &c, rate, &mut vu0, true, Some(&b3));
                        outln!(out, 
                            "{dir} seal {id} negative control (the planning stop not a Navy SEAL's): planning stops {} thr {} first {:?}",
                            n3.planning_stops, n3.thr_same, n3.thr_first_diff
                        );
                        // and CreepTick's stop with no goal not written (teammate 4's mode-4 creep at s15-meetC 1979)
                        let b4 = ai::Brain { neg: ai::Neg { creep_none_kept: true, ..Default::default() }, ..b3 };
                        let n4 = ai::drive_with(&rec, &srec, id, &c, rate, &mut vu0, true, Some(&b4));
                        outln!(out, 
                            "{dir} seal {id} negative control (CreepTick's stop with no goal kept out): stops {} (ours {}) thr {} first {:?}",
                            n4.creep_none_stops, d.creep_none_stops, n4.thr_same, n4.thr_first_diff
                        );
                        // and PreTick's early returns (no L line: a dead SEAL) ramped as any frame (walker 23 at s15-meetC 2016)
                        let b5 = ai::Brain { neg: ai::Neg { early_return_ramped: true, ..Default::default() }, ..b4 };
                        let n5 = ai::drive_with(&rec, &srec, id, &c, rate, &mut vu0, true, Some(&b5));
                        outln!(out, 
                            "{dir} seal {id} negative control (PreTick's early returns ramped): held {} (ours {}) thr {} first {:?}",
                            n5.held_no_tick, d.held_no_tick, n5.thr_same, n5.thr_first_diff
                        );
                        // and PathFollowTick on the frames the mode stays only (the path's end into mode 1 the record's)
                        let b6 = ai::Brain { neg: ai::Neg { pft_same_mode_only: true, ..Default::default() }, ..b5 };
                        let n6 = ai::drive_with(&rec, &srec, id, &c, rate, &mut vu0, true, Some(&b6));
                        outln!(out, 
                            "{dir} seal {id} negative control (PathFollowTick where the mode stays only): ends {} (ours {}, refused {}) stops taken {} (ours {}) thr {}",
                            n6.pft_ends, d.pft_ends, d.pft_end_refused, n6.thr_stop_taken, d.thr_stop_taken, n6.thr_same
                        );
                        // and the suspended state's stop not written (SetAiEnabled(false) at s15-meetC frames 1 and 113)
                        let b7 = ai::Brain { neg: ai::Neg { susp_kept: true, ..Default::default() }, ..b6 };
                        let n7 = ai::drive_with(&rec, &srec, id, &c, rate, &mut vu0, true, Some(&b7));
                        outln!(out, 
                            "{dir} seal {id} negative control (the suspension's stop not written): stops {} (ours {}) stops taken {} (ours {}) thr {}",
                            n7.susp_stops, d.susp_stops, n7.thr_stop_taken, d.thr_stop_taken, n7.thr_same
                        );
                        // and PathFollowTick's empty path after the state tick's route not written (walker 23, s17-meetC 1289, 1494)
                        let b8 = ai::Brain { neg: ai::Neg { empty_path_kept: true, ..Default::default() }, ..b7 };
                        let n8 = ai::drive_with(&rec, &srec, id, &c, rate, &mut vu0, true, Some(&b8));
                        outln!(out, 
                            "{dir} seal {id} negative control (the empty path's stop not written): stops {} (ours {}) stops taken {} (ours {}) thr {}",
                            n8.empty_path_stops, d.empty_path_stops, n8.thr_stop_taken, d.thr_stop_taken, n8.thr_same
                        );
                        if d.thr_stop_taken != 0 {
                            failed.push(format!("{dir} seal {id}: the record's stops taken on {:?}", d.thr_stop_frames));
                        }
                        // every SEAL reported before the test fails (lane S13)
                        if d.pft_legs_differ != 0 {
                            failed.push(format!("{dir} seal {id}: the legs set"));
                        }
                        if d.thr_same != d.frames {
                            failed.push(format!("{dir} seal {id}: the throttles {}/{}", d.thr_same, d.frames));
                        }
                        // lane S21: the place on every frame (the slide's push written: SEAL 6 from s19-meetC frame 1084)
                        if d.pos_same != d.frames {
                            failed.push(format!(
                                "{dir} seal {id}: the place {}/{} first {:?}",
                                d.pos_same, d.frames, d.pos_first_diff
                            ));
                        }
                        if d.quat_same != d.frames {
                            failed.push(format!("{dir} seal {id}: the quaternion {}/{}", d.quat_same, d.frames));
                        }
                        }
                        results.lock().unwrap().push((k, out, failed, s25_parted, pins_parted));
                    }
                });
            }
        });
        let mut results = results.into_inner().unwrap();
        results.sort_by_key(|r| r.0);
        for (_, out, f, s25, pp) in results {
            print!("{out}");
            failed.extend(f);
            for (w, p) in s25 {
                *s25_parted.entry(w).or_insert(false) |= p;
            }
            if let Some(p) = pp {
                *pins_parted.get_or_insert(false) |= p;
            }
        }
    }
    // each lane S25 piece that ran parts from the record without it somewhere
    for (what, parted) in &s25_parted {
        println!("negative control ({what}): parts {parted}");
        if !parted {
            failed.push(format!("the negative control ({what}) agrees everywhere"));
        }
    }
    // lane S32: the foot pin's control parts where a record posed a SEAL that pinned
    match pins_parted {
        Some(p) => {
            println!("negative control (the pin's reach along the foot dropped): parts {p}");
            if !p {
                failed.push("the negative control (the pin's reach dropped) agrees everywhere".into());
            }
        }
        None => println!("the foot pin (lane S32): no record posed a SEAL that pinned -- every pin step FED from the c line"),
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
