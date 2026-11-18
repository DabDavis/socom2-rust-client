//! Lane S30: an AI SEAL's foot pin through a turn in place (func_0054EA80, `sim::aipose::foot_pins`) on this
//! side's pose of it (`sim::aipose::run`, free), held to the port's step -- the `c` line's m_f44 on every frame
//! the pin's gate is open. Record: SOCOM_AIPIN_REC (default ~/.cache/socom-ai/s30-meet: socom-port
//! `RUN_TIMEOUT=7200 PLAT_FPE_TRAP=1 PLAT_AI_TRACE=1 PLAT_RAND_TRACE=1 PLAT_DI_TRACE=1 PLAT_PT_TRACE=1 SIM=2
//! PLAT_POSE_TRACE=2 PLAT_POSE_IDS=6,7 tools/sim_record.sh ~/.cache/socom-ai/s30-meet test/sim_ai_meet6.pad`),
//! SOCOM_AIPIN_IDS (default 6,7). Negative controls: the foot's reach along it dropped (asserted), the latches never cleared (reported).
mod common;
use sim::aipose::{self, Mode};
use sim::record;

#[test]
fn aipin_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = std::env::var("SOCOM_AIPIN_REC").unwrap_or_else(|_| format!("{home}/.cache/socom-ai/s30-meet"));
    let ids: Vec<u32> = std::env::var("SOCOM_AIPIN_IDS")
        .unwrap_or_else(|_| "6,7".into())
        .split(',')
        .filter_map(|x| x.parse().ok())
        .collect();
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    common::require_records("aipin_record", &dir);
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
    let log = std::fs::read(format!("{dir}/run.log")).expect("run.log");
    let log = String::from_utf8_lossy(&log);
    let mut total = 0;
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
    }
    assert!(total > 0, "no frame opened the pin's gate");
}
