//! Lane aistate2: the script's pop ([`sim::aitask::Ctl::pop_script`], CAiStateStack::Pop of the script with nothing
//! under it) held to the records' `[ai] <id>` lines around every such pop: socom-port lane S15's `P` line (the op, the
//! stack after, m_c / m_10 / m_14), lane S17's `X` (ClearGoal) and lane S21's `SG` (CAiSScript::OnSignal, the words
//! before and after). The records' script pops are ClearStack's PopAll at a death -- the same Pop as the Tick's done
//! (no record has a script whose anim stopped or was missing: no `SS` line answers done) -- so what is held is Pop's
//! work: Signal(1)'s own part (ClearGoal(GOAL_NONE) before the state's OnSignal), OnSignal(1) writing none of the
//! script's words, the stack after (empty, func_005F7470's words). Negative control: the pop without
//! func_005F7470's update (the words left as the script's).
//! SOCOM_AI_RECS (default ~/.cache/socom-ai/s{21,29,34,36}-* and s35/s37: the records with SG lines).
mod common;
use std::io::BufRead;

#[test]
fn script_pop() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_AI_RECS").unwrap_or_else(|_| {
        ["s21-meetC", "s29-meetC", "s34-refuseC", "s35-meet", "s36-holdC", "s36-refuseC", "s37-meet"]
            .map(|r| format!("{home}/.cache/socom-ai/{r}"))
            .join(":")
    });
    common::require_records("script_pop", &recs);
    let (mut pops, mut same, mut neg_same) = (0, 0, 0);
    let mut failed = Vec::new();
    for dir in recs.split(':') {
        let Ok(mut r) = gamez::runlog::open(format!("{dir}/run.log")) else { continue };
        // per id: the main stack's kinds after its last P line, and the X / SG lines since that line
        let mut last: std::collections::HashMap<String, (Vec<i32>, Vec<String>)> = Default::default();
        let mut n = 0;
        let mut buf = Vec::new();
        loop {
            buf.clear();
            if r.read_until(b'\n', &mut buf).unwrap_or(0) == 0 {
                break;
            }
            // (the [screen] lines are not UTF-8)
            let line = String::from_utf8_lossy(&buf);
            let line = line.trim_end();
            let Some(rest) = line.strip_prefix("[ai] ") else { continue };
            let t: Vec<&str> = rest.split_whitespace().collect();
            let (Some(id), Some(kind)) = (t.first(), t.get(1)) else { continue };
            match *kind {
                "X" | "SG" => {
                    if let Some(e) = last.get_mut(*id) {
                        e.1.push(rest.to_string());
                    }
                }
                "P" => {
                    let Some(p) = sim::stack::parse_p(&t[2..]) else { continue };
                    let main = p.sub.is_none() && !rest.contains(" sub 1 ");
                    let before = last.get(*id).cloned().unwrap_or_default();
                    if main && p.op == '-' && p.kind == 1 && before.0 == [1] {
                        n += 1;
                        pops += 1;
                        // ours: the script pushed (the creation's stack), then popped
                        let mut k = sim::aitask::Ctl::default();
                        k.push_script(Some(0));
                        let st0 = k.stack.clone().unwrap();
                        k.pop_script();
                        let st = k.stack.clone().unwrap();
                        let words = p.words.unwrap_or_default();
                        // m_14: func_005F7470 sets 2 and clears it only for a state that cannot attack -- none left
                        let ok_words = st.kinds == p.stack && [st.c, st.m10, 2] == words && k.refused.is_none() && k.script.is_none();
                        let neg_words = [st0.c, st0.m10, 2] == words;
                        // Signal(1): ClearGoal(GOAL_NONE) (an X 0 at depth 0) before OnSignal(1), whose words are unchanged
                        let x = before.1.iter().position(|l| l.split_whitespace().nth(1) == Some("X") && l.split_whitespace().nth(2) == Some("0") && l.contains(" dp 0 "));
                        let sg = before.1.iter().position(|l| l.split_whitespace().nth(1) == Some("SG") && l.split_whitespace().nth(2) == Some("1"));
                        let sg_same = sg.is_some_and(|i| {
                            let l = &before.1[i];
                            let (a, b) = l.split_once(" -> ").unwrap_or((l, ""));
                            let a = a.split_once(" held ").map(|x| x.1).unwrap_or("");
                            let b = b.strip_prefix("held ").unwrap_or("-");
                            a == b
                        });
                        let order = matches!((x, sg), (Some(x), Some(s)) if x < s);
                        if ok_words && sg_same && order {
                            same += 1;
                        } else {
                            failed.push(format!("{dir}: id {id}: words {ok_words} ({words:x?} vs ours {:x} {:x}) SG same {sg_same} X before SG {order}", st.c, st.m10));
                        }
                        if neg_words {
                            neg_same += 1;
                        }
                    }
                    if main {
                        last.insert(id.to_string(), (p.stack.clone(), Vec::new()));
                    } else if let Some(e) = last.get_mut(*id) {
                        e.1.clear();
                    }
                }
                _ => {}
            }
        }
        println!("{dir}: the script's pops (nothing under it): {n}");
    }
    println!("script pops held {same}/{pops} || negative control (func_005F7470 not run): {neg_same}/{pops}");
    assert!(pops > 0, "no script pop found in the records");
    assert!(failed.is_empty(), "{failed:#?}");
    assert!(neg_same < pops, "the negative control agrees");
}

/// Lane aistate2: data_0064FE60 (the difficulty table) read off OVL2: every word a finite float, and the -1 time's delay
/// by difficulty printed (no record traces SetAiAware's timer: the table is read, not held to a run).
#[test]
fn difficulty_table() {
    let Some(mut disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
    let c = sim::aitask::Consts::new(&ovl.zsealetc).expect("the AI constants");
    let t = c.difficulty_table.expect("data_0064FE60");
    for (i, row) in t.iter().enumerate() {
        println!("difficulty {i}: {row:?}");
        assert!(row.iter().all(|x| x.is_finite()));
    }
    let d = c.clone().with_difficulty(None);
    println!("the default (no ai_difficulty valve: 1): SetAiAware(-1)'s delay {:?}", d.aware_delay());
    assert_eq!(d.aware_delay(), Some(t[1][5]));
    assert_eq!(c.with_difficulty(Some(9)).difficulty, 7);
}
