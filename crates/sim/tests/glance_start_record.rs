//! Lane aibody21: CSealCtrlAi's m_3fc at the start. The constructor sets mode 1 directly (`m_3f4 = 1`, no SetAiMode(1),
//! which would write `m_3fc = data_00650098`), so func_00567690's countdown begins on the heap's word (`_new`'s
//! malloc). Held on socom-port lane ai4's rec25a: every AI awake past frame 0 in mode 1 (the `[ai] <id> t` lines) has
//! no goal at frame 0 and a kind-1 goal at frame 1 -- the glance's ModifyLookFlags(1, 2) and ScanTick's SetGoalDir(1)
//! -- along one of func_00559580's eight map directions: the countdown under a frame at the start (taken as 0, as the
//! heap's other unwritten words). Negative control: started at the glance's own reset (s_wait's least, 5 s), the
//! first kind-1 goal could come no sooner than frame 300 -- none of them waits.
//!
//! AITASK_REC (default ~/.cache/socom-ai4/rec25a-ai.log).
use std::collections::BTreeMap;

fn hexf(s: &str) -> Option<f32> {
    sim::record::hexf(s)
}

#[test]
fn glance_start_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let path = std::env::var("AITASK_REC").unwrap_or(format!("{home}/.cache/socom-ai4/rec25a-ai.log"));
    let Ok(log) = gamez::runlog::read(&path) else {
        println!("SKIP: {path}");
        return;
    };
    let log = String::from_utf8_lossy(&log);
    let mut frame = -1i32;
    // id -> (frame, mode, goal kind, goal dir) of each t line, frames 0..=1
    let mut seen: BTreeMap<u32, Vec<(i32, i32, i32, [f32; 3])>> = BTreeMap::new();
    for l in log.lines() {
        if let Some(r) = l.strip_prefix("[sim] F ") {
            frame = r.split(' ').next().and_then(|x| x.parse().ok()).unwrap_or(-1);
            if frame > 1 {
                break;
            }
            continue;
        }
        let t: Vec<&str> = l.split(' ').collect();
        if t.len() < 20 || t[0] != "[ai]" || t[2] != "t" || t[3] != "mode" {
            continue;
        }
        let Ok(id) = t[1].parse::<u32>() else { continue };
        let g = t.iter().position(|x| *x == "gl").unwrap();
        let kind: i32 = t[g + 1].parse().unwrap();
        let dir = [hexf(t[g + 7]).unwrap(), hexf(t[g + 8]).unwrap(), hexf(t[g + 9]).unwrap()];
        seen.entry(id).or_default().push((frame, t[4].parse().unwrap(), kind, dir));
    }
    let (mut awake, mut glanced, mut control_waits) = (0, 0, 0);
    for (id, v) in &seen {
        if !v.iter().any(|x| x.0 == 1) || v[0].1 != 1 {
            continue; // asleep past frame 0 (PreTick's early return), or not in mode 1
        }
        awake += 1;
        let f0 = v.iter().find(|x| x.0 == 0).map(|x| x.2);
        let f1 = v.iter().find(|x| x.0 == 1).unwrap();
        let d = f1.3;
        let unit = (d[0] * d[0] + d[2] * d[2] - 1.0).abs() < 1e-5 && d[1] == 0.0;
        let eight = [d[0].abs(), d[2].abs()].iter().all(|a| *a < 1e-6 || (a - 1.0).abs() < 1e-6 || (a - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
        println!("AI {id}: frame 0 goal kind {f0:?}, frame 1 kind {} dir {d:?}", f1.2);
        if f0 == Some(0) && f1.2 == 1 && unit && eight {
            glanced += 1;
        }
        // the control: a countdown from 5 s at dT 1/60 is not done by frame 1
        if 5.0 - 2.0 / 60.0 >= 0.0 && f1.2 == 1 {
            control_waits += 1;
        }
    }
    println!("awake mode-1 AIs {awake}: glanced at frame 1 {glanced}; the control (m_3fc from 5 s) contradicted by {control_waits}");
    assert!(awake >= 5, "too few awake AIs to hold the start ({awake})");
    assert_eq!(glanced, awake);
    assert_eq!(control_waits, awake, "the control must part on every one");
}
