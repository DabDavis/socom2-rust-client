//! The AI SEALs' controller (lane S5, `sim::ai`) held to the port's `[ai]` records:
//! socom-port `PLAT_AI_TRACE=1 PLAT_RAND_TRACE=1 SIM=2 tools/sim_record.sh`. SOCOM_AI_RECS: records
//! (colon-separated), default ~/.cache/socom-ai/walkc{1,2}.
mod common;
use sim::ai;

#[test]
fn ai_records() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs =
        std::env::var("SOCOM_AI_RECS").unwrap_or_else(|_| ["walkc1", "walkc2"].map(|r| format!("{home}/.cache/socom-ai/{r}")).join(":"));
    let Some(mut d2) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let c = ai::Consts::new(&ovl.zsealetc).expect("the AI's tunings");
    common::require_records("ai_record", &recs);
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir} (no run.log)");
            continue;
        };
        let rec = ai::parse(&String::from_utf8_lossy(&log));
        let r = ai::replay(&rec, &c, &[]);
        for (id, s) in &r {
            println!("{dir} seal {id}: {s:?}");
        }
    }
}

/// Goal 2: each moving AI SEAL's body driven by this side's controller, its position run free.
/// SOCOM_AI_IDS: the SEALs (default the walkers 6, 8, 23 and the teammates 3, 4, 5).
#[test]
fn ai_drive() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_AI_RECS")
        .unwrap_or_else(|_| ["walkc1", "walkc2"].map(|r| format!("{home}/.cache/socom-ai/{r}")).join(":"));
    let ids: Vec<u32> = std::env::var("SOCOM_AI_IDS")
        .unwrap_or_else(|_| "6,8,23,3,4,5".into())
        .split(',')
        .filter_map(|x| x.parse().ok())
        .collect();
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let mut files = gamez::files::Files::new(disc);
    let rate = sim::body::turn_max_rate(&mut files).expect("dynamics.rdr");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
    let c = ai::Consts::new(&ovl.zsealetc).expect("the AI's tunings");
    common::require_records("ai_record", &recs);
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir} (no run.log)");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        let rec = ai::parse(&log);
        for &id in &ids {
            let srec = ai::seal_record(&log, id);
            let d = ai::drive(&rec, &srec, id, &c, rate, &mut vu0, true);
            println!("{dir} seal {id} drive: {d:?}");
            // negative control: the pull's spring off by one ulp
            let mut c2 = c.clone();
            c2.along_k = f32::from_bits(c.along_k.to_bits() + 1);
            c2.up[2] = f32::from_bits(c.up[2].to_bits() + 1);
            let n = ai::drive(&rec, &srec, id, &c2, rate, &mut vu0, true);
            println!("{dir} seal {id} negative control (along_k, up[2] + 1 ulp): thr {} pos {} of {}", n.thr_same, n.pos_same, n.frames);
            // negative control: the AI's turn rate off by one ulp (the heading's dependence on this side's goals)
            let mut c3 = c.clone();
            c3.turn_max = f32::from_bits(c.turn_max.to_bits() + 1);
            let n3 = ai::drive(&rec, &srec, id, &c3, rate, &mut vu0, true);
            println!(
                "{dir} seal {id} negative control (turn_max + 1 ulp): thr {} quat {} pos {} of {}",
                n3.thr_same, n3.quat_same, n3.pos_same, n3.frames
            );
            // the record's goals throughout (no goal of this side's): the same chain
            let rg = ai::drive(&rec, &srec, id, &c, rate, &mut vu0, false);
            assert_eq!(rg.thr_same, rg.frames, "{dir} seal {id}: the ramp over the record's goals");
            assert_eq!(d.thr_same, d.frames, "{dir} seal {id}: the throttles");
            assert_eq!(d.quat_same, d.frames, "{dir} seal {id}: the quaternion");
            assert_eq!(d.cut_same + d.cut_idle, d.frames, "{dir} seal {id}: the cuts");
        }
    }
}
