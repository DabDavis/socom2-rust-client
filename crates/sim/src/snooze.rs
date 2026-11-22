//! Lane sense: the snoozer (seal_sensors.cpp's CSealCtrlAi::PreTick(float, void *), OVL2 0x5CCCD0, the
//! "ai_pre_tick" task): once a second offline, the AI SEALs among the player's targets sorted by
//! their XZ distance to the player or the team 3 unit's leader (the nearer) -- the awake ones that may
//! doze (not m_nosnooze, not mode 7, in no group) and are neither seen by the player (visibility > 0
//! and in the player's view cone) nor inside either's band (XZ within 400, -100..300 in height), the
//! dozing ones out of the player's cone and beyond 200 of both -- then as many dozing woken, nearest
//! first, as the mission's limit on awake AIs allows (an awake one nearer than the next to wake gives
//! up its place), and past the limit the farthest awake put to doze. SetSnoozing (seal_ai.cpp
//! 0x56CFE0's): refused when the bit is already so, asleep, or m_nosnooze; else bit 9 and the
//! SNOOZE state (18) pushed or popped.
//!
//! Its inputs: the player's target list (`tlist`), each AI's bits, the player's visibility of it (the
//! player's perception: a record's, or 0 where no ray has come back), the player's view cone
//! (CSealCtrl::UpdateViewCone: the camera's) and the mission's limits. Held to socom-port lane sense's
//! `[sn] Z` (the pass's inputs) and `[sn] S` (every SetSnoozing) lines: `tests/snooze_record.rs`.
use crate::record::hexf;
use crate::sense::Cone;

pub const SLEEP_RADIUS_SQ: f32 = 160000.0;
pub const WAKEUP_RADIUS_SQ: f32 = 40000.0;
pub const MIN_DY: f32 = -100.0;
pub const MAX_DY: f32 = 300.0;

/// A target of the player's list as the snoozer reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SnTgt {
    pub id: u32,
    pub ty: i32,
    pub ai: bool,
    pub alive: bool,
    /// m_aibit8 (asleep), m_aibit9 (dozing)
    pub sleeping: bool,
    pub snoozing: bool,
    pub nosnooze: bool,
    pub mode: u8,
    pub group: bool,
    pub visibility: f32,
    pub pos: [f32; 3],
}

/// One pass's inputs.
#[derive(Clone, Debug, Default)]
pub struct Pass {
    pub frame: usize,
    pub limit: i32,
    pub unsnoozable_limit: i32,
    pub player: [f32; 3],
    pub leader: Option<[f32; 3]>,
    pub cone: Cone,
    pub targets: Vec<SnTgt>,
    /// the record's ContainsPoint per target (checked against ours)
    pub contains: Vec<bool>,
}

/// CSnoozeZone::Classify: 1 below, 2 above, 3 inside the radius, 4 outside; and the XZ distance squared.
fn classify(center: [f32; 3], p: [f32; 3]) -> (u8, f32) {
    let dx = p[0] - center[0];
    let dz = p[2] - center[2];
    let d = dx * dx + dz * dz;
    let dy = p[1] - center[1];
    let r = if dy < MIN_DY {
        1
    } else if dy > MAX_DY {
        2
    } else if d < SLEEP_RADIUS_SQ {
        3
    } else {
        4
    };
    (r, d)
}

fn dist_xz(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = b[0] - a[0];
    let dz = b[2] - a[2];
    dx * dx + dz * dz
}

fn insert_sorted(l: &mut Vec<(usize, f32)>, i: usize, d: f32) {
    match l.iter().position(|x| d < x.1) {
        Some(k) => l.insert(k, (i, d)),
        None => l.push((i, d)),
    }
}

/// The pass: every SetSnoozing call in order (the SEAL's id, on). `targets`' bits are updated as
/// SetSnoozing leaves them.
pub fn pass(p: &mut Pass) -> Vec<(u32, bool)> {
    let mut calls = vec![];
    let mut unsnoozable = 0;
    let (mut awake, mut snoozing): (Vec<(usize, f32)>, Vec<(usize, f32)>) = (vec![], vec![]);
    let (mut active, mut queued) = (0i32, 0i32);
    for (i, t) in p.targets.iter().enumerate() {
        if t.ty != 2 || !t.ai || !t.alive {
            continue;
        }
        if !t.sleeping && !t.snoozing {
            active += 1;
            if t.nosnooze || t.mode == 7 || t.group {
                unsnoozable += 1;
                continue;
            }
            if t.visibility > 0.0 && p.cone.contains(t.pos).0 {
                continue;
            }
            let (rp, dp) = classify(p.player, t.pos);
            if rp == 3 {
                continue;
            }
            let mut d = dp;
            if let Some(l) = p.leader {
                let (rl, dl) = classify(l, t.pos);
                if rl == 3 {
                    continue;
                }
                // NearerSq: ai::_min(a, b), a < b ? a : b
                d = if dp < dl { dp } else { dl };
            }
            insert_sorted(&mut awake, i, d);
            queued += 1;
        } else if t.snoozing {
            if p.cone.contains(t.pos).0 {
                continue;
            }
            let mut d = dist_xz(p.player, t.pos);
            if let Some(l) = p.leader {
                let dl = dist_xz(l, t.pos);
                d = if d < dl { d } else { dl };
            }
            if d <= WAKEUP_RADIUS_SQ {
                continue;
            }
            insert_sorted(&mut snoozing, i, d);
        }
    }
    if awake.is_empty() && snoozing.is_empty() {
        return calls;
    }
    let mut limit = p.limit;
    if p.unsnoozable_limit < unsnoozable {
        limit += p.unsnoozable_limit - unsnoozable;
    }
    let mut count = active - queued;
    for &(si, sd) in &snoozing {
        while let Some(&(_, ad)) = awake.first() {
            if !(ad < sd) {
                break;
            }
            awake.remove(0);
            queued -= 1;
            count += 1;
        }
        if !(count < limit) {
            break;
        }
        let t = &mut p.targets[si];
        calls.push((t.id, false));
        set_snoozing(t, false);
        if !t.snoozing {
            count += 1;
        }
    }
    count += queued;
    for &(ai, _) in awake.iter().rev() {
        if !(limit < count) {
            break;
        }
        let t = &mut p.targets[ai];
        calls.push((t.id, true));
        set_snoozing(t, true);
        if t.snoozing {
            count -= 1;
        }
    }
    calls
}

