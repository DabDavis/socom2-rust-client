//! The AI SEALs' controller (lane S5, `sim::ai`) held to the port's `[ai]` records:
//! socom-port `PLAT_AI_TRACE=1 PLAT_RAND_TRACE=1 SIM=2 tools/sim_record.sh`. SOCOM_AI_RECS: records
//! (colon-separated), default ~/.cache/socom-ai/walk{1,2}.
use sim::ai;

#[test]
fn ai_records() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs =
        std::env::var("SOCOM_AI_RECS").unwrap_or_else(|_| ["walk1", "walk2"].map(|r| format!("{home}/.cache/socom-ai/{r}")).join(":"));
    let Some(mut d2) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let c = ai::Consts::new(&ovl.zsealetc).expect("the AI's tunings");
    for dir in recs.split(':') {
        let Ok(log) = std::fs::read(format!("{dir}/run.log")) else {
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
