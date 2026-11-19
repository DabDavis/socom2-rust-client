//! Lane S9: an AI's alert record (seal_ai.cpp's CAlertLevel over the AI's `m_stamp`, 0x324) and the
//! raises that write it -- func_00557F60 (a level raised, added to, or decayed), func_00558030 (a
//! cell, level 2: the line walk blocked, the AI map's repel), func_00558440 (another SEAL met, level
//! 1: the line walk, CollidePlayers) -- and AlertHeld, the test PathFollowTick stops on.
//!
//! Held to the port's `[ai] A` lines (socom-port lane S9: the record before and after each raise,
//! the game's clock, the AI's mode, ShouldAvoid's answer). Not written: the record's tick
//! (func_00556370: the decay after data_006504B8 ticks, the follow step, the avoid and path-recover
//! states it pushes) -- a chain of frames takes the record's state at each raise.
use crate::record::hexf;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Alert {
    pub time: f32,
    pub amount: f32,
    pub level: u8,
    pub c: i32,
    pub m10: f32,
    pub mode: u8,
    /// the cause's cell (its loc word), the SEAL that caused it (its id; 0 none), the avoid flag
    pub loc: u32,
    pub who: u32,
    pub avoid: u8,
}

/// The OVL2 constants the raises read: the decay's scale (0x6504C0), how many changes a level-2
/// record keeps its cell through (0x6504A8), how many cells away a new one restarts it (0x6504B0).
#[derive(Clone, Copy, Debug)]
pub struct Consts {
    pub decay: f32,
    pub keep: i32,
    pub steps: i32,
    /// lane S36: how far, squared, a noise may move before it counts as a new one (OVL2 0x6504A0)
    pub noise_move: f32,
}

