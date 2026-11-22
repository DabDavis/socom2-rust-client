//! Lane ai27: the rush's plan (`sim::rush`: CAiSRush::Tick's step 1 -- outdoors, a goal cell by the travel counts out
//! of the target's cell, CountMapTravelDir range 64 flags 0, in GetBestDir's direction around the target's node row 0,
//! reversed every other rush (data_0066BBB0, flipped at each step-1 push), then the target's cell; CAiSPlan with m_11c
//! 10000 and no planner of its own) held to every `P + 24 .. sub 1` a RUSH (29) on top pushes in the records: the plan's
//! first Tick registers the route, the planner runs at the next frame start, and the first p line whose path changed
//! must show it (the count and the last points, as splan_record). The target's cell is its `[ai] o` line's (the target
//! the AI's `tg` entity, the player: id 2), its row 0 from the player's `[sim] b` quat (CQuat::ToMatrix). m_inside is
//! not traced: taken outdoors (M51's rushes are in the open). Three variants planned: facing (row 0), behind (-row 0),
//! the target's cell alone; which one the record took is counted, and the facing/behind choice held to the flip's
//! alternation from the bss's false at boot.
//! RUSH_NEG=1: the travel count's range 32 -- must part; RUSH_NEG=2: the flank cell dropped -- must part.
//! SOCOM_SRUSH_RECS overrides the list.
use std::collections::{BTreeMap, HashSet};
use std::io::BufRead;

use sim::aimap::{AiMaps, Loc};
use sim::aipath::{self, World};
use sim::splan::{self, Plan};
use sim::hide;

#[derive(Default, Debug)]
struct Tally {
    pushes: usize,
    no_cell: usize,
    planned: usize,
    no_route: usize,
    same: usize,
    same_popped: usize,
    /// which variant the record's path is
    variant: BTreeMap<&'static str, usize>,
    /// the facing/behind match against the flip's alternation (agree, disagree)
    flip: [usize; 2],
    both_same: usize,
    /// (lane ai27) the copy equal to the path the controller had: invisible on the p lines
    same_as_before: usize,
    /// popped in the frame after the planner, before the copy showed (CopyPlan refuses a controller path that is
    /// queued or planning: the follower's own route, its state not on the p line)
    popped_next: usize,
    differ: usize,
    unchanged_ok: usize,
    unseen: usize,
    refused: BTreeMap<String, usize>,
    first: Vec<String>,
    offsets: BTreeMap<u32, usize>,
}

#[derive(Debug)]
enum St {
    /// pushed in frame `at`: the cell found; the plan's first Tick is next
    Pushed { at: u32, plan: Vec<Plan>, before: (usize, Vec<(u32, u8, u8)>) },
    /// registered in frame `at`: the planner at the next frame start
    Queued { at: u32, plan: Vec<Plan>, before: (usize, Vec<(u32, u8, u8)>) },
    /// planned: the path the controller is to show
    Done { at: u32, ours: Vec<Option<(usize, Vec<(u32, u8, u8)>)>>, before: (usize, Vec<(u32, u8, u8)>) },
}

fn tail(p: &aipath::Path) -> (usize, Vec<(u32, u8, u8)>) {
    let n = p.points.len();
    (n, p.points.iter().rev().take(3).map(|q| (q.loc.word(), q.width as u8, q.flags as u8)).collect())
}

