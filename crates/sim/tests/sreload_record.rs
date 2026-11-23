//! Lane aibody12: AI_STATE_RELOAD (20) on an AI's own stack (`[ai] <id> P + 20 .. sub 0`, AttackTick's push with the
//! magazine empty) run from there with `sim::sreload::SReload`, tick by tick at each of the SEAL's state-tick lines
//! (`[ai] <id> L`, the frame's dT from its `[sim] F` line):
//! - step 0's two `Chance`s are the two `[rand] 8212e94` draws after the push frame's L line (the shout's 0.1, the
//!   prone's 0.25), its hide plan's push the record's `P + 24 .. sub 1` in the same frame (the host's answer: the plan
//!   pushed when the target is valid and func_005F0CD0 finds a cell);
//! - the shout (PlayAiSound(68, 1.0)) in the next frame's B line exactly when ours drew it;
//! - the pop (`P - 20`) in the frame ours answers done: Virtual14's step 1 then its 0.5 s wait run down by dT.
//!
//! Controls: SRELOAD_NEG=1 the wait one frame longer (0.5 + 1/60); 2 the wait run by a fixed 1/60.
//! Records: SOCOM_SRELOAD_RECS (`:`-separated directories holding run.log), default the meets with a reload.

use sim::sreload::{Host, SReload, Sub};
use std::io::BufRead;

fn recs() -> Vec<String> {
    let h = std::env::var("HOME").unwrap();
    match std::env::var("SOCOM_SRELOAD_RECS") {
        Ok(v) => v.split(':').map(str::to_string).collect(),
        Err(_) => ["socom-combat/ai17-die-1", "socom-ai/s17-meetC", "socom-ai/s29-meetC", "socom-ai/s34-refuseC", "socom-sense/sn3-meet6A"]
            .iter()
            .map(|r| format!("{h}/.cache/{r}"))
            .collect(),
    }
}

struct H {
    draws: Vec<i32>,
    plan: bool,
    shouted: bool,
    reloaded: bool,
}

