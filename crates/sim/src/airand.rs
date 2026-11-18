//! Lane S29: the AI's own rand draws -- the bulk of them, `CSealCtrlAi::AttackTick`'s (seal_ai.cpp, OVL2
//! 0x563E10: SensorPreTick's first call, every sensing AI every frame), computed: which of its paths a tick
//! takes, how many draws each makes and what they roll.
//!
//! The draws are RollTime's (`static inline float RollTime(const float *r)`: the minimum, plus the range
//! times `4.656613e-10f * (float)rand()` when the range is not zero) on the controller's two trigger
//! Rfloats -- `m_734` and `m_73c`, each a minimum and a range -- into `m_748` (the first's roll) and `m_744`
//! (the first's plus the second's):
//! - `func_00565B80` (an attack let go): the weapon put in a state, then the two rolled again. AttackTick
//!   calls it -- each frame -- when the AI's state stack lacks flag 2 (`m_stateStack.m_14 & 2`), when it has
//!   no target or one not held (bit 9 of the target's flags) and not seen for 3 s, when the target is not
//!   held or the frame's ray budget is spent (`b`), and when the magazine is empty;
//! - the firing path (the target held, `b`): with `m_fire`'s flag 0x4000000 and its timeout past 3 s
//!   DropAim and the two rolled; the trigger timer `m_744` run down by dT; at 0 or below `func_00565D30`
//!   (the fire mode and `SetTriggerTimes` by the weapon: the two Rfloats set and rolled) and the two rolled
//!   again.
//!
//! What the firing path reads before its timer (ChooseWeapon, the reload, CanAttackTarget, the push of
//! TARGET or PURSUE with its 0.25 chance, func_005658D0, the no-shoot test, the reaction's chance, the aim's
//! dot) is not modelled here: whether a tick reached the timer, `func_00565D30`'s weapon choice and the draws
//! of the chances are the record's (fed, counted). Spraying (func_005659E0: not a Navy SEAL, `m_spraytimer`
//! running) returns before any of it.
//!
//! The record: socom-port lane S29's `[ai] <id> At` (AttackTick: its inputs, the six trigger words before
//! and after, the draws inside), `Ar` (func_00565B80) and `Aw` (func_00565D30), and every `[rand]` line
//! (PLAT_RAND_TRACE=1): the stream replayed from its seed, each draw the LCG's next.
use crate::ai::Lcg;
use crate::record::hexf;
use crate::target::Tg;

/// The game's one source of draws (newlib's rand: [`Lcg`]). The mission lane hands its own stream in.
pub trait Rand {
    fn rand(&mut self) -> i32;
}

impl Rand for Lcg {
    fn rand(&mut self) -> i32 {
        Lcg::rand(self)
    }
}

/// RollTime / Rfloat's `operator float`: `r[0]`, plus `r[1]` times a draw's fraction when `r[1]` is not
/// zero (single precision, no contraction: the port's `-msse2 -mfpmath=sse -ffp-contract=off`).
pub fn roll_time(r: [f32; 2], g: &mut impl Rand) -> f32 {
    if r[1] == 0.0 {
        return r[0];
    }
    let x = 4.656_613e-10f32 * g.rand() as f32;
    r[0] + r[1] * x
}

/// The draws [`roll_time`] takes on an Rfloat.
pub fn roll_draws(r: [f32; 2]) -> u32 {
    u32::from(r[1] != 0.0)
}

/// The controller's trigger words: `m_734` and `m_73c` (minimum, range), `m_744`, `m_748`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Trigger {
    pub t734: [f32; 2],
    pub t73c: [f32; 2],
    pub m744: f32,
    pub m748: f32,
}

