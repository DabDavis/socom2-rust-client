//! Lane S19: CAiSScript::Tick ([`sim::script`]) held to socom-port lane S19's `SS` lines: the script's words
//! after (m_hold, m_held_once, m_mode, m_seq, m_5f, m_60) ours from the words before, every frame (chained frame to
//! frame they part where ActivateSequence and the zanim's signals write the words between ticks: reported). SOCOM_SCRIPT_RECS (default ~/.cache/socom-ai/s19-meet{C,D}). Negative controls: the band's
//! wait not read, the hold not read.
mod common;
use sim::script;

#[test]
fn ai_script() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_SCRIPT_RECS")
        .unwrap_or_else(|_| ["s19-meetC", "s19-meetD"].map(|r| format!("{home}/.cache/socom-ai/{r}")).join(":"));
    common::require_records("ai_script", &recs);
    let Some(mut disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
    let wait = script::waits(&ovl.zsealetc).expect("data_00650B80");
    let mut failed = Vec::new();
    for dir in recs.split(':') {
        let Ok(log) = std::fs::read(format!("{dir}/run.log")) else { continue };
        let log = String::from_utf8_lossy(&log);
        let lines = script::parse(&log);
        let r = script::check(&lines, &wait, script::Neg::default());
        let n = script::check(&lines, &wait, script::Neg { no_wait: true, ..Default::default() });
        let n2 = script::check(&lines, &wait, script::Neg { no_hold: true, ..Default::default() });
        println!("{dir}: negative control (the hold not read): {}/{}", n2.same, n2.lines);
        println!(
            "{dir}: SCRIPT ticks {}/{} chained {}/{} (first apart {:?}) branches {:?} first {:?} || negative control (no wait): {}/{} first {:?}",
            r.same, r.lines, r.chain_same, r.chained, r.chain_first_diff, r.branches, r.first_diff, n.same, n.lines, n.first_diff
        );
        // the chain parts where the words change between ticks: ActivateSequence's SetHold and the zanim's signals
        // (Virtual0C, OnSignal) -- not traced, reported
        if r.same != r.lines || r.lines == 0 {
            failed.push(dir.to_string());
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
