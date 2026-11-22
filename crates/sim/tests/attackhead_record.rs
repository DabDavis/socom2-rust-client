//! Lane ai18: CSealCtrlAi::AttackTick's head (`sim::aifire::attack_head`, `may_attack`, func_00565B80's let-go) held to
//! every `[ai] <id> At` line of ai17-die-1 / ai17-shoot-1 (SOCOM_ATTACKHEAD_RECS overrides, colon-separated): the
//! line's inputs -- the stack's `m_14` and its states (kind, m_flags), the Navy bit, the spray timer, the trigger
//! words, the clock and the own target (`tg`: func_0060A850, its flags -- bit 9 is TargetHeld's `m_6a8 & 0x200` --
//! and m_time_lost_sight) -- and its outputs: the trigger words after and the draws inside (`nd`, the `[rand]` lines
//! printed before the At line, which the wrapper prints after the call).
//!
//! Held: (1) func_005F7470's bit 2 from the printed stack (`may_attack`) against the line's `m_14 & 2`; (2) every tick
//! the head lets go: the two trigger times rolled from the tick's own draws, bit for bit, and `r` 0; (3) the ticks the
//! head passes on counted with the draws after it (the gate's and the tail's: not compared here).
//!
//! Negative controls (ATTACKHEAD_NEG): 1 TargetHeld ignored (a valid target taken as held). The budget `b` is never
//! decisive here (ignoring it changes nothing: every held target's tick had a ray left).
mod common;

use sim::aifire::{self, Head, HeadIn};
use std::io::BufRead;

fn recs() -> String {
    let h = std::env::var("HOME").unwrap();
    std::env::var("SOCOM_ATTACKHEAD_RECS")
        .unwrap_or_else(|_| format!("{h}/.cache/socom-combat/ai17-die-1:{h}/.cache/socom-combat/ai17-shoot-1"))
}

fn hexf(s: &str) -> f32 {
    sim::record::hexf(s).unwrap_or_else(|| panic!("hex float {s}"))
}

fn after<'a>(t: &'a [&'a str], tag: &str) -> &'a [&'a str] {
    let i = t.iter().position(|w| *w == tag).unwrap_or_else(|| panic!("no {tag} in {t:?}"));
    &t[i + 1..]
}

fn tt(t: &[&str]) -> sim::airand::Trigger {
    let w: Vec<f32> = t[..6].iter().map(|x| hexf(x)).collect();
    sim::airand::Trigger::from_words([w[0], w[1], w[2], w[3], w[4], w[5]])
}

#[derive(Default, Debug)]
struct Count {
    at: usize,
    spray: usize,
    ss: usize,
    ss_same: usize,
    ss_refused: usize,
    letgo: usize,
    letgo_same: usize,
    gate: usize,
    gate_letgo: usize,
    reload: usize,
    gate_nd: std::collections::BTreeMap<usize, usize>,
    out: usize,
    first_bad: Vec<String>,
}

impl Count {
    fn bad(&mut self, s: String) {
        if self.first_bad.len() < 8 {
            self.first_bad.push(s);
        }
    }
}

struct Draws<'a>(&'a [i32], usize);
impl sim::airand::Rand for Draws<'_> {
    fn rand(&mut self) -> i32 {
        let v = self.0.get(self.1).copied().unwrap_or(0);
        self.1 += 1;
        v
    }
}

