//! Lane S19: the game clock and the AI's own target -- `CAiTarget` at the controller's 0x67C (ai/ai_target.cpp)
//! -- and the two decisions that read it: CSealCtrlAi::PreTick's look at the target (AI_LOOK 7: the target's
//! place while it is held or seen within two seconds, its last place up to five, else the look dropped) and
//! CSealCtrlAi::AttackTick's shoot direction (`SetGoalDir(4, &target.m_vec, false)`), held to socom-port lane
//! S19's lines:
//!
//! - the clock (`theMission+0xE0`, seal_ai.cpp's data_004365C0: CAiTarget::GetTimeSinceLastSighting's
//!   `theMission.m_time`) is the frames' dT summed in single precision from the first mission frame (the
//!   `p` lines' `ck`);
//! - the target as PreTick finds it (the `p` line's `tg` group: func_0060A850, the entity, its m_alive, the
//!   flags -- bit 9 seen --, m_time_lost_sight, m_time_visible, m_last_pos, m_vec, the entity's m_posW);
//! - the target list's vectors after SensorPreTick and the target after it (`[ai] <id> U`);
//! - the target's three writers (`[ai] <id> Ta`: CAiTarget::SetTarget, its copy func_0060A6A0, OnSetVisible),
//!   each with the entry it was handed and the target after.
//!
//! The target is ours from its writers: the copy (the entry whole, the last place its entity's, the time lost to
//! sight stamped for a new target or the same one no longer seen), SetTarget's stamps (the sighting on a change,
//! the time lost to sight always), OnSetVisible's. Fed: which entry each writer is handed (the calls' arguments --
//! the AI's states, the alertness's pass-on, the events, the sensing all call them; the entries' vectors are
//! checked against the target list's on the U line), the entity's place (the line's own), the validity
//! (func_0060A850's answer on the line). PreTick's look and AttackTick's direction then read only ours.
use crate::record::hexf;

pub type V3 = [f32; 3];

/// The game clock: the frames' dT summed in single precision, from 0 before the first mission frame.
#[derive(Clone, Debug, Default)]
pub struct Clock {
    /// by frame number: the clock during that frame
    pub at: std::collections::BTreeMap<usize, f32>,
}

impl Clock {
    /// From the `[sim] F <n> <field> <dT>` lines: CMission::Tick (`m_timer += dT`) is a scheduler task, so the
    /// clock runs only on the frames the scheduler runs -- those with the player's phase lines (`[sim] a`); a
    /// paused frame (Headquarters' pop-ups, the menu state 3) keeps it.
    pub fn from_log(log: &str) -> Clock {
        Self::from_log_with(log, false)
    }
    /// `every_frame` (a negative control): the clock run on paused frames too.
    pub fn from_log_with(log: &str, every_frame: bool) -> Clock {
        let mut c = Clock::default();
        let mut t = 0.0f32;
        let mut pending: Option<(usize, f32)> = None;
        for line in log.lines() {
            if let Some(rest) = line.strip_prefix("[sim] F ") {
                let v: Vec<&str> = rest.split_whitespace().collect();
                if let (Some(n), Some(dt)) = (v.first().and_then(|x| x.parse().ok()), v.get(2).and_then(|x| hexf(x))) {
                    if every_frame {
                        t += dt;
                    } else {
                        pending = Some((n, dt));
                    }
                    c.at.insert(n, t);
                }
            } else if line.starts_with("[sim] a ")
                && let Some((n, dt)) = pending.take()
            {
                t += dt;
                c.at.insert(n, t);
            }
        }
        c
    }
    pub fn get(&self, frame: usize) -> Option<f32> {
        self.at.get(&frame).copied()
    }
}

/// The AI's target as a line's `tg` group prints it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tg {
    /// func_0060A850: an entity, alive, not an AI asleep
    pub valid: bool,
    /// the entity's id (0: none)
    pub ent: u32,
    pub alive: bool,
    /// the CTarget's m_flags (bit 9: seen)
    pub flags: u32,
    pub time_lost_sight: f32,
    pub time_visible: f32,
    pub last_pos: V3,
    pub vec: V3,
    /// the entity's m_posW (zero without one)
    pub pos: V3,
}

