//! Lane sense3: the visibility pool (`sim::dipool`, seal_dipool.h's CDiPool) held to the port's `[sn] P` lines
//! (socom-port lane sense3: the used list before and after target_pretick, `b`/`a`, and target_post_tick, `B`/`A`)
//! and the `[ai] V` lines (the age a finished ray hands func_0060AA20, the ray's tail and tip). SOCOM_DIPOOL_RECS
//! (default ~/.cache/socom-sense/sn3-meet6{A,B}).
//!
//! Fed from the record: the requests SensorPreTick makes between a frame's `A` and the next `b` (a request whose
//! ordinal the list has not held -- its eye, neck point, viewer and target the line's; one listed whose tail or tip
//! moved: a re-aim; a state-2 one: the attack's Request1), the takes SensorTick makes between `a` and `B` (a
//! registered request now dropped) and SensorPreTick's drops (an unperceived target's ray: dir::Drop). Computed: which request a new one is (the free
//! list's front or a new one: the ordinal), the list's order, PreTick (the first six live in list order
//! registered, each DiIntersect's index, the ages), PostTick (the done and dropped put back, in order; the
//! registered let go or counted down) -- every field of every request after each, bit for bit -- and the age and
//! ray each `V` line reads. Negative controls: a free list taken from the back (LIFO); a pool of five.
mod common;
use sim::dipool::{Pool, Req};

fn hexf(x: &str) -> f32 {
    sim::record::hexf(x).unwrap_or_else(|| panic!("float {x}"))
}

#[derive(Clone, Debug, PartialEq)]
struct Item {
    k: usize,
    st: u8,
    index: i32,
    limited: bool,
    age: u32,
    ent: u32,
    target: u32,
    node: i32,
    tail: [u32; 3],
    tip: [u32; 3],
}

struct PLine {
    ph: char,
    dt: f32,
    items: Vec<Item>,
}

fn parse_p(l: &str) -> PLine {
    let mut groups = l.split(" | ");
    let head: Vec<&str> = groups.next().unwrap().split_whitespace().collect();
    // [sn] P <ph> <dT> f .. reg .. lim .. .. c .. n ..
    let ph = head[2].chars().next().unwrap();
    let dt = hexf(head[3]);
    let items = groups
        .map(|g| {
            let t: Vec<&str> = g.split_whitespace().collect();
            let f3 = |i: usize| [hexf(t[i]).to_bits(), hexf(t[i + 1]).to_bits(), hexf(t[i + 2]).to_bits()];
            Item {
                k: t[0].parse().unwrap(),
                st: t[1].parse().unwrap(),
                index: t[2].parse().unwrap(),
                limited: t[3] != "0",
                age: hexf(t[4]).to_bits(),
                ent: t[5].parse().unwrap(),
                target: t[6].parse().unwrap(),
                node: t[7].parse().unwrap(),
                tail: f3(8),
                tip: f3(11),
            }
        })
        .collect();
    PLine { ph, dt, items }
}

/// The pool's list as the record prints it (the fields every path writes: a done request's index and age are
/// what the request last held, so they are compared too -- this side keeps them as the game does).
fn ours(p: &Pool) -> Vec<Item> {
    p.used
        .iter()
        .map(|&q| {
            let d: &Req = &p.reqs[q];
            Item {
                k: q + 1,
                st: d.state,
                index: d.index,
                limited: d.limited,
                age: d.age.to_bits(),
                ent: d.ent,
                target: d.target,
                node: 0,
                tail: d.tail.map(f32::to_bits),
                tip: d.tip.map(f32::to_bits),
            }
        })
        .collect()
}

/// Compared without the node word (this side keeps the target's id there) and without a done request's place.
fn same(a: &[Item], b: &[Item]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            let place = x.st == 2 || (x.tail == y.tail && x.tip == y.tip);
            x.k == y.k && x.st == y.st && x.limited == y.limited && x.ent == y.ent && x.target == y.target && place
                && (x.st == 2 || (x.index == y.index && x.age == y.age))
        })
}

#[derive(Default, Debug)]
struct Tally {
    frames: usize,
    made: usize,
    reaims: usize,
    attacks: usize,
    takes: usize,
    drops: usize,
    registered: usize,
    waited: usize,
    v_lines: usize,
    v_age: usize,
    v_ray: usize,
    miss: Vec<String>,
    n: usize,
}

