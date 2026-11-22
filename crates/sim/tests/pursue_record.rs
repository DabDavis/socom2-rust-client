//! Lane S15: the pursuit's tick ([`sim::pursue`], CAiSPursue::Tick) held to the port's `[ai] <id> U` lines
//! and the `[rand]` draws inside each (the U line's `nd`: the [rand] lines just before it). Its AI modes
//! (SetAiMode 3 / 1) against the frame's g line where the tick asked one. Records as stack_record's
//! (SOCOM_STACK_RECS, default ~/.cache/socom-ai/s17-meet{C,D}); missing fail unless SIM_ALLOW_SKIP=1.
use sim::pursue;
mod common;

#[test]
fn pursue_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_STACK_RECS")
        .unwrap_or_else(|_| ["s17-meetC", "s17-meetD"].map(|r| format!("{home}/.cache/socom-ai/{r}")).join(":"));
    common::require_records("pursue_record", &recs);
    let mut failed = Vec::new();
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        let mut draws: Vec<i32> = Vec::new();
        let mut frame = 0usize;
        let (mut n, mut same, mut neg, mut callee_draws) = (0, 0, 0, 0);
        let mut diffs: Vec<String> = Vec::new();
        let mut by_step: std::collections::BTreeMap<(u32, u32), [usize; 2]> = Default::default();
        let mut refused: std::collections::BTreeMap<&str, usize> = Default::default();
        let mut first: Option<String> = None;
        // the modes the tick asked, per SEAL, to hold against the g line
        let mut asked: std::collections::BTreeMap<u32, u8> = Default::default();
        let (mut m_n, mut m_same) = (0, 0);
        let mut m_first: Option<String> = None;
        for line in log.lines() {
            if let Some(r) = line.strip_prefix("[sim] F ") {
                frame = r.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(frame);
                continue;
            }
            if let Some(r) = line.strip_prefix("[rand] ") {
                let t: Vec<&str> = r.split_whitespace().collect();
                if t.first() != Some(&"seed")
                    && let Some(v) = t.get(1).and_then(|x| x.parse().ok())
                {
                    draws.push(v);
                    if draws.len() > 64 {
                        draws.remove(0);
                    }
                }
                continue;
            }
            let Some(rest) = line.strip_prefix("[ai] ") else { continue };
            let t: Vec<&str> = rest.split_whitespace().collect();
            let (Some(id), Some(kind)) = (t.first().and_then(|x| x.parse::<u32>().ok()), t.get(1)) else {
                continue;
            };
            if *kind == "g" {
                if let Some(m) = asked.remove(&id) {
                    m_n += 1;
                    let gm = t.iter().position(|x| *x == "mode").and_then(|i| t.get(i + 1)).and_then(|x| x.parse::<u8>().ok());
                    if gm == Some(m) {
                        m_same += 1;
                    } else {
                        m_first.get_or_insert(format!("f{frame} seal {id}: asked {m}, the g line's {gm:?}"));
                    }
                }
                continue;
            }
            if *kind != "U" {
                continue;
            }
            let Some(u) = pursue::parse_u(&t[2..]) else { continue };
            let nd = t.iter().position(|x| *x == "nd").and_then(|i| t.get(i + 1)).and_then(|x| x.parse::<usize>().ok());
            let Some(nd) = nd else {
                failed.push(format!("{dir}: a U line without nd (a record before its trace?)"));
                break;
            };
            let d = &draws[draws.len().saturating_sub(nd)..];
            n += 1;
            let e = by_step.entry((u.before.phase, u.after.phase)).or_default();
            e[0] += 1;
            match pursue::tick(&u, d) {
                Ok(o) => {
                    let ok = o.m.phase == u.after.phase
                        && o.m.flags == u.after.flags
                        && o.m.active == u.after.active
                        && o.m.time.to_bits() == u.after.time.to_bits()
                        && o.m.m5c == u.after.m5c
                        && o.r == u.r
                        && o.draws <= nd;
                    if ok {
                        same += 1;
                        e[1] += 1;
                        callee_draws += nd - o.draws;
                    } else {
                        first.get_or_insert(format!("f{frame} seal {id}: ours {o:?}, the port's {u:?} nd {nd}"));
                        if diffs.len() < 6 {
                            diffs.push(format!("f{frame} seal {id}: ours {o:?}, the port's {u:?} nd {nd} draws {d:?}"));
                        }
                    }
                    if let Some(&m) = o.modes.last() {
                        asked.insert(id, m);
                    }
                    // negative control: the cover's wait as the look's (s_cover_time 1 s)
                    let mut v = u.clone();
                    v.phase_time = if u.phase_time >= 1.0 && u.phase_time < 2.0 { 2.0 } else { u.phase_time };
                    if let Ok(o2) = pursue::tick(&v, d)
                        && o2.m.phase != u.after.phase
                    {
                        neg += 1;
                    }
                }
                Err(e) => *refused.entry(e).or_default() += 1,
            }
        }
        println!(
            "{dir}: pursue {same}/{n} (draws the callees made after the tick's own: {callee_draws}) by (step in, step out) [ticks, agree] {by_step:?} refused {refused:?}; negative control (the step clock read 1-2 s as 2) differs on {neg}; the modes asked {m_same}/{m_n} first {m_first:?}; first {first:?}"
        );
        for d in &diffs {
            println!("  differs: {d}");
        }
        if n == 0 {
            failed.push(format!("{dir}: no U lines"));
        }
        let r: usize = refused.values().sum();
        if same + r != n {
            failed.push(format!("{dir}: pursue {same}/{n}"));
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