fn run(log: &str, neg: u32) -> Count {
    let mut c = Count::default();
    let r = gamez::runlog::open(log).expect("the record");
    let mut draws: Vec<i32> = vec![];
    let mut pending: std::collections::HashMap<String, usize> = Default::default();
    for (ln, line) in r.split(b'\n').enumerate() {
        let Ok(line) = line else { break };
        let line = String::from_utf8_lossy(&line);
        if let Some(rest) = line.strip_prefix("[rand] ") {
            if let Some(v) = rest.split(' ').nth(1).and_then(|x| x.parse().ok()) {
                draws.push(v);
                if draws.len() > 64 {
                    draws.drain(..32);
                }
            }
            continue;
        }
        let Some(rest) = line.strip_prefix("[ai] ") else { continue };
        let t: Vec<&str> = rest.split(' ').collect();
        if t.get(1) == Some(&"Fp")
            && let Some(at) = pending.remove(t[0])
        {
            // the gate's own let-go: the magazine empty after (CurMagHasAmmo: RELOAD or NOAMMO pushed, func_00565B80)
            if after(&t, "mag")[0] == "0" {
                c.reload += 1;
            } else {
                c.gate_letgo += 1;
                c.bad(format!("line {at}: SEAL {}: passed on, but the record let go (the magazine not empty)", t[0]));
            }
        }
        if t.get(1) != Some(&"At") {
            continue;
        }
        let id = t[0];
        c.at += 1;
        let arrow = t.iter().position(|w| *w == "->").expect("->");
        let (inp, out) = (&t[..arrow], &t[arrow + 1..]);
        let b = inp[3] == "1";
        let ss = u32::from_str_radix(after(inp, "ss")[0], 16).unwrap();
        let navy = after(inp, "nv")[0] == "1";
        let sp = hexf(after(inp, "sp")[0]);
        let tt0 = tt(after(inp, "tt"));
        let st = after(inp, "st");
        let n: usize = st[0].parse().unwrap();
        let states: Vec<(i32, Option<u32>)> =
            (0..n).map(|k| (st[1 + 2 * k].parse().unwrap(), Some(u32::from_str_radix(st[2 + 2 * k], 16).unwrap()))).collect();
        let clock = hexf(after(inp, "ck")[0]);
        let tg = sim::target::Tg::parse(after(inp, "tg")).expect("tg");
        let r = after(out, "r")[0] == "1";
        let tt1 = tt(after(out, "tt"));
        let nd: usize = after(&t, "nd")[0].parse().unwrap();
        let mine = &draws[draws.len().saturating_sub(nd)..];
        // (1) the stack's bit 2
        c.ss += 1;
        match aifire::may_attack(&states) {
            Ok(m) if m == (ss & 2 != 0) => c.ss_same += 1,
            Ok(m) => c.bad(format!("line {ln}: SEAL {id}: may_attack ours {m} the record's m_14 {ss:x} (stack {states:?})")),
            Err(_) => c.ss_refused += 1,
        }
        // the spray first (func_005659E0): not a Navy SEAL and its timer running -- the head not reached
        if !navy && sp > 0.0 {
            c.spray += 1;
            continue;
        }
        let held = if neg == 1 { tg.valid } else { tg.held() };
        let i = HeadIn {
            may_attack: ss & 2 != 0,
            item: Some(0),
            team_40000: false,
            ws_one: false,
            target: tg.valid.then(|| (held, sim::target::time_since_last_sighting(clock, tg.time_lost_sight))),
            b: b || neg == 2,
        };
        match aifire::attack_head(&i, 0) {
            Head::LetGo(_) => {
                c.letgo += 1;
                let mut want = tt0;
                let mut g = Draws(mine, 0);
                want.roll(&mut g);
                let used = g.1;
                if !r && used == nd && want.same(&tt1) {
                    c.letgo_same += 1;
                } else {
                    c.bad(format!("line {ln}: SEAL {id}: let go: ours {want:?} the record's {tt1:?} (r {r}, nd {nd}, used {used})"));
                }
            }
            h => {
                if h == Head::Gate {
                    c.gate += 1;
                    if std::env::var("ATTACKHEAD_GATE").is_ok() {
                        println!("gate line {ln} SEAL {id} nd {nd}");
                    }
                } else {
                    c.out += 1;
                }
                // the head draws nothing; what follows does (the push's Chance(0.25), the callout's chance, the tail's
                // rolls): the draws counted by number, not compared here
                *c.gate_nd.entry(nd).or_default() += 1;
                // a let-go's very roll where the tail cannot roll (m_744 not run out by this dT, no held aim past 3 s):
                // the head should have let go (the gate's own let-go -- the reload, no ammunition -- needs an empty
                // magazine: counted, and none in these records)
                let dt = hexf(inp[2]);
                let ff = u32::from_str_radix(after(inp, "ff")[0], 16).unwrap();
                let to = hexf(after(inp, "ff")[1]);
                let mut want = tt0;
                let mut g = Draws(mine, 0);
                want.roll(&mut g);
                if !r && nd == g.1 && nd > 0 && want.same(&tt1) && tt0.m744 - dt > 0.0 && !(ff & 0x4000000 != 0 && !(to <= 3.0)) {
                    pending.insert(id.to_string(), ln);
                }
            }
        }
    }
    c
}

#[test]
fn attackhead_record() {
    let recs = recs();
    common::require_records("attackhead_record", &recs);
    let neg: u32 = std::env::var("ATTACKHEAD_NEG").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
    let mut broke = false;
    for d in recs.split(':') {
        let log = format!("{d}/run.log");
        if !gamez::runlog::exists(&log) {
            println!("SKIP: {log}");
            continue;
        }
        let c = run(&log, neg);
        println!(
            "{d}: At {} (spray {}); m_14's bit 2 {}/{} (refused {}); let go {}/{}; passed on {} (the gate's reload let-go {}, let go otherwise {}; Gate {}, Out {}; draws after the head by count {:?})",
            c.at, c.spray, c.ss_same, c.ss, c.ss_refused, c.letgo_same, c.letgo, c.gate + c.out, c.reload, c.gate_letgo, c.gate, c.out, c.gate_nd
        );
        for b in &c.first_bad {
            println!("  {b}");
        }
        if neg == 0 {
            assert!(c.at > 0, "{d}: no At lines");
            assert_eq!(c.ss_same + c.ss_refused, c.ss, "{d}: m_14's bit 2");
            assert_eq!(c.letgo_same, c.letgo, "{d}: the let-go");
            assert_eq!(c.gate_letgo, 0, "{d}: passed on where the record let go");
        } else {
            broke |= c.letgo_same < c.letgo || c.gate_letgo > 0;
        }
    }
    assert!(neg == 0 || broke, "negative control {neg} broke nothing");
}
