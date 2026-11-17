//! Lane S15: the pursuit's tick -- `CAiSPursue::Tick` (gamez/zseal/seal_ai.cpp, OVL2 0x559930) -- held to
//! socom-port lane S15's `[ai] <id> U` lines (the state's members and what the tick reads on entry, its
//! members and answer on return) and the `[rand]` draws between them.
//!
//! Written: the step machine -- done once the target no longer counts or the pursuit's time is up; step 0
//! picks a look or a cover cell (flags 2 / 4, SetLook: by whether the target is held), 1 finds the cell and
//! routes there (2) or crouches and waits (4: 1.75 s), 2 walks there and takes a stance by chance (3), 3
//! watches from the cell, 4 waits, 5 routes to the target's last known place (6) or ends the state, 6 walks
//! there (5 s), 7 searches around it -- the clocks (`m_time` on the stack's clock, the step's clock), the
//! flags with their dirty bit, the answer, and the AI mode each step asks (SetAiMode 3 / 1).
//!
//! Taken from the record (refused as computed): whether step 1's cell search and route took (the map's
//! FindLookLoc / FindCoverLoc, CAiPath's planner) and the side it hands back (`m_5c`); step 5's the same
//! for the last known place; step 3's prone test (the SEAL's desired stance, the U line's); and step 7's
//! look (SetLookPosW's answer: whether the scan rate's draw follows). The draws are the record's values
//! in the record's order (rand is shared with the renderer), each consumed where the code draws.

use crate::record::hexf;

pub const AI_RUNNING: i32 = 0;
pub const AI_DONE: i32 = 1;
const PF_LOOK: u32 = 2;
const PF_COVER: u32 = 4;
const DIRTY: u32 = 0x8000_0000;
const STANCE_PRONE: i32 = 2;
/// the tick's statics (seal_ai.cpp's: s_cover_time, s_look_time, s_wait_time)
const COVER_TIME: f32 = 2.0;
const LOOK_TIME: f32 = 1.0;
const WAIT_TIME: f32 = 1.75;

/// The state's members (in and out of a tick).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Members {
    pub phase: u32,
    pub flags: u32,
    pub active: bool,
    pub time: f32,
    pub m5c: i32,
}

/// One `[ai] <id> U` line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ULine {
    pub before: Members,
    pub phase_time: f32,
    /// m_timer: the pursuit's end on the stack's clock (-1: none)
    pub timer: f32,
    /// the controller's stack's clock
    pub clock: f32,
    /// func_0060A850: the target counts
    pub target: bool,
    pub w6a8: u32,
    pub underfire: f32,
    /// func_005629B0 (the path free), func_00562960 (its status byte), m_path.m_state
    pub path_free: bool,
    pub path_status: i32,
    pub path_state: i32,
    pub desired_stance: i32,
    pub stance: i32,
    pub after: Members,
    pub r: i32,
}

pub fn parse_u(t: &[&str]) -> Option<ULine> {
    // U <phase> <flags> <active> <time> <phaseTime> <timer> <5c> st <clock> tv <tv> <6a8> <uf> pf <free> <status> <pstate>
    //   ds <desired> <stance> | <phase> <flags> <active> <time> <5c> r <r>
    let int = |s: &str| s.parse::<i64>().ok();
    let hex = |s: &str| u32::from_str_radix(s, 16).ok();
    let bar = t.iter().position(|x| *x == "|")?;
    let at = |k: &str| t.iter().position(|x| *x == k);
    let st = at("st")?;
    let tv = at("tv")?;
    let pf = at("pf")?;
    let ds = at("ds")?;
    let a = &t[bar + 1..];
    Some(ULine {
        before: Members {
            phase: int(t.first()?)? as u32,
            flags: hex(t.get(1)?)?,
            active: *t.get(2)? == "1",
            time: hexf(t.get(3)?)?,
            m5c: int(t.get(6)?)? as i32,
        },
        phase_time: hexf(t.get(4)?)?,
        timer: hexf(t.get(5)?)?,
        clock: hexf(t.get(st + 1)?)?,
        target: *t.get(tv + 1)? == "1",
        w6a8: hex(t.get(tv + 2)?)?,
        underfire: hexf(t.get(tv + 3)?)?,
        path_free: *t.get(pf + 1)? == "1",
        path_status: int(t.get(pf + 2)?)? as i32,
        path_state: int(t.get(pf + 3)?)? as i32,
        desired_stance: int(t.get(ds + 1)?)? as i32,
        stance: int(t.get(ds + 2)?)? as i32,
        after: Members {
            phase: int(a.first()?)? as u32,
            flags: hex(a.get(1)?)?,
            active: *a.get(2)? == "1",
            time: hexf(a.get(3)?)?,
            m5c: int(a.get(4)?)? as i32,
        },
        r: int(a.get(a.iter().position(|x| *x == "r")? + 1)?)? as i32,
    })
}

/// What the tick did.
#[derive(Clone, Debug, PartialEq)]
pub struct Out {
    pub m: Members,
    pub r: i32,
    /// the AI modes the tick asked, in order (SetAiMode)
    pub modes: Vec<u8>,
    /// the draws it took
    pub draws: usize,
}

