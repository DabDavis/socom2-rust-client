//! Lane sense5: hearing (`sim::aievent`) held to socom-port branch sense's `[sn] Q/e/H` lines (port_trace_sense.cpp:
//! the event lists at each frame's first EventTick, every EventTick's AI, every HandleEvent and its answer). Per
//! EventTick: UpdateEventMask's mask from the team and bits 8/9; the alternate-frame return ((frameNumber ^ id) & 1
//! clear: no walk); the walks' HandleEvent calls, in order, as `aievent::answered` lists them over the recorded lists
//! (in use, then -- awake, none taken -- persistent; an event a HandleEvent of this AI already met dropped unless a
//! footstep, which is never marked); a comrade's footstep answered false (the rule `event_walks` skips by); every
//! living SEAL's footstep within the bound `Consts::foot_max` (the game's own constants off the disc). Negative
//! controls: the parity ignored, the comrade rule on an enemy's footstep.
//!
//! SOCOM_HEAR_RECS (colon-separated record dirs; default ~/.cache/socom-sense/sn5-meet6A:sn5-shoot).
use sim::aievent::{self, Event, Range};
use sim::record::hexf;
use std::collections::{HashMap, HashSet};

fn ev9(t: &[&str]) -> Option<Event> {
    Some(Event {
        id: t[0].parse().ok()?,
        ty: t[1].parse().ok()?,
        owner: t[2].parse::<i32>().ok()? as u32,
        duration: hexf(t[3])?,
        range_sq: Range::Exact(hexf(t[4])?),
        visible: t[5] == "1",
        pos: [hexf(t[6])?, hexf(t[7])?, hexf(t[8])?],
        userdata: None,
    })
}

fn list(t: &[&str], at: usize) -> Option<(Vec<Event>, usize)> {
    let n: usize = t.get(at + 1)?.parse().ok()?;
    let mut v = vec![];
    for k in 0..n {
        v.push(ev9(&t[at + 2 + 9 * k..at + 11 + 9 * k])?);
    }
    Some((v, at + 2 + 9 * n))
}