impl Trigger {
    pub fn from_words(w: [f32; 6]) -> Trigger {
        Trigger { t734: [w[0], w[1]], t73c: [w[2], w[3]], m744: w[4], m748: w[5] }
    }
    /// bit for bit (the record's hex floats)
    pub fn same(&self, o: &Trigger) -> bool {
        let b = |t: &Trigger| [t.t734[0], t.t734[1], t.t73c[0], t.t73c[1], t.m744, t.m748].map(f32::to_bits);
        b(self) == b(o)
    }
    /// The two rolled (func_00565B80's tail, SetTriggerTimes', the firing path's): `m_748` the first's
    /// roll, `m_744` that plus the second's.
    pub fn roll(&mut self, g: &mut impl Rand) {
        self.m748 = roll_time(self.t734, g);
        self.m744 = self.m748 + roll_time(self.t73c, g);
    }
    /// SEAL_AI_PARAMS' constructor (OVL2 0x60BF40): its CAiTrigger -- these words -- given
    /// `SetTimes(Rfloat(0.5f, 1.2f), Rfloat(0.1f, 0.5f))`: the up time (0x734) the second, the down time
    /// (0x73c) the first, each rolled (`m_marker = m_up_time; m_timer = m_marker + m_dn_time`: the same
    /// two rolls as [`Trigger::roll`]).
    pub fn ai_params(g: &mut impl Rand) -> Trigger {
        let mut t = Trigger { t734: [0.1, 0.5f32 - 0.1f32], t73c: [0.5, 1.2f32 - 0.5f32], m744: 0.0, m748: 0.0 };
        t.roll(g);
        t
    }
    /// The draws one [`Trigger::roll`] takes.
    pub fn roll_draws(&self) -> u32 {
        roll_draws(self.t734) + roll_draws(self.t73c)
    }
    /// SetTriggerTimes (func_00565D30's inline): the second's set first, then the first's, then rolled.
    pub fn set_times(&mut self, a: f32, b: f32, c: f32, d: f32, g: &mut impl Rand) {
        self.t73c = [c, d];
        self.t734 = [a, b];
        self.roll(g);
    }
}

/// What AttackTick reads to choose its path (the `At` line's inputs).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AttackIn {
    pub dt: f32,
    /// the frame's ray budget left (`_diPool.m_8 - _diPool.m_34 > 0`)
    pub b: bool,
    /// the state stack's `m_14`
    pub ss: u32,
    pub navy: bool,
    pub spray: f32,
    pub fire_flags: u32,
    pub fire_timeout: f32,
    /// the game clock and the AI's target
    pub clock: f32,
    pub tg: Tg,
}

/// AttackTick's paths, by what its draws are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Path {
    /// func_005659E0: spraying -- no draws (its ammunition test aside: an empty item stops the spray and
    /// goes on)
    Spray,
    /// no flag 2 on the stack: func_00565B80
    NoFlag2,
    /// no target, or one not held and not seen for 3 s: func_00565B80
    Lost,
    /// a target seen within 3 s but not held, or the ray budget spent: func_00565B80
    NotHeld,
    /// the target held: the firing path
    Fire,
}

/// The path a tick takes from its inputs.
pub fn path(i: &AttackIn) -> Path {
    if !i.navy && i.spray > 0.0 {
        return Path::Spray;
    }
    if i.ss & 2 == 0 {
        return Path::NoFlag2;
    }
    let held = i.tg.held();
    let lost = if i.tg.valid { !held && i.clock - i.tg.time_lost_sight > 3.0 } else { true };
    if lost {
        return Path::Lost;
    }
    if !held || !i.b {
        return Path::NotHeld;
    }
    Path::Fire
}

/// What the firing path's unmodelled part decided (the record's: fed).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FireFed {
    /// the tick reached the trigger timer (past the fire gate, the no-shoot test and the aim's dot)
    pub reached: bool,
    /// the draws before the timer (ChooseWeapon's, the chances')
    pub pre: u32,
    /// the magazine empty (a reload pushed, or a Navy SEAL's refilled): func_00565B80 and the tick
    /// returns -- before the fire gate
    pub empty_mag: bool,
    /// func_00565D30 at the timer's end: its own draws before SetTriggerTimes (the 0.5 chance) and the
    /// times it set (none: no target, nothing set)
    pub d30: Option<(u32, Option<[f32; 4]>)>,
}

/// One AttackTick's draws, in order: `Fed(n)` draws not modelled, `Roll` one roll of the two Rfloats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Fed(u32),
    Roll,
}

