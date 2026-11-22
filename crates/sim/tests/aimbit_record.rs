//! Lane sense3: the AI's own target's aim bit (`sim::seen::AimTarget`, func_0060A6A0's m_aimBits) held to the
//! port's `[ai] <id> Ta C` lines (lane S19's, with lane sense3's `ab <m_aimBits after>`): per traced AI, every call
//! from the first -- the argument's entity and flags as the line prints them (a copy taken BEFORE the call: the
//! port's wrapper), the answer (changed) and the bits after. SOCOM_AIMBIT_RECS (default
//! ~/.cache/socom-sense/sn3-meet6{A,B}). Counted: the calls whose put-back moves the target's 0x800 (the bit
//! differs from the flag it came with). Negative control: the bit taken from the target at every call (a change
//! each time) -- differs on those.
mod common;
use sim::seen::AimTarget;
use std::collections::HashMap;

#[test]
fn aimbit_records() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_AIMBIT_RECS")
        .unwrap_or_else(|_| format!("{home}/.cache/socom-sense/sn3-meet6A:{home}/.cache/socom-sense/sn3-meet6B"));
    common::require_records("aimbit_record", &recs);
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        let mut ais: HashMap<u32, AimTarget> = HashMap::new();
        let (mut n, mut ok, mut changed, mut putback, mut nolines, mut moved, mut ctl) = (0, 0, 0usize, 0usize, 0, 0usize, 0usize);
        let mut miss = vec![];
        for l in log.lines() {
            let Some(r) = l.strip_prefix("[ai] ") else { continue };
            let t: Vec<&str> = r.split_whitespace().collect();
            if t.get(1) != Some(&"Ta") || t.get(2) != Some(&"C") {
                continue;
            }
            let Some(ab) = t.iter().position(|x| *x == "ab") else {
                nolines += 1;
                continue;
            };
            let id: u32 = t[0].parse().unwrap();
            let bits = u32::from_str_radix(t[ab + 1], 16).unwrap();
            // dp <d> <ent|-> x y z <flags> -> <ans>
            let arg = (t[5] != "-").then(|| (t[5].parse::<u32>().unwrap(), u32::from_str_radix(t[9], 16).unwrap()));
            let ans: i32 = t[11].parse().unwrap();
            let m = ais.entry(id).or_default();
            let before = *m;
            let (ch, flags) = m.set(arg);
            n += 1;
            let good = (ch as i32) == ans && m.bits == bits;
            moved += flags.zip(arg).is_some_and(|(f, (_, a))| f != a) as usize;
            if let Some((_, a)) = arg {
                ctl += ((a >> 11) & 1 != bits & 1) as usize;
            }
            if good {
                ok += 1;
            } else if miss.len() < 8 {
                miss.push(format!("{l}\n  ours: before {before:?} -> changed {ch} bits {} flags {flags:x?}", m.bits));
            }
            changed += ch as usize;
            putback += (!ch && arg.is_some()) as usize;
        }
        println!("{dir}: Ta C lines {n} (without ab {nolines}): {ok} agree (changed {changed}, the bit put back {putback}, of which the flag moved {moved}); control (the bit the target's each call) differs on {ctl}");
        for m in &miss {
            println!("  {m}");
        }
        if n == 0 {
            println!("SKIP: {dir} has no Ta C line with ab");
            continue;
        }
        assert_eq!(ok, n, "{dir}");
    }
}