impl Tg {
    /// `tg <valid> <id> <alive> <flags> <tls> <tvis> <last xyz> <vec xyz> <pos xyz>`: `t` starts after `tg`.
    pub fn parse(t: &[&str]) -> Option<Tg> {
        let f = |i: usize| t.get(i).and_then(|x| hexf(x));
        Some(Tg {
            valid: *t.first()? == "1",
            ent: t.get(1)?.parse().ok()?,
            alive: *t.get(2)? == "1",
            flags: u32::from_str_radix(t.get(3)?, 16).ok()?,
            time_lost_sight: f(4)?,
            time_visible: f(5)?,
            last_pos: [f(6)?, f(7)?, f(8)?],
            vec: [f(9)?, f(10)?, f(11)?],
            pos: [f(12)?, f(13)?, f(14)?],
        })
    }
    /// TargetHeld: valid and seen (bit 9 of the flags, the controller's m_6a8)
    pub fn held(&self) -> bool {
        self.valid && self.flags & 0x200 != 0
    }
}

/// `CAiTarget::GetTimeSinceLastSighting`: the clock less m_time_lost_sight.
pub fn time_since_last_sighting(clock: f32, tls: f32) -> f32 {
    clock - tls
}

/// PreTick's look at its target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PreLook {
    /// SetLookPosW(AI_LOOK 7, point)
    Pos(V3),
    /// ClearLook(AI_LOOK 7)
    Clear,
}

/// CSealCtrlAi::PreTick's look, after CAiTarget::Tick (`dropped`: the target given up for being invalid or on
/// the SEAL's side): lost unless valid and either held or seen within 5 s; not lost, the entity's place while
/// held or within 2 s, else its last place. `neg_lost_at` replaces the 5 s (a negative control).
pub fn pre_tick_look(t: &Tg, dropped: bool, clock: f32, tls: f32, lost_after: f32) -> PreLook {
    let valid = t.valid && !dropped;
    let held = valid && t.flags & 0x200 != 0;
    let mut lost = true;
    if valid {
        lost = if !held { time_since_last_sighting(clock, tls) > lost_after } else { false };
    }
    if lost {
        return PreLook::Clear;
    }
    let s = time_since_last_sighting(clock, tls);
    if held || s < 2.0 { PreLook::Pos(t.pos) } else { PreLook::Pos(t.last_pos) }
}

/// One target of a `U` line: the entity, its m_vec, its m_flags.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UEntry {
    pub id: u32,
    pub vec: V3,
    pub flags: u32,
}

/// `[ai] <id> U`: the AI's target and its list after SensorPreTick.
#[derive(Clone, Debug, Default)]
pub struct ULine {
    pub frame: usize,
    pub id: u32,
    pub tg: Tg,
    pub list: Vec<UEntry>,
}

/// A line of the record this module reads, in the record's order.
#[derive(Clone, Debug)]
pub enum Ev {
    /// PreTick's entry: the clock and the target
    P { frame: usize, id: u32, ck: f32, tg: Tg },
    U(ULine),
    /// OnSetTargetVisible (CSealCtrlAi's, `W 1`): the target's entity, seen
    W { frame: usize, id: u32, target: u32, visible: bool },
    /// the depth-0 look call with AI_LOOK 7 (PreTick's): a point, or a ClearLook
    Look { frame: usize, id: u32, call: PreLook },
    /// SetGoalDir(4, dir, false) at depth 0 (AttackTick's): the direction
    Shoot { frame: usize, id: u32, dir: V3 },
    /// one of the target's writers (`Ta`): S CAiTarget::SetTarget, C func_0060A6A0, V OnSetVisible -- the
    /// argument (the entry handed: entity, m_vec, m_flags; None for a null one), the visible flag, the answer
    /// and the target after
    Ta { frame: usize, id: u32, op: char, dp: i32, arg: Option<(u32, V3, u32)>, vis: bool, ans: bool, after: Tg },
}

