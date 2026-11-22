//! Lane ai15: the shot-at state ([`sim::shotat`]: CAiSShotAt's signals, Tick and sub-step under the stack's frame)
//! held to the cb-shoot records (socom-port branch combat; PLAT_AI_TRACE=1 / PLAT_RAND_TRACE=1). Every push of
//! AI_STATE_SHOTAT (19) on an AI's own stack (`[ai] <id> P + 19 .. sub 0`) is run from there, tick by tick while it
//! is on top, at each frame's `L` line (func_00556370, PreTick's, just before StateTick):
//! - signal 0's wait from the draw after the push (`Random(0.05, 0.2)`), its order anim under the general alert
//!   (a `J` line in the push's frame), the stance from the last phase line;
//! - step 0's SetAiMode(4): the next `p` line's mode;
//! - step 2's frame: the record's `B 72` (PlayAiSound inside the reaction, its `nd` draws taken as the host's) and
//!   `l P 6` (SetLookPosW(6) at m_5c) in the same frame as ours, the reaction's draw at its caller;
//! - the sub-state (the hide plan, `P + 24 .. sub 1`) pushed when step 2 runs and the point is on the maps (fed:
//!   the record's push), its end seen from the record (`P - 24 .. sub 1` in the frame: Finished), and Virtual14
//!   between on the L line's level after (m_stamp.m_8, the controller's 0x32C);
//! - the pop's frame (`P - 19`), signal 1's draw (`Random(0.25, 0.25)`) and ClearLook(6) (`l X 6`).
//! Fed: m_5c (CSealCtrlAi::Tick's m_724: the shooter's GetTargetPosW, not traced -- taken from the `l P 6` line),
//! whether the point is on the maps (the plan's push), step 4's search (func_00559580 on the maps and the
//! cells: not run here -- a push that reaches it is refused by name), m_26c (no writer of 4 offline: 0 / a Navy
//! SEAL's 1-3), the alertness from the phase line, func_00584B00's answer only below 30 (its speed test; the rest
//! refused). Controls: SHOTAT_NEG=1 the wait not drawn (its minimum), SHOTAT_NEG=2 the wait from the draw after the
//! push's P line (CSealCtrlAi::Tick's PlayAiSound(13) chance, the reading this test first took) -- each must part.
//! SOCOM_SHOTAT_RECS (default cb-shoot-1/2/3). Records missing fail unless SIM_ALLOW_SKIP=1.
mod common;
use sim::shotat::{Host, ShotAt, Sub};
use std::io::BufRead;

fn recs() -> String {
    let h = std::env::var("HOME").unwrap();
    std::env::var("SOCOM_SHOTAT_RECS")
        .unwrap_or_else(|_| (1..=3).map(|i| format!("{h}/.cache/socom-combat/cb-shoot-{i}")).collect::<Vec<_>>().join(":"))
}

/// One kept line: the frame it is in, and its words after the tag.
struct Line {
    frame: u32,
    kind: u8, // b'F' frame, b'r' rand, b'a' ai
    id: u32,
    t: Vec<String>,
}

fn load(log: &str) -> Vec<Line> {
    let r = gamez::runlog::open(log).expect("the record");
    let mut v = vec![];
    let mut frame = 0u32;
    for l in r.split(b'\n') {
        let l = l.unwrap();
        let s = String::from_utf8_lossy(&l);
        if let Some(rest) = s.strip_prefix("[sim] F ") {
            frame = rest.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(frame);
            v.push(Line { frame, kind: b'F', id: 0, t: rest.split_whitespace().map(str::to_string).collect() });
        } else if let Some(rest) = s.strip_prefix("[rand] ") {
            v.push(Line { frame, kind: b'r', id: 0, t: rest.split_whitespace().map(str::to_string).collect() });
        } else if let Some(rest) = s.strip_prefix("[ai] ") {
            let mut w = rest.split_whitespace();
            let (Some(id), Some(k)) = (w.next().and_then(|x| x.parse().ok()), w.next()) else { continue };
            if matches!(k, "P" | "p" | "L" | "B" | "l" | "J" | "a" | "b" | "c" | "d" | "e") {
                let mut t = vec![k.to_string()];
                t.extend(w.map(str::to_string));
                v.push(Line { frame, kind: b'a', id, t });
            }
        }
    }
    v
}

fn after<'a>(t: &'a [String], tag: &str) -> Option<&'a [String]> {
    t.iter().position(|w| w == tag).map(|i| &t[i + 1..])
}