impl Consts {
    pub fn new(zsealetc: &overlay::Overlay) -> Option<Consts> {
        let w = |va: u32| zsealetc.at(va, 4).map(|b| <[u8; 4]>::try_from(b).unwrap());
        Some(Consts {
            decay: f32::from_le_bytes(w(0x0065_04C0)?),
            keep: i32::from_le_bytes(w(0x0065_04A8)?),
            steps: i32::from_le_bytes(w(0x0065_04B0)?),
            noise_move: f32::from_le_bytes(w(0x0065_04A0)?),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    None,
    Set,
    Added,
}

impl Alert {
    /// CAiStamp::Reset: level, amount, who and flag cleared, the time the clock's (m_c, m_10, the
    /// mode and the cell kept).
    pub fn reset(&mut self, clock: f32) {
        self.level = 0;
        self.amount = 0.0;
        self.time = clock;
        self.who = 0;
        self.avoid = 0;
    }

    /// func_00557F60: `mode` the AI's m_3f4 (None: no AI, mode 1).
    pub fn raise(&mut self, mode: Option<u8>, level: u8, amount: f32, clock: f32, k: &Consts) -> Change {
        let mut r = Change::None;
        if self.level == level {
            self.amount += amount;
            self.mode = mode.unwrap_or(1);
            r = Change::Added;
        } else if level == 0 {
            self.amount -= amount * k.decay;
            if self.amount <= 0.0 {
                self.amount = 0.0;
                r = Change::Set;
                self.level = 0;
            }
        } else if self.level < level {
            self.level = level;
            self.amount = amount;
            self.time = clock;
            self.mode = mode.unwrap_or(1);
            r = Change::Set;
        }
        if r != Change::None {
            self.c = 0;
        }
        r
    }

    /// AlertHeld and the level asked: an untaken record (m_c 0) at `level`.
    pub fn held(&self, level: u8) -> bool {
        self.c == 0 && self.level == level
    }

    /// func_00558030: a disturbance at a cell (level 2) with the flag.
    pub fn cell(&mut self, mode: Option<u8>, loc: u32, flag: bool, amount: f32, clock: f32, k: &Consts) -> bool {
        let c = self.c;
        match self.raise(mode, 2, amount, clock, k) {
            Change::None => {}
            Change::Set => {
                self.loc = loc;
                self.avoid = flag as u8;
            }
            Change::Added => {
                if flag && self.avoid == 0 {
                    self.amount -= amount;
                    self.c = c;
                } else if !flag && self.avoid != 0 {
                    self.reset(clock);
                    self.raise(mode, 2, amount, clock, k);
                    self.loc = loc;
                    self.avoid = 0;
                } else if flag {
                    self.reset(clock);
                } else if self.loc != loc && (self.c >= k.keep || cell_steps(self.loc, loc) >= k.steps) {
                    self.reset(clock);
                    self.raise(mode, 2, amount, clock, k);
                    self.loc = loc;
                    self.avoid = flag as u8;
                }
            }
        }
        self.held(2)
    }

    /// func_00558440: another SEAL met (level 1). `me` the AI's own SEAL, `who` the SEAL met (0
    /// none) and its m_mapLocValid; `should_avoid` ShouldAvoid(me, who, 25)'s answer (asked only
    /// with `avoid`).
    #[allow(clippy::too_many_arguments)]
    pub fn seal(
        &mut self,
        mode: Option<u8>,
        me: u32,
        who: u32,
        who_loc: u32,
        amount: f32,
        avoid: bool,
        should_avoid: Option<bool>,
        clock: f32,
        k: &Consts,
    ) -> Result<bool, &'static str> {
        if who != 0 && who != me {
            let go = if avoid { should_avoid.ok_or("ShouldAvoid's answer")? } else { true };
            if go {
                match self.raise(mode, 1, amount, clock, k) {
                    Change::None => {}
                    Change::Set => {
                        self.loc = who_loc;
                        self.who = who;
                        self.avoid = avoid as u8;
                    }
                    Change::Added => {
                        if self.who != who {
                            self.reset(clock);
                            self.loc = who_loc;
                            self.who = who;
                            self.amount = amount;
                            self.avoid = avoid as u8;
                        } else if !avoid {
                            self.avoid = 0;
                        }
                    }
                }
            }
        }
        Ok(self.held(1))
    }
}

/// CellSteps: |dx| + |dy| of two loc words' cells (x unsigned, y as ints).
pub fn cell_steps(a: u32, b: u32) -> i32 {
    let (la, lb) = (crate::aimap::Loc::from_word(a), crate::aimap::Loc::from_word(b));
    (la.x.abs_diff(lb.x) + la.y.abs_diff(lb.y)) as i32
}

/// One raise of a record: `[ai] A <level> <ai id> <arg..> <amount> <flag> r <answer> <after: 9>
/// b <before: 9> ck <clock> md <m_3f4> sa <ShouldAvoid | -1> wl <who's m_mapLocValid>`.
#[derive(Clone, Debug)]
pub struct Raise {
    pub frame: usize,
    pub level: u8,
    pub ai: u32,
    /// level 1: the SEAL met's id; level 2: the cell's loc word
    pub arg: u32,
    pub amount: f32,
    pub flag: bool,
    pub answer: bool,
    pub after: Alert,
    pub before: Alert,
    pub clock: f32,
    pub mode: u8,
    pub should_avoid: Option<bool>,
    pub who_loc: u32,
}

fn alert_at(t: &[&str], i: usize) -> Option<Alert> {
    let int = |k: usize| t.get(i + k).and_then(|x| x.parse::<i64>().ok());
    Some(Alert {
        time: hexf(t.get(i)?)?,
        amount: hexf(t.get(i + 1)?)?,
        level: int(2)? as u8,
        c: int(3)? as i32,
        m10: hexf(t.get(i + 4)?)?,
        mode: int(5)? as u8,
        loc: u32::from_str_radix(t.get(i + 6)?, 16).ok()?,
        who: int(7)? as u32,
        avoid: int(8)? as u8,
    })
}

/// One `[ai] A` line (after the prefix): a level-1 or level-2 raise with the before group.
pub fn parse_raise(frame: usize, rest: &str) -> Option<Raise> {
    let t: Vec<&str> = rest.split_whitespace().collect();
    let level: u8 = match t.first().and_then(|x| x.parse().ok()) {
        Some(l @ (1 | 2)) => l,
        _ => return None,
    };
    let at = |k: &str| t.iter().position(|x| *x == k);
    let (r, b, ck, md, sa, wl) = (at("r")?, at("b")?, at("ck")?, at("md")?, at("sa")?, at("wl")?);
    Some(Raise {
        frame,
        level,
        ai: t.get(1)?.parse().ok()?,
        arg: if level == 1 {
            t.get(2)?.parse().ok()?
        } else {
            u32::from_str_radix(t.get(2)?, 16).ok()?
        },
        amount: hexf(t.get(3)?)?,
        flag: t.get(4)? == &"1",
        answer: t.get(r + 1)? == &"1",
        after: alert_at(&t, r + 2)?,
        before: alert_at(&t, b + 1)?,
        clock: hexf(t.get(ck + 1)?)?,
        mode: t.get(md + 1)?.parse().ok()?,
        should_avoid: match *t.get(sa + 1)? {
            "-1" => None,
            x => Some(x == "1"),
        },
        who_loc: u32::from_str_radix(t.get(wl + 1)?, 16).ok()?,
    })
}

/// Every level-1 and level-2 raise of a record with the before group (records after socom-port
/// lane S9's second trace commit).
pub fn raises(log: &str) -> Vec<Raise> {
    let mut v = Vec::new();
    let mut frame = 0usize;
    for line in log.lines() {
        if let Some(rest) = line.strip_prefix("[sim] F ") {
            frame = rest.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(frame);
            continue;
        }
        let Some(rest) = line.strip_prefix("[ai] A ") else { continue };
        if let Some(x) = parse_raise(frame, rest) {
            v.push(x);
        }
    }
    v
}

/// A raise run here from its before state: (the answer, the record after).
pub fn replay(x: &Raise, k: &Consts) -> Result<(bool, Alert), &'static str> {
    let mut a = x.before;
    let ans = match x.level {
        1 => a.seal(Some(x.mode), x.ai, x.arg, x.who_loc, x.amount, x.flag, x.should_avoid, x.clock, k)?,
        2 => a.cell(Some(x.mode), x.arg, x.flag, x.amount, x.clock, k),
        _ => return Err("a level not written"),
    };
    Ok((ans, a))
}

/// Lane S25: the alert record carried frame to frame through its writers (the stamp the AI's move reads:
/// the `p`/`g` lines' `stamp` and `al` -- m_level, m_amount, m_c), held where the record shows it.
#[derive(Clone, Debug, Default)]
pub struct CarryReport {
    /// the checks: each `p` and `g` line (level, amount, m_c) and each L / A line's before (every field)
    pub checks: usize,
    pub same: usize,
    pub first_diff: Option<(usize, String)>,
    /// the writers run here: func_00556370's ticks, the raises (func_00558030 / func_00558440), each
    /// refusal of a tick (then the record's after is taken)
    pub ticks: usize,
    pub raises: usize,
    /// the states' resets run (the stack's signals on the `P` lines)
    pub resets: usize,
    /// lane S36: pushes inside func_00556370 (a `P` line right before the SEAL's `L`): the reset the tick's own
    pub tick_pushes: usize,
    /// lane S36: the noise raises (func_005582C0, `[ai] A 4`) run, and those whose cell was the record's (no AI map)
    pub noises: usize,
    pub noise_loc_fed: usize,
    pub refused: std::collections::BTreeMap<&'static str, usize>,
    /// the record's start taken once (the first `p` line)
    pub fed: usize,
    /// the word's upper bytes (CAiStamp's padding 0x9-0xB) as the record shows them, each distinct value
    pub pad: std::collections::BTreeSet<u32>,
    /// ours where each `p` and `g` line reads it: (frame, 'p' | 'g') -> (m_level, m_amount, m_c)
    pub at: std::collections::BTreeMap<(usize, char), (u8, f32, i32)>,
}

/// What [`carry`] leaves out, each a negative control.
#[derive(Clone, Copy, Debug, Default)]
pub struct CarryNeg {
    /// func_00556370 not run (the record kept through the ticks)
    pub no_tick: bool,
    /// the raises not run
    pub no_raise: bool,
    /// the states' resets (CAiSAvoid's signals 1 and 2, CAiSPathRecover's 0) not run
    pub no_reset: bool,
    /// lane S36: a push inside func_00556370 reset as any other (before the tick's `L` line is checked)
    pub tick_push_reset: bool,
    /// lane S36: the noise raise (func_005582C0) not run
    pub no_noise: bool,
}

/// AI_STATE_AVOID and AI_STATE_PATHRECOVER (their OnSignals reset the record)
pub const AVOID_STATE: i32 = 3;
pub const PATHRECOVER_STATE: i32 = 16;

/// Lane S25: `id`'s alert record carried through a record's log in its order: started from the first `p`
/// line's (the record's, once), each func_00556370 (its `L` line's inputs but the record ours:
/// `crate::tick::alert_tick`, with the way past of the `Y` line before it), each raise (`A` lines:
/// [`Alert::seal`] / [`Alert::cell`] from ours -- the line walk's inside PreTick, CollidePlayers' after it),
/// held to every `L` and `A` line's before and the `p` and `g` lines' level, amount and m_c.
pub fn carry(log: &str, id: u32, tk: &crate::tick::TickConsts, k: &Consts, neg: CarryNeg) -> CarryReport {
    carry_with(log, id, tk, k, neg, None)
}

/// The noise's record at a point (`func_005582C0`, level 4: the lost ground's alert, 0x5B0420's call):
/// a first one keeps the point and its cell (`loc`, GetLocation's); more of it add up unless it moved
/// `noise_move` (squared, flat) or more away, which restarts the record on the new point. `at` is the
/// record's point as the last raise left it. Whether the record now holds an untaken level 4.
pub fn noise(a: &mut Alert, at: &mut [f32; 3], mode: Option<u8>, pos: [f32; 3], loc: u32, amount: f32, clock: f32, k: &Consts) -> bool {
    match a.raise(mode, 4, amount, clock, k) {
        Change::None => {}
        Change::Set => {
            *at = pos;
            a.loc = loc;
        }
        Change::Added => {
            let (dx, dz) = (at[0] - pos[0], at[2] - pos[2]);
            if !(dx * dx + dz * dz < k.noise_move) {
                a.reset(clock);
                a.raise(mode, 4, amount, clock, k);
                *at = pos;
                a.loc = loc;
            }
        }
    }
    a.held(4)
}

/// [`carry`] with the AI map (lane S36): the noise raise's cell ours (GetLocation of its point); without it
/// the record's (counted in `noise_loc_fed`)
pub fn carry_with(
    log: &str,
    id: u32,
    tk: &crate::tick::TickConsts,
    k: &Consts,
    neg: CarryNeg,
    maps: Option<&crate::aimap::AiMaps>,
) -> CarryReport {
    let mut r = CarryReport::default();
    // lane S36: the noise record's point (CAiStamp's m_pos: not traced)
    let mut noise_at = [0.0f32; 3];
    let mut ours: Option<Alert> = None;
    let full = |a: &Alert| {
        (a.time.to_bits(), a.amount.to_bits(), a.level, a.c, a.m10.to_bits(), a.mode, a.loc, a.who, a.avoid)
    };
    let check = |r: &mut CarryReport, n: usize, what: &str, ok: bool, detail: &dyn Fn() -> String| {
        r.checks += 1;
        if ok {
            r.same += 1;
        } else if r.first_diff.is_none() {
            r.first_diff = Some((n, format!("{what}: {}", detail())));
        }
    };
    let pre = format!("[ai] {id} ");
    let (mut n, mut dt) = (0usize, f32::NAN);
    let mut way: Option<bool> = None;
    // a p line's start is taken from the first L or A line after it (the record's before: the full record)
    let mut start_pending = false;
    // the game clock as this SEAL's lines last showed it (CMission::m_timer: one value a frame) and its own stack
    let mut clock = 0.0f32;
    let mut own_stack: Vec<i32> = Vec::new();
    // lane S36: a state's reset from a `P` line, held for the SEAL's next line (the clock it ran at)
    let mut pending_reset: Option<f32> = None;
    for line in log.lines() {
        if let Some(rest) = line.strip_prefix("[sim] F ") {
            let t: Vec<&str> = rest.split_whitespace().collect();
            n = t.first().and_then(|x| x.parse().ok()).unwrap_or(n);
            dt = t.get(2).and_then(|x| hexf(x)).unwrap_or(f32::NAN);
            way = None;
            continue;
        }
        if let Some(rest) = line.strip_prefix("[ai] A 4 ") {
            // lane S36: <id> <x y z> <amount> 0 r <answer> <after> b <before> ck <clock> md <mode> ...
            let t: Vec<&str> = rest.split_whitespace().collect();
            if t.first().and_then(|x| x.parse::<u32>().ok()) != Some(id) {
                continue;
            }
            let at = |key: &str| t.iter().position(|x| *x == key);
            let (Some(ri), Some(bi), Some(ci), Some(mi)) = (at("r"), at("b"), at("ck"), at("md")) else { continue };
            let (Some(after), Some(before), Some(ck), Some(md)) = (
                alert_at(&t, ri + 2),
                alert_at(&t, bi + 1),
                t.get(ci + 1).and_then(|x| hexf(x)),
                t.get(mi + 1).and_then(|x| x.parse::<u8>().ok()),
            ) else {
                continue;
            };
            let (Some(px), Some(py), Some(pz), Some(amount)) =
                (t.get(1).and_then(|x| hexf(x)), t.get(2).and_then(|x| hexf(x)), t.get(3).and_then(|x| hexf(x)), t.get(4).and_then(|x| hexf(x)))
            else {
                continue;
            };
            if let Some(ck0) = pending_reset.take()
                && let Some(a) = ours.as_mut()
            {
                r.resets += 1;
                a.reset(ck0);
            }
            if start_pending {
                start_pending = false;
                ours = Some(before);
                r.fed += 1;
            }
            let Some(a) = ours.as_mut() else { continue };
            check(&mut r, n, "A 4 before", full(a) == full(&before), &|| format!("ours {a:?}, the record's {before:?}"));
            if neg.no_raise || neg.no_noise {
                continue;
            }
            let loc = match maps.and_then(|m| m.location([px, py, pz])) {
                Some(l) => l.word(),
                None => {
                    r.noise_loc_fed += 1;
                    after.loc
                }
            };
            noise(a, &mut noise_at, Some(md), [px, py, pz], loc, amount, ck, k);
            r.noises += 1;
            check(&mut r, n, "A 4 after", full(a) == full(&after), &|| format!("ours {a:?}, the record's {after:?}"));
            continue;
        }
        if let Some(rest) = line.strip_prefix("[ai] A ") {
            let Some(x) = parse_raise(n, rest) else { continue };
            if x.ai != id {
                continue;
            }
            if let Some(ck) = pending_reset.take()
                && let Some(a) = ours.as_mut()
            {
                r.resets += 1;
                a.reset(ck);
            }
            if start_pending {
                start_pending = false;
                ours = Some(x.before);
                r.fed += 1;
            }
            let Some(a) = ours.as_mut() else { continue };
            check(&mut r, n, "A before", full(a) == full(&x.before), &|| format!("ours {a:?}, the record's {:?}", x.before));
            if neg.no_raise {
                continue;
            }
            let mut xi = x.clone();
            xi.before = *a;
            match replay(&xi, k) {
                Ok((_, after)) => {
                    r.raises += 1;
                    *a = after;
                }
                Err(e) => {
                    *r.refused.entry(e).or_default() += 1;
                    *a = x.after;
                }
            }
            continue;
        }
        let Some(rest) = line.strip_prefix(pre.as_str()) else { continue };
        let t: Vec<&str> = rest.split_whitespace().collect();
        if let Some(ck) = pending_reset.take() {
            if t.first() == Some(&"L") && !neg.tick_push_reset {
                r.tick_pushes += 1;
            } else if let Some(a) = ours.as_mut() {
                r.resets += 1;
                a.reset(ck);
            }
        }
        match t.first().copied() {
            Some("p") | Some("g") => {
                let at = |key: &str| t.iter().position(|x| *x == key).map(|i| &t[i + 1..]);
                let Some(stamp) = at("stamp").and_then(|v| v.first()).and_then(|x| u32::from_str_radix(x, 16).ok()) else {
                    continue;
                };
                let al = at("al").and_then(|v| Some((hexf(v.first()?)?, v.get(1)?.parse::<i32>().ok()?)));
                if let Some(ck) = at("ck").and_then(|v| v.first()).and_then(|x| hexf(x)) {
                    clock = ck;
                }
                r.pad.insert(stamp >> 8);
                match ours {
                    None => start_pending = true,
                    Some(a) => {
                        r.at.insert((n, if t[0] == "p" { 'p' } else { 'g' }), (a.level, a.amount, a.c));
                        let (amount, c) = al.unwrap_or((a.amount, a.c));
                        let ok = a.level == (stamp & 0xff) as u8 && a.amount.to_bits() == amount.to_bits() && a.c == c;
                        check(&mut r, n, t[0], ok, &|| {
                            format!("ours level {} amount {} c {}, the record's {stamp:08x} {amount} {c}", a.level, a.amount, a.c)
                        });
                    }
                }
            }
            Some("P") => {
                // the controller's own stack's ops (`sub 0`): CAiSAvoid's signals 1 (left: a pop or a set) and 2
                // (covered by a push) and CAiSPathRecover's 0 (entered) reset the record (CAiStamp::Reset at the
                // frame's clock)
                let at = |key: &str| t.iter().position(|x| *x == key);
                let (Some(op), Some(kind)) = (t.get(1).and_then(|x| x.chars().next()), t.get(2).and_then(|x| x.parse::<i32>().ok())) else {
                    continue;
                };
                let own = at("sub").and_then(|i| t.get(i + 1)) == Some(&"0");
                let after: Vec<i32> = at("s").map(|i| t[i + 1..].iter().filter_map(|x| x.parse().ok()).collect()).unwrap_or_default();
                if !own {
                    continue;
                }
                let mut resets = 0;
                match op {
                    '-' => resets += (kind == AVOID_STATE) as usize,
                    '+' => {
                        resets += (after.get(1) == Some(&AVOID_STATE)) as usize;
                        resets += (kind == PATHRECOVER_STATE) as usize;
                    }
                    '=' => {
                        resets += (own_stack.first() == Some(&AVOID_STATE)) as usize;
                        resets += (kind == PATHRECOVER_STATE) as usize;
                    }
                    _ => {}
                }
                own_stack = after;
                if resets > 0 && !neg.no_reset && ours.is_some() {
                    // lane S36: held until the SEAL's next line -- a push printed right before its `L` line is
                    // func_00556370's own (the recovery's PushAiState inside the tick: the `L` line is printed
                    // after the call, its before read at entry), the reset then the tick's ([`crate::tick::
                    // alert_tick`]'s recover arm); walker 23 at s34-refuseC frame 4135 (PATHRECOVER pushed in the
                    // tick, reset twice)
                    pending_reset = Some(clock);
                }
                continue;
            }
            Some("Y") => {
                way = crate::tick::parse_y(&t[1..]).map(|y| crate::tick::way_past(&y).r);
            }
            Some("L") => {
                let Some(l) = crate::tick::parse_l(&t[1..]) else { continue };
                clock = l.clock;
                if start_pending {
                    start_pending = false;
                    ours = Some(l.before);
                    r.fed += 1;
                }
                let Some(a) = ours.as_mut() else { continue };
                check(&mut r, n, "L before", full(a) == full(&l.before), &|| format!("ours {a:?}, the record's {:?}", l.before));
                if neg.no_tick {
                    continue;
                }
                let mut li = l.clone();
                li.before = *a;
                match crate::tick::alert_tick(tk, &li, dt, way.take(), k) {
                    Ok(o) => {
                        r.ticks += 1;
                        *a = o.after;
                    }
                    Err(e) => {
                        *r.refused.entry(e).or_default() += 1;
                        *a = l.after;
                    }
                }
            }
            _ => {}
        }
    }
    r
}
