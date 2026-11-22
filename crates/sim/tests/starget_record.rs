//! Lane ai22: CAiSTarget (`sim::starget`) held to every TARGET push on a controller's own stack in the records
//! (`[ai] <id> P + 26 .. sub 0`): AttackTick pushes it (SensorPreTick), the AI's Tick then runs the stack.
//!
//! Per push, frame by frame from the push's own frame to its pop, the state is ours: its Tick or, with a sub-state
//! on its own stack, Virtual14; the stack's clock zeroed by the push and run by each frame's dT (the `[sim] F` line)
//! after a running tick. Checked:
//! - signal 0's mode: the AI's `t` line (after its Tick) in the push frame shows mode 4;
//! - the plan: ours asks one (step 0, not staying put, the point on the maps) exactly in the frames the record
//!   pushes `P + 24 .. sub 1` on the state's own stack;
//! - the pop: ours ends in the frame the record pops `P - 26 .. sub 0` before the AI's `t` line (its own Tick's
//!   pop); a pop after the `t` line (a PopAll / ClearAiState from outside: a death, a script's end) ends the
//!   comparison, counted apart.
//!
//! Fed: the target at the Tick (the last `tg` group before the AI's `t` line -- the `p`, `At`, `U` lines and the
//! writers' `Ta` results -- and the last `At` line's clock `ck`; records without At lines keep the push frame's), StayPut false and the point on the maps (the plan's push says
//! both: a StayPut AI or a point off the maps pushes none -- a plan where ours stays or none where ours asks parts),
//! the plan's push answered and its end (`P - 24 .. sub 1` alone in a frame: Finished) as the record has them, m_718
//! (not traced: 0 -- the AI under fire would go for the target again from step 2; a second plan parts).
//!
//! Controls (STARGET_NEG): 1 the plan's end in the target's pop frame read as Virtual14 popping a running plan
//! (the other reading of the same lines), 2 TargetGone never (the target taken valid and seen), 3 m_time 25 s.
use std::collections::BTreeMap;

use sim::starget::{STarget, Sub};

struct Fr {
    dt: f32,
    /// per AI: the lines in order
    ai: BTreeMap<u32, Vec<Vec<String>>>,
}

fn load(log: &str) -> Option<Vec<(u32, Fr)>> {
    if !gamez::runlog::exists(log) {
        return None;
    }
    let r = gamez::runlog::open(log).ok()?;
    let mut v: Vec<(u32, Fr)> = vec![];
    for l in std::io::BufRead::split(r, b'\n') {
        let l = l.ok()?;
        let l = String::from_utf8_lossy(&l);
        let l: &str = &l;
        if let Some(r) = l.strip_prefix("[sim] F ") {
            let t: Vec<&str> = r.split_whitespace().collect();
            let n = t.first().and_then(|x| x.parse().ok()).unwrap_or(0);
            let dt = t.get(2).and_then(|x| sim::record::hexf(x)).unwrap_or(0.0);
            v.push((n, Fr { dt, ai: BTreeMap::new() }));
        } else if let Some(r) = l.strip_prefix("[ai] ") {
            let mut w = r.split_whitespace();
            let (Some(id), Some(k)) = (w.next().and_then(|x| x.parse::<u32>().ok()), w.next()) else { continue };
            if !matches!(k, "P" | "t" | "At" | "p" | "U" | "Ta") {
                continue;
            }
            let Some((_, f)) = v.last_mut() else { continue };
            let mut t = vec![k.to_string()];
            t.extend(w.map(str::to_string));
            f.ai.entry(id).or_default().push(t);
        }
    }
    Some(v)
}

fn after<'a>(t: &'a [String], tag: &str) -> Option<&'a [String]> {
    t.iter().position(|w| w == tag).map(|i| &t[i + 1..])
}

/// (op, kind, sub)
fn p_line(t: &[String]) -> Option<(char, i32, u32)> {
    if t[0] != "P" {
        return None;
    }
    let sub = after(t, "sub")?.first()?.parse().ok()?;
    Some((t[1].chars().next()?, t[2].parse().ok()?, sub))
}

fn tg_of(t: &[String]) -> Option<(sim::target::Tg, Option<f32>)> {
    let g = after(t, "tg")?;
    let g: Vec<&str> = g.iter().map(String::as_str).collect();
    let ck = after(t, "ck").and_then(|c| c.first()).and_then(|x| sim::record::hexf(x));
    Some((sim::target::Tg::parse(&g)?, ck))
}