/// The record's lines this module reads, in order.
pub fn parse(log: &str) -> Vec<Ev> {
    let mut v = Vec::new();
    let mut frame = 0usize;
    for line in log.lines() {
        if let Some(rest) = line.strip_prefix("[sim] F ") {
            frame = rest.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(frame);
            continue;
        }
        let Some(rest) = line.strip_prefix("[ai] ") else { continue };
        let t: Vec<&str> = rest.split_whitespace().collect();
        let (Some(id), Some(kind)) = (t.first().and_then(|x| x.parse::<u32>().ok()), t.get(1)) else {
            continue;
        };
        let at = |k: &str| t.iter().position(|x| *x == k);
        let f = |i: usize| t.get(i).and_then(|x| hexf(x));
        match *kind {
            "p" => {
                if let (Some(c), Some(g)) = (at("ck"), at("tg"))
                    && let (Some(ck), Some(tg)) = (f(c + 1), Tg::parse(&t[g + 1..]))
                {
                    v.push(Ev::P { frame, id, ck, tg });
                }
            }
            "U" => {
                let p = || -> Option<ULine> {
                    let g = at("tg")?;
                    let tg = Tg::parse(&t[g + 1..])?;
                    let n_at = g + 16;
                    if t.get(n_at) != Some(&"n") {
                        return None;
                    }
                    let n: usize = t.get(n_at + 1)?.parse().ok()?;
                    let mut list = Vec::with_capacity(n);
                    for k in 0..n {
                        let b = n_at + 2 + 5 * k;
                        list.push(UEntry {
                            id: t.get(b)?.parse().ok()?,
                            vec: [f(b + 1)?, f(b + 2)?, f(b + 3)?],
                            flags: u32::from_str_radix(t.get(b + 4)?, 16).ok()?,
                        });
                    }
                    Some(ULine { frame, id, tg, list })
                };
                if let Some(u) = p() {
                    v.push(Ev::U(u));
                }
            }
            "W" => {
                if t.get(2) == Some(&"1")
                    && let Some(target) = t.get(3).and_then(|x| x.parse().ok())
                {
                    v.push(Ev::W { frame, id, target, visible: t.get(4) == Some(&"1") });
                }
            }
            "l" => {
                // l <op> <look> ... dp <depth>
                let dp = at("dp").and_then(|i| t.get(i + 1)).and_then(|x| x.parse::<i32>().ok());
                if dp == Some(0) && t.get(3) == Some(&"7") {
                    match t.get(2) {
                        Some(&"P") => {
                            if let (Some(x), Some(y), Some(z)) = (f(4), f(5), f(6)) {
                                v.push(Ev::Look { frame, id, call: PreLook::Pos([x, y, z]) });
                            }
                        }
                        Some(&"X") => v.push(Ev::Look { frame, id, call: PreLook::Clear }),
                        _ => {}
                    }
                }
            }
            "G" => {
                // G <type> <has> <dir xyz> <flat> fwd .. dp <depth>
                let dp = at("dp").and_then(|i| t.get(i + 1)).and_then(|x| x.parse::<i32>().ok());
                if dp == Some(0)
                    && t.get(2) == Some(&"4")
                    && t.get(3) == Some(&"1")
                    && t.get(7) == Some(&"0")
                    && let (Some(x), Some(y), Some(z)) = (f(4), f(5), f(6))
                {
                    v.push(Ev::Shoot { frame, id, dir: [x, y, z] });
                }
            }
            "Ta" => {
                let p = || -> Option<Ev> {
                    let op = t.get(2)?.chars().next()?;
                    let dp = t.get(4)?.parse().ok()?;
                    let arrow = at("->")?;
                    let (arg, vis) = match op {
                        'V' => (None, t.get(5)? == &"1"),
                        _ if t.get(5)? == &"-" => (None, false),
                        _ => (Some((t.get(5)?.parse().ok()?, [f(6)?, f(7)?, f(8)?], u32::from_str_radix(t.get(9)?, 16).ok()?)), false),
                    };
                    let ans = t.get(arrow + 1)? == &"1";
                    let tg = Tg::parse(&t[at("tg")? + 1..])?;
                    Some(Ev::Ta { frame, id, op, dp, arg, vis, ans, after: tg })
                };
                if let Some(e) = p() {
                    v.push(e);
                }
            }
            _ => {}
        }
    }
    v
}

/// The AI's target as this side keeps it: what its writers set.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Target {
    pub ent: u32,
    pub vec: V3,
    pub flags: u32,
    pub tls: f32,
    pub tvis: f32,
    pub last_pos: V3,
}

impl Target {
    fn from_tg(t: &Tg) -> Target {
        Target { ent: t.ent, vec: t.vec, flags: t.flags, tls: t.time_lost_sight, tvis: t.time_visible, last_pos: t.last_pos }
    }
    /// the words a `tg` group shows, bit for bit (the entity's place aside)
    pub fn same(&self, t: &Tg) -> bool {
        let b = |v: V3| v.map(f32::to_bits);
        self.ent == t.ent
            && b(self.vec) == b(t.vec)
            && self.flags == t.flags
            && self.tls.to_bits() == t.time_lost_sight.to_bits()
            && self.tvis.to_bits() == t.time_visible.to_bits()
            && b(self.last_pos) == b(t.last_pos)
    }
}

