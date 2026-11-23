//! Lane aibody19: where ai::ANIMATE (CTPlay::Tick, seal_tasks.cpp OVL2 0x5D2F30) sits against the entity ticks, and
//! its push, held to socom-port lane ai4's rec25a (`[sim] F` frame lines, the controllers' PreTick `[ai] <id> p|t`
//! lines, the walk's `[fe] C` command ticks with their `[fe] S` (the SEAL's words before `b` and after `a`, the top
//! blend's m_animType the fourth) and `[fe] R` (the block after the tick: 0x20's word -- the count, the stance byte,
//! the state, the flags -- and m_2c at 0x2C)).
//!
//! The order is st_core.cpp's AddTask list: ai_pre_tick 0.9, entity_pre_tick 1.0, weapon_pre_tick 3.0, then every
//! CZAnim at its m_priority 3.0 (zanim_set.cpp: none set another; CSched_Manager::AddTask inserts ahead of the first
//! task of a higher priority, so after weapon_pre_tick), CAiEventTick 4.5, entity_tick 4.6 (CZSealBody::Tick ->
//! CSealCtrlAi::Tick). Held: (1) every PreTick line of a frame comes before that frame's walk; (2) on each ANIMATE
//! tick that leaves state 1 (m_2c made), the push is the walk's own -- the after-tick top is the anim whenever
//! `sim::play::walk_push_asked(before top, anim)` asks it, and the top unchanged when it does not (a push the body
//! refused -- can_go_on -- is counted apart); (3) each blocking wait's length (the push to the first tick reading
//! another top), per anim. Negative controls: the walk taken as running before ai_pre_tick (the order must part);
//! the push asked even over the same top (vacuous when no tick meets it: said); the push deferred past the walk.
//!
//! AITASK_REC (default ~/.cache/socom-ai4/rec25a-ai.log).
use std::collections::BTreeMap;

fn s_tops(l: &str) -> Option<(i32, i32, i32)> {
    let t: Vec<&str> = l.split(' ').collect();
    let id = t.get(2)?.parse().ok()?;
    let b = t.iter().position(|x| *x == "b")?;
    let a = t.iter().rposition(|x| *x == "a")?;
    Some((id, t.get(b + 4)?.parse().ok()?, t.get(a + 4)?.parse().ok()?))
}

#[test]
fn animate_order_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let path = std::env::var("AITASK_REC").unwrap_or(format!("{home}/.cache/socom-ai4/rec25a-ai.log"));
    let Ok(log) = gamez::runlog::read(&path) else {
        println!("SKIP: {path}");
        return;
    };
    let log = String::from_utf8_lossy(&log);
    let lines: Vec<&str> = log.lines().collect();
    // (1) the order, and its control
    let (mut frames, mut before, mut after, mut walk_first) = (0usize, 0usize, 0usize, 0usize);
    let mut seen_walk = false;
    let mut pre_seen = false;
    for l in &lines {
        if l.starts_with("[sim] F ") {
            frames += 1;
            seen_walk = false;
            pre_seen = false;
        } else if l.starts_with("[fe] C ") {
            if !seen_walk && !pre_seen && frames > 0 {
                walk_first += 1;
            }
            seen_walk = true;
        } else if l.starts_with("[ai] ") && matches!(l.split(' ').nth(2), Some("p" | "t")) {
            pre_seen = true;
            if seen_walk {
                after += 1;
            } else {
                before += 1;
            }
        }
    }
    println!("{frames} frames: the controllers' PreTick lines before the frame's walk {before}, after it {after}");
    assert!(frames > 1000 && before > 10000, "too little of the record");
    assert_eq!(after, 0, "a PreTick after the walk in its frame");
    // control: the walk taken as before ai_pre_tick -- every frame whose PreTick lines precede its walk parts
    let parted = before;
    println!("control (the walk before ai_pre_tick): {parted} PreTick lines out of place -- parts");
    assert!(parted > 0);
    let _ = walk_first;
    // (2) the push, (3) the waits
    let (mut took, mut same, mut refused, mut ctl_parts) = (0, 0, 0, 0);
    let mut open: BTreeMap<(String, i32), (usize, i32, bool)> = BTreeMap::new();
    let mut waits: BTreeMap<(i32, usize), usize> = BTreeMap::new();
    let mut frame = 0usize;
    let mut last_state: BTreeMap<(String, i32), u32> = BTreeMap::new();
    for (i, l) in lines.iter().enumerate() {
        if l.starts_with("[sim] F ") {
            frame += 1;
            continue;
        }
        if !(l.starts_with("[fe] C ") && l.contains(" ANIMATE ")) {
            continue;
        }
        let (Some(s), Some(r)) = (lines.get(i + 1).and_then(|x| s_tops(x)), lines.get(i + 2)) else { continue };
        let Some(blk) = r.split('|').nth(1) else { continue };
        let w: Vec<u32> = blk.split_whitespace().filter_map(|x| u32::from_str_radix(x, 16).ok()).collect();
        let (Some(&w20), Some(&w2c)) = (w.get(8), w.get(11)) else { continue };
        let (state, m2c) = ((w20 >> 16) & 0xff, w2c as i32);
        let key = (l.split(' ').nth(2).unwrap_or("").to_string(), s.0);
        let (_, tb, ta) = s;
        // the tick that left state 0/1 (a new block starts at 0; the slices' edges reset the key)
        let entered = !matches!(last_state.insert(key.clone(), state), Some(3 | 4)) && (state == 3 || state == 4);
        match open.get(&key).copied() {
            Some((start, anim, true)) if state == 3 => {
                *waits.entry((anim, frame - start)).or_default() += 1;
                open.remove(&key);
            }
            Some((_, _, true)) if state == 4 => {}
            _ if m2c != -1 && entered => {
                if sim::play::walk_push_asked(tb, m2c) {
                    if ta == m2c {
                        took += 1;
                    } else {
                        assert_eq!(ta, tb, "line {}: a push asked, the top neither the anim nor kept", i + 2);
                        refused += 1;
                    }
                } else {
                    assert_eq!(ta, tb, "line {}: no push asked, yet the top moved", i + 2);
                    same += 1;
                    // control: asked over the same top -- the after-tick top is the same anim either way
                    ctl_parts += (ta != m2c) as usize;
                }
                open.insert(key, (frame, m2c, state == 4));
            }
            Some((_, _, false)) if state == 3 => {}
            _ => {
                open.remove(&key);
            }
        }
    }
    println!("ANIMATE's pushes: {took} taken in the walk (the after-tick top the anim), {same} not asked (the top the anim already), {refused} asked and refused by the body");
    println!("control (the push asked over the same top): parts on {ctl_parts} -- vacuous: the top is that anim either way");
    let w: Vec<String> = waits.iter().map(|((a, n), k)| format!("{a}:{n}x{k}")).collect();
    println!("the blocking waits (anim:walk ticks x episodes, a slice's edge cuts some): {}", w.join(" "));
    // control: the push deferred to the body's frame (entity_tick: the walk's after-tick top still the old one)
    println!("control (the push deferred past the walk): parts on {took} (the after-tick top would be the old)");
    assert!(took > 20);
}
