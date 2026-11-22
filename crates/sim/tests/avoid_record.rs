//! Lane ai12: AI_STATE_AVOID (`sim::avoid`: CAiSAvoid::Begin and Tick) held to every AVOID push in the meets: the
//! SEAL's m_velW, m_posW and node (its `a` line), the cause's (the L line's `w`), Begin's branch and its draw (the one
//! `[rand]` line after the push), then Tick frame by frame on the record's dT until the state answers done -- the
//! frame the record's stack pops it (`P - 3`). Negative control: the wait not drawn (the step-0 static's 0).
//! SOCOM_AVOID_RECS (':'-separated record directories).
use sim::avoid::{self, Avoid, BeginIn, Host};
use sim::aimap::Loc;

struct H<'a> {
    draws: Vec<i32>,
    asked: usize,
    /// (lane ai14) FindDetour's world: the AI maps, the SEAL's path as its p line has it (the last two points;
    /// the state the last F line's), the cause's m_mapLoc (its p line's `ml`); None refuses it by name
    detour: Option<(&'a sim::aimap::AiMaps, sim::aipath::Path)>,
    detour_err: &'static str,
    /// the path after FindDetour (held to the g line's points)
    after: Option<sim::aipath::Path>,
}

impl Host for H<'_> {
    fn rand(&mut self) -> i32 {
        self.asked += 1;
        self.draws.get(self.asked - 1).copied().unwrap_or(0)
    }
    fn location(&self, _p: [f32; 3]) -> Option<Loc> {
        None
    }
    fn can_travel_line(&self, _: Loc, _: Loc) -> Result<bool, &'static str> {
        Err("CanTravelLine (the maps not loaded here)")
    }
    fn find_detour(&mut self, mine: Loc, pos: [f32; 3], theirs: Loc) -> Result<bool, &'static str> {
        let Some((maps, path)) = self.detour.as_ref() else { return Err(self.detour_err) };
        let mut path = path.clone();
        let r = path.find_detour(maps, mine, pos, theirs, 3)?;
        self.after = Some(path);
        Ok(r)
    }
    fn set_goal_pos(&mut self, _: i32, _: [f32; 3], _: f32) {}
    fn set_goal_dir(&mut self, _: i32, _: [f32; 3]) {}
    fn set_ai_mode(&mut self, _: i32) {}
    fn clear_goal(&mut self, _: i32) {}
    fn free_cell(&mut self, _: [f32; 3]) -> Result<Option<Loc>, &'static str> {
        Err("func_00559580 (the maps not loaded here)")
    }
    fn set_goal_cell(&mut self, _: i32, _: Loc, _: f32) {}
}

fn hexf(s: &str) -> Option<f32> {
    sim::record::hexf(s)
}

fn f3(t: &[&str], key: &str) -> Option<[f32; 3]> {
    let i = t.iter().position(|x| *x == key)?;
    Some([hexf(t.get(i + 1)?)?, hexf(t.get(i + 2)?)?, hexf(t.get(i + 3)?)?])
}

/// One push: its frame, the SEAL, the draws after it, the pop's frame.
#[derive(Default, Debug)]
struct Push {
    frame: usize,
    id: u32,
    draw: Option<i32>,
    pop: Option<usize>,
    a: Option<([f32; 3], [f32; 3], [f32; 4])>,
}

