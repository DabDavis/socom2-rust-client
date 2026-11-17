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

/// Lane S21: a write to the script's words between its ticks (socom-port lane S21's lines): ActivateSequence (`SA`:
/// the name, the flags, m_active, the anim set, SequenceExists(name), the anim paused), OnSignal (`SG`: the signal,
/// the anim set), the anim's events (`SV`: the signal, whether the anim is the script's own) -- each with the words
/// before and after (the hold, held once, the mode, the sequence, m_5f, m_60, a response name set, m_flags).
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Activate {
        flags: u32,
        named: bool,
        active: bool,
        anim: bool,
        exists: i32,
        paused: i32,
        r: bool,
    },
    Signal {
        sig: i32,
        anim: bool,
    },
    AnimEvent {
        sig: i32,
        own: bool,
    },
}

/// The words with the two the tick does not print: a response name set (`m_seqName[0] != 0`) and m_flags.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Full {
    pub w: Words,
    pub named: bool,
    pub flags: u32,
}

#[derive(Clone, Debug)]
pub struct Event {
    pub frame: usize,
    pub id: u32,
    pub op: Op,
    pub before: Full,
    pub after: Full,
}

/// The write an [`Op`] makes on the words (seal_aistate.cpp): ActivateSequence -- with a name, running, unheld (or
/// flags bit 3), the anim set and holding the sequence; bit 2 only on a paused anim (the state's flag 4 set, the
/// dirty bit with it) -- held by bit 0, the mode cleared (255) by bit 1, the name kept; OnSignal 4 (the reset) and 0
/// (an entry) clear the hold, the mode, the sequence and m_5f (255), set held-once, zero m_60 (4 also the name); 3
/// (back on top) with the anim: a held response (flag 4) let go -- its name cleared, held-once and the hold off, the
/// flag 4 traded for the dirty bit -- then held-once and m_60 0; the anim's own events 2 and 3 hold and let go
/// (m_5f 255). Returns the answer for ActivateSequence.
pub fn apply(f: &mut Full, op: &Op) -> bool {
    match *op {
        Op::Activate {
            flags,
            named,
            active,
            anim,
            exists,
            paused,
            ..
        } => {
            if !(named && active && (flags & 8 != 0 || !f.w.hold) && anim && exists == 1) {
                return false;
            }
            if flags & 4 != 0 {
                if paused != 1 {
                    return false;
                }
                f.flags |= 0x8000_0000;
                f.flags |= 4;
            }
            f.w.hold = flags & 1 != 0;
            if flags & 2 != 0 {
                f.w.mode = 255;
            }
            f.named = true;
            true
        }
        Op::Signal { sig, anim } => {
            match sig {
                4 | 0 => {
                    if sig == 4 {
                        f.named = false;
                    }
                    f.w.hold = false;
                    f.w.held_once = true;
                    f.w.mode = 255;
                    f.w.seq = 255;
                    f.w.m5f = 255;
                    f.w.m60 = 0.0;
                }
                3 if anim => {
                    if f.flags & 4 != 0 {
                        if f.named {
                            f.w.held_once = false;
                            f.w.hold = false;
                            f.named = false;
                        }
                        f.flags |= 0x8000_0000;
                        f.flags &= !4;
                    }
                    f.w.held_once = true;
                    f.w.m60 = 0.0;
                }
                _ => {}
            }
            false
        }
        Op::AnimEvent { sig, own } => {
            if own {
                match sig {
                    2 => {
                        f.w.hold = true;
                        f.w.m5f = 255;
                    }
                    3 => {
                        f.w.hold = false;
                        f.w.m5f = 255;
                    }
                    _ => {}
                }
            }
            false
        }
    }
}

fn parse_full(t: &[&str], from: usize) -> Option<Full> {
    let at = |k: &str| t.iter().skip(from).position(|x| *x == k).map(|i| i + from);
    let int = |i: usize| t.get(i).and_then(|x| x.parse::<i32>().ok());
    let h = at("held")?;
    let m = at("m")?;
    Some(Full {
        w: Words {
            hold: int(h + 1)? != 0,
            held_once: int(h + 2)? != 0,
            mode: int(m + 1)?,
            seq: int(m + 2)?,
            m5f: int(m + 3)?,
            m60: hexf(t.get(m + 4)?)?,
        },
        named: int(at("sn")? + 1)? != 0,
        flags: u32::from_str_radix(t.get(at("fl")? + 1)?, 16).ok()?,
    })
}

