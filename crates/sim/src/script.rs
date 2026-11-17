//! Lane S19: `CAiSScript::Tick` (ai/seal_aistate.cpp, OVL2 0x5F37C0) -- the script state's frame: done without
//! its anim or once the anim stops; else the response sequence first (while it runs nothing more; once it has
//! run out the hold let go and the name cleared), then the sequence of the AI's alertness -- changed when the
//! band has held longer than its wait (data_00650B80 by band, rising only), a rise from 0 to 1 pausing the
//! sequence, a fall from 1 to 0 resuming it, any other stopping it and starting the band's; a held script only
//! notes the band (m_5f) -- held to socom-port lane S19's `[ai] <id> SS` lines (the state's words before and
//! after: m_hold, m_held_once, m_mode, m_seq, m_5f, m_60).
//!
//! Fed: the zanim's answers (the anim set, Running, SequenceRunning of the response, SequenceExists of the
//! band's sequence), the band (GetAiAware) and m_5c8 (the time since the band changed), CAiState::m_dT.
use crate::record::hexf;

/// The script's words.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Words {
    pub hold: bool,
    pub held_once: bool,
    pub mode: i32,
    pub seq: i32,
    pub m5f: i32,
    pub m60: f32,
}

/// What the frame reads besides the words.
#[derive(Clone, Copy, Debug, Default)]
pub struct In {
    pub anim: bool,
    pub running: i32,
    pub has_resp: bool,
    pub resp_running: i32,
    pub dt: f32,
    pub aware: i32,
    pub t5c8: f32,
    pub exists: i32,
}

/// One SS line.
#[derive(Clone, Debug)]
pub struct Line {
    pub frame: usize,
    pub id: u32,
    pub inp: In,
    pub before: Words,
    pub after: Words,
    pub r: i32,
}

/// Negative controls.
#[derive(Clone, Copy, Debug, Default)]
pub struct Neg {
    /// the band's wait not read (every change at once)
    pub no_wait: bool,
    /// the hold not read (a held script changes its sequence as a free one)
    pub no_hold: bool,
}

/// What happened: the branch taken (for counting).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Branch {
    NoAnim,
    Stopped,
    ResponseRuns,
    HeldOnce,
    Waits,
    Changed,
    NoSequence,
    HeldNoted,
    Same,
}

/// `CAiSScript::Tick` on its words. `wait` is data_00650B80 (five floats, by band).
pub fn tick(w: &mut Words, i: &In, wait: &[f32; 5], neg: Neg) -> Branch {
    if !i.anim {
        return Branch::NoAnim;
    }
    if i.running != 1 {
        return Branch::Stopped;
    }
    // ResponseDone
    if i.has_resp {
        if i.resp_running == 1 {
            return Branch::ResponseRuns;
        }
        w.held_once = false;
        w.hold = false;
    }
    if w.held_once {
        w.held_once = false;
        return Branch::HeldOnce;
    }
    let mode = w.mode;
    let aware = i.aware;
    let wt = if mode < aware && !neg.no_wait { wait[aware.clamp(0, 4) as usize] } else { 0.0 };
    if i.t5c8 > wt && mode != aware {
        if !w.hold || neg.no_hold {
            let b = if i.exists == 1 || (mode < 2 && aware > 1) {
                w.m60 = 0.0;
                w.seq = aware;
                Branch::Changed
            } else {
                w.m60 = 0.5;
                Branch::NoSequence
            };
            w.mode = aware;
            b
        } else {
            if w.m5f != aware {
                w.m5f = aware;
            }
            Branch::HeldNoted
        }
    } else {
        w.m60 += i.dt;
        if mode == aware { Branch::Same } else { Branch::Waits }
    }
}

