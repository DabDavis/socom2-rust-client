//! Lane S19: the AI anim's hold on the throttles -- the controller's sound word (m_sound, m_sound_time,
//! m_sound_priority at 0x75C-0x764) and the functions that read and write it, held to socom-port lane S19's
//! lines (and lane S17's `J`):
//!
//! - `func_00571010` (an AI anim made when the alertness band reaches the priority's level: the word set to it,
//!   its time the clock plus data_0064FE50, the priority's low byte the band) -- `[ai] <id> J`;
//! - `func_00571150` (the anim played: the word forgotten first; whether the body took it is the record's: the
//!   SEAL's blend stack, a held anim, the top blend's test) -- `[ai] <id> N`;
//! - `func_005712F0` (the anim still holds: on top of the body's blends, and for the word's own anim not past
//!   its time and, with priority bit 8, the band not past the level -- else the word forgotten) -- `[ai] <id> O`;
//! - `func_0056C550`'s use of it (the end of PreTick): held, all four throttles 0 and nothing else; not held,
//!   the word forgotten before the ramp.
//!
//! Fed: the top blend's anim type (the body's blend stack, the O line's `top`), the alertness (the O line's
//! `aw`: m_aware's value), func_00571150's answer (the N line's), the J line's band (GetAiAware). Ours: the
//! clock ([`crate::target::Clock`]) and the word.
//!
//! The record's port bug this lane fixed (decomp, Z_PORT): func_005712F0 read the blend stack at MW's 0x1C0
//! where the host's CZSealBody has it at 0x1B4 -- on the host the hold never held (s17-meet's teammate 6 let
//! go of its callout's anim the frame after making it; the PS2 holds it while the anim plays).
use crate::record::hexf;

/// The word: the anim (-1 none), its time, the priority word.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Word {
    pub anim: i32,
    pub time: f32,
    pub pri: u32,
}

impl Default for Word {
    fn default() -> Word {
        Word { anim: -1, time: 0.0, pri: 0 }
    }
}

/// What the hold reads besides the word: data_0064FE50 (the anim's duration) and the alert bands.
#[derive(Clone, Copy, Debug)]
pub struct Consts {
    pub duration: f32,
    pub bands: [f32; 5],
}

impl Consts {
    pub fn new(zsealetc: &overlay::Overlay) -> Option<Consts> {
        let w = |va: u32| zsealetc.at(va, 4).map(|b| f32::from_le_bytes(b.try_into().unwrap()));
        let mut bands = [0.0; 5];
        for (i, b) in bands.iter_mut().enumerate() {
            *b = w(0x0065_C700 + 4 * i as u32)?;
        }
        Some(Consts { duration: w(0x0064_FE50)?, bands })
    }
    /// AlertBand / GetAiAware: the first band whose ceiling the value is under, else 4.
    pub fn band(&self, x: f32) -> i32 {
        (0..5).find(|&b| x < self.bands[b]).unwrap_or(4) as i32
    }
}

/// func_005712F0(anim): whether the anim holds (on top), the word's own anim dropped once its time passes or,
/// with priority bit 8, once the band passes its level. `neg_no_time` leaves the time test out.
pub fn holds(k: &Consts, w: &mut Word, anim: i32, top: i32, clock: f32, aware: f32, neg_no_time: bool) -> bool {
    holds_with(k, w, anim, top, clock, aware, neg_no_time, false)
}

/// [`holds`] with the negative controls: `neg_no_top` takes the anim as on top whatever the body holds.
#[allow(clippy::too_many_arguments)]
pub fn holds_with(k: &Consts, w: &mut Word, anim: i32, top: i32, clock: f32, aware: f32, neg_no_time: bool, neg_no_top: bool) -> bool {
    if anim == -1 {
        return false;
    }
    let mut r = top == anim || neg_no_top;
    if r && anim == w.anim {
        if !neg_no_time && clock > w.time {
            w.anim = -1;
            r = false;
        } else if w.pri & 0x100 != 0 {
            let level = (w.pri & 0xff) as i32;
            if level < k.band(aware) {
                w.anim = -1;
                r = false;
            }
        }
    }
    r
}