/// A P line: (op, kind, sub depth, the stack's kinds).
fn p_line(t: &[String]) -> Option<(String, i32, usize, Vec<i32>)> {
    if t[0] != "P" {
        return None;
    }
    let sub = after(t, "sub")?.first()?.parse().ok()?;
    let s: Vec<i32> = after(t, "s")?.iter().filter_map(|x| x.parse().ok()).collect();
    Some((t[1].clone(), t[2].parse().ok()?, sub, s))
}

/// The record build's callers of the state's draws (cb-shoot-1/2/3 are one build): 820e1b4 the Rfloat's out-of-line
/// copy (signal 0's Random(0.05, 0.2) -- drawn inside the push, BEFORE its P line -- and signal 1's Random(0.25,
/// 0.25)), 8206903 func_00609190's chance. (8437834, after the push's P line, is CSealCtrlAi::Tick's
/// CSealCtrl::PlayAiSound(13, 0.15): the base's, unwrapped -- no B line.) The stream is the mission's (other AIs and the renderer
/// draw between): a draw is taken at its call site, the next one from the cursor.
const CALLERS: [&str; 2] = ["820e1b4", "8206903"];

struct RecHost<'a> {
    lines: &'a [Line],
    id: u32,
    /// the draws' cursor (an index into lines)
    cur: usize,
    /// the frame's end (exclusive)
    end: usize,
    timer: f32,
    stance: i32,
    aware: u8,
    bits: u32,
    /// m_velM at the last body phase line (a-e)
    vel_m: Option<[f32; 3]>,
    /// the point (m_5c), fed from the l P 6 line
    plan_pushed: bool,
    log: Vec<String>,
    refused: Option<String>,
    sounds: Vec<i32>,
    looks: Vec<(u8, [f32; 3])>,
    cleared: Vec<u8>,
    modes: Vec<u8>,
    sprays: Vec<f32>,
    /// the control: the next draw whatever its caller, once
    any_once: bool,
}

impl RecHost<'_> {
    /// The next draw from `cur` within the frame (the stream is the mission's: other AIs and the renderer draw
    /// too; ours are the next ones at the cursor).
    fn draw(&mut self) -> i32 {
        while self.cur < self.end {
            let l = &self.lines[self.cur];
            self.cur += 1;
            if l.kind == b'r' && (CALLERS.contains(&l.t[0].as_str()) || std::mem::take(&mut self.any_once)) {
                self.log.push(l.t[0].clone());
                return l.t[1].parse().unwrap();
            }
        }
        self.refused.get_or_insert("the state's draw not in the frame".into());
        0
    }
}

