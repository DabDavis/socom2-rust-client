//! Lane ai6: what the AI controller's words do between two PreTicks. The `[ai] <id> p` line is
//! CSealCtrlAi::PreTick's entry, `g` its return (socom-port's port_trace_sim.cpp hook), so a word of the
//! `g` line at frame n that equals the `p` line's at frame n+1 for every SEAL and frame is the controller's
//! own across the frame's boundary (nothing between the two PreTicks writes it: the record-free tick
//! carries it); a word that differs is written between them (the body's Tick/PostTick, another entity's
//! call, a script's signal) and is listed with its first frames -- what the record-free tick must still
//! compute beyond the PreTick. Records: SOCOM_AI_RECS (default ai_brain's), read through gamez::runlog.
mod common;
use sim::ai;

macro_rules! fields {
    ($m:ident) => {
        $m!(mode, mode_prev, state, bits, thg, goal_type, pos_valid, dir_valid, goal_pos, goal_dir, tolerance, speed, stance,
            stance_asked, look_mode, aware, path_len, path_tail, leg_from, leg_to, leg_dot, leg_done, path_tolerance,
            strafe_time, strafe, here, face, thr, stamp, ss, leg_len, fudge_vel_m, dot_limit, strafe_switch, col,
            restrained, alert_rec)
    };
}

#[test]
fn ai_carry() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_AI_RECS").unwrap_or_else(|_| {
        ["s17-meetC", "s17-meetD", "s19-meetC", "s19-meetD", "s21-meetC", "s21-meetD", "s27-hideC", "s27-hideD",
         "s29-meetC", "s29-meetD", "s35-meet", "s34-refuseC", "s34-refuseD", "s36-refuseC", "s36-refuseD"]
            .map(|r| format!("{home}/.cache/socom-ai/{r}"))
            .join(":")
    });
    common::require_records("ai_carry", &recs);
    // per field: frames equal, frames differing, the first few differing (record, frame, SEAL, g, p)
    // the control: the same field's `p` and `g` on one frame (PreTick's own writes): a carried field PreTick never
    // writes on these records is carried vacuously
    let mut inside: std::collections::BTreeMap<&'static str, usize> = Default::default();
    let mut stat: std::collections::BTreeMap<&'static str, (usize, usize, Vec<String>)> = Default::default();
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else { continue };
        let rec = ai::parse(&String::from_utf8_lossy(&log));
        drop(log);
        let name = dir.rsplit('/').next().unwrap_or(dir);
        for w in rec.frames.windows(2) {
            if w[1].n != w[0].n + 1 {
                continue;
            }
            for (id, sf) in &w[0].seals {
                let (Some(g), Some(p)) = (sf.g.as_ref(), w[1].seals.get(id).and_then(|s| s.p.as_ref())) else { continue };
                macro_rules! cmp {
                    ($($f:ident),*) => {$(
                        let e = stat.entry(stringify!($f)).or_default();
                        let (a, b) = (format!("{:?}", g.$f), format!("{:?}", p.$f));
                        if a == b { e.0 += 1 } else {
                            e.1 += 1;
                            if e.2.len() < 4 { e.2.push(format!("{name} {} seal {id}: g {a} p {b}", w[1].n)); }
                        }
                    )*};
                }
                fields!(cmp);
            }
            for sf in w[0].seals.values() {
                let (Some(p), Some(g)) = (sf.p.as_ref(), sf.g.as_ref()) else { continue };
                macro_rules! ins {
                    ($($f:ident),*) => {$(
                        let e = inside.entry(stringify!($f)).or_default();
                        if format!("{:?}", p.$f) != format!("{:?}", g.$f) { *e += 1 }
                    )*};
                }
                fields!(ins);
            }
        }
    }
    let mut bad = vec![];
    for (f, (same, diff, first)) in &stat {
        let pre = inside.get(f).copied().unwrap_or(0);
        println!("{f:16} carried {same:7} written between {diff:6} (PreTick writes it on {pre} frames) {first:?}");
        // the words lane ai6 found carried on every frame of ai_brain's records (goal_pos, pos_valid and
        // path_tolerance on all but two: s19-meet{C,D} 1084 seal 6's goal set, s34-refuse{C,D} 4456 seal 7's
        // tolerance -- between the PreTicks, not yet named)
        let carried = ["dot_limit", "leg_from", "leg_len", "leg_to", "restrained", "strafe", "strafe_switch", "tolerance"];
        let near = ["goal_pos", "pos_valid", "path_tolerance"];
        if carried.contains(f) && *diff != 0 || near.contains(f) && *diff > 2 {
            bad.push(format!("{f}: written between the PreTicks on {diff} frames {first:?}"));
        }
    }
    if stat.is_empty() {
        println!("SKIP: no record parsed");
        return;
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