/// func_00571010's word once func_00571150 answered `made` (band <= level asked it): set to the anim.
pub fn made(k: &Consts, w: &mut Word, anim: i32, pri: u32, band: i32, clock: f32) {
    w.anim = anim;
    w.time = k.duration + clock;
    w.pri = (pri & !0xff) | band as u32;
}

/// (lane aibody15) func_00609530's four lists (seal_airesponse.cpp: filled on the first call from the AnimTypes statics
/// 0x3DF010.., by the record's `T` names -- the OVL1 address's last four hex digits).
pub const ORDER_LISTS: [&[&str]; 4] = [
    &["F010", "F018", "F020", "F028", "F030"],
    &["F048", "F050", "F058", "F060", "F068"],
    &["EFB0"],
    &["EFC8", "EFB8", "EFD8", "F008", "F000"],
];

/// (lane aibody15) func_00609530(kind): PickAnim -- `rand() % count` (RandIndex(count - 1): no draw for a list of one), the
/// type the static holds. A static InitializeAnimNames does not define is refused (never a type of our own).
pub fn pick_order(types: &std::collections::HashMap<String, i32>, kind: usize, draw: &mut dyn FnMut() -> i32) -> Result<i32, String> {
    let l = ORDER_LISTS.get(kind).ok_or("func_00609530: a kind past its four lists")?;
    let i = if l.len() == 1 { 0 } else { (draw() % l.len() as i32) as usize };
    types.get(l[i]).copied().ok_or_else(|| format!("func_00609530: AnimTypes static 0x3D{} not among InitializeAnimNames'", l[i]))
}

/// (lane aibody15) func_00571010(ai, anim, pri, state)'s controller side: the band against the priority's level -- `None`
/// when above it (nothing called), else func_00571150 asked (`play`: its body side, the word forgotten first) and, made,
/// the word set ([`made`]).
pub fn order(k: &Consts, w: &mut Word, anim: i32, pri: u32, band: i32, clock: f32, play: impl FnOnce() -> Result<bool, String>) -> Result<Option<bool>, String> {
    if band > (pri & 0xff) as i32 {
        return Ok(None);
    }
    w.anim = -1;
    let r = play()?;
    if r {
        made(k, w, anim, pri, band, clock);
    }
    Ok(Some(r))
}

/// A line this module reads.
#[derive(Clone, Debug)]
enum Ev {
    /// PreTick's entry
    P,
    /// StateTick's end: the word
    T { anim: i32, time: f32 },
    /// PreTick's end
    G,
    /// func_005712F0: anim, top, word before (anim, time, pri), aware, clock; after: r, anim
    O { anim: i32, top: i32, before: Word, aware: f32, ck: f32, r: bool, after: i32 },
    /// func_00571150: anim, played, word after
    N { anim: i32, r: bool, after: i32 },
    /// func_00571010: anim, pri, band, word before; after: made, the word
    J { anim: i32, pri: u32, band: i32, r: bool, after: Word },
}