/// AttackTick's draws on `tr` (the trigger words as the tick finds them), the steps it took. A path whose
/// own steps are not computed (spraying with draws, the firing path without its fed part) refuses.
pub fn attack_tick(tr: &mut Trigger, i: &AttackIn, fire: Option<&FireFed>, g: &mut impl Rand, steps: &mut Vec<Step>) -> Result<Path, &'static str> {
    let p = path(i);
    match p {
        Path::Spray => {}
        Path::NoFlag2 | Path::Lost | Path::NotHeld => {
            tr.roll(g);
            steps.push(Step::Roll);
        }
        Path::Fire => {
            let f = fire.ok_or("the firing path's gate (fed)")?;
            if f.pre > 0 {
                for _ in 0..f.pre {
                    g.rand();
                }
                steps.push(Step::Fed(f.pre));
            }
            if f.empty_mag {
                tr.roll(g);
                steps.push(Step::Roll);
            } else if f.reached {
                if i.fire_flags & 0x400_0000 != 0 && !(i.fire_timeout <= 3.0) {
                    tr.roll(g);
                    steps.push(Step::Roll);
                }
                tr.m744 -= i.dt;
                if tr.m744 <= 0.0 {
                    let (extra, times) = f.d30.ok_or("func_00565D30 at the timer's end (fed)")?;
                    if extra > 0 {
                        for _ in 0..extra {
                            g.rand();
                        }
                        steps.push(Step::Fed(extra));
                    }
                    if let Some([a, b, c, d]) = times {
                        tr.set_times(a, b, c, d, g);
                        steps.push(Step::Roll);
                    }
                    tr.roll(g);
                    steps.push(Step::Roll);
                }
            }
        }
    }
    Ok(p)
}

/// A count of draws computed and fed (the mission lane's census: the AI's share of a window).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Count {
    pub ours: u64,
    pub fed: u64,
}

/// One `[ai] <id> At` line.
#[derive(Clone, Debug, PartialEq)]
pub struct AtLine {
    pub id: u32,
    pub i: AttackIn,
    pub before: Trigger,
    pub r: bool,
    pub spray_after: f32,
    pub after: Trigger,
    pub nd: u32,
}

fn six(t: &[&str]) -> Option<[f32; 6]> {
    let mut w = [0f32; 6];
    for (k, x) in w.iter_mut().enumerate() {
        *x = hexf(t.get(k)?)?;
    }
    Some(w)
}

fn after_kw<'a>(t: &'a [&'a str], k: &str) -> Option<&'a [&'a str]> {
    t.iter().position(|x| *x == k).map(|i| &t[i + 1..])
}

/// `<dT> <b> ss <x> nv <d> sp <f> ff <x> <f> tt <6> ck <f> tg <...> -> r <d> sp <f> ff <x> <f> tt <6> nd <n>`
/// (`t` after the `At`).
pub fn parse_at(id: u32, t: &[&str]) -> Option<AtLine> {
    let arrow = t.iter().position(|x| *x == "->")?;
    let (a, z) = (&t[..arrow], &t[arrow + 1..]);
    let ff = after_kw(a, "ff")?;
    let i = AttackIn {
        dt: hexf(a.first()?)?,
        b: *a.get(1)? == "1",
        ss: u32::from_str_radix(after_kw(a, "ss")?.first()?, 16).ok()?,
        navy: *after_kw(a, "nv")?.first()? == "1",
        spray: hexf(after_kw(a, "sp")?.first()?)?,
        fire_flags: u32::from_str_radix(ff.first()?, 16).ok()?,
        fire_timeout: hexf(ff.get(1)?)?,
        clock: hexf(after_kw(a, "ck")?.first()?)?,
        tg: Tg::parse(after_kw(a, "tg")?)?,
    };
    Some(AtLine {
        id,
        i,
        before: Trigger::from_words(six(after_kw(a, "tt")?)?),
        r: *after_kw(z, "r")?.first()? == "1",
        spray_after: hexf(after_kw(z, "sp")?.first()?)?,
        after: Trigger::from_words(six(after_kw(z, "tt")?)?),
        nd: after_kw(z, "nd")?.first()?.parse().ok()?,
    })
}

/// One `Ar` (func_00565B80) or `Aw` (func_00565D30) line: the words before and after, the draws inside.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SubLine {
    pub id: u32,
    pub d30: bool,
    pub before: Trigger,
    pub after: Trigger,
    pub nd: u32,
}