#[test]
fn hear_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_HEAR_RECS").unwrap_or(format!("{home}/.cache/socom-sense/sn5-meet6A:{home}/.cache/socom-sense/sn5-shoot"));
    let k = (|| {
        let mut d = oracle::disc()?;
        let ovl = overlay::overlays_cached(&mut d, overlay::cache_dir().as_deref()).ok()?;
        aievent::Consts::new(&ovl.zsealetc)
    })();
    let mut any = false;
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        any = true;
        let log = String::from_utf8_lossy(&log);
        let mut teams: HashMap<u32, u32> = HashMap::new();
        let (mut inuse, mut persist) = (vec![], vec![]);
        let mut marked: HashSet<(u32, u32)> = HashSet::new();
        // the open EventTick: (ai id, team, state, expected calls in order with their kind/owner, pos in it, done)
        struct Open {
            ai: u32,
            exp: Vec<Event>,
            got: usize,
            taken: bool,
            persist_left: Option<Vec<Event>>,
        }
        let mut open: Option<Open> = None;
        let (mut ticks, mut skipped, mut walks, mut calls, mut call_ok, mut comrade, mut comrade_ok) = (0, 0, 0, 0, 0, 0, 0);
        let mut stale = 0;
        let (mut masks, mut mask_ok, mut feet, mut feet_ok, mut neg_parity, mut neg_comrade) = (0, 0, 0, 0, 0, 0);
        let mut miss: Vec<String> = vec![];
        let close = |o: Option<Open>, marked: &HashSet<(u32, u32)>, miss: &mut Vec<String>, calls: &mut i32, call_ok: &mut i32| {
            if let Some(o) = o {
                // the walk ended: every expected call made unless one answered true
                let left = o.exp[o.got.min(o.exp.len())..].iter().filter(|e| !(e.ty != aievent::AIE_ENTITY && marked.contains(&(o.ai, e.id)))).count();
                if !o.taken && left > 0 {
                    *calls += 1;
                    if miss.len() < 8 {
                        miss.push(format!("ai {}: {} calls expected, {} made", o.ai, o.exp.len(), o.got));
                    }
                } else if !o.taken && o.persist_left.as_ref().is_some_and(|p| p.iter().any(|e| !(e.ty != aievent::AIE_ENTITY && marked.contains(&(o.ai, e.id))))) {
                    *calls += 1;
                    if miss.len() < 8 {
                        miss.push(format!("ai {}: the persistent walk's calls not made", o.ai));
                    }
                } else {
                    *calls += 1;
                    *call_ok += 1;
                }
            }
        };
        for line in log.lines() {
            let t: Vec<&str> = line.split_whitespace().collect();
            if t.len() < 3 || t[0] != "[sn]" {
                continue;
            }
            match t[1] {
                "E" if t.len() > 7 => {
                    if let (Ok(id), Ok(team)) = (t[2].parse(), u32::from_str_radix(t[7], 16)) {
                        teams.insert(id, team);
                    }
                }
                "Q" => {
                    let Some((i, at)) = list(&t, 3) else { panic!("{dir}: a Q line: {line:.200}") };
                    let Some((p, _)) = list(&t, at) else { panic!("{dir}: a Q line's p") };
                    inuse = i;
                    persist = p;
                    if let Some(k) = &k {
                        let m = k.foot_max();
                        for e in persist.iter().filter(|e| e.ty == aievent::AIE_ENTITY) {
                            let Range::Exact(r) = e.range_sq else { continue };
                            if r > 1e-5 {
                                feet += 1;
                                if r <= m * m {
                                    feet_ok += 1;
                                }
                            }
                        }
                    }
                }
                "e" => {
                    close(open.take(), &marked, &mut miss, &mut calls, &mut call_ok);
                    ticks += 1;
                    let w = |i: usize| t[i].parse::<u32>().unwrap();
                    let (ai, frame, index, team, mask) = (w(2), w(3), w(4), w(5), w(6));
                    let scale = hexf(t[7]).unwrap() * hexf(t[8]).unwrap();
                    let awake = t[9] == "0" && t[10] == "0";
                    let state: i32 = t[11].parse().unwrap();
                    let pos = [hexf(t[14]).unwrap(), hexf(t[15]).unwrap(), hexf(t[16]).unwrap()];
                    masks += 1;
                    // m_eventMask is UpdateEventMask's at its last call (SetSleeping, a TEAM task, InitAiBrain), not
                    // the bits now: one of the team's two masks, the awake one a superset (what the viewer walks with)
                    let (up, down) = (aievent::event_mask(team, true, false), aievent::event_mask(team, false, false));
                    if (mask == up || mask == down) && mask & !up == 0 {
                        mask_ok += 1;
                        if mask != aievent::event_mask(team, awake, false) {
                            stale += 1;
                        }
                    } else if miss.len() < 8 {
                        miss.push(format!("ai {ai}: mask {mask:#x}, the team's {up:#x} / {down:#x}"));
                    }
                    let _ = (index, state);
                    let pick = |l: &[Event]| -> Vec<Event> {
                        aievent::answered(l, pos, mask, ai, scale)
                            .into_iter()
                            .map(|(i, _)| l[i].clone())
                            .collect()
                    };
                    let a = if mask != 0 { pick(&inuse) } else { vec![] };
                    let p = if awake { pick(&persist) } else { vec![] };
                    if (frame ^ ai) & 1 == 0 {
                        skipped += 1;
                        // control: ignoring the parity would expect calls here
                        if !a.is_empty() || !p.is_empty() {
                            neg_parity += 1;
                        }
                        open = Some(Open { ai, exp: vec![], got: 0, taken: false, persist_left: None });
                        continue;
                    }
                    walks += 1;
                    open = Some(Open { ai, exp: a, got: 0, taken: false, persist_left: Some(p) });
                }
                "H" => {
                    let w = |i: usize| t[i].parse::<i64>().unwrap();
                    let (ai, id, ty, owner) = (w(2) as u32, w(3) as u32, w(4) as u8, w(5) as i32 as u32);
                    let r = t[8] == "1";
                    let Some(o) = open.as_mut() else { panic!("{dir}: an H line outside EventTick") };
                    assert_eq!(o.ai, ai, "{dir}: H for another AI");
                    // an event this AI's HandleEvent met before may have been marked (MarkEvent: not on every path) --
                    // passed over by the walk: skip such expected ones up to the call
                    let skip = |o: &mut Open| {
                        while o.exp.get(o.got).is_some_and(|e| e.id != id && e.ty != aievent::AIE_ENTITY && marked.contains(&(ai, e.id))) {
                            o.got += 1;
                        }
                    };
                    skip(o);
                    if o.got >= o.exp.len() && !o.taken {
                        // the in-use walk done: the persistent walk's
                        if let Some(p) = o.persist_left.take() {
                            o.exp.extend(p);
                        }
                        skip(o);
                    }
                    let want = o.exp.get(o.got).cloned();
                    o.got += 1;
                    calls += 1;
                    if want.as_ref().is_some_and(|e| e.id == id && e.ty == ty) {
                        call_ok += 1;
                    } else if miss.len() < 8 {
                        miss.push(format!("ai {ai}: HandleEvent({id}, kind {ty}, owner {owner}), expected {want:?}"));
                    }
                    if ty != aievent::AIE_ENTITY {
                        marked.insert((ai, id));
                    }
                    let (mt, ot) = (teams.get(&ai).copied().unwrap_or(0), teams.get(&owner).copied());
                    if ty == aievent::AIE_ENTITY {
                        match ot {
                            Some(ot) if ot & mt != 0 => {
                                comrade += 1;
                                if !r {
                                    comrade_ok += 1;
                                } else if miss.len() < 12 {
                                    miss.push(format!("ai {ai} (team {mt:#x}): a comrade's ({owner}, team {ot:#x}) footstep answered true"));
                                }
                            }
                            // control: an enemy's footstep -- does the comrade rule's answer (false) hold there too?
                            Some(_) if r => neg_comrade += 1,
                            _ => {}
                        }
                    }
                    if r {
                        o.taken = true;
                        o.persist_left = None;
                    }
                }
                _ => {}
            }
        }
        close(open.take(), &marked, &mut miss, &mut calls, &mut call_ok);
        println!(
            "{dir}: {ticks} EventTicks ({skipped} on the alternate frame, {walks} walked): masks {mask_ok}/{masks} ({stale} not the bits' now: set at the last SetSleeping); HandleEvent calls and walk ends {call_ok}/{calls}; comrades' footsteps answered false {comrade_ok}/{comrade}; footsteps within the bound {feet_ok}/{feet}; controls: the parity ignored would expect calls on {neg_parity} skipped ticks, an enemy's footstep answered true {neg_comrade}"
        );
        for m in &miss {
            println!("  {m}");
        }
        assert!(ticks > 0, "{dir}: no EventTick lines");
        assert_eq!(mask_ok, masks, "{dir}: masks");
        assert_eq!(call_ok, calls, "{dir}: calls");
        assert_eq!(comrade_ok, comrade, "{dir}: comrades");
        assert_eq!(feet_ok, feet, "{dir}: footsteps");
    }
    if !any {
        println!("SKIP: no records");
    }
}
