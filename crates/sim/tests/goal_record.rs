//! Lane S17: CSealCtrl's goal and look calls ([`sim::goal`]) held to socom-port lane S17's `[ai] <id> G|H|X|l`
//! lines (each call's words before and after, its answer and draws): every call replayed from the line's
//! words before, ours after against the line's, bit for bit. SOCOM_GOAL_RECS (default
//! ~/.cache/socom-ai/s17-meet{C,D}, s19-meet{C,D}, s21-meet{C,D}). Lane S21: the goal and look mode carried frame to frame
//! (each next `p` line held to ours, the move's own writes in). Negative controls: SetGoalDir's direction left unnormalised, SetDefaultLookParams' first wait not drawn.
use sim::goal::{self, Call, Draws, GoalOp, LookOp};

#[test]
fn goal_and_look_calls() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_GOAL_RECS").unwrap_or_else(|_| {
        ["s17-meetC", "s17-meetD", "s19-meetC", "s19-meetD", "s21-meetC", "s21-meetD", "s27-hideC", "s27-hideD"]
            .map(|r| format!("{home}/.cache/socom-ai/{r}"))
            .join(":")
    });
    let Some(mut disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
    let k = goal::LookConsts::new(&ovl.zsealetc).expect("the look's constants");
    let mut failed = Vec::new();
    let mut neg_carry_parted = false;
    let mut ran = 0;
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            assert!(std::env::var("SIM_ALLOW_SKIP").is_ok(), "{dir}: no run.log (SIM_ALLOW_SKIP=1 to skip)");
            println!("SKIP: {dir}");
            continue;
        };
        ran += 1;
        let log = String::from_utf8_lossy(&log);
        let rec = goal::parse(&log);
        // func_00605770's callouts, and the negative control taking every SEAL as standing
        let co = goal::callouts(&log, false);
        let cn = goal::callouts(&log, true);
        println!(
            "{dir}: callouts {} -- the sound {} the order {} func_00571010 {} ({} made) first {:?} | negative control (the stance not read): the order {}",
            co.callouts, co.sound_same, co.order_same, co.made_same, co.made, co.first_diff, cn.order_same
        );
        if co.sound_same != co.callouts || co.order_same != co.callouts || co.made_same != co.callouts {
            failed.push(format!("{dir}: the callouts"));
        }
        let mut by: std::collections::BTreeMap<String, (usize, usize, Option<String>)> = Default::default();
        let (mut neg_goal, mut neg_look, mut refused) = (0usize, 0usize, std::collections::BTreeMap::<&str, usize>::new());
        for c in &rec.calls {
            match &c.call {
                Call::Goal { op, before, after } => {
                    let name = match op {
                        GoalOp::Dir { .. } => "G SetGoalDir",
                        GoalOp::Pos { .. } => "H SetGoalPos",
                        GoalOp::Clear { .. } => "X ClearGoal",
                    };
                    let (g, dot, r) = goal::replay_goal(op, before);
                    let same = g.bits() == after.bits()
                        && match op {
                            GoalOp::Dir { dot: d, .. } => dot.is_some_and(|x| x.to_bits() == d.to_bits()),
                            GoalOp::Pos { r: rr, .. } => r == Some(*rr),
                            _ => true,
                        };
                    let e = by.entry(name.into()).or_default();
                    e.0 += 1;
                    if same {
                        e.1 += 1;
                    } else if e.2.is_none() {
                        e.2 = Some(format!("{} seal {}: {op:?} from {before:?}: ours {g:?} dot {dot:?}, the port's {after:?}", c.frame, c.id));
                    }
                    // negative control: SetGoalDir's direction left as it came (flat asked: no unit vector)
                    if let GoalOp::Dir { kind, dir: Some(d), fwd, .. } = op {
                        let mut g2 = *before;
                        goal::set_goal_dir(&mut g2, *kind, Some([d[0], 0.0, d[2]]), true, *fwd);
                        if g2.bits() != after.bits() {
                            neg_goal += 1;
                        }
                    }
                }
                Call::Look { op, look, before, after, r, draws } => {
                    let name = format!("l {}", match op {
                        LookOp::Pos { .. } => "P SetLookPosW(point)",
                        LookOp::Cell { .. } => "C SetLookPosW(cell)",
                        LookOp::DirW { .. } => "W SetLookDirW",
                        LookOp::DirMap { .. } => "D SetLookDirW(map)",
                        LookOp::DirR { .. } => "R SetLookDirR",
                        LookOp::Clear => "X ClearLook",
                        LookOp::ScanAngle(_) => "A SetScanAngle",
                        LookOp::Timer(_) => "T SetLookTimer",
                        LookOp::ScanRate(_) => "S SetScanRate",
                        LookOp::Rate(_) => "K SetLookRate",
                        LookOp::Flags(_) => "F SetLookFlags",
                        LookOp::Modify { .. } => "M ModifyLookFlags",
                        LookOp::Defaults { .. } => "O SetDefaultLookParams",
                    });
                    let mut l = *before;
                    let mut d = Draws { v: draws, used: 0 };
                    match goal::look_call(&mut l, &k, *look, op, &mut d) {
                        Ok(ours) => {
                            let same = l.words() == after.words() && ours == *r && d.used == draws.len();
                            let e = by.entry(name).or_default();
                            e.0 += 1;
                            if same {
                                e.1 += 1;
                            } else if e.2.is_none() {
                                e.2 = Some(format!(
                                    "{} seal {}: {op:?} look {look} from {before:?}: ours {l:?} r {ours} draws {}/{}, the port's {after:?} r {r}",
                                    c.frame, c.id, d.used, draws.len()
                                ));
                            }
                            // negative control: SetDefaultLookParams' first wait taken as its minimum (no draw)
                            if let LookOp::Defaults { changed } = op {
                                let mut l2 = *before;
                                let mut d2 = Draws { v: &draws[draws.len().min(1)..], used: 0 };
                                if goal::set_default_look_params(&mut l2, &k, *look, *changed, &mut d2).is_err()
                                    || l2.words() != after.words()
                                {
                                    neg_look += 1;
                                }
                            }
                        }
                        Err(e) => *refused.entry(e).or_default() += 1,
                    }
                }
            }
        }
        println!("{dir}: {} calls ({} lines unparsed), {} t lines", rec.calls.len(), rec.bad, rec.after_state.len());
        for (name, (n, same, first)) in &by {
            println!("{dir} {name}: {same}/{n} first {first:?}");
            if same != n {
                failed.push(format!("{dir} {name}: {same}/{n}"));
            }
        }
        println!("{dir} refused {refused:?}; negative controls: SetGoalDir's direction not normalised differs on {neg_goal}, SetDefaultLookParams without its first draw on {neg_look}");
        // the words StateTick leaves for the move, ours from PreTick's entry and the calls
        for id in [3u32, 4, 5, 6, 8, 23] {
            let w = goal::state_tick_words(&rec, &k, id, false);
            let n = goal::state_tick_words(&rec, &k, id, true);
            println!(
                "{dir} seal {id}: StateTick's words over {} t lines ({} calls): goal {} look mode {} first {:?} {:?} refused {:?} | negative control (ClearGoal left out): goal {}",
                w.t_lines, w.calls_run, w.goal_same, w.look_same, w.first_goal, w.first_look, w.refused, n.goal_same
            );
            // lane S21: the goal carried frame to frame (the calls after StateTick, the creep's drops, CTMove's
            // tolerance), against each next entry; its negative control: the move's own writes left out
            let nc = goal::state_tick_words_with(&rec, &k, id, false, true);
            println!(
                "{dir} seal {id}: carried to the next entry {}/{} (look {}) first {:?} | negative control (the move's writes left out): {}/{}",
                w.entry_same, w.entries, w.entry_look_same, w.first_entry, nc.entry_same, nc.entries
            );
            if w.entry_same != w.entries || w.entry_look_same != w.entries {
                failed.push(format!(
                    "{dir} seal {id}: the carried goal {}/{} (look {})",
                    w.entry_same, w.entries, w.entry_look_same
                ));
            }
            if w.entries > 0 && nc.entry_same != nc.entries {
                neg_carry_parted = true;
            }
            if std::env::var("GOAL_DIFFS").is_ok() {
                for (f, d) in w.entry_diffs.iter().take(40) {
                    println!("  {f}: {d}");
                }
            }
        }
        if rec.bad != 0 {
            failed.push(format!("{dir}: {} lines unparsed", rec.bad));
        }
    }
    assert!(ran > 0 || std::env::var("SIM_ALLOW_SKIP").is_ok());
    // the carried goal's negative control parts somewhere (s19-meet's SEAL 6: CTMove's tolerance at 1084, the
    // creep's turn drop at 1094)
    if !neg_carry_parted && ran > 0 {
        failed.push("the carried goal's negative control (the move's writes left out) agrees everywhere".into());
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