struct H {
    timer: f32,
    tg: sim::target::Tg,
    clock: f32,
    plan_asked: bool,
    plan_answer: bool,
}

impl sim::starget::Host for H {
    fn stack_timer(&self) -> f32 {
        self.timer
    }
    fn target_valid(&self) -> bool {
        self.tg.valid
    }
    fn target_held(&self) -> bool {
        self.tg.held()
    }
    fn since_sighting(&self) -> f32 {
        sim::target::time_since_last_sighting(self.clock, self.tg.time_lost_sight)
    }
    fn target_pos(&self) -> Option<[f32; 3]> {
        (self.tg.ent != 0).then_some(self.tg.pos)
    }
    fn stay_put(&mut self) -> Result<bool, String> {
        Ok(false)
    }
    fn on_maps(&mut self, _: [f32; 3]) -> Result<bool, String> {
        Ok(true)
    }
    fn m718(&self) -> Result<f32, String> {
        Ok(0.0)
    }
    fn push_plan(&mut self, _: bool, _: [f32; 3]) -> Result<bool, String> {
        self.plan_asked = true;
        Ok(self.plan_answer)
    }
    fn drop_alert(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn path_free(&mut self) -> Result<bool, String> {
        Err("step 1 (a plan's return) not met".into())
    }
}

#[derive(Default, Debug)]
struct Counts {
    pushes: usize,
    mode4: usize,
    frames: usize,
    plans: usize,
    plans_met: usize,
    pops: usize,
    pops_met: usize,
    outside: usize,
    covered: usize,
    parted: Vec<String>,
}

fn run(name: &str, frames: &[(u32, Fr)], c: &mut Counts) {
    let neg = std::env::var("STARGET_NEG").ok();
    let ids: std::collections::BTreeSet<u32> = frames.iter().flat_map(|(_, f)| f.ai.keys().copied()).collect();
    for id in ids {
        let mut i = 0;
        while i < frames.len() {
            let (n, f) = (&frames[i].0, &frames[i].1);
            let Some(ls) = f.ai.get(&id) else {
                i += 1;
                continue;
            };
            let Some(pi) = ls.iter().position(|t| p_line(t).is_some_and(|p| p == ('+', 26, 0))) else {
                i += 1;
                continue;
            };
            c.pushes += 1;
            let t_after = ls[pi..].iter().find(|t| t[0] == "t");
            if t_after.and_then(|t| t.get(2)).map(String::as_str) == Some("4") {
                c.mode4 += 1;
            } else {
                c.parted.push(format!("{name} ai {id} frame {n}: the t line after the push not mode 4: {:?}", t_after.map(|t| t.iter().take(4).collect::<Vec<_>>())));
            }
            let mut s = STarget::begin();
            if neg.as_deref() == Some("3") {
                s.time = 25.0;
            }
            let mut timer = 0.0f32;
            let mut sub_on = false;
            let mut covered = false;
            let mut tg = None;
            let mut clock: Option<f32> = None;
            let mut j = i;
            let mut first = true;
            'fr: while j < frames.len() {
                let (fnum, fr) = (&frames[j].0, &frames[j].1);
                let empty = vec![];
                let ls = fr.ai.get(&id).unwrap_or(&empty);
                let from = if first { pi + 1 } else { 0 };
                first = false;
                // the record's frame: the tick's place (the t line), the plan pushed / ended, the pop
                let ti = ls.iter().position(|t| t[0] == "t");
                let Some(ti) = ti else {
                    j += 1;
                    continue;
                };
                for t in &ls[..ti] {
                    if let Some((g, ck)) = tg_of(t) {
                        clock = ck.or(clock);
                        tg = Some(g);
                    }
                }
                let ps: Vec<(char, i32, u32)> = ls[from..ti].iter().filter_map(|t| p_line(t)).collect();
                let rec_plan = ps.contains(&('+', 24, 1));
                let rec_pop = ps.contains(&('-', 26, 0));
                // the plan's end: its own pop (`P - 24 .. sub 1`; with the target's pop after it in the frame the same
                // lines are the target's Virtual14 end popping a running plan -- both readings give ours the pop)
                let plan_end = ps.contains(&('-', 24, 1));
                // covered: another state pushed over the target on the controller's stack (signal 2: no tick until
                // it is back on top, signal 3); every push on that stack zeroes its clock
                let tops: Vec<i32> = ls[from..ti]
                    .iter()
                    .filter(|t| p_line(t).is_some_and(|p| p.2 == 0))
                    .filter_map(|t| after(t, "s").and_then(|k| k.first()).and_then(|x| x.parse().ok()))
                    .collect();
                if ls[from..ti].iter().any(|t| p_line(t).is_some_and(|p| p.0 == '+' && p.2 == 0)) {
                    timer = 0.0;
                }
                let was = covered;
                if let Some(&top) = tops.last()
                    && !(rec_pop && !was)
                {
                    covered = top != 26;
                }
                if was || covered {
                    // (back on top this frame: the covering state's pop ended the stack's tick -- no dT)
                    c.covered += 1;
                    if covered {
                        timer += fr.dt;
                    }
                    if rec_pop {
                        c.outside += 1;
                        break 'fr;
                    }
                    j += 1;
                    continue;
                }
                let outside = !rec_pop && ls[ti..].iter().any(|t| p_line(t).is_some_and(|p| p == ('-', 26, 0)));
                let (Some(g), ck) = (tg, clock) else {
                    c.parted.push(format!("{name} ai {id} frame {fnum}: no target line"));
                    break 'fr;
                };
                // (control 1: a plan's end in the target's pop frame read as the target's Virtual14 popping it)
                let v14 = neg.as_deref() == Some("1") && rec_pop;
                let sub = if sub_on { if plan_end && !v14 { Sub::Finished } else { Sub::Running } } else { Sub::None };
                if plan_end {
                    sub_on = false;
                }
                let mut h = H { timer, tg: g, clock: ck.unwrap_or(0.0), plan_asked: false, plan_answer: rec_plan };
                if neg.as_deref() == Some("2") {
                    // TargetGone never: the target taken valid and seen
                    h.tg.valid = true;
                    h.tg.flags |= 0x200;
                }
                c.frames += 1;
                let popped = match s.stack_tick(sub, fr.dt, &mut h) {
                    Ok(p) => p,
                    Err(e) => {
                        c.parted.push(format!("{name} ai {id} frame {fnum}: refused: {e}"));
                        break 'fr;
                    }
                };
                if h.plan_asked || rec_plan {
                    c.plans += 1;
                    if h.plan_asked == rec_plan {
                        c.plans_met += 1;
                        sub_on = rec_plan;
                    } else {
                        c.parted.push(format!("{name} ai {id} frame {fnum}: plan ours {} record {rec_plan}", h.plan_asked));
                        break 'fr;
                    }
                }
                if popped || rec_pop {
                    c.pops += 1;
                    if popped == rec_pop {
                        c.pops_met += 1;
                    } else {
                        c.parted.push(format!("{name} ai {id} frame {fnum}: pop ours {popped} record {rec_pop} (phase {} timer {timer} valid {} held {})", s.phase, g.valid, g.held()));
                    }
                    break 'fr;
                }
                if outside {
                    c.outside += 1;
                    break 'fr;
                }
                timer += fr.dt;
                j += 1;
            }
            i = j.max(i + 1);
        }
    }
}

#[test]
fn starget_record() {
    let home = std::env::var("HOME").unwrap();
    let recs = std::env::var("SOCOM_STARGET_RECS").unwrap_or_else(|_| {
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
        .map(|r| format!("{home}/.cache/{r}/run.log"))
        .join(":")
    });
    let mut c = Counts::default();
    let mut any = false;
    for r in recs.split(':') {
        let Some(frames) = load(r) else {
            eprintln!("{r}: not here");
            continue;
        };
        any = true;
        let before = (c.pushes, c.pops_met);
        run(r, &frames, &mut c);
        eprintln!("{r}: pushes {} pops met {}", c.pushes - before.0, c.pops_met - before.1);
    }
    if !any {
        eprintln!("no records: skipped");
        return;
    }
    for p in c.parted.iter().take(20) {
        eprintln!("parted: {p}");
    }
    eprintln!("{c:?}");
    let all = c.parted.is_empty() && c.pushes > 0 && c.mode4 == c.pushes && c.plans_met == c.plans && c.pops_met == c.pops;
    if std::env::var("STARGET_NEG").is_ok() {
        assert!(!all, "the control did not part");
    } else {
        assert!(all, "parted: {}", c.parted.len());
    }
}