fn parse_seal(log: &str, id: u32) -> Vec<(usize, Ev)> {
    let pre = format!("[ai] {id} ");
    let mut v = Vec::new();
    let mut frame = 0usize;
    for line in log.lines() {
        if let Some(rest) = line.strip_prefix("[sim] F ") {
            frame = rest.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(frame);
            continue;
        }
        let Some(rest) = line.strip_prefix(pre.as_str()) else { continue };
        let t: Vec<&str> = rest.split_whitespace().collect();
        let at = |k: &str, from: usize| t.iter().skip(from).position(|x| *x == k).map(|i| i + from);
        let int = |i: usize| t.get(i).and_then(|x| x.parse::<i32>().ok());
        let f = |i: usize| t.get(i).and_then(|x| hexf(x));
        let arrow = t.iter().position(|x| *x == "->").unwrap_or(t.len());
        let e = match t.first() {
            Some(&"p") => Some(Ev::P),
            Some(&"g") => Some(Ev::G),
            Some(&"t") => (|| {
                let s = at("snd", 0)?;
                Some(Ev::T { anim: int(s + 1)?, time: f(s + 2)? })
            })(),
            Some(&"O") => (|| {
                let s = at("snd", 0)?;
                let s2 = at("snd", arrow)?;
                Some(Ev::O {
                    anim: int(1)?,
                    top: int(at("top", 0)? + 1)?,
                    before: Word { anim: int(s + 1)?, time: f(s + 2)?, pri: u32::from_str_radix(t.get(at("pri", 0)? + 1)?, 16).ok()? },
                    aware: f(at("aw", 0)? + 1)?,
                    ck: f(at("ck", 0)? + 1)?,
                    r: t.get(at("r", arrow)? + 1)? == &"1",
                    after: int(s2 + 1)?,
                })
            })(),
            Some(&"N") => (|| Some(Ev::N { anim: int(1)?, r: t.get(at("r", arrow)? + 1)? == &"1", after: int(at("snd", arrow)? + 1)? }))(),
            // J <anim> <pri> <stance> band <b> snd <s> <time> -> r <made> snd <s'> <time'> <pri word> ra
            Some(&"J") => (|| {
                let s2 = at("snd", arrow)?;
                Some(Ev::J {
                    anim: int(1)?,
                    pri: u32::from_str_radix(t.get(2)?, 16).ok()?,
                    band: int(at("band", 0)? + 1)?,
                    r: t.get(at("r", arrow)? + 1)? == &"1",
                    after: Word { anim: int(s2 + 1)?, time: f(s2 + 2)?, pri: u32::from_str_radix(t.get(s2 + 3)?, 16).ok()? },
                })
            })(),
            _ => None,
        };
        if let Some(e) = e {
            v.push((frame, e));
        }
    }
    v
}

/// What [`run`] found for one SEAL.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// O lines: the word before ours, the answer and the word after ours
    pub o_lines: usize,
    pub o_same: usize,
    /// of them func_0056C550's (between StateTick's end and PreTick's): and held
    pub o_ramp: usize,
    pub held: usize,
    /// J lines (func_00571010): the word after ours
    pub j_lines: usize,
    pub j_same: usize,
    pub n_lines: usize,
    pub n_same: usize,
    /// t lines: the word ours
    pub t_lines: usize,
    pub t_same: usize,
    /// the O lines' clock ours
    pub ck_same: usize,
    pub first_diff: Option<String>,
    /// by frame: func_0056C550 held the throttles (ours)
    pub held_frames: std::collections::BTreeSet<usize>,
}

/// Negative controls.
#[derive(Clone, Copy, Debug, Default)]
pub struct Neg {
    /// func_005712F0 without its time test
    pub no_time: bool,
    /// func_0056C550 does not forget the word when not held
    pub keep_word: bool,
    /// func_005712F0 without its top-blend test
    pub no_top: bool,
}

