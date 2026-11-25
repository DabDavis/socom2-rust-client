//! Lane pplayer13: when an AI's round lands, from the port's records (ai17-die-1, ai16-die-1, ai31-die-1, cb-die-1;
//! `SOCOM_ROUNDF_RECS` overrides, colon-separated). The scheduler's frame is `[sim] F`, its passes `[sim] a` .. `e`
//! (a SEAL's entry in each, `[sim] k<pass>`): every AI fire (`[cb] Af`, inside the shooter's CZKit::Tick) is in pass
//! d (the entities' Tick) of frame N; its ray (`[di] B 50002 40`, tail = the fire position) is registered in pass c of
//! frame N + 1 (CZProjectile::PreTick, after every SEAL's PreTick), and its impacts (`[cb] I`) and their damage
//! (`[cb] H`) come in pass e of frame N + 1 after every SEAL's entry there (the projectile's PostTick, the list's
//! last): the round lands after the SEALs' Tick of the frame after the fire. The viewer's order (`Combat::frame`'s
//! ray, `Combat::land` after the followers' tick) follows this. Control ROUNDF_NEG=1: the ray asserted in the fire's
//! frame -- must break.
//!
//! (lane pplayer16) The player's rounds the same: its fire (`[sim] Wf`, the player's CZKit::Fire in pass d -- cb-shoot-3 /
//! cb-shoot-4: the player kills walker 6 in 17 hits) has its ray in pass c of N + 1 and its impacts after every SEAL in
//! pass e of N + 1; and each victim's death there (UpdateHealth: `[cb] h <id> .. alive 0`, its death anim pushed) is
//! first seen in the victim's next tick: its `[ai] <id> a` line of N + 2 holds the new top blend (state 8), its lines
//! of N + 1 the old. (A flinch is not counted: WeaponHitAnim may not push -- the anim held -- so a later change is not
//! its answer.) What `Combat::land` after the followers' tick
//! does (the viewer's LAND_EARLY=1 control, deleted at lane switches: the rounds landed before the SEALs' tick of N + 1 -- the answer seen a
//! frame early).

fn recs() -> Vec<String> {
    let h = std::env::var("HOME").unwrap();
    std::env::var("SOCOM_ROUNDF_RECS")
        .unwrap_or_else(|_| ["ai17-die-1", "ai16-die-1", "ai31-die-1", "cb-die-1", "cb-shoot-3", "cb-shoot-4"].map(|r| format!("{h}/.cache/socom-combat/{r}")).join(":"))
        .split(':')
        .map(String::from)
        .collect()
}

