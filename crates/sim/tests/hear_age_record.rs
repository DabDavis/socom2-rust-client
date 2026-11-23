//! Lane pplayer15: the event pool's ageing against the frame's creations, held to socom-port branch sense's `[sn] Q`
//! lines (the in-use list at each frame's first EventTick) -- and with it an AI hearing another AI's fire.
//!
//! The scheduler (st_core.cpp): entity_pre_tick 1.0 (every EventTick: the Q line), CAiEventTick 4.5 (the ageing, the
//! frame's dT), entity_tick 4.6 (CZKit::Fire's AIE_WEPFIRE, the AIs' voices), weapon_post_tick 8.0 (the rounds'
//! impacts AIE_WEPHIT, OnWeaponEvent's AIE_HELPME). Every event a frame makes is made AFTER its ageing, so the next
//! frame's EventTicks meet it at its full duration and the ones before aged by the frame before's dT -- what
//! `aievent::Pool::frame_start` (the viewer's `hear_pool`) does: the ageing by the last frame's dT, then the events the
//! last frame made, in order.
//!
//! Replayed: from a Q line, each next frame's pool = `frame_start(dT of the frame before)` and the events first seen in
//! the new Q created (the makers' durations, ids the record's); every list equal (order, ids, kinds, owners, durations,
//! positions, ranges: bits). Negative control (the viewer's order before): the impacts and the rest created, the ageing
//! by THIS frame's dT, the fires created -- the lists must differ.
//!
//! SOCOM_HEAR_RECS (default ~/.cache/socom-sense/sn5-meet6A:sn5-shoot -- in sn5-meet6A AI 6 fires and AIs 3, 4, 5, 7
//! hear it: event 38, kind 7, first in the list at frame 4221 at 0.1 s, HandleEvent'd by AI 4 that frame (the
//! alternate-frame parity) and by 3, 5, 7 at 4222, each answering true).
use sim::aievent::{self, Event, Pool, Range};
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

fn inuse(t: &[&str]) -> Option<Vec<Event>> {
    let n: usize = t.get(4)?.parse().ok()?;
    (0..n).map(|k| ev9(t.get(5 + 9 * k..14 + 9 * k)?)).collect()
}

fn key(e: &Event) -> (u32, u8, u32, u32, [u32; 3], u32, bool) {
    (e.id, e.ty, e.owner, e.duration.to_bits(), e.pos.map(f32::to_bits), match e.range_sq { Range::Exact(r) | Range::AtMost(r) => r.to_bits() }, e.visible)
}

/// One record's replay: (frames compared, equal, first difference).
fn replay(qs: &[(u32, Vec<Event>)], dts: &HashMap<u32, f32>, old: bool) -> (usize, usize, Option<String>) {
    let (mut n, mut ok, mut first) = (0, 0, None);
    let mut pool: Option<Pool> = None;
    let mut last: Option<u32> = None;
    for (f, list) in qs {
        if let (Some(p), Some(l)) = (pool.as_mut(), last)
            && l + 1 == *f
            && let (Some(&prev), Some(&now)) = (dts.get(&l), dts.get(f))
        {
            let known: HashSet<u32> = p.inuse.iter().map(|e| e.id).collect();
            let made: Vec<&Event> = list.iter().filter(|e| !known.contains(&e.id)).collect();
            let make = |p: &mut Pool, e: &Event| {
                p.next_id = e.id;
                // the maker's duration: the record's at its first list (0.1 a fire's and an impact's, 0.5 a voice's and
                // a call for help's); the control ages it below
                p.create(e.clone());
            };
            if old {
                for e in made.iter().filter(|e| e.ty != aievent::AIE_WEPFIRE) {
                    make(p, e);
                }
                p.tick(now);
                for e in made.iter().filter(|e| e.ty == aievent::AIE_WEPFIRE) {
                    make(p, e);
                }
            } else {
                p.frame_start(Some(prev));
                for e in &made {
                    make(p, e);
                }
            }
            n += 1;
            let mine: Vec<_> = p.inuse.iter().map(key).collect();
            let theirs: Vec<_> = list.iter().map(key).collect();
            if mine == theirs {
                ok += 1;
            } else if first.is_none() {
                first = Some(format!("frame {f}: {:?} the port's {:?}", p.inuse.iter().map(|e| (e.id, e.ty, e.duration)).collect::<Vec<_>>(), list.iter().map(|e| (e.id, e.ty, e.duration)).collect::<Vec<_>>()));
            }
        }
        // (re)seeded from the record where a frame is missing or the run diverged
        let mut p = Pool { inuse: list.clone(), persist: vec![], next_id: 0 };
        if let Some(q) = pool.take() {
            p.next_id = q.next_id;
        }
        pool = Some(p);
        last = Some(*f);
    }
    (n, ok, first)
}