pub fn parse_sub(id: u32, d30: bool, t: &[&str]) -> Option<SubLine> {
    let arrow = t.iter().position(|x| *x == "->")?;
    Some(SubLine {
        id,
        d30,
        before: Trigger::from_words(six(after_kw(&t[..arrow], "tt")?)?),
        after: Trigger::from_words(six(after_kw(&t[arrow + 1..], "tt")?)?),
        nd: after_kw(&t[arrow + 1..], "nd")?.first()?.parse().ok()?,
    })
}

/// The negative controls' switches.
#[derive(Clone, Copy, Debug, Default)]
pub struct Neg {
    /// the target's bit 9 (held) not read: the firing path let go as a target not held (the 3 s limit
    /// itself is invisible in the draws -- Lost and NotHeld both reset)
    pub held_ignored: bool,
    /// the timer not run down on the firing path
    pub no_rundown: bool,
    /// the trigger words not carried: each tick's from the record
    pub fed_words: bool,
    /// the rolls' fraction from the draw before (the stream one behind)
    pub draw_behind: bool,
}

/// Held to a record: every draw line stepped from the seed (each the LCG's next: no draw left out of the
/// trace), every At line's path ours, its draws computed where the path is ours (the rolls, their values
/// from the stream at their place) and the trigger words after it ours, carried tick to tick per SEAL.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// draw lines, and those whose value was not the LCG's next
    pub draws: u64,
    pub stream_broken: u64,
    /// At lines; their draws computed (ours) and fed; the ticks whose words after agree
    pub ticks: usize,
    pub count: Count,
    pub words_same: usize,
    pub words_first_diff: Option<String>,
    /// the draw counts agreeing with the line's nd
    pub nd_same: usize,
    pub nd_first_diff: Option<String>,
    /// per path: ticks
    pub paths: std::collections::BTreeMap<String, usize>,
    /// ticks refused (a path not computed)
    pub refused: usize,
    pub refused_first: Option<String>,
    /// the words before a tick not ours (another writer: CTFireMode's trigger, ChooseWeapon elsewhere, the
    /// first tick): fed from the line
    pub words_fed: usize,
    pub words_fed_first: Option<String>,
    /// SEALs whose first tick found the constructor's Rfloats ([`Trigger::ai_params`]: the times ours,
    /// its two rolls at the SEAL's making not traced -- the words fed), and those that did not
    pub words_init: usize,
    pub words_init_other: usize,
    /// firing ticks: reached the timer (fed), func_00565D30 at its end (fed choice)
    pub fire_reached: usize,
    pub fire_d30: usize,
    /// firing ticks that found the magazine empty (func_00565B80 inside: its `Ar` line -- fed)
    pub fire_empty: usize,
    /// per frame: the AI's draws inside AttackTick ours / fed (the mission lane's census)
    pub per_frame: Vec<(usize, Count)>,
}