#[test]
fn avoid_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_AVOID_RECS").unwrap_or_else(|_| {
        ["s17-meetC", "s19-meetC", "s21-meetC", "s29-meetC", "s34-refuseC", "s37-meet"].map(|r| format!("{home}/.cache/socom-ai/{r}")).join(":")
    });
    let (mut n, mut same, mut neg, mut refused) = (0, 0, 0, 0);
    // (lane ai14) the AI maps for CAiPath::FindDetour
    let maps = oracle::disc().map(|disc| {
        let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
        let mut files = gamez::files::Files::new(disc);
        files.mount(Some(&game)).expect("the package");
        let mut d2 = oracle::disc().unwrap();
        let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
        sim::aimap::AiMaps::load(&mut files, "m51", &ovl.zsealetc).expect("aimaps.mps")
    });
    let (mut detours, mut detour_points, mut detour_neg) = (0, 0, 0);
    // the pushes held whose Begin drew its wait (the no-draw control bites only there)
    let mut drawn = 0usize;
    let mut branches: std::collections::BTreeMap<String, usize> = Default::default();
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            assert!(std::env::var("SIM_ALLOW_SKIP").is_ok(), "{dir}: no run.log (SIM_ALLOW_SKIP=1 to skip)");
            println!("SKIP: {dir}");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        // the pushes, in order: the draw right after, the SEAL's a line that frame, the pop
        let mut pushes: Vec<Push> = vec![];
        let mut frame = 0usize;
        let mut want_draw: Option<usize> = None;
        for l in log.lines() {
            if let Some(r) = l.strip_prefix("[sim] F ") {
                frame = r.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(frame);
                continue;
            }
            if let Some(r) = l.strip_prefix("[rand] ") {
                if let Some(i) = want_draw.take() {
                    pushes[i].draw = r.split_whitespace().nth(1).and_then(|x| x.parse().ok());
                }
                continue;
            }
            let Some(r) = l.strip_prefix("[ai] ") else { continue };
            let t: Vec<&str> = r.split_whitespace().collect();
            let Some(id) = t.first().and_then(|x| x.parse::<u32>().ok()) else { continue };
            match (t.get(1), t.get(2), t.get(3)) {
                (Some(&"P"), Some(&"+"), Some(&"3")) => {
                    pushes.push(Push { frame, id, ..Default::default() });
                    want_draw = Some(pushes.len() - 1);
                }
                (Some(&"P"), Some(&"-"), Some(&"3")) => {
                    if let Some(p) = pushes.iter_mut().rev().find(|p| p.id == id && p.pop.is_none()) {
                        p.pop = Some(frame);
                    }
                }
                (Some(&"a"), ..) => {
                    if let Some(p) = pushes.iter_mut().rev().find(|p| p.id == id && p.frame == frame && p.a.is_none())
                        && let (Some(pos), Some(vel), Some(qi)) = (f3(&t, "pos"), f3(&t, "velW"), t.iter().position(|x| *x == "quat"))
                        && let Some(q) = (|| Some([hexf(t.get(qi + 1)?)?, hexf(t.get(qi + 2)?)?, hexf(t.get(qi + 3)?)?, hexf(t.get(qi + 4)?)?]))()
                    {
                        p.a = Some((pos, vel, q));
                    }
                }
                _ => {}
            }
        }
        let rec = sim::ai::parse(&log);
        let by_n: std::collections::BTreeMap<usize, &sim::ai::Frame> = rec.frames.iter().map(|f| (f.n, f)).collect();
        for p in &pushes {
            n += 1;
            let f0 = by_n.get(&p.frame).copied();
            let l = f0.and_then(|f| f.seals.get(&p.id)).and_then(|s| s.ticks.last());
            let (Some(l), Some((pos, sv, q)), Some(pop)) = (l, p.a, p.pop) else {
                println!("{dir}: push at {} by {}: the inputs not all recorded ({:?})", p.frame, p.id, p);
                refused += 1;
                continue;
            };
            let Some(w) = l.who else {
                refused += 1;
                continue;
            };
            let mut m = [0.0f32; 16];
            gamez::chars::quat_to_matrix(&q, &mut m);
            // (lane ai14) FindDetour's inputs (mode 3): the SEAL's m_mapLocValid and path (its p line this frame, the
            // path's state the last F line's before it, its point count the same), the cause's m_mapLoc (its p line's
            // `ml` this frame: the cause an AI)
            let sf = f0.and_then(|f| f.seals.get(&p.id));
            let pl = sf.and_then(|s| s.p.as_ref());
            let st = rec.frames.iter().rev().filter(|f| f.n < p.frame).find_map(|f| f.seals.get(&p.id)?.follow.as_ref()).map(|x| x.path);
            let theirs = f0.and_then(|f| f.seals.get(&w.id)).and_then(|s| s.p.as_ref()).and_then(|g| g.col).map(|c| Loc::from_word(c.2));
            let mut detour_err = "CAiPath::FindDetour: the AI maps not loaded (no disc)";
            let mut detour = None;
            let mut theirs_loc = None;
            if let (Some(maps), Some(pl), Some(st), Some(th)) = (maps.as_ref(), pl, st, theirs) {
                if st.2 as usize != pl.path_len {
                    detour_err = "CAiPath::FindDetour: the path's points changed since its state was traced";
                } else {
                    let mut path = sim::aipath::Path { state: st.0, ..Default::default() };
                    let fill = Loc::from_word(0);
                    path.points = (0..pl.path_len).map(|_| sim::snake::Point { loc: fill, width: 0, flags: 0 }).collect();
                    for (k, &(lw, wd, fl)) in pl.path_tail.iter().enumerate() {
                        let i = pl.path_len - 1 - k;
                        path.points[i] = sim::snake::Point { loc: Loc::from_word(lw), width: wd as _, flags: fl as _ };
                    }
                    // (a pop past the two points traced would read an untraced one)
                    detour = Some((maps, path));
                    theirs_loc = Some(th);
                }
            } else if pl.is_some() && theirs.is_none() {
                detour_err = "CAiPath::FindDetour: the cause's m_mapLoc not traced (the player, or no p line)";
            }
            let bi = BeginIn {
                other: w.id,
                sv,
                pos,
                row2: [m[8], m[9], m[10]],
                ov: w.vel,
                opos: w.pos,
                mode: 6,
                follow: Some((l.follow_mode == 4, l.follow_mode == 3)),
                path_points: true,
                mine: pl.map(|g| Loc::from_word(g.here)),
                theirs: theirs_loc,
                ..Default::default()
            };
            // the pops each way: the record's draws, and the control's (none drawn: a zero wait)
            let after: std::cell::RefCell<Option<sim::aipath::Path>> = Default::default();
            let run = |draws: Vec<i32>| -> Result<(usize, Avoid, usize), &'static str> {
                let mut h = H { draws, asked: 0, detour: detour.clone(), detour_err, after: None };
                let mut s = Avoid::begin(&bi, &mut h)?;
                let asked = h.asked;
                if after.borrow().is_none() {
                    *after.borrow_mut() = h.after.take();
                }
                s.active = true;
                let mut fr = p.frame;
                loop {
                    let dt = by_n.get(&fr).map(|f| f.dt).ok_or("a frame missing")?;
                    if s.tick(&mut h, true, Some(false), true, 0, dt)? {
                        return Ok((fr, s, asked));
                    }
                    fr += 1;
                    if fr > p.frame + 2000 {
                        return Err("no end");
                    }
                }
            };
            match run(p.draw.into_iter().collect()) {
                Ok((fr, s, asked)) => {
                    let b = format!("phase {} asked {asked}", if s.phase == avoid::STEP_4 { "4" } else { "other" });
                    *branches.entry(b).or_default() += 1;
                    // (lane ai14) FindDetour's found detour waits 0.5 s, nothing drawn
                    let detoured = asked == 0 && after.borrow().as_ref().is_some_and(|a| detour.as_ref().is_some_and(|(_, b)| a.points.len() != b.points.len()));
                    if fr == pop && (asked == 1 || detoured) {
                        same += 1;
                        drawn += (asked == 1) as usize;
                    } else {
                        println!("{dir}: push at {} by {}: popped at {fr}, the record's {pop} (draws asked {asked}, {s:?})", p.frame, p.id);
                    }
                }
                Err(e) => {
                    refused += 1;
                    println!("{dir}: push at {} by {}: refused: {e} (FollowMode {})", p.frame, p.id, l.follow_mode);
                }
            }
            if let Ok((fr, ..)) = run(vec![0]) {
                if fr != pop {
                    neg += 1;
                }
            }
            // (lane ai14) FindDetour's path held to the SEAL's g line (the path after the frame's controller): its
            // count and its last two points; control: the path left as it was (no detour put in)
            if let (Some(a), Some(g)) = (after.borrow().as_ref(), sf.and_then(|s| s.g.as_ref())) {
                detours += 1;
                let tail: Vec<u32> = a.points.iter().rev().take(2).map(|x| x.loc.word()).collect();
                let theirs_tail: Vec<u32> = g.path_tail.iter().map(|x| x.0).collect();
                if a.points.len() == g.path_len && tail == theirs_tail {
                    detour_points += 1;
                } else {
                    println!("{dir}: push at {} by {}: FindDetour's path {} points {:x?}, the g line's {} {:x?}", p.frame, p.id, a.points.len(), tail, g.path_len, theirs_tail);
                }
                if let Some((_, before)) = detour.as_ref()
                    && before.points.len() != g.path_len
                {
                    detour_neg += 1;
                }
            }
        }
    }
    println!("AVOID pushes {n}: the pop's frame {same}/{n}, refused {refused}; branches {branches:?}; negative control (no wait drawn) differs on {neg}");
    println!("FindDetour (lane ai14): {detours} asked, the path after {detour_points}/{detours} as the g line's; negative control (the path untouched) differs on {detour_neg}");
    assert_eq!(detours, detour_points, "FindDetour's path differs");
    assert_eq!(detour_neg, detours, "FindDetour's negative control rejected nothing");
    assert!(n > 0, "no AVOID push in the records");
    assert_eq!(same + refused, n, "an AVOID's pop differs");
    assert_eq!(neg, drawn, "the negative control rejected nothing");
}
