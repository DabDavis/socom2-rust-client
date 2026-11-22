//! Lane S30: an AI SEAL's foot pin through a turn in place (func_0054EA80, `sim::aipose::foot_pins`) on this
//! side's pose of it (`sim::aipose::run`, free), held to the port's step -- the `c` line's m_f44 on every frame
//! the pin's gate is open. Record: SOCOM_AIPIN_REC (default ~/.cache/socom-ai/s30-meet: socom-port
//! `RUN_TIMEOUT=7200 PLAT_FPE_TRAP=1 PLAT_AI_TRACE=1 PLAT_RAND_TRACE=1 PLAT_DI_TRACE=1 PLAT_PT_TRACE=1 SIM=2
//! PLAT_POSE_TRACE=2 PLAT_POSE_IDS=6,7 tools/sim_record.sh ~/.cache/socom-ai/s30-meet test/sim_ai_meet6.pad`),
//! SOCOM_AIPIN_IDS (default 6,7). Negative controls: the foot's reach along it dropped (asserted), the latches never cleared (reported).
//! Lane S34: SOCOM_AIPIN_REC is a `:` list, default s30-meet and s34-refuseC (socom-port lane S34: `... SIM=2
//! PLAT_POSE_TRACE=2 PLAT_POSE_IDS=3,4,5,6,7 tools/sim_record.sh ~/.cache/socom-ai/s34-refuseC
//! test/sim_ai_refuse.pad`: the teammates 3-5 posed too); SOCOM_AIPIN_IDS default 3,4,5,6,7 (a SEAL a record does not
//! pose is said and passed over). s34-refuseC was held to frame 3328 (`dir@STOP`): at 3329 walker 6 changes to its
//! pistol and the free pose (sim::aipose, lane S30's) parted on the weapon's part's parent (18 ours, 7 the port's).
//! Lane S36: that swap's part work (ChangeToPistolMode's: the rifle onto the lower spine, kept in its slot, made
//! inactive, the weapon's slot cleared) is ours, its frame the record's (FED, counted, with a negative control), and
//! the weapon slots are left alone while a swap's blend (53-55) is on top (IsChangingWeapons); s34-refuseC is held to
//! frame 3620 -- at 3621 the swap's end (the top blend 54 to 18) unslots the rifle and makes it inactive (the swap
//! machine's completion, not written for the AI: open). s36-refuseC (socom-port lane S36: `PLAT_POSE_IDS=3,4,5,6,7,23
//! ... test/sim_ai_refuse2.pad`) in the defaults: teammates 3-5 posed whole (4,118 frames each; their pin's gate never
//! opened again: 11/42/17 turns begun, none pinned), walker 7's 57 pin steps ours; walker 23 (SOCOM_AIPIN_IDS=23)
//! parts at 1401 on its rifle part's place (open: left out of the default ids).
//! Lane S35: s35-meet in place of s30-meet (s30-meet's command with the teammates 3-5 posed too: the same 57 of 57
//! steps of walker 7, the teammates' pins vacuous -- no turn in place gated).
//! Lane S38: the swap whole -- its start (the swap blend pushed before PreTick's end: ChangeToPistolMode), its blend's
//! callback in Tick (the pistol's parenting) and its end (func_005A60D0 at the blend's done) ours, nothing fed; s34-refuseC
//! in the defaults whole (walker 6: 3329, 3615, 3621); a control for each piece (`aipose::with_swap_off`).
mod common;
use sim::aipose::{self, Mode};
use sim::record;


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
fn aipin_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_AIPIN_REC").unwrap_or_else(|_| ["s35-meet", "s34-refuseC", "s36-refuseC"].map(|r| format!("{home}/.cache/socom-ai/{r}")).join(":"));
    let ids: Vec<u32> = std::env::var("SOCOM_AIPIN_IDS")
        .unwrap_or_else(|_| "3,4,5,6,7".into())
        .split(',')
        .filter_map(|x| x.parse().ok())
        .collect();
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    common::require_records("aipin_record", &recs.split(':').map(|r| split_stop(r).0).collect::<Vec<_>>().join(":"));
    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with("/m51.zdb"))
        .expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
    let tables = sim::pose::LookTables::from_overlay(&ovl.zsealetc, &mut vu0).expect("the look tables");
    let builtin = gamez::animset::builtin_names(&|a, n| ovl.zsealetc.at(a, n).map(|b| b.to_vec())).expect("names");
    let along = f32::from_le_bytes(ovl.ftscore.at(0x3F3430, 4).expect("OVL1").try_into().unwrap());
    // lane S38: the gear poses the swap's end takes (SetPartAsGear: character.rdr's rifle and pistol)
    let rdr = gamez::chars::read_rdr(&mut files, b"character.rdr").expect("character.rdr");
    let chars = gamez::chars::Characters::open(&rdr, &mut gamez::chars::BodyIds::default());
    aipose::set_gear(sim::pose::gear_of(&chars));
    let mut total = 0;
    for spec in recs.split(':') {
        let (dir, stop) = split_stop(spec);
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            assert!(std::env::var("SIM_ALLOW_SKIP").is_ok(), "{dir}: no run.log (SIM_ALLOW_SKIP=1 to skip)");
            println!("SKIP: {dir}");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        let log = upto(&log, stop);
        let mut posed = 0;
        for &id in &ids {
            let rec = record::seal_pose_record(&log, id);
            if rec.parts.is_empty() {
                println!("{dir}: SEAL {id} not posed by this record");
                continue;
            }
            let motion = common::motion_for(&mut files, &rec);
            let sets = gamez::animset::AnimSets::load(&mut files, &builtin, &motion).expect("animset.rdr");
            let inp = aipose::Inputs { motion: &motion, tables: &tables, prone: aipose::prone_script(&sets, &motion) };
            let r = aipose::run(&rec, &inp, &mut vu0, Mode::Free);
            println!(
                "{dir} SEAL {id} pose free: stages q r b d {:?} of {:?}; refused {:?}; first {:?}",
                r.same, r.n, r.refused, r.first
            );
            assert!(r.same == r.n && r.refused.is_empty(), "SEAL {id}: the pose");
            // lane S36: the swap's reparent (a weapon part's parent changed in the frame's tick) the record's -- fed,
            // counted; control: kept as the first frame's
            if r.parents_fed > 0 {
                let rk = aipose::with_parents_kept(|| aipose::run(&rec, &inp, &mut vu0, Mode::Free));
                println!(
                    "{dir} SEAL {id}: the swap's reparent FED {} times; negative control (kept): stages {:?} of {:?}, first {:?}",
                    r.parents_fed, rk.same, rk.n, rk.first.iter().flatten().map(|x| x.0).min()
                );
                assert!(rk.same != rk.n || !rk.refused.is_empty(), "SEAL {id}: the reparent's control agrees");
            }
            // lane S38: the swap's start, its blend's callback and its end ours (nothing of the swap fed); controls: each
            // not done (lane S36's fallback off too) -- each parts at its own frame
            if r.swap_ends + r.swap_starts + r.swap_callbacks > 0 {
                println!(
                    "{dir} SEAL {id}: the swap's start ours {} times, its callback {}, its end {} (gear fed {}; the reparent still fed {})",
                    r.swap_starts, r.swap_callbacks, r.swap_ends, r.gear_fed, r.parents_fed
                );
                assert_eq!(r.gear_fed, 0, "SEAL {id}: the gear's pose fed");
                for (mask, what, ran) in [(1u8, "start", r.swap_starts), (2, "callback", r.swap_callbacks), (4, "end", r.swap_ends)] {
                    if ran == 0 {
                        continue;
                    }
                    let rk = aipose::with_swap_off(mask, || aipose::run(&rec, &inp, &mut vu0, Mode::Free));
                    println!(
                        "{dir} SEAL {id}: negative control (the swap's {what} not done): stages {:?} of {:?}, first {:?}",
                        rk.same, rk.n, rk.first.iter().flatten().map(|x| x.0).min()
                    );
                    assert!(rk.same != rk.n || !rk.refused.is_empty(), "SEAL {id}: the swap {what}'s control agrees");
                }
            }
            let check = |p: &aipose::Pins| {
                let (mut n, mut same, mut first) = (0, 0, None);
                for f in &rec.frames {
                    let Some(s) = p.steps.get(&f.n) else { continue };
                    let Some(c) = f.phases[2].as_ref().and_then(|c| c.mv.as_ref()) else { continue };
                    n += 1;
                    if s.map(f32::to_bits) == c.f44.map(f32::to_bits) {
                        same += 1;
                    } else {
                        first.get_or_insert((f.n, *s, c.f44));
                    }
                }
                (n, same, first)
            };
            let p = aipose::foot_pins(&rec, &r, &mut vu0, along).expect("the foot pin");
            let (n, same, first) = check(&p);
            println!("{dir} SEAL {id}: the foot pin's steps {same} of {n} (turns begun {}); first {first:?}", p.turn_setups);
            assert_eq!(same, n, "SEAL {id}: the foot pin");
            total += n;
            // negative controls: the foot's spot at its part's place (data_003F3430's reach along it dropped) -- must
            // differ; no TurnSetup (a later turn keeps the last turn's latch) -- reported: each turn here plants the
            // other foot first, so a stale latch is never read
            if n > 0 {
                let p0 = aipose::foot_pins(&rec, &r, &mut vu0, 0.0).expect("the foot pin");
                let (n0, same0, first0) = check(&p0);
                println!("{dir} SEAL {id}: negative control (the reach along the foot dropped): {same0} of {n0}; first differs {:?}", first0.map(|x| x.0));
                assert!(same0 < n0, "SEAL {id}: the reach control made no difference");
                let mut rec2 = rec.clone();
                for f in rec2.frames.iter_mut() {
                    for m in f.machine.iter_mut().flatten() {
                        m.limp = false;
                    }
                }
                let p2 = aipose::foot_pins(&rec2, &r, &mut vu0, along).expect("the foot pin");
                let (n2, same2, first2) = check(&p2);
                println!("{dir} SEAL {id}: negative control (no TurnSetup): {same2} of {n2}; first differs {:?} (reported)", first2.map(|x| x.0));
            }
            posed += 1;
        }
        assert!(posed > 0, "{dir}: no SEAL of {ids:?} posed");
    }
    assert!(total > 0, "no frame opened the pin's gate");
}
