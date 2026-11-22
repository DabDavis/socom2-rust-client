//! Lane ai9: the AI's route planner ([`sim::aipath`]) held to the port's follower plans (socom-port lane
//! S12's trace, PLAT_AI_TRACE=1). On `[ai] <id> F 0 2` CAiSFollow::Tick asked SetRoute(m_104) from the
//! SEAL's m_mapLocValid (the last `p`/`g` line's `here`): the plan is registered (the F line's path must
//! show it queued, no points), and the planner's answer is read off the SEAL's next `p` line (`path <count>
//! <last loc> <width> <flags> <2nd-last ...>`); the follow's next `F 2 3` ran RebuildLegs(maps, true) and
//! GetLength(true) (its line's path: state, status, count, flags, first loc, m_length); `F 2 8` found no
//! points. Fed: the occupied cells (`[ai] o`: SetOccupied), the master's snake path (the template,
//! rebuilt as tests/follow_tick.rs does: AddSnakePoint per `o` line of the master, seeded from the first
//! F line that shows one point -- a plan whose template is not tracked is refused), the path's flags (the
//! F line's: the follow sets 0x20 with the template, 8 under m_75), the type PATH_DEFAULT and bias 1
//! (GetDefaultRouteType for a Navy SEAL outside state 8: the follow is state 9).
//! The planner is the scheduler's `ai_route_planner` task (10.5, st_core.cpp: after the entities' ticks
//! that move the SEALs, SetOccupied and AddSnakePoint): the occupied cells and the snake are taken at the
//! first frame start after the request (PLAN_OCC=pline: at the follower's next p line instead -- s17-meetC
//! seal 4's plan at frame 2726 parts that way, a cell occupied by then that was not at the plan).
//! PLAN_NEG=1: the diagonal's factor 1.4; PLAN_NEG=2: no cell occupied -- each must part.
//! Held (2026-11-22): every request of the eight records, 407 plans and their 407 rebuilds (count, last two
//! points, then state / status / flags / m_length; count and first point where the goal did not move: 13
//! not compared). NEG=1 parts on 2 plans in s29-meetC and s35-meet (the diagonal is rare after the
//! smoothing), NEG=2 on most plans of every record. Most plans are 3 points: middle points are seen only
//! through m_length.
//! SOCOM_PLAN_RECS (default the meets' C halves). Records missing fail unless SIM_ALLOW_SKIP=1.
use sim::aimap::{AiMaps, Loc};
use sim::aipath::{self, Path, Template, World};
use sim::{follow, snake};
use std::collections::{BTreeMap, HashSet};
use std::io::BufRead;

#[derive(Default, Debug)]
struct Tally {
    requests: usize,
    plans: usize,
    rebuilds: usize,
    same: BTreeMap<&'static str, usize>,
    diff: BTreeMap<&'static str, usize>,
    first: BTreeMap<&'static str, String>,
    refused: BTreeMap<String, usize>,
    /// plans whose answer differs with the occupied cells taken at the frame's start rather than the p line
    occ_timing_matters: usize,
    overlay_kept: usize,
    snake_parted: usize,
    snake_emptied: usize,
    snake_summed: usize,
    /// the plans by path type
    types: BTreeMap<u32, usize>,
    path_lens: BTreeMap<usize, usize>,
}

impl Tally {
    fn check(&mut self, k: &'static str, ok: bool, what: impl FnOnce() -> String) {
        if ok {
            *self.same.entry(k).or_default() += 1;
        } else {
            *self.diff.entry(k).or_default() += 1;
            let s = what();
            if std::env::var("PLAN_VERBOSE").is_ok() && self.diff[k] <= 8 {
                println!("{k}: {s}");
            }
            self.first.entry(k).or_insert(s);
        }
    }
    fn refuse(&mut self, e: impl Into<String>) {
        *self.refused.entry(e.into()).or_default() += 1;
    }
}