impl Host for RecHost<'_> {
    fn rand(&mut self) -> i32 {
        self.draw()
    }
    fn stack_timer(&self) -> f32 {
        self.timer
    }
    fn stance(&self) -> i32 {
        self.stance
    }
    fn aware(&self) -> u8 {
        self.aware
    }
    fn m26c(&self) -> u8 {
        0
    }
    fn fleeing(&self) -> bool {
        self.bits & 0x80 != 0
    }
    fn underfire(&self) -> f32 {
        // read only in step 6, past step 4 (refused here)
        0.0
    }
    fn underfire_move(&self) -> f32 {
        0.0
    }
    fn has_goal(&self) -> bool {
        false
    }
    fn seal_pos(&self) -> [f32; 3] {
        [0.0; 3]
    }
    fn order_anim(&mut self) -> Result<(), String> {
        // func_00571010's draws none; its J line in the frame
        self.log.push("J".into());
        Ok(())
    }
    fn play_ai_sound(&mut self, sound: i32, _chance: f32, _event: i32) -> Result<(), String> {
        // the B line inside: its own draws (nd) before it
        let b = (self.cur..self.end)
            .find(|&i| {
                let l = &self.lines[i];
                l.kind == b'a' && l.id == self.id && l.t[0] == "B"
            })
            .ok_or_else(|| format!("PlayAiSound({sound}): no B line in the frame"))?;
        let t = &self.lines[b].t;
        if t[1] != sound.to_string() {
            return Err(format!("PlayAiSound({sound}): the B line's sound {}", t[1]));
        }
        // its draws (nd) are its own, between the chance and the B line: the cursor goes past it
        self.cur = b + 1;
        self.sounds.push(sound);
        Ok(())
    }
    fn dive_may(&mut self) -> Result<bool, String> {
        // func_00584B00's tests are all refusals: its speed test alone is computed (m_velM from the SEAL's last
        // phase line); a SEAL moving at 30 or more needs the rest (the blend, the water, func_00589900)
        match self.vel_m {
            Some(v) if v[0] * v[0] + v[1] * v[1] + v[2] * v[2] < 900.0 => Ok(false),
            Some(_) => Err("func_00584B00: moving at 30 or more (its blend, water and func_00589900 tests not fed)".into()),
            None => Err("func_00584B00: no phase line for m_velM".into()),
        }
    }
    fn dive(&mut self) -> Result<(), String> {
        Err("func_0057E540 (the dive) not run here".into())
    }
    fn set_spray_timer(&mut self, t: f32) -> Result<(), String> {
        // SetSprayTimer (seal_ai.cpp 0x565AE0): AttackTick's spray -- its own lane's (sim::airand); noted
        self.sprays.push(t);
        Ok(())
    }
    fn set_ai_aware(&mut self, _a: u8, _p: Option<[f32; 3]>, _t: f32) -> Result<(), String> {
        Ok(())
    }
    fn set_look_pos(&mut self, mode: u8, pos: [f32; 3]) -> Result<bool, String> {
        self.looks.push((mode, pos));
        // the l P line's answer (r <taken>)
        let l = (self.cur..self.end)
            .map(|i| &self.lines[i])
            .find(|l| l.kind == b'a' && l.id == self.id && l.t[0] == "l" && l.t[1] == "P" && l.t[2] == mode.to_string())
            .ok_or("SetLookPosW: no l P line")?;
        Ok(after(&l.t, "r").and_then(|x| x.first()).is_some_and(|x| x == "1"))
    }
    fn look_flags_timer(&mut self, _s: u32, _m: u8, _t: f32) -> Result<(), String> {
        Ok(())
    }
    fn clear_look(&mut self, mode: u8) -> Result<(), String> {
        self.cleared.push(mode);
        Ok(())
    }
    fn speed(&mut self, _t: f32) -> Result<(), String> {
        Ok(())
    }
    fn change_stance_delayed(&mut self, _f: i32, _t: i32, _d: f32) -> Result<(), String> {
        Ok(())
    }
    fn set_stance_delayed(&mut self, _s: i32, _d: f32) -> Result<(), String> {
        Ok(())
    }
    fn on_maps(&mut self, _pos: [f32; 3]) -> Result<bool, String> {
        // fed: the record's hide plan pushed in the frame
        let pushed = (self.cur..self.end).map(|i| &self.lines[i]).any(|l| {
            l.kind == b'a' && l.id == self.id && p_line(&l.t).is_some_and(|(op, k, sub, _)| op == "+" && k == 24 && sub == 1)
        });
        Ok(pushed)
    }
    fn push_hide_plan(&mut self, _pos: [f32; 3]) -> Result<(), String> {
        self.plan_pushed = true;
        Ok(())
    }
    fn step_away(&mut self, _dir: [f32; 3]) -> Result<Option<[f32; 3]>, String> {
        Err("step 4: func_00559580's step from the shot (the AI maps and the SEAL's cell: not fed)".into())
    }
    fn set_goal_pos(&mut self, _ty: u8, _p: [f32; 3], _tol: f32) -> Result<bool, String> {
        Err("SetGoalPos not fed".into())
    }
    fn set_goal_dir(&mut self, _ty: u8, _d: [f32; 3], _f: bool) -> Result<(), String> {
        Ok(())
    }
    fn set_ai_mode(&mut self, mode: u8) -> Result<(), String> {
        self.modes.push(mode);
        Ok(())
    }
    fn set_ai_bit2(&mut self, _on: bool) -> Result<(), String> {
        Ok(())
    }
}

#[derive(Default, Debug)]
struct Tally {
    pushes: usize,
    held: usize,
    held_to_refusal: usize,
    outside: Vec<String>,
    refused: Vec<String>,
    parted: Vec<String>,
    step2_same: usize,
    pop_same: usize,
    plans: usize,
    draws_same: usize,
}

