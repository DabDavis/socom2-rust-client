//! Lane ai12: AI_STATE_AVOID (`sim::avoid`: CAiSAvoid::Begin and Tick) held to every AVOID push in the meets: the
//! SEAL's m_velW, m_posW and node (its `a` line), the cause's (the L line's `w`), Begin's branch and its draw (the one
//! `[rand]` line after the push), then Tick frame by frame on the record's dT until the state answers done -- the
//! frame the record's stack pops it (`P - 3`). Negative control: the wait not drawn (the step-0 static's 0).
//! SOCOM_AVOID_RECS (':'-separated record directories).
use sim::avoid::{self, Avoid, BeginIn, Host};
use sim::aimap::Loc;

struct H {
    draws: Vec<i32>,
    asked: usize,
}

impl Host for H {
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
    fn find_detour(&mut self, _: Loc, _: [f32; 3], _: Loc) -> Result<bool, &'static str> {
        Err("CAiPath::FindDetour (not written)")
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
            let bi = BeginIn { other: w.id, sv, pos, row2: [m[8], m[9], m[10]], ov: w.vel, opos: w.pos, mode: 6, follow: Some((l.follow_mode == 4, l.follow_mode == 3)), path_points: true, ..Default::default() };
            // the pops each way: the record's draws, and the control's (none drawn: a zero wait)
            let run = |draws: Vec<i32>| -> Result<(usize, Avoid, usize), &'static str> {
                let mut h = H { draws, asked: 0 };
                let mut s = Avoid::begin(&bi, &mut h)?;
                let asked = h.asked;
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
                    if fr == pop && asked == 1 {
                        same += 1;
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
        }
    }
    println!("AVOID pushes {n}: the pop's frame {same}/{n}, refused {refused}; branches {branches:?}; negative control (no wait drawn) differs on {neg}");
    assert!(n > 0, "no AVOID push in the records");
    assert_eq!(same + refused, n, "an AVOID's pop differs");
    assert_eq!(neg, same, "the negative control rejected nothing");
}
