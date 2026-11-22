//! Lane ai6: the AI SEALs' state stacks before the first mission frame ([`sim::aitask::Ctl::created_stack`]),
//! held to the records' `[ai] <id> P` lines up to the first `[sim] F` line: every AI SEAL's creation PopAll
//! (`P * -1`), then a Navy SEAL's (the first `p` line's bits & 2: IsNavySeal) ClearAiState's PopAll and FOLLOW,
//! anyone else's SCRIPT -- the stack's kinds after and its m_c and m_10 words as func_005F7470 left them.
//! Control: the two pushes swapped part on every SEAL. Records: SOCOM_AI_RECS (default four of ai_brain's and
//! lane ai5's pw5a), read through gamez::runlog.
mod common;
use std::io::BufRead;

#[test]
fn ai_created() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_AI_RECS").unwrap_or_else(|_| {
        let mut v: Vec<String> = ["s17-meetC", "s27-hideC", "s35-meet", "s36-refuseC"].map(|r| format!("{home}/.cache/socom-ai/{r}")).to_vec();
        v.push(format!("{home}/.cache/socom-ai5/pw5a"));
        v.join(":")
    });
    common::require_records("ai_created", &recs);
    let (mut held, mut ctl_parts, mut seals) = (0usize, 0usize, 0usize);
    let mut bad = vec![];
    for dir in recs.split(':') {
        let Ok(mut rd) = gamez::runlog::open(format!("{dir}/run.log")) else { continue };
        let name = dir.rsplit('/').next().unwrap_or(dir).to_string();
        // per SEAL: the P ops before the first frame, then its first p line's bits
        let mut ops: std::collections::BTreeMap<u32, Vec<sim::stack::POp>> = Default::default();
        let mut navy: std::collections::BTreeMap<u32, bool> = Default::default();
        let mut started = false;
        // (bytes: the logs carry non-UTF-8 lines)
        let mut buf = Vec::new();
        loop {
            buf.clear();
            if rd.read_until(b'\n', &mut buf).map_or(true, |n| n == 0) {
                break;
            }
            let line = String::from_utf8_lossy(&buf);
            let line = line.trim_end();
            if line.starts_with("[sim] F ") {
                started = true;
            }
            let Some(rest) = line.strip_prefix("[ai] ") else { continue };
            let t: Vec<&str> = rest.split_whitespace().collect();
            let (Some(id), Some(k)) = (t.first().and_then(|x| x.parse::<u32>().ok()), t.get(1)) else { continue };
            if !started && *k == "P" {
                if let Some(op) = sim::stack::parse_p(&t[2..]) {
                    ops.entry(id).or_default().push(op);
                }
            } else if started && *k == "p" && !navy.contains_key(&id) {
                if let Some(g) = sim::ai::group(&t[2..]) {
                    navy.insert(id, g.bits & 2 != 0);
                }
                if navy.len() >= ops.len() {
                    break;
                }
            }
        }
        for (id, o) in &ops {
            seals += 1;
            let Some(&nv) = navy.get(id) else {
                bad.push(format!("{name} seal {id}: no p line"));
                continue;
            };
            let Some(last) = o.last() else { continue };
            let want = sim::aitask::Ctl::created_stack(nv);
            let got_words = last.words.map(|w| (w[0], w[1]));
            let first_popall = o.first().is_some_and(|p| p.op == '*' && p.stack.is_empty());
            if first_popall && last.stack == want.kinds && got_words == Some((want.c, want.m10)) {
                held += 1;
            } else {
                bad.push(format!("{name} seal {id} (navy {nv}): ours {:?} {:x} {:x}, the record's {:?}", want.kinds, want.c, want.m10, o));
            }
            let other = sim::aitask::Ctl::created_stack(!nv);
            if last.stack != other.kinds || got_words != Some((other.c, other.m10)) {
                ctl_parts += 1;
            }
        }
    }
    println!("the creation's stacks: {held}/{seals} as the records'; control (the pushes swapped) parts {ctl_parts}/{seals}");
    assert!(bad.is_empty(), "{bad:#?}");
    assert!(seals > 0, "no creation P lines read");
    assert_eq!(ctl_parts, seals);
}