impl Host for H {
    fn weapon_down(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn stance(&self) -> Result<i32, String> {
        Ok(0)
    }
    fn chance(&mut self, odds: f32) -> bool {
        let r = if self.draws.is_empty() { i32::MAX } else { self.draws.remove(0) };
        0.0f32 + 1.0f32 * (4.656_613e-10f32 * r as f32) <= odds
    }
    fn target_valid(&self) -> bool {
        true
    }
    fn target_pos(&self) -> Option<[f32; 3]> {
        Some([0.0; 3])
    }
    fn push_hide_plan(&mut self, _: Option<[f32; 3]>) -> Result<bool, String> {
        Ok(self.plan)
    }
    fn shout(&mut self) -> Result<(), String> {
        self.shouted = true;
        Ok(())
    }
    fn kit_reload(&mut self) -> Result<(), String> {
        self.reloaded = true;
        Ok(())
    }
    fn change_stance_delayed(&mut self, _: i32, _: i32) -> Result<(), String> {
        Ok(())
    }
}

struct Run {
    id: u32,
    st: SReload,
    push: u32,
    /// step 0 waits for its L line, then collects two draws
    stage: u8,
    draws: Vec<i32>,
    plan: bool,
    shout_frame: Option<u32>,
    ours_pop: Option<u32>,
}

#[test]
fn sreload_record() {
    let neg: u32 = std::env::var("SRELOAD_NEG").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let (mut held, mut total, mut shouts, mut plans) = (0, 0, 0, 0);
    let mut fails = vec![];
    let mut any = false;
    for rec in recs() {
        let log = format!("{rec}/run.log");
        if !gamez::runlog::exists(&log) {
            eprintln!("{rec}: no record, skipped");
            continue;
        }
        any = true;
        let r = gamez::runlog::open(&log).unwrap();
        let (mut frame, mut dt) = (0u32, 0.0f32);
        let mut runs: Vec<Run> = vec![];
        let mut b_lines: Vec<(u32, u32, i32)> = vec![];
        for l in r.split(b'\n') {
            let l = l.unwrap();
            let s = String::from_utf8_lossy(&l);
            if let Some(rest) = s.strip_prefix("[sim] F ") {
                let t: Vec<&str> = rest.split_whitespace().collect();
                frame = t[0].parse().unwrap_or(frame);
                dt = sim::record::hexf(t[2]).unwrap();
                // the push frame over: step 0 run with its draws and the plan's answer
                for x in runs.iter_mut().filter(|x| x.stage == 2 || x.stage == 1) {
                    let mut h = H { draws: std::mem::take(&mut x.draws), plan: x.plan, shouted: false, reloaded: false };
                    assert!(!x.st.stack_tick(Sub::None, dt, &mut h).unwrap());
                    x.stage = 3;
                }
                continue;
            }
            if let Some(rest) = s.strip_prefix("[rand] ") {
                let mut w = rest.split_whitespace();
                if w.next() == Some("8212e94")
                    && let Some(x) = runs.iter_mut().find(|x| x.stage == 1 && x.draws.len() < 2)
                {
                    x.draws.push(w.next().unwrap().parse().unwrap());
                    if x.draws.len() == 2 {
                        x.stage = 2;
                    }
                }
                continue;
            }
            let Some(rest) = s.strip_prefix("[ai] ") else { continue };
            let t: Vec<&str> = rest.split_whitespace().collect();
            let Ok(id) = t[0].parse::<u32>() else { continue };
            match t.get(1).copied() {
                Some("P") if t[2] == "+" && t[3] == "20" && t.iter().position(|w| *w == "sub").is_some_and(|i| t[i + 1] == "0") => {
                    runs.push(Run { id, st: SReload::begin(), push: frame, stage: 0, draws: vec![], plan: false, shout_frame: None, ours_pop: None });
                }
                Some("P") if t[2] == "+" && t[3] == "24" => {
                    if let Some(x) = runs.iter_mut().find(|x| x.id == id && x.push == frame && x.stage < 3) {
                        x.plan = true;
                    }
                }
                Some("L") => {
                    if let Some(x) = runs.iter_mut().find(|x| x.id == id && x.stage == 0 && x.push == frame) {
                        x.stage = 1;
                    } else if let Some(x) = runs.iter_mut().find(|x| x.id == id && x.stage == 3 && x.ours_pop.is_none()) {
                        let mut h = H { draws: vec![], plan: false, shouted: false, reloaded: false };
                        let d = if neg == 2 { 1.0 / 60.0 } else { dt };
                        if neg == 1 && x.st.phase == 1 {
                            x.st.virtual14(d, &mut h).unwrap();
                            x.st.time += 1.0 / 60.0;
                            x.st.phase_time += d;
                        } else if x.st.stack_tick(Sub::Running, d, &mut h).unwrap() {
                            x.ours_pop = Some(frame);
                        }
                        if h.shouted {
                            x.shout_frame = Some(frame);
                        }
                        assert!(h.reloaded || x.st.phase == 2, "Virtual14's step 1 reloads");
                    }
                }
                Some("B") if t[2] == "68" => b_lines.push((frame, id, 68)),
                Some("P") if t[2] == "-" && t[3] == "20" => {
                    let Some(k) = runs.iter().position(|x| x.id == id && x.stage == 3) else { continue };
                    let x = runs.remove(k);
                    total += 1;
                    plans += x.plan as u32;
                    let shout_rec = b_lines.iter().find(|b| b.1 == id && b.0 > x.push && b.0 <= frame).map(|b| b.0);
                    shouts += shout_rec.is_some() as u32;
                    let ok = x.ours_pop == Some(frame) && shout_rec == x.shout_frame;
                    eprintln!(
                        "{rec}: SEAL {id} pushed {} flags {:x}: popped {frame}, ours {:?}; shout {:?}, ours {:?} {}",
                        x.push,
                        x.st.flags,
                        x.ours_pop,
                        shout_rec,
                        x.shout_frame,
                        if ok { "held" } else { "PARTS" }
                    );
                    if ok {
                        held += 1;
                    } else {
                        fails.push(format!("{rec} SEAL {id} {}", x.push));
                    }
                }
                _ => {}
            }
        }
    }
    if !any {
        eprintln!("no record: skipped");
        return;
    }
    eprintln!("reloads held {held}/{total} (plans pushed {plans}, shouts {shouts})");
    if neg != 0 {
        assert!(held < total, "the control held");
        return;
    }
    assert!(fails.is_empty(), "{fails:?}");
    assert!(total > 0);
}