/// Rfloat(min, range): `min + range * (rand() * 2^-31)` -- none drawn for a zero range.
fn rfloat(min: f32, range: f32, draws: &mut std::slice::Iter<i32>, n: &mut usize) -> Result<f32, &'static str> {
    if range == 0.0 {
        return Ok(min);
    }
    let v = *draws.next().ok_or("a draw the record does not have")?;
    *n += 1;
    let r = 4.656_613e-10_f32 * v as f32;
    Ok(min + range * r)
}

/// `CAiSPursue::Tick` on a U line's inputs: `draws` the record's rand values inside the tick, in order (the
/// tick's own first: what its callees draw -- ClearLook, the look's -- comes after them and is not taken).
/// What is taken from the record is the U line's after-members where the tick hands them to a search
/// (see the module's doc).
pub fn tick(u: &ULine, draws: &[i32]) -> Result<Out, &'static str> {
    let mut m = u.before;
    let mut modes = Vec::new();
    let mut it = draws.iter();
    let mut n = 0usize;
    let done = |m: Members| Out {
        m,
        r: AI_DONE,
        modes: Vec::new(),
        draws: 0,
    };
    if !u.target {
        return Ok(done(m));
    }
    if u.timer != -1.0 && !(u.clock <= u.timer) {
        return Ok(done(m));
    }
    let set_flags = |m: &mut Members, set: u32, clear: u32| {
        m.flags |= DIRTY;
        m.flags &= !clear;
        m.flags |= set;
    };
    let set_look = |m: &mut Members, look: bool| {
        if look {
            set_flags(m, PF_LOOK, PF_COVER)
        } else {
            set_flags(m, PF_COVER, PF_LOOK)
        }
    };
    let held = u.target && u.w6a8 & 0x200 != 0;
    let mut step = m.phase;
    match step {
        0 => {
            if m.flags & 6 != 0 {
                step = 1;
            } else if u.underfire > 0.0 {
                step = 1;
                set_look(&mut m, !held);
            } else {
                set_look(&mut m, !held);
            }
        }
        1 => {
            // the cell's search and the route: the record's (step 2 when both took, else 4)
            let routed = u.after.phase == 2;
            if m.flags & 2 != 0 {
                m.m5c = u.after.m5c;
            } else if m.flags & 4 != 0 {
                m.m5c = u.after.m5c;
                // Chance(0.5): a spray timer then
                let c = rfloat(0.0, 1.0, &mut it, &mut n)?;
                if c <= 0.5 {
                    rfloat(0.25, 1.25, &mut it, &mut n)?;
                }
            }
            if routed {
                if m.flags & 6 == 0 {
                    return Err("a route with neither flag (no search ran)");
                }
                modes.push(3);
                step = 2;
            } else {
                step = 4;
                m.time = WAIT_TIME + u.clock;
            }
        }
        2 => {
            if !u.path_free {
                modes.push(3);
            } else {
                rfloat(0.0, 1.0, &mut it, &mut n)?;
                step = 3;
            }
        }
        3 => {
            modes.push(1);
            if held {
                set_look(&mut m, true);
                if (u.underfire > 0.0 && !(u.phase_time < 1.0)) || !(u.phase_time < COVER_TIME) {
                    step = 1;
                    set_look(&mut m, false);
                }
            } else if m.flags & 4 != 0 {
                if !(u.phase_time < LOOK_TIME) {
                    step = 1;
                    set_look(&mut m, true);
                }
            } else if m.flags & 2 != 0 {
                if u.desired_stance == STANCE_PRONE {
                    m.m5c = STANCE_PRONE;
                    if !(u.phase_time < COVER_TIME) {
                        step = 5;
                    }
                }
            } else {
                step = 0;
            }
        }
        4 => {
            if !(u.clock < m.time) {
                step = 5;
                set_look(&mut m, true);
            }
        }
        5 => {
            if !held {
                // the last known place's search and route: the record's (step 6 when they took)
                if u.after.phase == 6 {
                    m.m5c = u.after.m5c;
                    modes.push(3);
                    step = 6;
                    m.time = 5.0 + u.clock;
                } else {
                    m.m5c = u.after.m5c;
                }
            } else {
                step = 1;
            }
            if step != 6 {
                m.active = false;
            }
        }
        6 => {
            if !(u.clock < m.time) {
                step = 7;
                modes.push(1);
                let t = rfloat(1.5, 2.5, &mut it, &mut n)?;
                m.time = t + u.clock;
            } else if u.path_status != 0 {
                m.active = false;
            } else if held {
                step = 1;
            } else if u.path_free {
                step = 5;
            }
        }
        7 => {
            if held {
                step = 1;
            } else if !(u.clock < m.time) {
                let t = rfloat(1.0, 3.0, &mut it, &mut n)?;
                m.time = t + u.clock;
                // SetLookPosW's answer: the scan rate's draw follows when it took (the record's)
                if it.len() > 0 {
                    rfloat(0.25, 0.75, &mut it, &mut n)?;
                }
                modes.push(3);
                step = 6;
            }
        }
        _ => return Err("a step past 7"),
    }
    if step != m.phase {
        m.phase = step;
    }
    let r = if m.active { AI_RUNNING } else { AI_DONE };
    Ok(Out { m, r, modes, draws: n })
}