#[test]
fn hear_age_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_HEAR_RECS").unwrap_or(format!("{home}/.cache/socom-sense/sn5-meet6A:{home}/.cache/socom-sense/sn5-shoot"));
    let mut any = false;
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        any = true;
        let log = String::from_utf8_lossy(&log);
        let mut dts: HashMap<u32, f32> = HashMap::new();
        let mut qs: Vec<(u32, Vec<Event>)> = vec![];
        let mut ais: HashSet<u32> = HashSet::new();
        // each AI-owned fire event's hearings: (event, owner, first list frame) -> [(frame, hearer, answer)]
        let mut fires: HashMap<u32, (u32, u32)> = HashMap::new();
        let mut heard: Vec<(u32, u32, u32, u32, bool)> = vec![];
        let mut cur = 0u32;
        for line in log.lines() {
            let t: Vec<&str> = line.split_whitespace().collect();
            match (t.first(), t.get(1)) {
                (Some(&"[sim]"), Some(&"F")) if t.len() > 5 => {
                    if let (Some(dt), Ok(f)) = (hexf(t[4]), t[5].parse::<u32>()) {
                        dts.insert(f, dt);
                    }
                }
                (Some(&"[sn]"), Some(&"Q")) => {
                    let f: u32 = t[2].parse().unwrap();
                    cur = f;
                    let l = inuse(&t).unwrap_or_else(|| panic!("{dir}: a Q line: {line:.200}"));
                    for e in l.iter().filter(|e| e.ty == aievent::AIE_WEPFIRE) {
                        fires.entry(e.id).or_insert((e.owner, f));
                    }
                    qs.push((f, l));
                }
                (Some(&"[sn]"), Some(&"e")) => {
                    ais.insert(t[2].parse().unwrap());
                }
                (Some(&"[sn]"), Some(&"H")) => {
                    let w = |i: usize| t[i].parse::<i64>().unwrap();
                    if w(4) as u8 == aievent::AIE_WEPFIRE {
                        heard.push((cur, w(3) as u32, w(2) as u32, w(5) as i32 as u32, t[8] == "1"));
                    }
                }
                _ => {}
            }
        }
        // an AI hearing another AI's fire: the fire's owner an AI (it ticks EventTick), the hearer another
        let ai_ai: Vec<_> = heard.iter().filter(|h| ais.contains(&h.3) && h.2 != h.3).collect();
        let events: HashSet<u32> = ai_ai.iter().map(|h| h.1).collect();
        println!("{dir}: {} Q frames; {} HandleEvent calls on an AI's fire by another AI ({} events, {} answered true)", qs.len(), ai_ai.len(), events.len(), ai_ai.iter().filter(|h| h.4).count());
        if let Some(h) = ai_ai.first() {
            let (owner, at) = fires[&h.1];
            println!("  the first: event {} (AI {owner}'s fire, first listed at frame {at}) heard by AI {} at frame {} -> {}", h.1, h.2, h.0, h.4);
            for x in ai_ai.iter().filter(|x| x.1 == h.1) {
                println!("    frame {} AI {} -> {}", x.0, x.2, x.4);
            }
        }
        // every AI fire heard was in the list at that frame at the hearing (the pool's, replayed, equal to it below)
        let (n, ok, first) = replay(&qs, &dts, false);
        println!("  the pool replayed (frame_start: the ageing by the frame before's dT, then the frame's events): {ok} of {n} lists equal; first diff {first:?}");
        let (cn, cok, cfirst) = replay(&qs, &dts, true);
        println!("  control (the impacts made before the ageing by this frame's dT, the fires after): {cok} of {cn} equal; first diff {cfirst:?}");
        assert!(n > 1000, "{dir}: too few consecutive frames");
        assert_eq!(ok, n, "{dir}: the pool's lists differ from the port's");
        assert!(cok < cn, "{dir}: the control agreed");
        // the fires' first listing: always at their full 0.1 (made after the ageing of the frame before)
        for (id, (_, f)) in &fires {
            let e = qs.iter().find(|q| q.0 == *f).and_then(|q| q.1.iter().find(|e| e.id == *id)).unwrap();
            assert_eq!(e.duration.to_bits(), 0.1f32.to_bits(), "{dir}: fire {id} first listed at {}", e.duration);
        }
    }
    if !any {
        println!("SKIP: no records");
    }
}