/// `func_0060A6A0(self, t)`: whether the target changed (another entity, or a null entry: always), taken -- copied whole
/// from the entry handed (none clears the entity alone); with an entry the last place its entity's (`pos`), and
/// the time lost to sight now for a new target, or for the same one that stops being seen (bit 9 gone).
pub fn copy_target(me: &mut Target, arg: Option<(u32, V3, u32)>, pos: V3, now: f32) -> bool {
    // SameTarget: a null entry is never the same (`!a || !b` answers false), whatever the target holds
    let changed = match arg {
        Some((e, _, _)) => e != me.ent,
        None => true,
    };
    let visible = me.flags & 0x200 != 0;
    match arg {
        None => me.ent = 0,
        Some((e, v, f)) => {
            me.ent = e;
            me.vec = v;
            me.flags = f;
        }
    }
    if arg.is_some() {
        me.last_pos = pos;
        if changed || (visible && me.flags & 0x200 == 0) {
            me.tls = now;
        }
    }
    changed
}

/// `CAiTarget::SetTarget(t)` past its copy: a change stamps the acquisition and the sighting, any entry the last
/// place and the time lost to sight.
pub fn set_target(me: &mut Target, changed: bool, arg: bool, pos: V3, now: f32) {
    if changed {
        me.tvis = now;
    }
    if arg {
        me.last_pos = pos;
        me.tls = now;
    }
}

/// `CAiTarget::OnSetVisible(v)`: a valid target's last place taken, and the time it came into sight or went out.
pub fn on_set_visible(me: &mut Target, valid: bool, v: bool, pos: V3, now: f32) {
    if valid {
        me.last_pos = pos;
        if v {
            me.tvis = now;
        } else {
            me.tls = now;
        }
    }
}

/// What [`check`] found for one SEAL.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// the `p` lines whose clock is ours
    pub p_lines: usize,
    pub clock_same: usize,
    pub clock_first_diff: Option<String>,
    /// the target's writers (`Ta` lines): ours after each, from ours before and the call's argument
    pub writes: usize,
    pub write_same: usize,
    pub write_first_diff: Option<String>,
    /// the entries handed whose m_vec is the U line's for that entity (the target list's, as SensorPreTick left it)
    pub args: usize,
    pub args_listed: usize,
    /// the target at PreTick's entry (the `p` lines after this side's first sight of it): ours
    pub p_target: usize,
    pub p_target_same: usize,
    pub p_first_diff: Option<String>,
    /// PreTick's look: ours (the clock, m_time_lost_sight and the last place ours; the validity, the bit 9 and
    /// the entity's place the p line's) against the depth-0 AI_LOOK 7 call after the p line
    pub looks: usize,
    pub look_same: usize,
    pub look_first_diff: Option<String>,
    pub look_pos: usize,
    pub look_last: usize,
    pub look_clear: usize,
    /// AttackTick's shoot direction: our target's m_vec against the G line's argument
    pub shoots: usize,
    pub shoot_same: usize,
    pub shoot_first_diff: Option<String>,
}

/// Per-SEAL negative controls.
#[derive(Clone, Copy, Debug, Default)]
pub struct Neg {
    /// the clock run on paused frames too (`Clock::from_log_with(.., true)` is passed in)
    pub clock_every_frame: bool,
    /// func_0060A6A0 stamping only a new target (not the same one lost to sight)
    pub copy_new_only: bool,
    /// PreTick's look lost after 3 s, not 5
    pub lost_after_3: bool,
    /// the shoot direction taken from the target list's entry as the last U line has it (not the target's copy)
    pub shoot_from_list: bool,
}