pub fn parse(log: &str) -> Vec<Line> {
    let mut v = Vec::new();
    let mut frame = 0usize;
    for line in log.lines() {
        if let Some(rest) = line.strip_prefix("[sim] F ") {
            frame = rest.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(frame);
            continue;
        }
        let Some(rest) = line.strip_prefix("[ai] ") else { continue };
        let t: Vec<&str> = rest.split_whitespace().collect();
        if t.get(1) != Some(&"SS") {
            continue;
        }
        // SS <anim> <running> <has resp> <resp running> held <h> <ho> m <mode> <seq> <5f> <60> dt <dT> aw <b> t <5c8>
        //   ex <e> -> r <r> held <h> <ho> m <mode> <seq> <5f> <60> an <x>
        let p = || -> Option<Line> {
            let int = |i: usize| t.get(i).and_then(|x| x.parse::<i32>().ok());
            let f = |i: usize| t.get(i).and_then(|x| hexf(x));
            let arrow = t.iter().position(|x| *x == "->")?;
            let at = |k: &str, from: usize| t.iter().skip(from).position(|x| *x == k).map(|i| i + from);
            let words = |h: usize, m: usize| -> Option<Words> {
                Some(Words {
                    hold: int(h + 1)? != 0,
                    held_once: int(h + 2)? != 0,
                    mode: int(m + 1)?,
                    seq: int(m + 2)?,
                    m5f: int(m + 3)?,
                    m60: f(m + 4)?,
                })
            };
            Some(Line {
                frame,
                id: t.first()?.parse().ok()?,
                inp: In {
                    anim: int(2)? != 0,
                    running: int(3)?,
                    has_resp: int(4)? != 0,
                    resp_running: int(5)?,
                    dt: f(at("dt", 0)? + 1)?,
                    aware: int(at("aw", 0)? + 1)?,
                    t5c8: f(at("t", 0)? + 1)?,
                    exists: int(at("ex", 0)? + 1)?,
                },
                before: words(at("held", 0)?, at("m", 0)?)?,
                after: words(at("held", arrow)?, at("m", arrow)?)?,
                r: int(at("r", arrow)? + 1)?,
            })
        };
        if let Some(l) = p() {
            v.push(l);
        }
    }
    v
}

/// What [`check`] found.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub lines: usize,
    pub same: usize,
    pub branches: std::collections::BTreeMap<String, usize>,
    pub first_diff: Option<String>,
    /// the words chained: the line's before ours (the last line's after, ours) per SEAL
    pub chained: usize,
    pub chain_same: usize,
    pub chain_first_diff: Option<String>,
}

pub fn check(lines: &[Line], wait: &[f32; 5], neg: Neg) -> Report {
    let mut r = Report::default();
    let mut last: std::collections::HashMap<u32, Words> = Default::default();
    for l in lines {
        r.lines += 1;
        if let Some(p) = last.get(&l.id) {
            r.chained += 1;
            if *p == l.before || (p.hold == l.before.hold && p.held_once == l.before.held_once && p.mode == l.before.mode && p.seq == l.before.seq && p.m5f == l.before.m5f && p.m60.to_bits() == l.before.m60.to_bits()) {
                r.chain_same += 1;
            } else if r.chain_first_diff.is_none() {
                r.chain_first_diff = Some(format!("{} seal {}: ours {p:?}, the line's {:?}", l.frame, l.id, l.before));
            }
        }
        let mut w = l.before;
        let b = tick(&mut w, &l.inp, wait, neg);
        *r.branches.entry(format!("{b:?}")).or_default() += 1;
        if w.hold == l.after.hold
            && w.held_once == l.after.held_once
            && w.mode == l.after.mode
            && w.seq == l.after.seq
            && w.m5f == l.after.m5f
            && w.m60.to_bits() == l.after.m60.to_bits()
        {
            r.same += 1;
        } else if r.first_diff.is_none() {
            r.first_diff = Some(format!("{} seal {}: {b:?} ours {w:?}, the port's {:?} (in {:?}, before {:?})", l.frame, l.id, l.after, l.inp, l.before));
        }
        last.insert(l.id, w);
    }
    r
}

/// data_00650B80: the waits before a higher band shows.
pub fn waits(zsealetc: &overlay::Overlay) -> Option<[f32; 5]> {
    let mut w = [0.0; 5];
    for (i, x) in w.iter_mut().enumerate() {
        *x = f32::from_le_bytes(zsealetc.at(0x0065_0B80 + 4 * i as u32, 4)?.try_into().ok()?);
    }
    Some(w)
}
