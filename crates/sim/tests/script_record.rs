//! Lane S19: CAiSScript::Tick ([`sim::script`]) held to socom-port lane S19's `SS` lines: the script's words
//! after (m_hold, m_held_once, m_mode, m_seq, m_5f, m_60) ours from the words before, every frame (chained frame to
//! frame they part where ActivateSequence and the zanim's signals write the words between ticks: reported). SOCOM_SCRIPT_RECS (default ~/.cache/socom-ai/s19-meet{C,D}, and lane S21's s21-meet{C,D} with the `SA`/`SG`/`SV` lines). Negative controls: the band's
//! wait not read, the hold not read.
mod common;
use sim::script;

#[test]
fn ai_script() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_SCRIPT_RECS")
        .unwrap_or_else(|_| ["s19-meetC", "s19-meetD", "s21-meetC", "s21-meetD", "s27-hideC", "s27-hideD"].map(|r| format!("{home}/.cache/socom-ai/{r}")).join(":"));
    common::require_records("ai_script", &recs);
    let Some(mut disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
    let wait = script::waits(&ovl.zsealetc).expect("data_00650B80");
    let mut failed = Vec::new();
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else { continue };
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
        // lane S21: the words carried tick to tick with the writes between (ActivateSequence, OnSignal, the anim's
        // events: socom-port lane S21's SA/SG/SV lines) ours; records before lane S21 have none
        let c = script::carry(&log, &wait, false);
        if c.events > 0 {
            let nc = script::carry(&log, &wait, true);
            println!(
                "{dir}: the script's words carried: events {}/{} ({:?}; ActivateSequence's answer {}/{}), ticks' words before {}/{} first {:?} || negative control (the events left out): events {}/{}, ticks {}/{}",
                c.event_same,
                c.events,
                c.by_op,
                c.activate_answer_same,
                c.activates,
                c.tick_before_same,
                c.ticks,
                c.first_diff,
                nc.event_same,
                nc.events,
                nc.tick_before_same,
                nc.ticks
            );
            if c.event_same != c.events || c.tick_before_same != c.ticks || c.activate_answer_same != c.activates {
                failed.push(format!("{dir}: the carried words"));
            }
            if nc.event_same == nc.events && nc.tick_before_same == nc.ticks {
                failed.push(format!("{dir}: the carry's negative control agrees"));
            }
        } else {
            println!("{dir}: no SA/SG/SV lines (a record before lane S21's trace): the carry not checked");
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