/// Replay a record's stream and its At lines.
pub fn check(log: &str, neg: Neg) -> Report {
    let mut r = Report::default();
    let mut g = Lcg(0);
    // the draws since the last At line: (value, the LCG state before it)
    let mut pending: Vec<(i32, Lcg)> = Vec::new();
    let mut subs: Vec<(SubLine, usize)> = Vec::new();
    let mut words: std::collections::BTreeMap<u32, Trigger> = Default::default();
    let mut frame = 0usize;
    let mut cur = Count::default();
    for line in log.lines() {
        if let Some(rest) = line.strip_prefix("[rand] ") {
            let t: Vec<&str> = rest.split_whitespace().collect();
            if t.first() == Some(&"seed") {
                if let Some(s) = t.get(1).and_then(|x| x.parse::<u32>().ok()) {
                    g = Lcg::srand(s);
                }
                continue;
            }
            let Some(v) = t.last().and_then(|x| x.parse::<i32>().ok()) else { continue };
            let before = g;
            r.draws += 1;
            if g.rand() != v {
                r.stream_broken += 1;
                // re-sync is impossible from a value alone: keep stepping (every later value fails)
            }
            pending.push((v, before));
            if pending.len() > 4096 {
                pending.drain(..2048);
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("[sim] F ") {
            if frame != 0 || cur != Count::default() {
                r.per_frame.push((frame, cur));
            }
            cur = Count::default();
            frame = rest.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(frame);
            continue;
        }
        let Some(rest) = line.strip_prefix("[ai] ") else { continue };
        let t: Vec<&str> = rest.split_whitespace().collect();
        let (Some(id), Some(kind)) = (t.first().and_then(|x| x.parse::<u32>().ok()), t.get(1)) else { continue };
        match *kind {
            "Ar" | "Aw" => {
                if let Some(s) = parse_sub(id, *kind == "Aw", &t[2..]) {
                    subs.push((s, pending.len()));
                }
            }
            "At" => {
                let Some(at) = parse_at(id, &t[2..]) else { continue };
                r.ticks += 1;
                let nd = at.nd as usize;
                let inside: Vec<(i32, Lcg)> = pending[pending.len().saturating_sub(nd)..].to_vec();
                let start = pending.len().saturating_sub(nd);
                let mine: Vec<(SubLine, usize)> = std::mem::take(&mut subs).into_iter().filter(|s| s.0.id == id).collect();
                pending.clear();
                let mut i = at.i;
                if neg.held_ignored {
                    i.tg.flags &= !0x200;
                }
                let p = path(&i);
                *r.paths.entry(format!("{p:?}")).or_default() += 1;
                let mut tr = match words.get(&id) {
                    Some(w) if !neg.fed_words => *w,
                    Some(_) => at.before,
                    None => {
                        let k = Trigger::ai_params(&mut Lcg(0));
                        if k.t734 == at.before.t734 && k.t73c == at.before.t73c {
                            r.words_init += 1;
                        } else {
                            r.words_init_other += 1;
                        }
                        at.before
                    }
                };
                if !tr.same(&at.before) {
                    r.words_fed += 1;
                    if r.words_fed_first.is_none() {
                        r.words_fed_first = Some(format!("frame {frame} seal {id}: ours {tr:?}, the line's {:?}", at.before));
                    }
                    tr = at.before;
                }
                // the firing path's fed part, from the record: reached the timer when m_744 moved; the draws
                // before it all the tick's but the computed ones (func_00565D30's choice from its Aw line)
                let d30 = mine.iter().find(|s| s.0.d30);
                let fire = (p == Path::Fire).then(|| {
                    let reached = at.after.m744.to_bits() != at.before.m744.to_bits() || d30.is_some();
                    let d30f = d30.map(|(s, _)| {
                        let set = s.after.t734 != s.before.t734 || s.after.t73c != s.before.t73c || s.after.m744.to_bits() != s.before.m744.to_bits();
                        let times = set.then_some([s.after.t734[0], s.after.t734[1], s.after.t73c[0], s.after.t73c[1]]);
                        let own = times.map_or(0, |_| roll_draws(s.after.t734) + roll_draws(s.after.t73c));
                        (s.nd.saturating_sub(own), times)
                    });
                    let empty = mine.iter().any(|s| !s.0.d30);
                    (reached && !empty, d30f, empty)
                });
                // the computed draws' count first (a dry run on a counter), so the fed part before them is
                // the rest of the tick's
                struct Counter(u32);
                impl Rand for Counter {
                    fn rand(&mut self) -> i32 {
                        self.0 += 1;
                        0
                    }
                }
                let fed_of = |reached: bool, d30f: Option<(u32, Option<[f32; 4]>)>, empty_mag: bool| -> Option<FireFed> {
                    let mut c = Counter(0);
                    let mut t2 = tr;
                    let ff = FireFed { reached, pre: 0, empty_mag, d30: d30f };
                    let mut st = Vec::new();
                    attack_tick(&mut t2, &i, Some(&ff), &mut c, &mut st).ok()?;
                    Some(FireFed { pre: (at.nd).checked_sub(c.0)?, ..ff })
                };
                let ff = match fire {
                    Some((reached, d30f, empty)) => match fed_of(reached, d30f, empty) {
                        Some(f) => Some(f),
                        None => {
                            r.refused += 1;
                            if r.refused_first.is_none() {
                                r.refused_first = Some(format!("frame {frame} seal {id}: the firing path's draws more than the line's {}", at.nd));
                            }
                            words.insert(id, at.after);
                            continue;
                        }
                    },
                    None => None,
                };
                if let Some(f) = &ff {
                    r.fire_reached += usize::from(f.reached);
                    r.fire_d30 += usize::from(f.d30.is_some());
                    r.fire_empty += usize::from(f.empty_mag);
                }
                // the stream as it stood before the tick's first draw
                let mut gg = match inside.first() {
                    Some((_, s)) => *s,
                    None => g,
                };
                if neg.draw_behind {
                    // one draw early: the state before the tick's first draw stepped back is not
                    // recoverable, so step one ahead instead (the fraction from the next draw)
                    gg.rand();
                }
                let mut steps = Vec::new();
                let mut tr2 = tr;
                if neg.no_rundown && p == Path::Fire {
                    tr2.m744 += i.dt;
                }
                match attack_tick(&mut tr2, &i, ff.as_ref(), &mut gg, &mut steps) {
                    Ok(_) => {
                        let mut n = 0u32;
                        let mut ours = 0u32;
                        let mut fed = 0u32;
                        for s in &steps {
                            match s {
                                Step::Fed(k) => {
                                    n += k;
                                    fed += k;
                                }
                                Step::Roll => {
                                    let k = tr2.roll_draws();
                                    n += k;
                                    ours += k;
                                }
                            }
                        }
                        // the spray's ammunition test is not modelled: a spraying tick with draws refuses
                        if p == Path::Spray && at.nd != 0 {
                            r.refused += 1;
                            if r.refused_first.is_none() {
                                r.refused_first = Some(format!("frame {frame} seal {id}: spraying with {} draws", at.nd));
                            }
                            words.insert(id, at.after);
                            continue;
                        }
                        if n == at.nd {
                            r.nd_same += 1;
                        } else if r.nd_first_diff.is_none() {
                            r.nd_first_diff = Some(format!("frame {frame} seal {id} ({p:?}): {n} draws ours, the line's {} ({steps:?})", at.nd));
                        }
                        r.count.ours += u64::from(ours);
                        r.count.fed += u64::from(fed);
                        cur.ours += u64::from(ours);
                        cur.fed += u64::from(fed);
                        if tr2.same(&at.after) {
                            r.words_same += 1;
                        } else if r.words_first_diff.is_none() {
                            r.words_first_diff = Some(format!(
                                "frame {frame} seal {id} ({p:?}, {steps:?}, start {start}): ours {tr2:?}, the line's {:?} (before {:?})",
                                at.after, at.before
                            ));
                        }
                        words.insert(id, tr2);
                    }
                    Err(e) => {
                        r.refused += 1;
                        if r.refused_first.is_none() {
                            r.refused_first = Some(format!("frame {frame} seal {id}: {e}"));
                        }
                        words.insert(id, at.after);
                    }
                }
            }
            _ => {}
        }
    }
    r.per_frame.push((frame, cur));
    r
}

/// The look's draws (lane S17's `sim::goal`: SetDefaultLookParams' Rfloat and CAiTimer::Period rolls under
/// the look setters, ClearLook's): every outermost look call that drew, run through [`crate::goal::look_call`]
/// on the record's draws -- ours when the model takes exactly the line's draws and leaves the line's look
/// words, else fed.
#[derive(Clone, Debug, Default)]
pub struct LookCount {
    pub calls: usize,
    pub calls_same: usize,
    pub count: Count,
    pub first_diff: Option<String>,
}

pub fn look_draws(rec: &crate::goal::GoalRecord, k: &crate::goal::LookConsts) -> LookCount {
    use crate::goal::{Call, Draws};
    let mut r = LookCount::default();
    for c in &rec.calls {
        let Call::Look { op, look, before, after, draws, .. } = &c.call else { continue };
        if c.depth != 0 || draws.is_empty() {
            continue;
        }
        r.calls += 1;
        let mut l = *before;
        let mut d = Draws { v: draws, used: 0 };
        let ok = crate::goal::look_call(&mut l, k, *look, op, &mut d).is_ok() && d.used == draws.len() && l.words() == after.words();
        if ok {
            r.calls_same += 1;
            r.count.ours += draws.len() as u64;
        } else {
            r.count.fed += draws.len() as u64;
            if r.first_diff.is_none() {
                r.first_diff = Some(format!("frame {} seal {}: {op:?} took {} of {} draws", c.frame, c.id, d.used, draws.len()));
            }
        }
    }
    r
}
