//! Lane ai20: the controller's goal carried from its calls alone, and the live carry's claim -- that AttackTick's
//! `SetGoalDir(4, ..)` (the aim's cone) is decided by whether the kind is above 4, which only a call of kind 5 or 6
//! (GOAL_AVOID, GOAL_RECOVER) or ClearGoal(GOAL_NONE) changes ([`sim::goal::High`]). Over the combat records'
//! `[ai] <id> G|H|X` lines (socom-port lane S17's trace: each call's words before and after):
//!
//! 1. every outermost call's KIND before equals the kind carried from the SEAL's earlier calls (from its first
//!    line's words): no writer of the kind is missing from the trace. The whole words are said, not held: the
//!    move writes the two valid flags directly (seal_ai.cpp's creep and route drops -- m_goal_pos_valid /
//!    m_goal_dir_valid = false, never the kind), untraced;
//! 2. the kind-only carry (`High`, fed every outermost call's kind and arguments, nothing else) answers "above 4"
//!    as each line's before does, every line;
//! 3. every AttackTick-shaped `G 4` call (a direction, not flat): allowed or refused as `High` says, and its dot
//!    bit for bit from the direction and the line's facing.
//!
//! SOCOM_GOALKIND_RECS (default ~/.cache/socom-combat/ai17-die-1, ai17-shoot-1). GOALKIND_NEG=1: the kind taken
//! as above 4 throughout -- every G 4 call refused (dot 1): must part.
use sim::goal::{self, Call, GoalOp};

#[test]
fn goal_kind_carried() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_GOALKIND_RECS")
        .unwrap_or_else(|_| ["ai17-die-1", "ai17-shoot-1"].map(|r| format!("{home}/.cache/socom-combat/{r}")).join(":"));
    let neg = std::env::var("GOALKIND_NEG").is_ok_and(|v| v == "1");
    let mut ran = 0;
    let mut failed = Vec::new();
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            assert!(std::env::var("SIM_ALLOW_SKIP").is_ok(), "{dir}: no run.log (SIM_ALLOW_SKIP=1 to skip)");
            println!("SKIP: {dir}");
            continue;
        };
        ran += 1;
        let rec = goal::parse(&String::from_utf8_lossy(&log));
        let mut full: std::collections::HashMap<u32, goal::Goal> = Default::default();
        let mut high: std::collections::HashMap<u32, goal::High> = Default::default();
        let mut kind_same = 0;
        let mut first_kind = None;
        let (mut calls, mut same, mut hi_same, mut g4, mut g4_same, mut above) = (0, 0, 0, 0, 0, 0);
        let (mut first, mut first_hi, mut first_g4) = (None, None, None);
        for c in &rec.calls {
            let Call::Goal { op, before, after } = &c.call else { continue };
            if c.depth != 0 {
                continue;
            }
            calls += 1;
            let ours = *full.entry(c.id).or_insert(*before);
            if ours.bits() == before.bits() {
                same += 1;
            } else if first.is_none() {
                first = Some(format!("frame {} seal {}: carried {ours:?}, the line's before {before:?}", c.frame, c.id));
            }
            if ours.kind == before.kind {
                kind_same += 1;
            } else if first_kind.is_none() {
                first_kind = Some(format!("frame {} seal {}: carried kind {}, the line's {}", c.frame, c.id, ours.kind, before.kind));
            }
            let h = high.entry(c.id).or_insert_with(|| goal::High::from_kind(before.kind));
            if before.kind > 4 {
                above += 1;
            }
            if h.above4() == (before.kind > 4) {
                hi_same += 1;
            } else if first_hi.is_none() {
                first_hi = Some(format!("frame {} seal {}: High {h:?}, the line's kind {}", c.frame, c.id, before.kind));
            }
            // 3: the cone's shape
            if let GoalOp::Dir { kind: 4, dir: Some(d), flat: false, fwd, dot } = op {
                g4 += 1;
                let refused = neg || h.above4();
                let ours_dot = if refused { 1.0 } else { goal::set_goal_dir(&mut before.clone(), 4, Some(*d), false, *fwd) };
                let kind_after_ours = if refused { before.kind } else { 4 };
                if ours_dot.to_bits() == dot.to_bits() && kind_after_ours == after.kind {
                    g4_same += 1;
                } else if first_g4.is_none() {
                    first_g4 = Some(format!("frame {} seal {}: dot ours {ours_dot} line {dot}, kind after ours {kind_after_ours} line {}", c.frame, c.id, after.kind));
                }
            }
            let (next, _, _) = goal::replay_goal(op, &ours);
            full.insert(c.id, next);
            h.call(op);
        }
        println!(
            "{dir}: outermost goal calls {calls}: carried kind = before {kind_same}/{calls} {first_kind:?}; (said) carried words = before {same}/{calls} {first:?}; above-4 answered {hi_same}/{calls} ({above} above) {first_hi:?}; G 4 dir calls {g4_same}/{g4} {first_g4:?}{}",
            if neg { " [NEG: kind taken above 4]" } else { "" }
        );
        if neg {
            if g4_same == g4 {
                failed.push(format!("{dir}: the negative control did not part"));
            }
        } else if kind_same != calls || hi_same != calls || g4_same != g4 || g4 == 0 {
            failed.push(dir.to_string());
        }
    }
    assert!(ran > 0 || std::env::var("SIM_ALLOW_SKIP").is_ok(), "no record read");
    assert!(failed.is_empty(), "{failed:?}");
}