/// Every line of one SEAL checked in order: the clock and the target ours through its writers, PreTick's look
/// and the attack's direction from them.
pub fn check(ev: &[Ev], clock: &Clock, id: u32, neg: Neg) -> Report {
    let mut r = Report::default();
    let ck = |f: usize| clock.get(f).unwrap_or(f32::NAN);
    let mut me: Option<Target> = None;
    let mut pending: Option<(usize, Tg, Target)> = None;
    let mut last_u: Option<ULine> = None;
    let mut last_changed = false;
    for e in ev {
        match e {
            Ev::P { frame, id: i, ck: c, tg } if *i == id => {
                r.p_lines += 1;
                let ours = ck(*frame);
                if ours.to_bits() == c.to_bits() {
                    r.clock_same += 1;
                } else if r.clock_first_diff.is_none() {
                    r.clock_first_diff = Some(format!("{frame}: ours {ours}, the port's {c}"));
                }
                match me {
                    Some(m) => {
                        r.p_target += 1;
                        if m.same(tg) {
                            r.p_target_same += 1;
                        } else if r.p_first_diff.is_none() {
                            r.p_first_diff = Some(format!("{frame}: ours {m:?}, the port's {tg:?}"));
                        }
                    }
                    // the run's first: the constructor's words, the record's
                    None => me = Some(Target::from_tg(tg)),
                }
                pending = Some((*frame, *tg, me.unwrap()));
            }
            Ev::Ta { frame, id: i, op, arg, vis, ans, after, .. } if *i == id => {
                let Some(m) = me.as_mut() else { continue };
                let now = ck(*frame);
                r.writes += 1;
                if let Some((e, v, _)) = arg {
                    r.args += 1;
                    if last_u.as_ref().and_then(|u| u.list.iter().find(|x| x.id == *e)).is_some_and(|x| x.vec.map(f32::to_bits) == v.map(f32::to_bits)) {
                        r.args_listed += 1;
                    }
                }
                let ours_ans = match op {
                    'C' => {
                        let before = *m;
                        let c = copy_target(m, *arg, after.pos, now);
                        if neg.copy_new_only && !c && arg.is_some() {
                            m.tls = before.tls;
                        }
                        last_changed = c;
                        c
                    }
                    'S' => {
                        set_target(m, last_changed, arg.is_some(), after.pos, now);
                        false
                    }
                    _ => {
                        on_set_visible(m, after.valid, *vis, after.pos, now);
                        false
                    }
                };
                if m.same(after) && (*op != 'C' || ours_ans == *ans) {
                    r.write_same += 1;
                } else {
                    if r.write_first_diff.is_none() {
                        r.write_first_diff = Some(format!("{frame} {op}: ours {m:?} ({ours_ans}), the port's {after:?} ({ans}) arg {arg:?}"));
                    }
                    *m = Target::from_tg(after);
                }
            }
            Ev::Look { frame, id: i, call } if *i == id => {
                let Some((pf, tg, _)) = pending.take() else { continue };
                if pf != *frame {
                    continue;
                }
                let Some(m) = me else { continue };
                r.looks += 1;
                // the target as CAiTarget::Tick left it (ours: its SetTarget(0) is a writer's line); its validity and
                // its entity's place the p line's while it is the same entity
                let mut t = tg;
                t.valid = tg.valid && m.ent == tg.ent && m.ent != 0;
                t.flags = m.flags;
                t.last_pos = m.last_pos;
                let ours = pre_tick_look(&t, false, ck(*frame), m.tls, if neg.lost_after_3 { 3.0 } else { 5.0 });
                match ours {
                    PreLook::Clear => r.look_clear += 1,
                    PreLook::Pos(p) if p == tg.pos => r.look_pos += 1,
                    PreLook::Pos(_) => r.look_last += 1,
                }
                let same = match (ours, call) {
                    (PreLook::Clear, PreLook::Clear) => true,
                    (PreLook::Pos(a), PreLook::Pos(b)) => a.map(f32::to_bits) == b.map(f32::to_bits),
                    _ => false,
                };
                if same {
                    r.look_same += 1;
                } else if r.look_first_diff.is_none() {
                    r.look_first_diff = Some(format!("{frame}: ours {ours:?}, the port's {call:?} (target {tg:?}, ours {m:?})"));
                }
            }
            Ev::U(u) if u.id == id => last_u = Some(u.clone()),
            Ev::Shoot { frame, id: i, dir } if *i == id => {
                r.shoots += 1;
                let ours = if neg.shoot_from_list {
                    me.and_then(|m| last_u.as_ref().and_then(|u| u.list.iter().find(|x| x.id == m.ent)).map(|x| x.vec))
                } else {
                    me.map(|m| m.vec)
                };
                if ours.is_some_and(|o| o.map(f32::to_bits) == dir.map(f32::to_bits)) {
                    r.shoot_same += 1;
                } else if r.shoot_first_diff.is_none() {
                    r.shoot_first_diff = Some(format!("{frame}: ours {ours:?}, the port's {dir:?}"));
                }
            }
            _ => {}
        }
    }
    r
}
