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
        // lane ai7: the record-free controller's script frame (`aitask::Ctl::script_tick`) on every SS line it takes (no
        // response sequence, the anim set and running): the words after ours from the words before and the answers
        let ac = sim::aitask::Consts::new(&ovl.zsealetc).expect("the AI constants");
        let (mut taken, mut same, mut first) = (0, 0, None);
        let mut neg_same = 0;
        for l in &lines {
            if l.inp.has_resp || !l.inp.anim || l.inp.running != 1 {
                continue;
            }
            let ex = l.inp.exists == 1;
            let exists = move |_: &str| ex;
            let run = |c: &sim::aitask::Consts, step: i32| {
                let mut k = sim::aitask::Ctl::default();
                k.push_script(Some(0));
                k.script.as_mut().unwrap().f.w = l.before;
                let i = sim::aitask::ScriptIn { running: Some(true), aware: Some(((l.inp.aware + step) % 5, l.inp.t5c8)), exists: &exists, dt: l.inp.dt };
                k.script_tick(c, &i);
                k.script.unwrap().f.w
            };
            taken += 1;
            let w = run(&ac, 0);
            let eq = |a: &script::Words| a.hold == l.after.hold && a.held_once == l.after.held_once && a.mode == l.after.mode && a.seq == l.after.seq && a.m5f == l.after.m5f && a.m60.to_bits() == l.after.m60.to_bits();
            if eq(&w) {
                same += 1;
            } else if first.is_none() {
                first = Some((l.frame, l.id));
            }
            // negative control: the band a step on (GetAiAware misread)
            if eq(&run(&ac, 1)) {
                neg_same += 1;
            }
        }
        println!("{dir}: aitask::Ctl::script_tick {same}/{taken} (first apart {first:?}) || negative control (the band a step on): {neg_same}/{taken}");
        if same != taken {
            failed.push(format!("{dir}: Ctl::script_tick"));
        }
        if taken > 0 && neg_same == taken {
            failed.push(format!("{dir}: Ctl::script_tick's negative control agrees"));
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