#[test]
fn round_lands_after_the_seals_tick() {
    let neg = std::env::var("ROUNDF_NEG").is_ok_and(|v| v == "1");
    let (mut fires, mut matched, mut impacts, mut bad, mut unmatched) = (0, 0, 0, vec![], vec![]);
    // (lane pplayer16) the player's fires; the victims' answers: (victim, the hit's frame) of each death and each top
    // change after a hit, and the frame its new top was first seen
    let (mut pfires, mut answers, mut answers_ok) = (0, 0, 0);
    for rec in recs() {
        let Ok(log) = gamez::runlog::read(format!("{rec}/run.log")) else {
            println!("SKIP: {rec}");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        let (mut frame, mut pass) = (0u32, ' ');
        // the open fires: (fire position, frame); the impacts' frame and whether a SEAL's entry followed one
        let mut open: Vec<(String, u32)> = vec![];
        let mut last_impact: Option<(u32, usize)> = None;
        // each SEAL's top blend (type, state) as its last `[ai] <id> a|e` line printed it, and the hits waiting for an
        // answer: victim -> (the hit's frame, the top before)
        let mut tops: std::collections::HashMap<u32, (String, String)> = Default::default();
        let mut waiting: std::collections::HashMap<u32, (u32, (String, String))> = Default::default();
        let mut dead: std::collections::HashSet<u32> = Default::default();
        for (ln, l) in log.lines().enumerate() {
            if let Some(r) = l.strip_prefix("[sim] F ") {
                frame = r.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(0);
                pass = ' ';
                last_impact = None;
            } else if let Some(r) = l.strip_prefix("[sim] Wf ") {
                // (lane pplayer16) the player's fire: `Wf <slot> <item> <fire position> <dir> ..`
                pfires += 1;
                if pass != 'c' && pass != 'd' {
                    bad.push(format!("{rec}:{ln}: the player's fire in pass {pass:?}"));
                }
                let t: Vec<&str> = r.split_whitespace().collect();
                if t.len() >= 5 {
                    open.push((t[2..5].join(" "), frame));
                }
            } else if let Some(r) = l.strip_prefix("[sim] ") {
                let r = r.split_whitespace().next().unwrap_or("").as_bytes();
                if r.len() == 1 && (b'a'..=b'e').contains(&r[0]) {
                    pass = r[0] as char;
                    last_impact = None;
                } else if r.len() == 2 && r[0] == b'k' && (b'a'..=b'e').contains(&r[1]) {
                    if let Some((f, i)) = last_impact.take() {
                        bad.push(format!("{rec}:{i}: an impact in frame {f} before a SEAL's entry in pass {}", r[1] as char));
                    }
                }
            } else if let Some(r) = l.strip_prefix("[cb] Af ") {
                fires += 1;
                if pass != 'd' {
                    bad.push(format!("{rec}:{ln}: a fire in pass {pass:?}"));
                }
                let t: Vec<&str> = r.split_whitespace().collect();
                let fp = t.iter().position(|w| *w == "fp").map(|i| t[i + 1..i + 4].join(" "));
                if let Some(fp) = fp {
                    open.push((fp, frame));
                }
            } else if let Some(r) = l.strip_prefix("[di] B 50002 40 ") {
                let t: Vec<&str> = r.split_whitespace().collect();
                let tail = t.iter().position(|w| *w == "tail").map(|i| t[i + 1..i + 4].join(" "));
                if let Some(k) = tail.and_then(|tl| open.iter().position(|(fp, _)| *fp == tl)) {
                    let (_, f) = open.remove(k);
                    matched += 1;
                    let want = if neg { f } else { f + 1 };
                    if frame != want || pass != 'c' {
                        bad.push(format!("{rec}:{ln}: the ray of a fire in frame {f}: frame {frame} pass {pass:?}"));
                    }
                }
            } else if let Some(r) = l.strip_prefix("[ai] ") {
                let t: Vec<&str> = r.split_whitespace().collect();
                if let (Some(id), Some(&("a" | "e"))) = (t.first().and_then(|x| x.parse::<u32>().ok()), t.get(1))
                    && let Some(i) = t.iter().position(|w| *w == "top")
                    && t.len() > i + 2
                {
                    let top = (t[i + 1].to_string(), t[i + 2].to_string());
                    if let Some((f, before)) = waiting.get(&id).cloned()
                        && top != before
                    {
                        // the victim's first line with its new top: the a line of the frame after the hit's (neg: the hit's)
                        answers += 1;
                        let want = if neg { f } else { f + 1 };
                        if frame == want && t[1] == "a" {
                            answers_ok += 1;
                        } else {
                            bad.push(format!("{rec}:{ln}: SEAL {id} killed in frame {f}: its top {before:?} -> {top:?} first seen frame {frame} line {}", t[1]));
                        }
                        waiting.remove(&id);
                    }
                    tops.insert(id, top);
                }
            } else if let Some(r) = l.strip_prefix("[cb] h ") {
                // a hit's death (UpdateHealth: `alive 0` on a SEAL alive before): its death anim pushed there
                let t: Vec<&str> = r.split_whitespace().collect();
                if let (Some(v), Some(a)) = (t.first().and_then(|x| x.parse::<u32>().ok()), t.iter().position(|w| *w == "alive"))
                    && t.get(a + 1) == Some(&"0")
                    && !dead.contains(&v)
                {
                    dead.insert(v);
                    if let Some(top) = tops.get(&v) {
                        waiting.insert(v, (frame, top.clone()));
                    }
                }
            } else if l.starts_with("[cb] I ") || l.starts_with("[cb] H ") {
                impacts += 1;
                if pass != 'e' {
                    bad.push(format!("{rec}:{ln}: an impact in pass {pass:?}"));
                }
                last_impact = Some((frame, ln));
            }
        }
        unmatched.extend(open.iter().map(|(_, f)| format!("{rec} frame {f}")));
    }
    println!("fires with no ray found (their tail not the fire position): {} {:?}", unmatched.len(), &unmatched[..unmatched.len().min(6)]);
    println!("(lane pplayer16) {pfires} player fires; the victims' deaths (their new top after the killing hit): {answers_ok} of {answers} first seen in the next frame's PreTick line");
    assert!(pfires > 0 && answers > 0, "no player fire or no answer to a hit in the records");
    println!("{fires} AI fires, {matched} rays matched to them, {impacts} impacts / hits; {} out of order: {:?}", bad.len(), &bad[..bad.len().min(12)]);
    assert!(matched > 0, "no AI fire's ray in the records");
    if neg {
        assert!(!bad.is_empty(), "the control agreed");
    } else {
        assert!(bad.is_empty(), "{:?}", &bad[..bad.len().min(5)]);
    }
}