/// The record's `SA`, `SG` and `SV` lines in order (records before lane S21 have none).
pub fn parse_events(log: &str) -> Vec<Event> {
    let mut v = Vec::new();
    let mut frame = 0usize;
    for line in log.lines() {
        if let Some(rest) = line.strip_prefix("[sim] F ") {
            frame = rest.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(frame);
            continue;
        }
        let Some(rest) = line.strip_prefix("[ai] ") else { continue };
        let t: Vec<&str> = rest.split_whitespace().collect();
        let Some(kind @ ("SA" | "SG" | "SV")) = t.get(1).copied() else {
            continue;
        };
        let p = || -> Option<Event> {
            let int = |i: usize| t.get(i).and_then(|x| x.parse::<i32>().ok());
            let arrow = t.iter().position(|x| *x == "->")?;
            let op = match kind {
                // SA <name> <flags> act <a> an <x> ex <e> pz <p> held .. -> r <r> held ..
                "SA" => Op::Activate {
                    named: t.get(2)? != &"-",
                    flags: t.get(3)?.parse().ok()?,
                    active: int(5)? != 0,
                    anim: int(7)? != 0,
                    exists: int(9)?,
                    paused: int(11)?,
                    r: int(arrow + 2)? != 0,
                },
                // SG <sig> an <x> held .. -> held ..
                "SG" => Op::Signal {
                    sig: int(2)?,
                    anim: int(4)? != 0,
                },
                // SV <sig> <own> held .. -> held ..
                _ => Op::AnimEvent {
                    sig: int(2)?,
                    own: int(3)? != 0,
                },
            };
            Some(Event {
                frame,
                id: t.first()?.parse().ok()?,
                op,
                before: parse_full(&t[..arrow], 0)?,
                after: parse_full(&t, arrow)?,
            })
        };
        if let Some(e) = p() {
            v.push(e);
        }
    }
    v
}

/// Lane S21: the script's words carried tick to tick with the writes between them ours ([`apply`] on each event, in
/// the record's order), against each event's words after and each next tick's words before. `skip` (a negative
/// control) leaves the events out.
#[derive(Clone, Debug, Default)]
pub struct CarryReport {
    pub events: usize,
    pub event_same: usize,
    pub activate_answer_same: usize,
    pub activates: usize,
    pub ticks: usize,
    pub tick_before_same: usize,
    pub first_diff: Option<String>,
    pub by_op: std::collections::BTreeMap<String, usize>,
}

pub fn carry(log: &str, wait: &[f32; 5], skip: bool) -> CarryReport {
    let mut r = CarryReport::default();
    // the record's SS lines and events merged in the log's order
    let mut ours: std::collections::HashMap<u32, Full> = Default::default();
    let ticks = parse(log);
    let events = parse_events(log);
    // order: by line position -- re-scan the log, taking the next of either kind
    let (mut ti, mut ei) = (0usize, 0usize);
    for line in log.lines() {
        let Some(rest) = line.strip_prefix("[ai] ") else { continue };
        let mut it = rest.split_whitespace();
        let _ = it.next();
        match it.next() {
            Some("SS") if ti < ticks.len() => {
                let l = &ticks[ti];
                ti += 1;
                if let Some(f) = ours.get_mut(&l.id) {
                    r.ticks += 1;
                    if f.w == l.before || words_eq(&f.w, &l.before) {
                        r.tick_before_same += 1;
                    } else {
                        r.first_diff.get_or_insert(format!(
                            "{} seal {}: tick before ours {:?}, the line's {:?}",
                            l.frame, l.id, f.w, l.before
                        ));
                        f.w = l.before;
                    }
                    let mut w = f.w;
                    tick(&mut w, &l.inp, wait, Neg::default());
                    // the tick's own writes beside the words: a response done (ResponseDone) clears the name
                    if l.inp.anim && l.inp.running == 1 && l.inp.has_resp && l.inp.resp_running != 1 {
                        f.named = false;
                    }
                    f.w = if words_eq(&w, &l.after) { w } else { l.after };
                } else {
                    ours.insert(
                        l.id,
                        Full {
                            w: l.after,
                            named: l.inp.has_resp,
                            flags: 0,
                        },
                    );
                }
            }
            Some("SA" | "SG" | "SV") if ei < events.len() => {
                let e = &events[ei];
                ei += 1;
                let key = match e.op {
                    Op::Activate { .. } => "activate",
                    Op::Signal { .. } => "signal",
                    Op::AnimEvent { .. } => "anim event",
                };
                *r.by_op.entry(key.to_string()).or_default() += 1;
                r.events += 1;
                // the words before: ours where carried (m_flags the line's: the state's other writers not traced)
                let mut f = match ours.get(&e.id) {
                    Some(o) => Full {
                        flags: e.before.flags,
                        ..*o
                    },
                    None => e.before,
                };
                if !(words_eq(&f.w, &e.before.w) && f.named == e.before.named) {
                    r.first_diff.get_or_insert(format!(
                        "{} seal {}: {:?} before ours {f:?}, the line's {:?}",
                        e.frame, e.id, e.op, e.before
                    ));
                    f = e.before;
                }
                let ans = if skip { false } else { apply(&mut f, &e.op) };
                if let Op::Activate { r: rr, .. } = e.op {
                    r.activates += 1;
                    if ans == rr {
                        r.activate_answer_same += 1;
                    }
                }
                if words_eq(&f.w, &e.after.w) && f.named == e.after.named && f.flags == e.after.flags {
                    r.event_same += 1;
                } else {
                    r.first_diff.get_or_insert(format!(
                        "{} seal {}: {:?} ours {f:?}, the line's {:?}",
                        e.frame, e.id, e.op, e.after
                    ));
                    f = e.after;
                }
                ours.insert(e.id, f);
            }
            _ => {}
        }
    }
    r
}

fn words_eq(a: &Words, b: &Words) -> bool {
    a.hold == b.hold
        && a.held_once == b.held_once
        && a.mode == b.mode
        && a.seq == b.seq
        && a.m5f == b.m5f
        && a.m60.to_bits() == b.m60.to_bits()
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