/// Replay one record; `lifo` / `count` the controls.
fn replay(log: &str, lifo: bool, count: i32) -> Tally {
    let mut pool = Pool { count, ..Default::default() };
    let mut t = Tally::default();
    let mut slots: std::collections::HashMap<usize, usize> = Default::default(); // k -> slot value
    let mut frame = 0usize;
    let mut last: Option<char> = None;
    for l in log.lines() {
        if let Some(r) = l.strip_prefix("[sim] F ") {
            frame = r.split(' ').next().and_then(|x| x.parse().ok()).unwrap_or(frame);
            continue;
        }
        if l.starts_with("[ai] ") && l.split_whitespace().nth(2) == Some("V") {
            let Some(c) = sim::vis::calls(l).into_iter().next() else { continue };
            t.v_lines += 1;
            // the request this take dropped: the viewer's to the target, state 1 now
            let q = pool.used.iter().copied().find(|&q| pool.reqs[q].ent == c.viewer && pool.reqs[q].target == c.target && pool.reqs[q].state == 4);
            let mut age_taken = None;
            if let Some(q) = q {
                let mut slot = q + 1;
                if let Some(Some((_, age))) = pool.take(&mut slot) {
                    age_taken = Some(age);
                }
                t.takes += 1;
            }
            let hit = q.map(|q| &pool.reqs[q]).filter(|_| age_taken.is_some());
            match hit {
                Some(d) if d.age.to_bits() == c.age.to_bits() => {
                    t.v_age += 1;
                    if let Some((tail, tip, _)) = &c.ray {
                        if tail.map(f32::to_bits) == d.tail.map(f32::to_bits) && tip.map(f32::to_bits) == d.tip.map(f32::to_bits) {
                            t.v_ray += 1;
                        }
                    }
                }
                _ => {
                    t.n += 1;
                    if t.miss.len() < 8 {
                        t.miss.push(format!("frame {frame}: V {} -> {} age {:?}: no taken request with that age", c.viewer, c.target, c.age));
                    }
                }
            }
            continue;
        }
        let Some(_) = l.strip_prefix("[sn] P ") else { continue };
        let p = parse_p(l);
        match p.ph {
            'b' => {
                t.frames += 1;
                // SensorPreTick's requests since the last post-tick (and any drop)
                let mut seen = std::collections::HashSet::new();
                // the new rays in list order first, then the attack's done requests (SensorPreTick's per AI: the
                // records' attacks take the free list's request after the frame's rays -- the AI order not traced)
                // the new requests: the rays appended in list order, the attack's done requests put first -- all taken
                // off the free list's front (then made) in SensorPreTick's order, which interleaves the AIs (not
                // traced): the order is the free list's, checked -- the rays' requests in list order must be that
                // sequence less the attacks'
                let listed: std::collections::HashSet<usize> = pool.used.iter().map(|&q| q + 1).collect();
                let rays: Vec<&Item> = p.items.iter().filter(|i| !listed.contains(&i.k) && i.st != 2).collect();
                let atks: Vec<&Item> = p.items.iter().filter(|i| !listed.contains(&i.k) && i.st == 2).collect();
                let nn = rays.len() + atks.len();
                let mut order: Vec<usize> = if lifo { pool.free.iter().rev().map(|&q| q + 1).collect() } else { pool.free.iter().map(|&q| q + 1).collect() };
                order.extend(((pool.reqs.len() + 1)..).take(nn));
                order.truncate(nn);
                let ak: std::collections::HashSet<usize> = atks.iter().map(|i| i.k).collect();
                let rest: Vec<usize> = order.iter().copied().filter(|k| !ak.contains(k)).collect();
                if rest != rays.iter().map(|i| i.k).collect::<Vec<_>>() || !atks.iter().all(|a| order.contains(&a.k)) {
                    t.n += 1;
                    if t.miss.len() < 8 {
                        t.miss.push(format!("frame {frame}: the new requests {:?} / attacks {:?}, the free list's next {order:?}", rays.iter().map(|i| i.k).collect::<Vec<_>>(), ak));
                    }
                }
                if lifo {
                    pool.free = pool.free.iter().rev().copied().collect();
                }
                let (mut ri, mut ai) = (0, 0);
                for &k in &order {
                    if ak.contains(&k) {
                        let a = atks.iter().find(|i| i.k == k).unwrap();
                        pool.request_done(a.ent);
                        t.attacks += 1;
                        ai += 1;
                    } else if let Some(it) = rays.get(ri) {
                        let mut slot = 0;
                        pool.request(&mut slot, it.tail.map(f32::from_bits), it.tip.map(f32::from_bits), it.ent, it.target, it.target);
                        slots.insert(it.k, slot);
                        t.made += 1;
                        ri += 1;
                    }
                }
                if lifo {
                    pool.free = pool.free.iter().rev().copied().collect();
                }
                let _ = ai;
                for it in p.items.iter().filter(|i| listed.contains(&i.k)) {
                    seen.insert(it.k);
                    let tail = it.tail.map(f32::from_bits);
                    let tip = it.tip.map(f32::from_bits);
                    {
                        let q = it.k - 1;
                        let d = &pool.reqs[q];
                        if (d.state == 3 || d.state == 4) && (d.tail.map(f32::to_bits) != it.tail || d.tip.map(f32::to_bits) != it.tip) {
                            let mut slot = it.k;
                            pool.request(&mut slot, tail, tip, it.ent, it.target, it.target);
                            t.reaims += 1;
                        }
                        if it.st == 1 && pool.reqs[q].state != 1 {
                            // an unperceived target's ray dropped (dir::Drop on its slot)
                            let mut slot = it.k;
                            pool.drop(&mut slot);
                            t.drops += 1;
                        }
                    }
                }
            }
            'a' => {
                let regs = pool.pre_tick(p.dt, &mut |_| true);
                t.registered += regs.len();
                t.waited += pool.used.iter().filter(|&&q| pool.reqs[q].state == 3).count();
            }
            'B' => {
                // SensorTick's takes (and drops) since the pre-tick
                for it in &p.items {
                    let q = it.k - 1;
                    // a taken request (state 1, its index kept) dropped again after its take (dir::Drop: index -1)
                    if pool.reqs.get(q).is_some_and(|d| d.state == 1 && d.index >= 0) && it.st == 1 && it.index == -1 {
                        let mut slot = it.k;
                        pool.drop(&mut slot);
                        t.drops += 1;
                    }
                    let held = pool.reqs.get(q).is_some_and(|d| d.state == 4 && d.index >= 0);
                    if (pool.reqs.get(q).map(|d| d.state) == Some(3) || (held && it.index == -1)) && it.st == 1 {
                        // a pending or registered ray dropped during the frame's ticks (dir::Drop: index -1 -- a take keeps it)
                        let mut slot = it.k;
                        pool.drop(&mut slot);
                        t.drops += 1;
                    }
                    if pool.reqs.get(q).map(|d| d.state) == Some(4) && it.st == 1 {
                        let mut slot = it.k;
                        let _ = pool.take(&mut slot);
                        t.takes += 1;
                    }
                }
                // the V lines came before this line in the log: settled above against the state-1 requests
            }
            'A' => {
                pool.post_tick();
            }
            _ => {}
        }
        if !same(&p.items, &ours(&pool)) {
            t.n += 1;
            if t.miss.len() < 8 {
                t.miss.push(format!("frame {frame} {}: record {:?}\n  ours {:?}", p.ph, p.items.iter().map(|i| (i.k, i.st, i.index, f32::from_bits(i.age))).collect::<Vec<_>>(), ours(&pool).iter().map(|i| (i.k, i.st, i.index, f32::from_bits(i.age))).collect::<Vec<_>>()));
            }
            // resynchronise on the record's list so one miss is counted once
            pool.used = p.items.iter().map(|i| i.k - 1).collect();
            while pool.reqs.len() < p.items.iter().map(|i| i.k).max().unwrap_or(0) {
                pool.reqs.push(Req { state: 0, tail: [0.0; 3], tip: [0.0; 3], index: -1, limited: false, age: 0.0, ent: 0, node: 0, target: 0 });
            }
            for i in &p.items {
                let d = &mut pool.reqs[i.k - 1];
                d.state = i.st;
                d.index = i.index;
                d.age = f32::from_bits(i.age);
                d.ent = i.ent;
                d.target = i.target;
                d.tail = i.tail.map(f32::from_bits);
                d.tip = i.tip.map(f32::from_bits);
            }
            let used: std::collections::HashSet<usize> = pool.used.iter().copied().collect();
            pool.free.retain(|q| !used.contains(q));
        }
        last = Some(p.ph);
    }
    let _ = last;
    t
}