/// CSealCtrlAi::SetSnoozing's bit: false when refused.
pub fn set_snoozing(t: &mut SnTgt, on: bool) -> bool {
    if t.snoozing == on || t.sleeping || t.nosnooze {
        return false;
    }
    t.snoozing = on;
    true
}

/// Every `[sn] Z` line, and every `[sn] S` line after it up to the next (id, on, before, after).
pub fn parse(log: &str) -> Vec<(Pass, Vec<(u32, bool, bool, bool)>)> {
    let mut v: Vec<(Pass, Vec<(u32, bool, bool, bool)>)> = vec![];
    let mut frame = 0usize;
    for line in log.lines() {
        if let Some(rest) = line.strip_prefix("[sim] F ") {
            frame = rest.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(frame);
            continue;
        }
        if let Some(rest) = line.strip_prefix("[sn] S ") {
            let t: Vec<&str> = rest.split_whitespace().collect();
            if let (Some(last), Some(id)) = (v.last_mut(), t.first().and_then(|x| x.parse().ok())) {
                last.1.push((id, t[1] == "1", t[2] == "1", t[3] == "1"));
            }
            continue;
        }
        let Some(rest) = line.strip_prefix("[sn] Z ") else { continue };
        let t: Vec<&str> = rest.split_whitespace().collect();
        let p = || -> Option<Pass> {
            let f = |i: usize| hexf(t.get(i)?);
            let at = |k: &str| t.iter().position(|x| *x == k);
            let lim = at("lim")?;
            let pl = at("pl")?;
            let ld = at("ld")?;
            let cone = at("cone")?;
            let c = |i: usize| Some([f(i)?, f(i + 1)?, f(i + 2)?]);
            let leader = if t.get(ld + 1) == Some(&"-") { None } else { Some(c(ld + 1)?) };
            let cn = Cone {
                dot: f(cone + 1)?,
                vec: c(cone + 2)?,
                height: f(cone + 5)?,
                radius: f(cone + 6)?,
                point_radius: f(cone + 7)?,
                inv_height: f(cone + 8)?,
                pos: c(cone + 9)?,
                dir: c(cone + 12)?,
            };
            let mut targets = vec![];
            let mut contains = vec![];
            let mut k = at("n")? + 2;
            while k < t.len() {
                if t[k] != "|" {
                    return None;
                }
                if t.get(k + 2) == Some(&"-1") {
                    targets.push(SnTgt::default());
                    contains.push(false);
                    k += 3;
                    continue;
                }
                let b = |i: usize| t.get(k + i).map(|x| *x == "1");
                targets.push(SnTgt {
                    id: t.get(k + 1)?.parse().ok()?,
                    ty: t.get(k + 2)?.parse().ok()?,
                    ai: b(3)?,
                    alive: b(4)?,
                    sleeping: b(5)?,
                    snoozing: b(6)?,
                    nosnooze: b(7)?,
                    mode: t.get(k + 8)?.parse().ok()?,
                    group: b(9)?,
                    visibility: f(k + 10)?,
                    pos: c(k + 11)?,
                });
                contains.push(b(14)?);
                k += 15;
            }
            Some(Pass {
                frame,
                limit: t.get(lim + 1)?.parse().ok()?,
                unsnoozable_limit: t.get(lim + 2)?.parse().ok()?,
                player: c(pl + 1)?,
                leader,
                cone: cn,
                targets,
                contains,
            })
        };
        if let Some(p) = p() {
            v.push((p, vec![]));
        }
    }
    v
}

/// Lane aibody7: theMission's m_ai_active_limit / m_ai_unsnoozable_limit (0x178 / 0x17C: CMission::AI_PARAMS's
/// active_limit and nosnooze_limit, fts_mission.cpp) -- Reset's 9 and 5, mission.rdr's `ai_params` over them.
pub fn limits(mission: &gamez::rdr::Value) -> (i32, i32) {
    let (mut a, mut n) = ([9i32], [5i32]);
    if let Some(ai) = gamez::rdr::findtag(mission, b"ai_params").and_then(|f| f.value()) {
        gamez::rdr::find_int(ai, b"active_limit", &mut a);
        gamez::rdr::find_int(ai, b"nosnooze_limit", &mut n);
    }
    (a[0], n[0])
}