/// Lane pplayer16: the order of a frame's events of different kinds. CAiEvent::Create numbers every event in the
/// order it is made, so a frame's new ids (the next frame's Q list less the last) give its creation order: on every
/// frame making two kinds or more, `aievent::creation_rank` (fires, then voices, then the impacts and calls for help)
/// must not decrease along the ids. Negative control: the viewer's order before (fires, the impacts and calls, then
/// the voices) -- it must break a frame (sn5-meet6A 4623: voice 151 before impact 152). SOCOM_ORDER_RECS (default the
/// sense records with Q lines: sn5-meet6A, sn5-shoot, ab8-pv).
#[test]
fn creation_order_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_ORDER_RECS").unwrap_or(format!("{home}/.cache/socom-sense/sn5-meet6A:{home}/.cache/socom-sense/sn5-shoot:{home}/.cache/socom-sense/ab8-pv"));
    let old = |ty: u8| match ty {
        aievent::AIE_WEPFIRE => Some(0u8),
        aievent::AIE_WEPHIT | aievent::AIE_HELPME => Some(1),
        aievent::AIE_VOICE => Some(2),
        _ => None,
    };
    let (mut frames, mut held, mut ctl_held, mut pairs) = (0usize, 0usize, 0usize, std::collections::BTreeSet::new());
    let mut any = false;
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        any = true;
        let log = String::from_utf8_lossy(&log);
        let mut prev: Option<(u32, HashSet<u32>)> = None;
        for line in log.lines().filter(|l| l.starts_with("[sn] Q ")) {
            let t: Vec<&str> = line.split_whitespace().collect();
            let f: u32 = t[2].parse().unwrap();
            let list = inuse(&t).unwrap_or_else(|| panic!("{dir}: a Q line: {line:.200}"));
            let ids: HashSet<u32> = list.iter().map(|e| e.id).collect();
            if let Some((pf, pids)) = prev.as_ref()
                && pf + 1 == f
            {
                let mut made: Vec<&Event> = list.iter().filter(|e| !pids.contains(&e.id)).collect();
                made.sort_by_key(|e| e.id);
                let kinds: HashSet<u8> = made.iter().map(|e| e.ty).collect();
                if kinds.len() > 1 {
                    frames += 1;
                    let ranks: Vec<Option<u8>> = made.iter().map(|e| aievent::creation_rank(e.ty)).collect();
                    assert!(ranks.iter().all(|r| r.is_some()), "{dir} frame {f}: a kind with no rank made beside another: {:?}", made.iter().map(|e| (e.id, e.ty)).collect::<Vec<_>>());
                    let ok = ranks.windows(2).all(|w| w[0] <= w[1]);
                    let c = made.iter().map(|e| old(e.ty)).collect::<Vec<_>>().windows(2).all(|w| w[0] <= w[1]);
                    held += ok as usize;
                    ctl_held += c as usize;
                    for w in made.windows(2).filter(|w| w[0].ty != w[1].ty) {
                        pairs.insert((w[0].ty, w[1].ty));
                    }
                    println!("{dir} frame {}: made {:?} -- {}{}", f - 1, made.iter().map(|e| (e.id, e.ty, e.owner)).collect::<Vec<_>>(), if ok { "in rank" } else { "OUT of rank" }, if c { "" } else { " (the old order breaks it)" });
                }
            }
            prev = Some((f, ids));
        }
    }
    if !any {
        println!("SKIP: no records");
        return;
    }
    println!("frames making two kinds or more: {frames}; in creation_rank's order {held}; the old order {ctl_held}; kinds met in turn (earlier, later): {pairs:?}");
    assert!(frames > 0, "no frame makes two kinds");
    assert_eq!(held, frames, "a frame's events made out of creation_rank's order");
    assert!(ctl_held < frames, "the control (the old order) agreed");
}