#[test]
fn dipool_records() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_DIPOOL_RECS")
        .unwrap_or_else(|_| format!("{home}/.cache/socom-sense/sn3-meet6A:{home}/.cache/socom-sense/sn3-meet6B"));
    common::require_records("dipool_record", &recs);
    let mut any = false;
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        if !log.contains("[sn] P ") {
            println!("SKIP: {dir} (no [sn] P lines)");
            continue;
        }
        any = true;
        let t = replay(&log, false, 6);
        println!(
            "{dir}: {} frames; made {} re-aimed {} attack {} taken {} dropped {}; registered {} (waiting after a pre-tick {}); V lines {}: age {} ray {}; misses {}",
            t.frames, t.made, t.reaims, t.attacks, t.takes, t.drops, t.registered, t.waited, t.v_lines, t.v_age, t.v_ray, t.miss.len()
        );
        for m in &t.miss {
            println!("  {m}");
        }
        assert!(t.miss.is_empty(), "{dir}: the pool differs");
        assert_eq!(t.n, 0);
        assert_eq!(t.v_age, t.v_lines, "{dir}: a V line's age");
        let lifo = replay(&log, true, 6);
        let five = replay(&log, false, 5);
        println!("  controls: LIFO free list {} misses; a pool of five {} misses", lifo.n, five.n);
    }
    if !any {
        println!("SKIP: no record with the pool's lines");
    }
}
