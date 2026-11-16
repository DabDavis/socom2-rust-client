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
}

impl Consts {
    pub fn new(zsealetc: &overlay::Overlay) -> Option<Consts> {
        let w = |va: u32| zsealetc.at(va, 4).map(|b| <[u8; 4]>::try_from(b).unwrap());
        Some(Consts {
            decay: f32::from_le_bytes(w(0x0065_04C0)?),
            keep: i32::from_le_bytes(w(0x0065_04A8)?),
            steps: i32::from_le_bytes(w(0x0065_04B0)?),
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
        let t: Vec<&str> = rest.split_whitespace().collect();
        let level: u8 = match t.first().and_then(|x| x.parse().ok()) {
            Some(l @ (1 | 2)) => l,
            _ => continue,
        };
        let at = |k: &str| t.iter().position(|x| *x == k);
        let (Some(r), Some(b), Some(ck), Some(md), Some(sa), Some(wl)) = (at("r"), at("b"), at("ck"), at("md"), at("sa"), at("wl")) else {
            continue;
        };
        let p = || -> Option<Raise> {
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
        };
        if let Some(x) = p() {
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
