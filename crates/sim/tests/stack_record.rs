//! Lane S15: the AI state stack ([`sim::stack`]) held to the port's `[ai] <id> P` lines (every op on a
//! controller's stack or a state's own, the stack and its words after it) and `[ai] <id> Q` lines (every
//! CanPushAiState with what it decides from) -- socom-port lane S15: `RUN_TIMEOUT=1800 PLAT_FPE_TRAP=1
//! PLAT_AI_TRACE=1 PLAT_RAND_TRACE=1 PLAT_DI_TRACE=1 PLAT_PT_TRACE=1 SIM=2 tools/sim_record.sh OUT
//! test/sim_ai_meet5.pad`. SOCOM_STACK_RECS (default ~/.cache/socom-ai/s15-meet{C,D}). Records missing
//! fail unless SIM_ALLOW_SKIP=1.
use sim::stack::{self, Stacks};
mod common;

#[test]
fn stack_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_STACK_RECS")
        .unwrap_or_else(|_| ["s15-meetC", "s15-meetD"].map(|r| format!("{home}/.cache/socom-ai/{r}")).join(":"));
    common::require_records("stack_record", &recs);
    let mut failed = Vec::new();
    for dir in recs.split(':') {
        let Ok(log) = std::fs::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        let mut by_id: std::collections::BTreeMap<u32, Stacks> = Default::default();
        let (mut p_n, mut p_same, mut p_words, mut p_neg) = (0, 0, 0, 0);
        let (mut q_n, mut q_same, mut q_true, mut q_mask, mut q_neg_cur, mut q_neg_held) = (0, 0, 0, 0, 0, 0);
        let mut q_refused: std::collections::BTreeMap<&str, usize> = Default::default();
        let mut p_diff: Option<String> = None;
        let mut q_diff: Option<String> = None;
        let mut frame = 0usize;
        for line in log.lines() {
            if let Some(r) = line.strip_prefix("[sim] F ") {
                frame = r.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(frame);
                continue;
            }
            let Some(rest) = line.strip_prefix("[ai] ") else { continue };
            let t: Vec<&str> = rest.split_whitespace().collect();
            let (Some(id), Some(kind)) = (t.first().and_then(|x| x.parse::<u32>().ok()), t.get(1)) else {
                continue;
            };
            match *kind {
                "P" => {
                    let Some(p) = stack::parse_p(&t[2..]) else { continue };
                    let st = by_id.entry(id).or_default();
                    p_n += 1;
                    let ours = match st.apply(&p) {
                        Ok(o) => o,
                        Err(e) => {
                            p_diff.get_or_insert(format!("f{frame} seal {id}: {e} {p:?}"));
                            continue;
                        }
                    };
                    let kinds_ok = st.main.st.kinds == p.stack && p.sub.as_ref().is_none_or(|s| *s == ours.kinds);
                    let words_ok = p.words.is_none_or(|w| w[0] == ours.c && w[1] == ours.m10);
                    if kinds_ok && words_ok {
                        p_same += 1;
                        if p.words.is_some() {
                            p_words += 1;
                        }
                    } else {
                        p_diff.get_or_insert(format!("f{frame} seal {id}: ours {:?} operated {:?}, the port's {p:?}", st.main.st, ours));
                    }
                    // the negative control: the top state's mask alone
                    if let Some(w) = p.words {
                        let top_only = ours.kinds.first().map(|&k| stack::push_mask(k)).unwrap_or(u32::MAX);
                        if top_only != w[0] {
                            p_neg += 1;
                        }
                    }
                }
                "Q" => {
                    let Some(q) = stack::parse_q(&t[2..]) else { continue };
                    q_n += 1;
                    let st = by_id.entry(id).or_default();
                    st.group_cams = q.group == Some(true);
                    let mut s = st.main.st.clone();
                    if s.kinds != q.stack {
                        q_diff.get_or_insert(format!("f{frame} seal {id}: our stack {:?}, the Q line's {:?}", s.kinds, q.stack));
                        s.kinds = q.stack.clone();
                    }
                    s.update(st.group_cams);
                    if s.c == q.words[0] {
                        q_mask += 1;
                    } else {
                        q_diff.get_or_insert(format!("f{frame} seal {id}: our mask {:x}, the Q line's {:x}", s.c, q.words[0]));
                    }
                    let own = || stack::own_can_push(s.top(), q.state, q.i.script);
                    match stack::can_push(q.state, q.flags, &s, &q.i, own) {
                        Ok(r) => {
                            if r == q.r {
                                q_same += 1;
                                if r {
                                    q_true += 1;
                                }
                            } else {
                                q_diff.get_or_insert(format!("f{frame} seal {id}: ours {r} {q:?}"));
                            }
                            // negative controls: the current kind not refused again; the held script ignored
                            let rec_own = || q.i.own_rec.flatten().ok_or("no own");
                            if let Ok(n) = stack::can_push(q.state, q.flags | 1, &s, &q.i, rec_own)
                                && n != q.r
                            {
                                q_neg_cur += 1;
                            }
                            let unheld = stack::PushIn { m14: 0, ..q.i.clone() };
                            if let Ok(n) = stack::can_push(q.state, q.flags, &s, &unheld, rec_own)
                                && n != q.r
                            {
                                q_neg_held += 1;
                            }
                        }
                        Err(e) => {
                            *q_refused.entry(e).or_default() += 1;
                            // the record's own answer, the rest ours
                            let rec_own = || q.i.own_rec.flatten().ok_or("no own");
                            if stack::can_push(q.state, q.flags, &s, &q.i, rec_own) == Ok(q.r) {
                                q_same += 1;
                            } else {
                                q_diff.get_or_insert(format!("f{frame} seal {id}: (own the record's) {q:?}"));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        println!("{dir}: P {p_same}/{p_n} (words compared {p_words}; the top's mask alone differs on {p_neg}) first {p_diff:?}");
        println!(
            "{dir}: Q {q_same}/{q_n} (true {q_true}; the mask {q_mask}/{q_n}; own refused {q_refused:?}; negative controls: the current kind again {q_neg_cur}, the held script ignored {q_neg_held}) first {q_diff:?}"
        );
        if p_n == 0 || q_n == 0 {
            failed.push(format!("{dir}: no P or Q lines (a record before lane S15's trace?)"));
        }
        if p_same != p_n {
            failed.push(format!("{dir}: P {p_same}/{p_n}"));
        }
        if q_same != q_n || q_mask != q_n {
            failed.push(format!("{dir}: Q {q_same}/{q_n}, mask {q_mask}/{q_n}"));
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