fn run(dir: &str, maps: &AiMaps, c: &aipath::Consts, neg: u32, t: &mut Tally) -> Option<()> {
    let r = gamez::runlog::open(format!("{dir}/run.log")).ok()?;
    let mut occ: HashSet<u32> = HashSet::new();
    let mut frame = 0u32;
    let mut here: BTreeMap<u32, Loc> = BTreeMap::new();
    let mut pos: BTreeMap<u32, [f32; 3]> = BTreeMap::new();
    let mut tgpos: BTreeMap<u32, [f32; 3]> = BTreeMap::new();
    let mut path: BTreeMap<u32, (usize, Vec<(u32, u8, u8)>)> = BTreeMap::new();
    let mut target_on: HashSet<u32> = HashSet::new();
    let mut tgent: BTreeMap<u32, u32> = BTreeMap::new();
    let mut entloc: BTreeMap<u32, Loc> = BTreeMap::new();
    let mut pquat: Option<[f32; 4]> = None;
    let mut flip = false;
    let mut popped_at: BTreeMap<u32, u32> = BTreeMap::new();
    let mut expect: BTreeMap<u32, bool> = BTreeMap::new();
    let mut st: BTreeMap<u32, St> = BTreeMap::new();
    for line in r.split(b'\n') {
        let Ok(line) = line else { break };
        let line = String::from_utf8_lossy(&line);
        if let Some(rest) = line.strip_prefix("[sim] F ") {
            frame = rest.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(frame + 1);
            // (lane ai27) a plan popped two frames ago whose copy never showed
            let gone: Vec<u32> = popped_at.iter().filter(|&(_, &f)| f + std::env::var("RUSH_WAIT").ok().and_then(|v| v.parse().ok()).unwrap_or(2) < frame).map(|(&k, _)| k).collect();
            for id in gone {
                popped_at.remove(&id);
                match st.remove(&id) {
                    Some(St::Done { ours, at, before }) => {
                        if ours.iter().all(|o| o.is_none()) {
                            t.unchanged_ok += 1;
                        } else if ours.iter().take(2).any(|o| o.as_ref() == Some(&before)) {
                            // the copy the path it already had: nothing to see
                            t.same_as_before += 1;
                        } else {
                            t.unseen += 1;
                            if t.first.len() < 8 {
                                t.first.push(format!("{dir} ai {id}: popped (planned {at}) with ours {ours:?} never shown (before {before:?})"));
                            }
                        }
                    }
                    Some(x) => {
                        st.insert(id, x);
                    }
                    None => {}
                }
            }
            // the planner's task: the queued plans planned at the first frame start after their request
            let ids: Vec<u32> = st.keys().copied().collect();
            for id in ids {
                if let Some(St::Queued { at, .. }) = st.get(&id)
                    && *at < frame
                {
                    let Some(St::Queued { at, mut plan, before }) = st.remove(&id) else { unreachable!() };
                    let o2 = occ.clone();
                    let occf = |l: Loc| o2.contains(&l.word());
                    let w = World { maps, occupied: &occf };
                    let r: Result<Vec<_>, _> = plan
                        .iter_mut()
                        .map(|p| {
                            aipath::tick_planner(c, &w, &mut p.path)
                                .map(|()| (p.path.state == aipath::COMPLETE && !p.path.points.is_empty()).then(|| tail(&p.path)))
                        })
                        .collect();
                    match r {
                        Ok(ours) => {
                            t.planned += 1;
                            st.insert(id, St::Done { at, ours, before });
                        }
                        Err(e) => *t.refused.entry(format!("the planner: {e}")).or_default() += 1,
                    }
                }
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("[ai] o ") {
            let o: Vec<&str> = rest.split_whitespace().collect();
            let (Some(from), Some(to), Some(bit)) = (
                o.get(1).and_then(|x| u32::from_str_radix(x, 16).ok()),
                o.get(2).and_then(|x| u32::from_str_radix(x, 16).ok()),
                o.get(3).and_then(|x| x.parse::<i32>().ok()),
            ) else {
                continue;
            };
            if let Some(e) = o.first().and_then(|x| x.parse::<u32>().ok()) {
                entloc.insert(e, Loc::from_word(to));
            }
            if bit != 1 {
                occ.remove(&from);
            }
            if maps.map(to & 0x3f).and_then(|m| m.cell(Loc::from_word(to))).is_some() {
                occ.insert(to);
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("[sim] b pos ") {
            let tk: Vec<&str> = rest.split_whitespace().collect();
            if let Some(i) = tk.iter().position(|x| *x == "quat") {
                let f = |k: usize| tk.get(i + k).and_then(|x| sim::record::hexf(x));
                if let (Some(a), Some(b), Some(cc), Some(d)) = (f(1), f(2), f(3), f(4)) {
                    pquat = Some([a, b, cc, d]);
                }
            }
            continue;
        }
        let Some(rest) = line.strip_prefix("[ai] ") else { continue };
        let tk: Vec<&str> = rest.split_whitespace().collect();
        let (Some(id), Some(tag)) = (tk.first().and_then(|x| x.parse::<u32>().ok()), tk.get(1)) else { continue };
        if let Some(i) = tk.iter().position(|x| *x == "tg")
            && let Some(g) = sim::target::Tg::parse(&tk[i + 1..])
        {
            tgpos.insert(id, g.pos);
            tgent.insert(id, g.ent);
        }
        if matches!(*tag, "a" | "b" | "c" | "d" | "e") && tk.get(2) == Some(&"pos") {
            let f = |k: usize| tk.get(k).and_then(|x| sim::record::hexf(x));
            if let (Some(x), Some(y), Some(z)) = (f(3), f(4), f(5)) {
                pos.insert(id, [x, y, z]);
            }
        }
        if matches!(*tag, "p" | "g")
            && let Some(g) = sim::ai::group(&tk)
        {
            here.insert(id, Loc::from_word(g.here));
            if *tag == "p" {
                let cur = (g.path_len, g.path_tail.clone());
                // the plan's first Tick (the frame after its push): step 0 registers the route from this here
                if let Some(St::Pushed { at, .. }) = st.get(&id)
                    && *at < frame
                {
                    let Some(St::Pushed { mut plan, before, .. }) = st.remove(&id) else { unreachable!() };
                    let o2 = occ.clone();
                    let occf = |l: Loc| o2.contains(&l.word());
                    let w = World { maps, occupied: &occf };
                    struct NoHost;
                    impl splan::Host for NoHost {
                        fn copy_plan(&mut self, _: &aipath::Path) -> Result<bool, String> {
                            Err("step 1 in step 0's frame".into())
                        }
                        fn hold(&mut self, _: f32, _: bool, _: bool, _: f32) -> Result<(), String> {
                            Err("hold".into())
                        }
                        fn route_free(&mut self) -> Result<bool, String> {
                            Err("route_free".into())
                        }
                    }
                    let r: Result<Vec<i32>, String> = plan.iter_mut().map(|p| p.tick(c, &w, Loc::from_word(g.here), &mut NoHost)).collect();
                    match r {
                        Ok(rs) if rs.iter().all(|&r| r == splan::RUNNING) => {
                            st.insert(id, St::Queued { at: frame, plan, before });
                        }
                        Ok(_) => {
                            t.no_route += 1;
                            st.insert(id, St::Done { at: frame, ours: vec![None, None, None], before });
                        }
                        Err(e) => *t.refused.entry(e).or_default() += 1,
                    }
                } else if let Some(St::Done { before, .. }) = st.get_mut(&id)
                    && cur.0 + 1 == before.0
                    && cur.1.iter().zip(before.1.iter().skip(1)).all(|(a, b)| a.0 == b.0)
                    && cur.1.len() + 1 >= before.1.len()
                {
                    // the old path's PopPoint (the move), not the copy: still waiting
                    *before = cur.clone();
                } else if let Some(St::Done { at, ours, before }) = st.get(&id)
                    && *at < frame
                    && cur != *before
                {
                    // the copy, then the move's PopPoint of the first point in the same frame (before this line): the
                    // count one less, the points after it the same cells (the flags the move's)
                    let popped = |o: &(usize, Vec<(u32, u8, u8)>)| {
                        o.0 == cur.0 + 1 && cur.1.iter().zip(o.1.iter().skip(1)).all(|(a, b)| a.0 == b.0 && a.1 == b.1)
                    };
                    let exact = |o: &(usize, Vec<(u32, u8, u8)>)| o.0 == cur.0 && o.1.iter().zip(cur.1.iter()).all(|(a, b)| a == b);
                    let hit = ours.iter().position(|o| o.as_ref().is_some_and(|o| exact(o) || popped(o)));
                    match hit {
                        Some(v) => {
                            if ours[v].as_ref().is_some_and(exact) {
                                t.same += 1;
                            } else {
                                t.same_popped += 1;
                            }
                            *t.variant.entry(["facing", "behind", "the target's cell alone"][v]).or_default() += 1;
                            if ours[0] == ours[1] {
                                t.both_same += 1;
                            } else if v < 2 && let Some(&e) = expect.get(&id) {
                                t.flip[((v == 1) != e) as usize] += 1;
                            }
                            *t.offsets.entry(frame - at).or_default() += 1;
                        }
                        _ => {
                            t.differ += 1;
                            if t.first.len() < 8 {
                                t.first.push(format!("{dir} ai {id} frame {frame}: ours {ours:?} record {cur:?} (before {before:?})"));
                            }
                        }
                    }
                    st.remove(&id);
                }
                path.insert(id, cur);
            }
        }
        if *tag == "P" && tk.len() > 3 {
            let sub = tk.iter().position(|x| *x == "sub").and_then(|i| tk.get(i + 1)).and_then(|x| x.parse::<u32>().ok());
            let (op, kind) = (tk[2], tk[3].parse::<i32>().unwrap_or(-1));
            match (op, kind, sub) {
                ("+", 29, Some(0)) => {
                    target_on.insert(id);
                }
                ("-", 29, Some(0)) => {
                    target_on.remove(&id);
                }
                ("+", 24, Some(1)) if target_on.contains(&id) && tk.iter().position(|x| *x == "s").and_then(|i| tk.get(i + 1)) == Some(&"29") => {
                    t.pushes += 1;
                    // the flip: taken at each step-1 push outdoors (this one's the value before it)
                    expect.insert(id, flip);
                    flip = !flip;
                    let r = (|| -> Result<Option<Vec<Plan>>, String> {
                        let e = *tgent.get(&id).ok_or("no tg")?;
                        if e != 2 {
                            return Err(format!("the rush's target {e} not the player"));
                        }
                        let his = *entloc.get(&e).ok_or("the target's cell (no o line)")?;
                        let q = pquat.ok_or("the player's quat")?;
                        let row0 = sim::mrun::to_matrix(q)[0];
                        let map = maps.map(his.map).ok_or("the target's map")?;
                        let dc = hide::count_travel(map, his, 0, if neg == 1 { 32 } else { 64 }, 2);
                        let mut v = vec![];
                        for k in 0..3 {
                            let mut plan = Plan::begin(Some(0))?;
                            plan.m11c = sim::rush::PLAN_LIMIT;
                            if k < 2 && neg != 2 {
                                let h = if k == 0 { row0 } else { [-row0[0], -row0[1], -row0[2]] };
                                let d = hide::best_of(&dc, Some(h))?;
                                plan.add_goal(maps, dc.loc[d as usize]);
                            }
                            plan.add_goal(maps, his);
                            v.push(plan);
                        }
                        Ok(Some(v))
                    })();
                    match r {
                        Ok(Some(plan)) => {
                            let before = path.get(&id).cloned().unwrap_or_default();
                            st.insert(id, St::Pushed { at: frame, plan, before });
                        }
                        Ok(None) => t.no_cell += 1,
                        Err(e) => *t.refused.entry(e).or_default() += 1,
                    }
                }
                ("-", 24, Some(1)) => {
                    // the plan popped: its copy shows on the p lines of this frame or the next two
                    if matches!(st.get(&id), Some(St::Done { .. })) {
                        popped_at.insert(id, frame);
                    } else if st.remove(&id).is_some() {
                        t.unseen += 1;
                    }
                }
                _ => {}
            }
        }
    }
    Some(())
}

#[test]
fn srush_record() {
    let recs = std::env::var("SOCOM_SRUSH_RECS").unwrap_or_else(|_| {
        [
            "socom-combat/cb-shoot-1",
            "socom-ai/s21-meetC",
            "socom-ai/s29-meetD",
            "socom-ai/s34-refuseC",
            "socom-ai/s35-meet",
            "socom-ai/s36-holdC",
            "socom-ai/s36-refuseD",
            "socom-ai/s37-meet",
            "socom-sense/sn2-meet6E",
            "socom-sense/sn3-meet6A",
            "socom-sense/sn-meetA",
            "socom-sense/sn-meetB",
            "socom-sense/sn-meetC",
        ]
        .join(":")
    });
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let mut disc = disc;
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let maps = AiMaps::load(&mut files, "m51", &ovl.zsealetc).expect("aimaps.mps");
    let c = aipath::Consts::new(&ovl.zsealetc).expect("the tunings");
    println!("hide height {} cell step {} margin {} tol {}", c.hide_height, c.cell_step, c.plan_margin, c.plan_tol);
    assert_eq!(c.hide_height, 8.0, "s_hideHeight as the decomp names it");
    let neg = std::env::var("RUSH_NEG").ok().and_then(|v| v.parse().ok()).unwrap_or(0u32);
    let home = std::env::var("HOME").unwrap();
    let mut t = Tally::default();
    for r in recs.split(':') {
        let dir = format!("{home}/.cache/{r}");
        if !gamez::runlog::exists(format!("{dir}/run.log")) {
            assert!(std::env::var("SIM_ALLOW_SKIP").is_ok(), "{dir}: no run.log (SIM_ALLOW_SKIP=1 to skip)");
            continue;
        }
        run(&dir, &maps, &c, neg, &mut t).expect("the record");
    }
    println!("{t:#?}");
    if neg == 0 {
        // the plans the record never copied (`unseen`: 3 distinct situations, 15 lines over the shared runs) are
        // KNOWN, unexplained (candidates: the game's planner's budget across the two goals' legs)
        assert!(t.pushes > 0 && t.differ == 0 && t.flip[1] == 0 && t.same + t.same_popped > 0 && t.refused.is_empty(), "{t:#?}");
    } else {
        assert!(t.differ > 0 || t.unseen > 0, "negative control {neg} did not part");
    }
}
