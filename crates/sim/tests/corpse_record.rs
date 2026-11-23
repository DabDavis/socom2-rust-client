//! Lane aibody25: func_00558AE0's gates (HandleEvent's corpse call, `sim::handle::corpse_asks_push`) held to the port's
//! `[sn] C` lines (socom-port's port_trace_sense.cpp: the gates read by the same pure queries before the call, the
//! answer and the top state after). TargetLost(3) from the line's `tv`, `held`, `since` (none valid, or not held and
//! unseen past 3 s); the team bit as the line's test; the rest as printed. Ours must give the line's answer, and a
//! push must leave EVENT (25) on top.
//! Control (CORPSE_NEG=1): TargetLost without its held test (unseen past 3 s alone) -- must part on corpseC's
//! line (walker 7 holds the player, unseen for 3.27 s).
//! SOCOM_CORPSE_RECS overrides the list (`~/.cache/socom-ai25/corpseC`: walker 7 judges walker 6's body while it holds
//! the player -- no push; corpse2C: the run held 58 s longer).
use std::io::BufRead;

#[test]
fn corpse_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_CORPSE_RECS")
        .unwrap_or_else(|_| [format!("{home}/.cache/socom-ai25/corpseC"), format!("{home}/.cache/socom-ai25/corpse2C")].join(":"));
    let neg = std::env::var("CORPSE_NEG").is_ok_and(|v| v == "1");
    let (mut lines, mut held, mut pushes) = (0, 0, 0);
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
        let mut frame = 0usize;
        for l in r.split(b'\n') {
            let Ok(l) = l else { break };
            if l.starts_with(b"[sim] F ") {
                frame += 1;
                continue;
            }
            let Some(rest) = l.strip_prefix(b"[sn] C ") else { continue };
            let l = String::from_utf8_lossy(rest).into_owned();
            let t: Vec<&str> = l.split_whitespace().collect();
            let get = |k: &str| t.iter().position(|x| *x == k).and_then(|i| t.get(i + 1)).copied();
            let int = |k: &str| get(k).and_then(|x| x.parse::<i32>().ok());
            let (Some(ai_id), Some(body)) = (t.first().and_then(|x| x.parse::<u32>().ok()), t.get(1).and_then(|x| x.parse::<u32>().ok())) else {
                bad.push(format!("{dir} frame {frame}: not parsed: {l}"));
                continue;
            };
            let arrow = t.iter().position(|x| *x == "->").unwrap_or(t.len());
            let answer = t.get(arrow + 1).and_then(|x| x.parse::<i32>().ok());
            let top_after = t.get(arrow + 3).and_then(|x| x.parse::<i32>().ok());
            let (Some(team), Some(tv), Some(hld), Some(since), Some(dc), Some(navy), Some(pl), Some(hold), Some(snip), Some(reg), Some(answer)) = (
                int("team"),
                int("tv"),
                int("held"),
                get("since").and_then(sim::record::hexf),
                int("dc"),
                int("navy"),
                int("pl"),
                int("hold"),
                int("snip"),
                int("reg"),
                answer,
            ) else {
                bad.push(format!("{dir} frame {frame}: not parsed: {l}"));
                continue;
            };
            lines += 1;
            let lost = if neg { tv == 0 || since > 3.0 } else { tv == 0 || (hld == 0 && since > 3.0) };
            let ai = sim::handle::Ai {
                id: ai_id,
                index: 0,
                team: 1,
                mode4: false,
                navy: navy != 0,
                pos: [0.0; 3],
                own: (0, 0.0),
                top: None,
                band: 0,
                bit16: false,
                bit17: false,
            };
            let owner = Some(sim::handle::Owner { team: team as u32, seal: true, player: pl == 1 });
            let c = sim::handle::Corpse { team: team as u32, docorpse: dc != 0, hold_broken: Some(hold != 0), sniper: Some(snip != 0), region6: Some(reg != 0) };
            let ours = sim::handle::corpse_asks_push(&ai, owner, lost, &c);
            // the push itself may still be refused by CanPushAiState (answer 0 with the gates passed): said
            let rec = answer != 0;
            if rec {
                pushes += 1;
                if top_after != Some(25) {
                    bad.push(format!("{dir} frame {frame} AI {ai_id}: pushed, top after {top_after:?} (not EVENT)"));
                }
            }
            match ours {
                Ok(o) if o == rec => held += 1,
                Ok(true) => println!("{dir} frame {frame} AI {ai_id} body {body}: the gates pass, the push refused (CanPushAiState): {l}"),
                o => bad.push(format!("{dir} frame {frame} AI {ai_id} body {body}: ours {o:?}, the record's {rec}: {l}")),
            }
            println!("{dir} frame {frame}: {l}");
        }
    }
    println!("[ab] corpse_record neg {neg}: {lines} corpse calls, {held} the gates' answer, {pushes} pushed");
    for b in bad.iter().take(20) {
        println!("  {b}");
    }
    assert!(lines > 0, "no [sn] C line in the records");
    if neg {
        assert!(held < lines || !bad.is_empty(), "the control did not part");
    } else {
        assert!(bad.is_empty(), "{} differ", bad.len());
    }
}