struct Pending {
    path: Path,
    master: u32,
    at: String,
    /// the occupied cells and the template at the first frame start after the request
    occ_frame: Option<HashSet<u32>>,
    tmpl_frame: Option<Result<Option<Template>, &'static str>>,
}

fn key(l: Loc) -> u32 {
    l.word()
}

fn run(dir: &str, maps: &AiMaps, c: &aipath::Consts, neg: u32) -> Option<Tally> {
    let r = gamez::runlog::open(format!("{dir}/run.log")).ok()?;
    let occ_at_frame = !std::env::var("PLAN_OCC").is_ok_and(|v| v == "pline");
    let mut t = Tally::default();
    let mut occ: HashSet<u32> = HashSet::new();
    let mut snakes: BTreeMap<u32, snake::Snake> = BTreeMap::new();
    let mut here: BTreeMap<u32, u32> = BTreeMap::new();
    // masters whose tracked snake parted from the lines (an AI master's InvalidateFollowParams: not traced)
    let mut dead: HashSet<u32> = HashSet::new();
    // each SEAL's IsNavySeal (the p line's bits & 2) and m_restrained (`rs`)
    let mut kind: BTreeMap<u32, (bool, Option<bool>)> = BTreeMap::new();
    let mut pending: BTreeMap<u32, Pending> = BTreeMap::new();
    // the follower's path after its plan, awaiting the F 2 x line
    let mut planned: BTreeMap<u32, (Path, u32, String)> = BTreeMap::new();
    let mut frame = 0usize;
    let tmpl = |snakes: &BTreeMap<u32, snake::Snake>, path: &Path, master: u32| -> Result<Option<Template>, &'static str> {
        if path.flags & 0x20 == 0 {
            return Ok(None);
        }
        snakes.get(&master).map(|s| Some(Template::from_snake(s))).ok_or("the master's snake not tracked (or parted from the F lines)")
    };
    for line in r.split(b'\n') {
        let Ok(line) = line else { break };
        let line = String::from_utf8_lossy(&line);
        if line.starts_with("[sim] F ") {
            frame += 1;
            for p in pending.values_mut() {
                if p.occ_frame.is_none() {
                    p.occ_frame = Some(occ.clone());
                    p.tmpl_frame = Some(tmpl(&snakes, &p.path, p.master));
                }
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("[ai] o ") {
            let o: Vec<&str> = rest.split_whitespace().collect();
            let (Some(id), Some(from), Some(to), Some(bit)) = (
                o.first().and_then(|x| x.parse::<u32>().ok()),
                o.get(1).and_then(|x| u32::from_str_radix(x, 16).ok()),
                o.get(2).and_then(|x| u32::from_str_radix(x, 16).ok()),
                o.get(3).and_then(|x| x.parse::<i32>().ok()),
            ) else {
                continue;
            };
            if bit == 1 {
                t.overlay_kept += 1;
            }
            if bit != 1 {
                occ.remove(&from);
            }
            if maps.map(to & 0x3f).and_then(|m| m.cell(Loc::from_word(to))).is_some() {
                occ.insert(to);
            }
            if let Some(s) = snakes.get_mut(&id) {
                let _ = s.add_point(maps, Loc::from_word(to), 5, 0);
            }
            continue;
        }
        let Some(rest) = line.strip_prefix("[ai] ") else { continue };
        let tk: Vec<&str> = rest.split_whitespace().collect();
        if tk.len() < 3 {
            continue;
        }
        let Ok(id) = tk[0].parse::<u32>() else { continue };
        if tk[1] == "p" || tk[1] == "g" {
            let Some(g) = sim::ai::group(&tk[2..]) else { continue };
            if tk[1] == "p"
                && let Some(mut p) = pending.remove(&id)
            {
                t.plans += 1;
                let (o, tm) = if occ_at_frame {
                    (p.occ_frame.clone().unwrap_or_else(|| occ.clone()), p.tmpl_frame.clone().unwrap_or_else(|| tmpl(&snakes, &p.path, p.master)))
                } else {
                    (occ.clone(), tmpl(&snakes, &p.path, p.master))
                };
                let tm = match tm {
                    Ok(tm) => tm,
                    Err(e) => {
                        t.refuse(e);
                        here.insert(id, g.here);
                        continue;
                    }
                };
                let none: HashSet<u32> = HashSet::new();
                let o2 = if neg == 2 { &none } else { &o };
                let occf = |l: Loc| o2.contains(&key(l));
                let w = World { maps, occupied: &occf };
                p.path.set_template(tm.clone());
                // the other timing's answer, for the count of plans it matters to
                let mut alt = p.path.clone();
                let ao = if occ_at_frame { occ.clone() } else { p.occ_frame.clone().unwrap_or_else(|| occ.clone()) };
                let aof = |l: Loc| ao.contains(&key(l));
                let wa = World { maps, occupied: &aof };
                match aipath::tick_planner(c, &w, &mut p.path) {
                    Err(e) => {
                        t.refuse(e);
                        here.insert(id, g.here);
                        continue;
                    }
                    Ok(()) => {}
                }
                if aipath::tick_planner(c, &wa, &mut alt).is_ok() && alt.points != p.path.points {
                    t.occ_timing_matters += 1;
                }
                if std::env::var("PLAN_DUMP").is_ok_and(|v| v == format!("{id}:{frame}")) {
                    println!("dump: flags {:x} template {:?}", p.path.flags, p.path.template.as_ref().map(|t| t.points.iter().map(|q| (q.loc.x, q.loc.y, q.width)).collect::<Vec<_>>()));
                    println!("dump: occupied {:?}", o.iter().map(|w| { let l = Loc::from_word(*w); (l.map, l.x, l.y) }).collect::<Vec<_>>());
                    if let Some(m) = maps.map(0) {
                        for yy in 284..289u32 {
                            println!("dump: y {yy}: {:?}", (140..150u32).map(|xx| m.cell(Loc { map: 0, x: xx, y: yy }).map(|c| (c & 0x1f, (c >> 7) & 3, (c >> 9) & 0x3ff))).collect::<Vec<_>>());
                        }
                    }
                    println!("dump: ours {:?}", p.path.points.iter().map(|q| (q.loc.x, q.loc.y, q.width, q.flags)).collect::<Vec<_>>());
                }
                *t.path_lens.entry(p.path.points.len()).or_default() += 1;
                let path = &p.path;
                let at = format!("{} -> frame {frame}", p.at);
                t.check("count", path.points.len() == g.path_len, || format!("{at}: count ours {} line {}", path.points.len(), g.path_len));
                let tail: Vec<(u32, u8, u8)> =
                    path.points.iter().rev().take(2).map(|q| (q.loc.word(), q.width as u8, q.flags as u8)).collect();
                t.check("tail", tail == g.path_tail, || format!("{at}: tail ours {tail:x?} line {:x?} (ours {:x?})", g.path_tail, path.points.iter().map(|q| q.loc.word()).collect::<Vec<_>>()));
                planned.insert(id, (p.path, p.master, at));
            }
            here.insert(id, g.here);
            kind.insert(id, (g.bits & 2 != 0, g.restrained));
            continue;
        }
        if tk[1] != "F" {
            continue;
        }
        let Some(f) = follow::parse_f(&tk[2..]) else { continue };
        // the master's snake: seeded as follow_tick does (the player's: set_update with the line's length,
        // the master's cell when the line shows one point)
        if let Some(sn) = f.snake
            && !snakes.contains_key(&f.master)
            && !dead.contains(&f.master)
        {
            let mut s = snake::Snake::default();
            let mut on = false;
            s.set_update(&mut on, true, sn.3);
            if sn.1 == 1 {
                let _ = s.add_point(maps, Loc::from_word(f.mloc), 5, 0);
            }
            snakes.insert(f.master, s);
        }
        // the tracked snake held to the line's (points, m_length); a template from one that parted is refused
        // an AI master's snake emptied (InvalidateFollowParams' SetSnakeLength(0) while it has no followers:
        // m_followers not traced) -- taken up again from the line's empty one
        // (CAiPath::Clear: the points dropped, m_length kept)
        if let Some(sn) = f.snake
            && sn.1 == 0
            && f.master != 2
            && let Some(s) = snakes.get_mut(&f.master)
            && !s.points.is_empty()
        {
            s.clear();
            t.snake_emptied += 1;
        }
        // the follow's Tick sums the master's snake afresh (seal_aifollow.cpp: m_snakePath.GetLength(true),
        // the start test) where AddSnakePoint keeps only the longest step: taken when the line shows it
        if let (Some(sn), Some(s)) = (f.snake, snakes.get_mut(&f.master))
            && s.points.len() as u32 == sn.1
            && s.length.to_bits() != sn.2.to_bits()
        {
            let mut k = s.clone();
            if k.get_length(true).to_bits() == sn.2.to_bits() {
                *s = k;
                t.snake_summed += 1;
            }
        }
        if let (Some(sn), Some(s)) = (f.snake, snakes.get(&f.master)) {
            let ok = (s.points.len() as u32, s.length.to_bits(), s.snake_len) == (sn.1, sn.2.to_bits(), sn.3);
            if !ok {
                if std::env::var("PLAN_VERBOSE").is_ok() {
                    println!("snake of {} parted at {dir} frame {frame}: ours {} {} {} line {:?}", f.master, s.points.len(), s.length, s.snake_len, sn);
                }
                t.snake_parted += 1;
                snakes.remove(&f.master);
                dead.insert(f.master);
            }
        }
        let at = format!("{dir} frame {frame} seal {id} F {} {}", f.step_in, f.step_out);
        if f.step_in == 2
            && let Some((mut path, master, pat)) = planned.remove(&id)
        {
            let (st, status, count, flags, first, len) = f.path;
            let Some(&h) = here.get(&id) else {
                t.refuse("no here before F 2");
                continue;
            };
            path.flags = flags; // the Tick's own flag changes (m_75's 8) are the follow's
            match f.step_out {
                3 => {
                    t.rebuilds += 1;
                    let tm = match tmpl(&snakes, &path, master) {
                        Ok(x) => x,
                        Err(e) => {
                            t.refuse(e);
                            continue;
                        }
                    };
                    path.set_template(tm);
                    let o2 = if neg == 2 { HashSet::new() } else { occ.clone() };
                    let occf = |l: Loc| o2.contains(&key(l));
                    let w = World { maps, occupied: &occf };
                    if let Err(e) = path.rebuild_legs(&w, true) {
                        t.refuse(e);
                        continue;
                    }
                    let hl = Loc::from_word(h);
                    let goal = Loc::from_word(f.goal_loc);
                    if hl.map == goal.map {
                        path.get_length(true);
                    }
                    let at = format!("{pat} -> {at}");
                    let extended = path.points.first().is_some_and(|q| q.loc.word() & !0x3f != f.goal_loc & !0x3f);
                    if extended {
                        t.refuse("F 2 3: the first point not the goal (ExtendPath may have run): count/first not compared");
                    } else {
                        t.check("rb_count", path.points.len() as u32 == count, || format!("{at}: count ours {} line {count}", path.points.len()));
                        t.check("rb_first", path.points.first().map_or(0, |q| q.loc.word()) == first, || {
                            format!("{at}: first ours {:x?} line {first:x}", path.points.first().map(|q| q.loc.word()))
                        });
                    }
                    t.check("rb_state", (path.state, path.status, path.flags) == (st, status, flags), || {
                        format!("{at}: state ours {} {} {:x} line {st} {status} {flags:x}", path.state, path.status, path.flags)
                    });
                    t.check("rb_length", path.length.to_bits() == len.to_bits(), || format!("{at}: m_length ours {} line {len}", path.length));
                }
                _ => {
                    t.check("nopoints_state", (path.state, path.points.len() as u32) == (st, count), || {
                        format!("{pat} -> {at}: ours {} {} line {st} {count}", path.state, path.points.len())
                    });
                }
            }
        }
        if f.step_in == 0 && f.step_out == 2 {
            t.requests += 1;
            let Some(&h) = here.get(&id) else {
                t.refuse("no p line before the request");
                continue;
            };
            let (st, _status, count, flags, _first, _len) = f.path;
            let mut path = Path { flags, ..Path::default() };
            let none: HashSet<u32> = HashSet::new();
            let occf = |l: Loc| none.contains(&key(l));
            let w = World { maps, occupied: &occf };
            let start = Loc::from_word(h);
            let goal = Loc::from_word(f.goal_loc);
            // SetRoute: the same cell only drops the route; else a walkable goal is planned to
            if start.x == goal.x && start.y == goal.y {
                t.refuse("SetRoute onto the SEAL's own cell");
                continue;
            }
            match aipath::register(c, &w, start, &[goal], &mut path) {
                Err(e) => {
                    t.refuse(e);
                    continue;
                }
                Ok(ok) => {
                    t.check("register", (ok, path.state, path.points.len() as u32) == (st == 1, st, count), || {
                        format!("{at}: ours ok {ok} state {} line {st} {count}", path.state)
                    });
                    if !ok || path.state != aipath::INQUEUE {
                        continue;
                    }
                }
            }
            // GetDefaultRouteType: a Navy SEAL outside state 8 the default (the follow is state 9); an enemy,
            // offline (data_0045A0C1 0), the restrained planner when m_restrained, else the basic one
            let ty = match kind.get(&id) {
                Some((true, _)) => aipath::PATH_DEFAULT,
                Some((false, Some(true))) => aipath::PATH_RESTRAINED,
                Some((false, Some(false))) => aipath::PATH_BASIC,
                _ => {
                    t.refuse("the SEAL's side or m_restrained not traced");
                    continue;
                }
            };
            *t.types.entry(ty).or_default() += 1;
            if path.set_path_type(ty) {
                path.type_bias = 1.0;
            }
            if path.path_type == aipath::PATH_STEALTH && start.x.abs_diff(goal.x) + start.y.abs_diff(goal.y) > 200 {
                path.type_bias = 0.0;
            }
            pending.insert(id, Pending { path, master: f.master, at, occ_frame: None, tmpl_frame: None });
        }
    }
    Some(t)
}

#[test]
fn plan_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_PLAN_RECS").unwrap_or_else(|_| {
        ["s17-meetC", "s19-meetC", "s21-meetC", "s27-hideC", "s29-meetC", "s34-refuseC", "s35-meet", "s36-holdC"]
            .map(|r| format!("{home}/.cache/socom-ai/{r}"))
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
    let mut c = aipath::Consts::new(&ovl.zsealetc).expect("the planners' tunings");
    println!("consts {c:?}");
    assert_eq!((c.type_bias0, c.basic_wet, c.basic_off_road), (1.0, 5.0, 1.5), "the planners' variables as the decomp names them");
    let neg = std::env::var("PLAN_NEG").ok().and_then(|v| v.parse().ok()).unwrap_or(0u32);
    if neg == 1 {
        c.diag = 1.4;
    }
    for m in maps.maps() {
        println!("map {} graph {} kind-4 regions {}", m.id, m.has_graph, m.regions.iter().filter(|r| r.kind == 4).count());
    }
    let mut bad = vec![];
    for dir in recs.split(':') {
        if !gamez::runlog::exists(format!("{dir}/run.log")) {
            assert!(std::env::var("SIM_ALLOW_SKIP").is_ok(), "{dir}: no run.log (SIM_ALLOW_SKIP=1 to skip)");
            println!("SKIP: {dir}");
            continue;
        }
        let t = run(dir, &maps, &c, neg).expect("the record");
        println!("{dir}: {t:#?}");
        if !t.diff.is_empty() {
            bad.push(dir.to_string());
        }
    }
    if neg == 0 {
        assert!(bad.is_empty(), "differ: {bad:?}");
    } else {
        assert!(!bad.is_empty(), "negative control {neg} did not part");
    }
}