/// One SEAL's word run through its lines in order, the O and N lines nested as the calls nest (an O line printed
/// just before an N line of the same anim is func_00571150's own question; an N line just before a J line of
/// the same anim is func_00571010's call).
pub fn run(log: &str, id: u32, k: &Consts, clock: &crate::target::Clock, neg: Neg) -> Report {
    let ev = parse_seal(log, id);
    let mut r = Report::default();
    let mut w = Word::default();
    let mut after_t = false;
    let mut seen_t = false;
    let diff = |r: &mut Report, s: String| {
        r.first_diff.get_or_insert(s);
    };
    let mut i = 0;
    while i < ev.len() {
        let (frame, e) = &ev[i];
        let ck = clock.get(*frame).unwrap_or(f32::NAN);
        // the nesting: J ( N ( O ) )
        let nested_o_in_n = |j: usize| matches!((&ev[j].1, ev.get(j + 1).map(|x| &x.1)), (Ev::O { anim, .. }, Some(Ev::N { anim: a2, .. })) if anim == a2);
        match e {
            Ev::P => after_t = false,
            Ev::T { anim, time } if r.t_lines == 0 && !seen_t => {
                // the word as the run starts (the constructor's: m_sound 0, not -1): the record's
                seen_t = true;
                after_t = true;
                w.anim = *anim;
                w.time = *time;
            }
            Ev::T { anim, time } => {
                after_t = true;
                r.t_lines += 1;
                if *anim == w.anim && (w.anim == -1 || time.to_bits() == w.time.to_bits()) {
                    r.t_same += 1;
                } else {
                    diff(&mut r, format!("{frame} t: ours {w:?}, the port's {anim} {time}"));
                    w.anim = *anim;
                    w.time = *time;
                }
            }
            Ev::G => after_t = false,
            Ev::O { .. } | Ev::N { .. } => {
                // gather an N (with its O) and a J around it
                let (o, n_at) = if nested_o_in_n(i) { (Some(i), i + 1) } else if matches!(e, Ev::O { .. }) { (Some(i), usize::MAX) } else { (None, i) };
                let j_at = if n_at != usize::MAX && matches!((&ev[n_at].1, ev.get(n_at + 1).map(|x| &x.1)), (Ev::N { anim, .. }, Some(Ev::J { anim: a2, .. })) if anim == a2) {
                    n_at + 1
                } else {
                    usize::MAX
                };
                if n_at != usize::MAX {
                    // func_00571150: forgotten first
                    w.anim = -1;
                }
                if let Some(oi) = o
                    && let Ev::O { anim, top, before, aware, ck: ock, r: rr, after } = &ev[oi].1
                {
                    r.o_lines += 1;
                    if ock.to_bits() == ck.to_bits() {
                        r.ck_same += 1;
                    }
                    let ramp = n_at == usize::MAX && after_t;
                    let same_before = before.anim == w.anim && (w.anim == -1 || (before.time.to_bits() == w.time.to_bits() && before.pri == w.pri));
                    let h = holds_with(k, &mut w, *anim, *top, ck, *aware, neg.no_time, neg.no_top);
                    if ramp {
                        r.o_ramp += 1;
                        if h {
                            r.held += 1;
                            r.held_frames.insert(*frame);
                        } else if !neg.keep_word {
                            // func_0056C550: not held, the word forgotten
                        }
                    }
                    if same_before && h == *rr && w.anim == *after {
                        r.o_same += 1;
                    } else {
                        diff(&mut r, format!("{frame} O: ours {h} {w:?}, the port's {rr} {after} (before {before:?})"));
                        w.anim = *after;
                    }
                    if ramp && !h && !neg.keep_word {
                        w.anim = -1;
                    }
                }
                if n_at != usize::MAX
                    && let Ev::N { r: played, after, .. } = &ev[n_at].1
                {
                    r.n_lines += 1;
                    if w.anim == *after {
                        r.n_same += 1;
                    } else {
                        diff(&mut r, format!("{frame} N: ours {}, the port's {after}", w.anim));
                    }
                    if j_at != usize::MAX
                        && let Ev::J { anim, pri, band, r: jr, after: ja } = &ev[j_at].1
                    {
                        r.j_lines += 1;
                        if *played {
                            made(k, &mut w, *anim, *pri, *band, ck);
                        }
                        if *jr == *played && w.anim == ja.anim && (w.anim == -1 || (w.time.to_bits() == ja.time.to_bits() && w.pri == ja.pri)) {
                            r.j_same += 1;
                        } else {
                            diff(&mut r, format!("{frame} J: ours {w:?}, the port's {ja:?}"));
                            w = *ja;
                        }
                    }
                }
                i = [i, o.unwrap_or(i), if n_at == usize::MAX { i } else { n_at }, if j_at == usize::MAX { i } else { j_at }]
                    .into_iter()
                    .max()
                    .unwrap();
            }
            Ev::J { anim, pri, band, r: jr, after } => {
                // a J with no N inside: the band above the level, nothing played
                r.j_lines += 1;
                let level = (*pri & 0xff) as i32;
                if band > &level && !jr && w.anim == after.anim {
                    r.j_same += 1;
                } else {
                    diff(&mut r, format!("{frame} J alone: {anim} band {band} level {level}, ours {w:?}, the port's {after:?}"));
                    w = *after;
                }
            }
        }
        // func_0056C550 with no word: nothing printed; a word left after a frame's PreTick with no O line is
        // forgotten only by its O line, so nothing to do here
        i += 1;
    }
    r
}
