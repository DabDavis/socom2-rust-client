//! Lane ai23: the target's plan (`sim::splan`: func_005F0990's cell search and push, CAiSPlan's step 0 --
//! func_005F15A0 registering the route with the hide planner, `sim::aipath::Hide` -- the planner's task, then step
//! 1's CopyPlan into the controller's path) held to every `P + 24 .. sub 1` a TARGET (26) on top pushes in the
//! records ai22's starget_record reads.
//!
//! Per plan: the cell from the target's point (the AI's last `tg` group before the push: the entity's m_posW), the
//! SEAL's m_mapLocValid (its last p/g line's `here`) and m_posW (its last body `pos`); the route registered at the
//! plan's first Tick (the next frame: `here` from that frame's p line); the planner run at the first frame start
//! after it (the occupied cells, `[ai] o`, as then -- plan_record's timing); then the controller's path as the
//! first p line that shows it changed must show it: the count and the last two points (cell, width, flags). A plan
//! ours finds no route for must leave the path unchanged until the plan's pop. m_718 is not traced: taken 0 (so
//! func_005F0990, the point seen from).
//! SPLAN_NEG=1: the hide planner's test inverted (hidden from: func_005F0B30's) -- must part; SPLAN_NEG=2: the
//! default planner (the goal cell itself) -- must part. SOCOM_SPLAN_RECS overrides the list.
use std::collections::{BTreeMap, HashSet};
use std::io::BufRead;

use sim::aimap::{AiMaps, Loc};
use sim::aipath::{self, World};
use sim::splan::{self, Plan};

#[derive(Default, Debug)]
struct Tally {
    pushes: usize,
    no_cell: usize,
    planned: usize,
    no_route: usize,
    same: usize,
    same_popped: usize,
    /// which push's planner the record's path is (m_718 not traced: held && m_718 > 0 picks func_005F0B30)
    variant: BTreeMap<&'static str, usize>,
    both_same: usize,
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
    let mut st: BTreeMap<u32, St> = BTreeMap::new();
    for line in r.split(b'\n') {
        let Ok(line) = line else { break };
        let line = String::from_utf8_lossy(&line);
        if let Some(rest) = line.strip_prefix("[sim] F ") {
            frame = rest.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(frame + 1);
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
            if bit != 1 {
                occ.remove(&from);
            }
            if maps.map(to & 0x3f).and_then(|m| m.cell(Loc::from_word(to))).is_some() {
                occ.insert(to);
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
                            st.insert(id, St::Done { at: frame, ours: vec![None, None], before });
                        }
                        Err(e) => *t.refused.entry(e).or_default() += 1,
                    }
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
                            *t.variant.entry(if v == 0 { "seen from (func_005F0990)" } else { "hidden from (func_005F0B30)" }).or_default() += 1;
                            if ours[0] == ours[1] {
                                t.both_same += 1;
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
                ("+", 26, Some(0)) => {
                    target_on.insert(id);
                }
                ("-", 26, Some(0)) => {
                    target_on.remove(&id);
                }
                ("+", 24, Some(1)) if target_on.contains(&id) => {
                    t.pushes += 1;
                    let r = (|| -> Result<Option<Vec<Plan>>, String> {
                        let h = *here.get(&id).ok_or("no here")?;
                        let sp = *pos.get(&id).ok_or("no body pos")?;
                        let tp = *tgpos.get(&id).ok_or("no tg")?;
                        let Some(cell) = splan::cell_for(c, maps, h, sp, tp)? else { return Ok(None) };
                        if std::env::var("SPLAN_DEBUG").is_ok_and(|v| v == format!("{id}:{frame}")) {
                            let m = maps.map(cell.map).unwrap();
                            println!("debug: here {h:?} seal {sp:?} target {tp:?} cell {cell:?}");
                            let _ = m;
                        }
                        let mut v = vec![];
                        for hide in [false, true] {
                            let mut plan = Plan::begin(Some(0))?;
                            splan::hide_plan(c, maps, &mut plan, cell, hide, 5, 2, 2);
                            if let Some(h) = plan.planner.as_mut()
                                && neg == 1
                            {
                                h.height = 0.0;
                            }
                            if neg == 2 {
                                plan.planner = None;
                            }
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
                    // the plan popped: a plan ours found no route for must have left the path as it was
                    if let Some(St::Done { ours, .. }) = st.get(&id)
                        && ours.iter().all(|o| o.is_none())
                    {
                        t.unchanged_ok += 1;
                        st.remove(&id);
                    } else if let Some(St::Done { at, ours, .. }) = st.remove(&id) {
                        if frame == at + 1 {
                            t.popped_next += 1;
                        } else {
                            t.unseen += 1;
                            if t.first.len() < 8 {
                                t.first.push(format!("{dir} ai {id}: popped at {frame} (planned {at}) with ours {ours:?} never shown"));
                            }
                        }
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
fn splan_record() {
    let recs = std::env::var("SOCOM_SPLAN_RECS").unwrap_or_else(|_| {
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
    let neg = std::env::var("SPLAN_NEG").ok().and_then(|v| v.parse().ok()).unwrap_or(0u32);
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
        assert!(t.pushes > 0 && t.differ == 0 && t.unseen == 0 && t.refused.is_empty(), "{t:#?}");
    } else {
        assert!(t.differ > 0 || t.unseen > 0, "negative control {neg} did not part");
    }
}
