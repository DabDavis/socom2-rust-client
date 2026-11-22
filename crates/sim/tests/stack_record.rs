//! Lane S15: the AI state stack ([`sim::stack`]) held to the port's `[ai] <id> P` lines (every op on a
//! controller's stack or a state's own, the stack and its words after it) and `[ai] <id> Q` lines (every
//! CanPushAiState with what it decides from) -- socom-port lane S15: `RUN_TIMEOUT=1800 PLAT_FPE_TRAP=1
//! PLAT_AI_TRACE=1 PLAT_RAND_TRACE=1 PLAT_DI_TRACE=1 PLAT_PT_TRACE=1 SIM=2 tools/sim_record.sh OUT
//! test/sim_ai_meet5.pad`. SOCOM_STACK_RECS (default ~/.cache/socom-ai/s17-meet{C,D}; lane S21: s21-meet{C,D}, with the `Wu` lines). Records missing
//! fail unless SIM_ALLOW_SKIP=1.
use sim::stack::{self, Stacks};
mod common;

#[test]
fn stack_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_STACK_RECS")
        .unwrap_or_else(|_| ["s17-meetC", "s17-meetD", "s21-meetC", "s21-meetD", "s27-hideC", "s27-hideD"].map(|r| format!("{home}/.cache/socom-ai/{r}")).join(":"));
    common::require_records("stack_record", &recs);
    let mut failed = Vec::new();
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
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
        // lane S21: func_005F7470's updates (`Wu`): ours from the states against the line's words after; each state's
        // CanAttack and Virtual40 ours against the line's; the negative controls' (CanAttack all true, the hold
        // not read) words
        let (mut w_n, mut w_same, mut w_states, mut w_ca, mut w_v40, mut w_kinds, mut w_neg_ca, mut w_neg_hold, mut w_grp) =
            (0, 0, 0, 0, 0, 0, 0, 0, 0);
        let mut w_diff: Option<String> = None;
        // and the word carried to each PreTick's entry (`p` lines' `ss`): ours from the last update
        let mut m14_ours: std::collections::BTreeMap<u32, u32> = Default::default();
        let (mut ss_n, mut ss_same) = (0, 0);
        let mut ss_diff: Option<String> = None;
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
                "p" if w_n > 0 => {
                    let ss = t.iter().position(|x| *x == "ss").and_then(|i| u32::from_str_radix(t.get(i + 1)?, 16).ok());
                    if let (Some(ss), Some(o)) = (ss, m14_ours.get(&id)) {
                        ss_n += 1;
                        if ss == *o {
                            ss_same += 1;
                        } else {
                            ss_diff.get_or_insert(format!("f{frame} seal {id}: ours {o:x}, the p line's {ss:x}"));
                        }
                    }
                }
                "Wu" => {
                    let Some(w) = stack::parse_w(&t[1..]) else {
                        w_diff.get_or_insert(format!("f{frame} seal {id}: unparsed {rest}"));
                        w_n += 1;
                        continue;
                    };
                    w_n += 1;
                    // the stack the P lines left (the top first), bottom up as the update walks it (reported: an op's own
                    // update prints before its P line)
                    if let Some(st) = by_id.get(&id) {
                        let ours: Vec<i32> = st.main.st.kinds.iter().rev().copied().collect();
                        let line_kinds: Vec<i32> = w.states.iter().map(|x| x.kind).collect();
                        if ours == line_kinds {
                            w_kinds += 1;
                        }
                    }
                    for x in &w.states {
                        w_states += 1;
                        if stack::can_attack(x) == x.can_attack {
                            w_ca += 1;
                        } else {
                            w_diff.get_or_insert(format!(
                                "f{frame} seal {id}: CanAttack ours {}, the port's {x:?}",
                                stack::can_attack(x)
                            ));
                        }
                        if stack::virtual40(x) == x.v40 {
                            w_v40 += 1;
                        } else {
                            w_diff.get_or_insert(format!(
                                "f{frame} seal {id}: Virtual40 ours {}, the port's {x:?}",
                                stack::virtual40(x)
                            ));
                        }
                    }
                    // the group's cameras (m_c 0x100) the line's: fed, counted
                    let plain = stack::update_word(&w.states, w.focus, false);
                    let grp = w.after[0] == 0x100 && plain[0] != 0x100;
                    if grp {
                        w_grp += 1;
                    }
                    let ours = stack::update_word(&w.states, w.focus, grp);
                    m14_ours.insert(id, ours[2]);
                    if ours == w.after {
                        w_same += 1;
                    } else {
                        w_diff.get_or_insert(format!("f{frame} seal {id}: ours {ours:x?}, the port's {w:?}"));
                    }
                    let all_ca: Vec<stack::WState> = w.states.iter().map(|x| stack::WState { kind: 0, ..*x }).collect();
                    let n1 = stack::update_word(&all_ca, w.focus, grp);
                    if n1[2] != w.after[2] {
                        w_neg_ca += 1;
                    }
                    let unheld: Vec<stack::WState> = w.states.iter().map(|x| stack::WState { hold: 0, ..*x }).collect();
                    if stack::update_word(&unheld, w.focus, grp)[2] != w.after[2] {
                        w_neg_hold += 1;
                    }
                }
                _ => {}
            }
        }
        if w_n > 0 {
            println!(
                "{dir}: W {w_same}/{w_n} (the stack's kinds {w_kinds}; CanAttack {w_ca}/{w_states}, Virtual40 {w_v40}/{w_states}; the group's m_c fed {w_grp}; negative controls: CanAttack all true parts {w_neg_ca}, the script's hold not read parts {w_neg_hold}) first {w_diff:?}"
            );
            if w_same != w_n || w_ca != w_states || w_v40 != w_states {
                failed.push(format!(
                    "{dir}: W {w_same}/{w_n}, kinds {w_kinds}, CanAttack {w_ca}/{w_states}, Virtual40 {w_v40}/{w_states}"
                ));
            }
            println!("{dir}: the stack word at PreTick's entry (`ss`) ours from the last update: {ss_same}/{ss_n} first {ss_diff:?}");
            if ss_same != ss_n {
                failed.push(format!("{dir}: the stack word at the p lines {ss_same}/{ss_n}"));
            }
            if w_neg_ca == 0 {
                failed.push(format!("{dir}: W's negative control (CanAttack all true) agrees everywhere"));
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
