//! Lane aibody25: AttackTick's PURSUE push held to the records -- every `[ai] <id> P + 12` (CAiStateStack::Push of
//! AI_STATE_PURSUE on the controller's stack) and the first `[ai] <id> U` after it (CAiSPursue::Tick's entry: the
//! push's words). `sim::pursue::Live::begin(navy, bit16_only)` -- CAiState::Signal(SIGNAL_0)'s reset, AttackTick's
//! `m_timer = IsNavySeal() ? 5 : -1`, Bit16OnlyT's SetFlags(4, 2), SetActive(true) -- must give the line's phase,
//! flags, active, m_time, m_phaseTime and m_timer. navy and Bit16OnlyT are read off the push's own CanPushAiState
//! line (`[ai] <id> Q 12 ... b <0x264's word>`, the host's bit order: bit 1 m_navyseal, 16 m_aibit16, 17 m_aibit17),
//! as InitAiBrain left them -- the client's push takes navy = the team's bit 1 and Bit16OnlyT = navy
//! (`Free::pursue_push`), so the word must say the same: checked too.
//! Held (6 records): 25 pushes (14 Navy), 25 the words; Bit16OnlyT = navy on 23, the other 2 s36-hold's Navy SEALs under
//! the player's hold order (bit 16 clear: the orders are not run record-free, so the client's rule holds without them).
//! Control (PURSUE_NEG=1): Bit16OnlyT false on every push -- the Navy pushes must part.
//! SOCOM_NPURSUE_RECS overrides the list (s37-meet: Navy AIs 3 and 4 push PURSUE once each).
mod common;
use std::io::BufRead;

#[test]
fn navy_pursue_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_NPURSUE_RECS").unwrap_or_else(|_| {
        [
            format!("{home}/.cache/socom-ai/s37-meet"),
            format!("{home}/.cache/socom-ai/s17-meetC"),
            format!("{home}/.cache/socom-ai/s36-holdC"),
            format!("{home}/.cache/socom-ai/s21-meetC"),
            format!("{home}/.cache/socom-ai/s29-meetC"),
            format!("{home}/.cache/socom-combat/cb-shoot-3"),
        ]
        .join(":")
    });
    common::require_records("navy_pursue_record", &recs);
    let neg = std::env::var("PURSUE_NEG").is_ok_and(|v| v == "1");
    let (mut pushes, mut navy_pushes, mut held, mut team_same, mut ordered) = (0, 0, 0, 0, 0);
    let mut bad = vec![];
    for dir in recs.split(':') {
        let log = format!("{dir}/run.log");
        if !gamez::runlog::exists(&log) {
            println!("SKIP: {dir}");
            continue;
        }
        let Ok(r) = gamez::runlog::open(&log) else {
            println!("SKIP: {dir}");
            continue;
        };
        // per SEAL: the last Q 12 word, and a push waiting for its U line
        let mut word: std::collections::BTreeMap<u32, u32> = Default::default();
        let mut wait: std::collections::BTreeMap<u32, (usize, u32)> = Default::default();
        let mut frame = 0usize;
        for l in r.split(b'\n') {
            let Ok(l) = l else { break };
            if l.starts_with(b"[sim] F ") {
                frame += 1;
                continue;
            }
            if !l.starts_with(b"[ai] ") {
                continue;
            }
            let l = String::from_utf8_lossy(&l[5..]);
            let t: Vec<&str> = l.split_whitespace().collect();
            let Some(id) = t.first().and_then(|x| x.parse::<u32>().ok()) else { continue };
            match (t.get(1).copied(), t.get(2).copied(), t.get(3).copied()) {
                (Some("Q"), Some("12"), _) => {
                    if let Some(b) = t.iter().position(|x| *x == "b").and_then(|i| t.get(i + 1)).and_then(|x| u32::from_str_radix(x, 16).ok()) {
                        word.insert(id, b);
                    }
                }
                // AttackTick's push passes flags 0 (the rush's passes 2, its own words: not this push)
                (Some("P"), Some("+"), Some("12")) if t.get(4) == Some(&"0") && t.get(5) == Some(&"r") && t.get(6) == Some(&"1") => {
                    let Some(&b) = word.get(&id) else {
                        bad.push(format!("{dir} frame {frame} SEAL {id}: a PURSUE push with no Q line before it"));
                        continue;
                    };
                    wait.insert(id, (frame, b));
                }
                // (`U tg ...` is another line: the target's words)
                (Some("U"), Some(x), _) if x.parse::<u32>().is_ok() => {
                    let Some((f, b)) = wait.remove(&id) else { continue };
                    // U <phase> <m_flags> <m_active> <m_time> <m_phaseTime> <m_timer> ... (the entry's words)
                    let hf = |i: usize| t.get(i).and_then(|x| sim::record::hexf(x));
                    let (Some(ph), Some(fl), Some(ac), Some(tm), Some(pt), Some(tr)) = (
                        t.get(2).and_then(|x| x.parse::<u32>().ok()),
                        t.get(3).and_then(|x| u32::from_str_radix(x, 16).ok()),
                        t.get(4).map(|x| *x == "1"),
                        hf(5),
                        hf(6),
                        hf(7),
                    ) else {
                        bad.push(format!("{dir} frame {frame} SEAL {id}: the U line not parsed"));
                        continue;
                    };
                    pushes += 1;
                    let navy = b & 2 != 0;
                    let bit16_only = b >> 16 & 1 != 0 && b >> 17 & 1 == 0;
                    if navy {
                        navy_pushes += 1;
                    }
                    // the client's: Bit16OnlyT = navy (InitAiBrain's bits, no order rewriting them record-free)
                    if bit16_only == navy {
                        team_same += 1;
                    } else if navy && !bit16_only {
                        // s36-hold's: bit 16 cleared under the player's orders (not run record-free)
                        println!("{dir} frame {f} SEAL {id}: bits 16/17 {} {} (word {b:x}: the orders') -- Bit16OnlyT false", b >> 16 & 1, b >> 17 & 1);
                        ordered += 1;
                    } else {
                        bad.push(format!("{dir} frame {f} SEAL {id}: the word {b:x}'s Bit16OnlyT {bit16_only} is not navy {navy}"));
                    }
                    let l = sim::pursue::Live::begin(navy, bit16_only && !neg);
                    let ours = (l.m.phase, l.m.flags, l.m.active, l.m.time, l.phase_time, l.timer);
                    let rec = (ph, fl, ac, tm, pt, tr);
                    if ours == rec {
                        held += 1;
                    } else {
                        bad.push(format!("{dir} frame {f} SEAL {id} (navy {navy}, word {b:x}): ours {ours:?}, the record's {rec:?}"));
                    }
                    if frame != f {
                        println!("{dir} SEAL {id}: pushed at frame {f}, first ticked at {frame}");
                    }
                }
                _ => {}
            }
        }
        for (id, (f, _)) in wait {
            println!("{dir} SEAL {id}: pushed at frame {f}, never ticked");
        }
    }
    println!("[ab] navy_pursue_record neg {neg}: {pushes} PURSUE pushes ({navy_pushes} by a Navy SEAL), {held} the push's words, Bit16OnlyT = navy on {team_same}, not under the orders on {ordered}");
    for b in bad.iter().take(20) {
        println!("  {b}");
    }
    assert!(pushes > 0, "no PURSUE push in the records");
    if neg {
        assert!(navy_pushes == 0 || held < pushes, "the control (Bit16OnlyT false) did not part");
    } else {
        assert!(navy_pushes > 0, "no Navy PURSUE push in the records");
        assert!(bad.is_empty(), "{} differ", bad.len());
    }
}