fn run(lines: &[Line], neg: u32, ta: &mut Tally, name: &str) {
    // frame boundaries: the index of each frame's F line
    let mut frame_end = vec![lines.len(); lines.len()];
    let mut next = lines.len();
    for i in (0..lines.len()).rev() {
        frame_end[i] = next;
        if lines[i].kind == b'F' {
            next = i;
        }
    }
    let mut last_p: std::collections::HashMap<u32, (i32, u8, u32, u8)> = Default::default();
    for (i, l) in lines.iter().enumerate() {
        if l.kind != b'a' {
            continue;
        }
        if l.t[0] == "p" {
            let stn = after(&l.t, "stn").and_then(|x| x.first()?.parse().ok()).unwrap_or(-9);
            let aw = after(&l.t, "aw").and_then(|x| sim::record::hexf(x.first()?)).unwrap_or(0.0);
            let bits = after(&l.t, "bits").and_then(|x| u32::from_str_radix(x.first()?, 16).ok()).unwrap_or(0);
            let mode = after(&l.t, "mode").and_then(|x| x.first()?.parse().ok()).unwrap_or(255);
            last_p.insert(l.id, (stn, sim::aware::band(aw), bits, mode));
            continue;
        }
        let Some((op, kind, sub, _)) = p_line(&l.t) else { continue };
        if !(op == "+" && kind == 19 && sub == 0) {
            continue;
        }
        ta.pushes += 1;
        let id = l.id;
        let push_frame = l.frame;
        let (stance, aware, bits, _) = last_p.get(&id).copied().unwrap_or((-9, 0, 0, 0));
        // the point: the first l P 6 of this SEAL after the push
        let point = lines[i..].iter().find(|x| x.kind == b'a' && x.id == id && x.t[0] == "l" && x.t[1] == "P" && x.t[2] == "6").map(|x| {
            [3, 4, 5].map(|k| sim::record::hexf(&x.t[k]).unwrap())
        });
        let mut h = RecHost {
            lines,
            id,
            // signal 0 runs inside the push: its draw is the last of the Rfloat's before the P line
            cur: if neg == 2 {
                i + 1
            } else {
                let fs = (0..i).rev().find(|&k| lines[k].kind == b'F').unwrap_or(0);
                (fs..i).rev().find(|&k| lines[k].kind == b'r' && lines[k].t[0] == CALLERS[0]).unwrap_or(i + 1)
            },
            end: frame_end[i],
            timer: 0.0,
            stance,
            aware,
            bits,
            vel_m: None,
            plan_pushed: false,
            log: vec![],
            refused: None,
            sounds: vec![],
            looks: vec![],
            cleared: vec![],
            modes: vec![],
            sprays: vec![],
            any_once: neg == 2,
        };
        let mut s = match ShotAt::begin(point.unwrap_or([0.0; 3]), &mut h) {
            Ok(s) => s,
            Err(e) => {
                ta.refused.push(format!("{name} {id}@{push_frame}: begin: {e}"));
                continue;
            }
        };
        if neg == 1 {
            s.time = 0.05;
        }
        let begin_caller = h.log.first().cloned();
        // walk the frames after the push: the record's step-2 frame and pop frame for this push
        let rec_step2 = lines[i..].iter().find(|x| x.kind == b'a' && x.id == id && x.t[0] == "B" && x.t[1] == "72").map(|x| x.frame);
        let rec_pop = lines[i + 1..]
            .iter()
            .find(|x| x.kind == b'a' && x.id == id && p_line(&x.t).is_some_and(|(op, k, sub, _)| sub == 0 && (op == "-" && k == 19)))
            .map(|x| x.frame);
        let mut top19 = true;
        let mut plan_on = false;
        let mut our_step2 = None;
        let mut our_pop = None;
        let mut why: Option<String> = None;
        let mut outside: Option<(u32, u32)> = None;
        let mut j = i + 1;
        while j < lines.len() {
            let x = &lines[j];
            if x.kind == b'a' && x.id == id {
                if matches!(x.t[0].as_str(), "a" | "b" | "c" | "d" | "e") {
                    h.vel_m = after(&x.t, "velM").and_then(|v| Some([0, 1, 2].map(|k| sim::record::hexf(&v[k]).unwrap())));
                }
                if let Some((op, k, sub, st)) = p_line(&x.t) {
                    if sub == 0 && op == "-" && k == 19 {
                        if our_pop.is_none() {
                            // popped from outside (a death's PopAll, StateTick's PopTo past the kept target's range, a
                            // push's pop): signal 1 runs all the same -- its draw before the record's P line
                            let fs = (i..j).rev().find(|&k| lines[k].kind == b'F').unwrap_or(i);
                            h.cur = fs;
                            h.end = j;
                            match s.end(&mut h) {
                                Ok(()) if h.refused.is_none() => outside = Some((x.frame, s.phase)),
                                Ok(()) => {}
                                Err(e) => {
                                    h.refused.get_or_insert(e);
                                }
                            }
                        }
                        break;
                    }
                    if sub == 0 {
                        top19 = st.first() == Some(&19);
                    }
                }
                if x.t[0] == "L" && top19 && our_pop.is_none() {
                    let stamp = sim::tick::parse_l(&x.t.iter().map(String::as_str).collect::<Vec<_>>()).map(|t| t.after.level).unwrap_or(0);
                    let stamp = if neg == 2 { 0 } else { stamp };
                    let fe = frame_end[j];
                    let fin = plan_on
                        && lines[j..fe].iter().any(|y| y.kind == b'a' && y.id == id && p_line(&y.t).is_some_and(|(op, k, sub, _)| op == "-" && k == 24 && sub == 1));
                    let sub = if !plan_on {
                        Sub::None
                    } else if fin {
                        Sub::Finished
                    } else {
                        Sub::Running
                    };
                    h.cur = j + 1;
                    h.end = fe;
                    if fin {
                        // the plan's pop first (the sub-stack's tick), then the state's Tick
                        if let Some(k) = (j..fe).find(|&k| {
                            let y = &lines[k];
                            y.kind == b'a' && y.id == id && p_line(&y.t).is_some_and(|(op, kk, sub, _)| op == "-" && kk == 24 && sub == 1)
                        }) {
                            h.cur = k + 1;
                        }
                        plan_on = false;
                    }
                    let phase = s.phase;
                    let dt = lines[..j].iter().rev().find(|y| y.kind == b'F').and_then(|y| sim::record::hexf(&y.t[2])).unwrap_or(0.0);
                    h.plan_pushed = false;
                    match s.stack_tick(sub, stamp, dt, &mut h) {
                        Ok((popped, _ended)) => {
                            if phase == 2 && sub != Sub::Running {
                                our_step2 = Some(x.frame);
                            }
                            if h.plan_pushed {
                                plan_on = true;
                                ta.plans += 1;
                            }
                            if popped {
                                our_pop = Some(x.frame);
                                if h.cleared.last() != Some(&6) {
                                    why.get_or_insert("signal 1: no ClearLook(6)".into());
                                }
                                let lx = lines[j..fe].iter().any(|y| y.kind == b'a' && y.id == id && y.t[0] == "l" && y.t[1] == "X" && y.t[2] == "6");
                                if !lx {
                                    why.get_or_insert(format!("signal 1 at {}: no l X 6 in the record's frame", x.frame));
                                }
                            } else {
                                h.timer += dt;
                            }
                        }
                        Err(e) => {
                            h.refused.get_or_insert(e);
                            break;
                        }
                    }
                    if h.refused.is_some() {
                        break;
                    }
                }
            }
            j += 1;
        }
        let s2 = our_step2 == rec_step2.filter(|f| rec_pop.is_none_or(|p| *f <= p));
        if let Some(r) = h.refused {
            // held up to the refusal: the steps before it agree
            ta.step2_same += (s2 && our_step2.is_some()) as usize;
            if s2 {
                ta.held_to_refusal += 1;
            } else {
                ta.parted.push(format!("{name} {id}@{push_frame}: step 2 ours {our_step2:?} the record's {rec_step2:?} (then refused)"));
            }
            ta.refused.push(format!("{name} {id}@{push_frame}: {r} (step 2 ours {our_step2:?} the record's {rec_step2:?})"));
            continue;
        }
        let pop = our_pop.is_some() && our_pop == rec_pop;
        ta.step2_same += (s2 && our_step2.is_some()) as usize;
        ta.pop_same += pop as usize;
        ta.draws_same += begin_caller.is_some() as usize;
        if s2 && why.is_none() && (pop || outside.is_some()) {
            if let Some((f, ph)) = outside {
                ta.outside.push(format!("{name} {id}@{push_frame}: popped by the record at {f} in step {ph} (signal 1's draw taken)"));
            } else {
                ta.held += 1;
            }
        } else {
            ta.parted.push(format!(
                "{name} {id}@{push_frame}: step 2 ours {our_step2:?} the record's {rec_step2:?}; pop ours {our_pop:?} the record's {rec_pop:?}; {why:?}"
            ));
        }
    }
}

#[test]
fn shotat_record() {
    let recs = recs();
    common::require_records("shotat_record", &recs);
    let neg: u32 = std::env::var("SHOTAT_NEG").ok().and_then(|x| x.parse().ok()).unwrap_or(0);
    let mut ta = Tally::default();
    for d in recs.split(':') {
        let log = format!("{d}/run.log");
        if !gamez::runlog::exists(&log) {
            continue;
        }
        let lines = load(&log);
        let name = d.rsplit('/').next().unwrap();
        run(&lines, neg, &mut ta, name);
    }
    println!("shotat_record (neg {neg}): {ta:#?}");
    if neg == 0 {
        assert!(ta.pushes > 0, "no SHOTAT push in the records");
        assert!(ta.parted.is_empty(), "parted: {:#?}", ta.parted);
        assert!(ta.held + ta.outside.len() + ta.held_to_refusal == ta.pushes, "not every push held");
    } else {
        assert!(!ta.parted.is_empty(), "the control did not part");
    }
}
