//! Lane ai3: the AI's ZAnim task commands ([`sim::aitask`]) held to the mission record rec24a (socom-port lane
//! M16's: `PLAT_AI_TRACE=1 PLAT_SIM_TRACE=1 tools/mstart_record.sh`, 4.4 GB). The test reads the record's slice
//! the lane cut from it (AITASK_REC, default ~/.cache/socom-ai3/rec24a-ai.log: `extract.awk` beside it keeps the
//! `[sim] F` lines, the ai set's `[fe] C` lines with their `[fe] R`, the controllers' `[ai] <id> p|t|P|S|o|Q`
//! heads, the `[ms] Aa` activations and the first census -- every line as the record has it).
//!
//! Each command's tick is run on its block as the record had it BEFORE the tick: the last `[fe] R`'s words of
//! the same command (anim, sequence, offset), else -- a block's first tick -- its words after with the fields
//! the tick writes put back as Parse left them (a TASK_ENT found is by name: type 1). Compared: done (`[fe] C`),
//! the dT left and the block's words after (`[fe] R`); SETMODE's sleep on the SEAL's next `p` line (0x264's bit
//! 8). The SEAL of a task (TASK_SEAL's argument) is the activation's: the `[ms] Aa` line's node (N3) names it,
//! its id the census's place + 2 (the `[ai] o` lines' first placements, ids 2..38, in the census's order).
//! Fed and said: HOLD's draw (the slice has no `[rand]` lines: the timer at its first tick is the record's
//! after + dT), an entity a TASK_ENT names (its id the record's after-tick word: the anim's names are the disc's).

use sim::aitask::{self, Ctl, Ent, Host};
use std::collections::BTreeMap;

struct RecHost {
    seal: Option<usize>,
    ent: Option<u32>,
    ctls: BTreeMap<usize, Ctl>,
    anim: String,
    drawn: Option<i32>,
}

impl Host for RecHost {
    fn arg_seal(&mut self, index: i32) -> Option<usize> {
        if index == 0 { self.seal } else { None }
    }
    fn anim_name(&self, _i: u16) -> Option<Vec<u8>> {
        Some(b"?".to_vec())
    }
    fn anim(&self) -> String {
        self.anim.clone()
    }
    fn entity_by_name(&self, _name: &[u8]) -> Option<Ent> {
        self.ent.map(|id| Ent { id, seal: Some(id as usize), bit13: false })
    }
    fn entity_by_id(&self, id: u32) -> Option<Ent> {
        (id != u32::MAX).then_some(Ent { id, seal: Some(id as usize), bit13: false })
    }
    fn seal_count(&self) -> usize {
        39
    }
    fn seal_team(&self, _s: usize) -> u32 {
        0
    }
    fn ctl(&mut self, s: usize) -> Option<&mut Ctl> {
        // the player (id 2) has no AI
        if s == 2 { None } else { Some(self.ctls.entry(s).or_default()) }
    }
    fn on_top(&mut self, _s: usize) -> Option<bool> {
        Some(false)
    }
    fn rand(&mut self) -> i32 {
        self.drawn.take().expect("a draw the test did not feed")
    }
}

fn hexw(s: &str) -> Option<u32> {
    u32::from_str_radix(s, 16).ok()
}
fn hexf(s: &str) -> Option<f32> {
    // %a
    let neg = s.starts_with('-');
    let s = s.trim_start_matches('-').strip_prefix("0x")?;
    let (mant, exp) = s.split_once('p')?;
    let (int, frac) = mant.split_once('.').unwrap_or((mant, ""));
    let mut v = u64::from_str_radix(int, 16).ok()? as f64;
    let mut scale = 1.0 / 16.0;
    for c in frac.chars() {
        v += c.to_digit(16)? as f64 * scale;
        scale /= 16.0;
    }
    let v = v * 2f64.powi(exp.parse().ok()?);
    Some((if neg { -v } else { v }) as f32)
}

#[test]
fn aitask_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let path = std::env::var("AITASK_REC").unwrap_or(format!("{home}/.cache/socom-ai3/rec24a-ai.log"));
    let Ok(log) = std::fs::read_to_string(&path) else {
        println!("SKIP: {path}");
        return;
    };
    let c = aitask::Consts { glance: 0.0 };
    // the census's names, ids from 2
    let mut ids: BTreeMap<String, usize> = BTreeMap::new();
    // anim -> its SEAL's name (the activation's N3 node)
    let mut anim_seal: BTreeMap<String, String> = BTreeMap::new();
    let mut stacks: BTreeMap<usize, sim::stack::Stack> = BTreeMap::new();
    let mut ctls: BTreeMap<usize, Ctl> = BTreeMap::new();
    let mut last_r: BTreeMap<(String, String, String), Vec<u32>> = BTreeMap::new();
    let mut last_done: BTreeMap<(String, String, String), bool> = BTreeMap::new();
    let mut pending_sleep: Vec<(usize, usize, usize)> = vec![];
    let mut stats: BTreeMap<String, [usize; 4]> = BTreeMap::new(); // same, ticks, fed, refused
    let mut bad = vec![];
    let mut frame = 0usize;
    let lines: Vec<&str> = log.lines().collect();
    // the census (the first `[ms] Ce`, after the start anims' first ticks): name then 13 words per entity
    if let Some(l) = lines.iter().find(|l| l.starts_with("[ms] Ce ")) {
        let t: Vec<&str> = l.split(' ').collect();
        let n: usize = t[4].parse().unwrap();
        for e in 0..n {
            ids.insert(t[5 + 14 * e].to_string(), e + 2);
        }
    }
    let mut instate = [0usize; 2];
    let mut k = 0;
    let mut sleeps_seen = 0;
    while k < lines.len() {
        let l = lines[k];
        k += 1;
        let t: Vec<&str> = l.split(' ').collect();
        if let Some(r) = l.strip_prefix("[sim] F ") {
            frame = r.split(' ').next().and_then(|x| x.parse().ok()).unwrap_or(frame);
            continue;
        }
        if l.starts_with("[ms] Ce ") {
            continue;
        }
        if false {
            // name then 13 words, per entity
            let n: usize = t[4].parse().unwrap();
            let mut i = 5;
            for e in 0..n {
                ids.insert(t[i].to_string(), e + 2);
                i += 14;
            }
            continue;
        }
        if l.starts_with("[ms] Aa ") {
            if let Some(p) = t.iter().position(|x| *x == "N3") {
                anim_seal.insert(t[3].to_string(), t[p + 2].to_string());
            }
            continue;
        }
        if l.starts_with("[ai] ") && t.len() > 3 {
            let Ok(id) = t[2].parse::<usize>() else { continue };
            match t[3] {
                "P" => {
                    if let Some(p) = sim::stack::parse_p(&t[4..]) {
                        let mut s = sim::stack::Stack { kinds: p.stack.clone(), ..Default::default() };
                        s.update(false);
                        stacks.insert(id, s);
                    }
                }
                "p" => {
                    let bits = t.iter().position(|x| *x == "bits").and_then(|i| hexw(t[i + 1])).unwrap();
                    pending_sleep.retain(|&(sid, f, _)| {
                        if sid != id || f >= frame {
                            return true;
                        }
                        sleeps_seen += 1;
                        if bits & 0x100 == 0 {
                            bad.push(format!("frame {frame}: SEAL {id} not asleep after SETMODE (bits {bits:x})"));
                        }
                        false
                    });
                }
                _ => {}
            }
            continue;
        }
        let Some(_) = l.strip_prefix("[fe] C ") else { continue };
        let (anim, seq, pc, ty, done) = (t[2], t[3], t[4], u16::from_str_radix(t[5], 16).unwrap(), t[7] == "1");
        if !aitask::runs(ty) {
            continue;
        }
        let name = aitask::name(ty).unwrap();
        if ty == aitask::INSTATE {
            // the port traces no [fe] R for INSTATE (port_trace.cpp's trace_record skips the conditions): its
            // block is the disc's archive's, not in the slice -- not held here (counted, answers)
            instate[usize::from(done)] += 1;
            continue;
        }
        let Some(r) = lines.get(k).and_then(|x| x.strip_prefix("[fe] R ")) else {
            bad.push(format!("frame {frame}: {l} has no R line"));
            continue;
        };
        k += 1;
        let (a, b) = r.split_once(" | ").unwrap();
        let w: Vec<&str> = a.split(' ').collect();
        let (dt_in, dt_out) = (hexf(w[0]).unwrap(), hexf(w[1]).unwrap());
        let after: Vec<u32> = b.split(' ').filter_map(hexw).collect();
        let key = (anim.to_string(), seq.to_string(), pc.to_string());
        let st = stats.entry(name.to_string()).or_default();
        st[1] += 1;
        // the block before the tick
        let before = match last_r.get(&key) {
            Some(v) => v.clone(),
            None => {
                let mut v = after.clone();
                if matches!(ty, aitask::SIGNAL | aitask::INSTATE) && v[3] & 0xFFFF == 2 {
                    v[3] = (v[3] & !0xFFFF) | 1;
                }
                v
            }
        };
        let seal = anim_seal.get(anim).and_then(|n| ids.get(n)).copied();
        let mut host = RecHost { seal, ent: None, ctls: std::mem::take(&mut ctls), anim: anim.to_string(), drawn: None };
        if matches!(ty, aitask::SIGNAL | aitask::INSTATE) && after[3] & 0xFFFF == 2 {
            host.ent = Some(after[4]);
            if before[3] & 0xFFFF == 1 {
                st[2] += 1;
            }
        }
        if let Some(s) = seal.or(host.ent.map(|e| e as usize)) {
            let stack = stacks.get(&s).cloned().unwrap_or_default();
            host.ctls.entry(s).or_default().stack = Some(stack);
        }
        if let Some(e) = host.ent {
            let stack = stacks.get(&(e as usize)).cloned().unwrap_or_default();
            host.ctls.entry(e as usize).or_default().stack = Some(stack);
        }
        let mut bytes: Vec<u8> = before.iter().flat_map(|x| x.to_le_bytes()).collect();
        // a HOLD begins again once its last tick was done (CmdTick's Begin on the command's first frame)
        let first = last_done.get(&key).copied().unwrap_or(true);
        if ty == aitask::HOLD && first {
            // a new run of the HOLD: its Begin (the draw fed: the record's timer after, plus dT)
            let range = f32::from_bits(before[3]);
            let t0 = f32::from_bits(after[4]) + dt_in;
            if range != 0.0 {
                // the draw that gives t0: fed (no [rand] lines in the slice)
                let x = (t0 - f32::from_bits(before[2])) / range / 4.656_613e-10f32;
                host.drawn = Some(x.round() as i32);
                st[2] += 1;
            }
            if let Err(e) = aitask::begin(ty, &mut bytes, &c, &mut host) {
                st[3] += 1;
                bad.push(format!("frame {frame}: {name}'s Begin refused: {e}"));
            }
        }
        let mut dt = dt_in;
        let got = aitask::tick(ty, &mut bytes, &mut dt, &c, &mut host);
        if got.as_ref().is_ok_and(|&d| d) {
            let _ = aitask::end(ty, &mut bytes, &c, &mut host);
        }
        ctls = host.ctls;
        let ours: Vec<u32> = bytes.chunks(4).map(|x| u32::from_le_bytes(x.try_into().unwrap())).collect();
        match got {
            Err(e) => {
                st[3] += 1;
                bad.push(format!("frame {frame}: {l}: refused: {e}"));
            }
            Ok(d) => {
                let hold_tol = ty == aitask::HOLD && first;
                let words_ok = ours == after || (hold_tol && ours[..4] == after[..4] && (f32::from_bits(ours[4]) - f32::from_bits(after[4])).abs() < 1e-5);
                if d == done && dt.to_bits() == dt_out.to_bits() && words_ok {
                    st[0] += 1;
                } else {
                    bad.push(format!("frame {frame}: {l}: ours done {d} dT {dt} words {ours:08x?}; the record's dT {dt_out} words {after:08x?}"));
                }
            }
        }
        if ty == aitask::SETMODE
            && let Some(s) = seal
            && ctls.get(&s).is_some_and(|c| c.asleep)
        {
            pending_sleep.push((s, frame, k));
        }
        last_done.insert(key.clone(), done);
        last_r.insert(key, after);
    }
    for (n, s) in &stats {
        println!("ai::{n}: {}/{} ticks as the record (fed {}, refused {})", s[0], s[1], s[2], s[3]);
    }
    println!("ai::INSTATE: {} ticks, {} true -- not held (no block in the slice)", instate[0] + instate[1], instate[1]);
    println!("SETMODE's sleep: {sleeps_seen} SEALs' next p line asleep, {} with no p line after", pending_sleep.len());
    for (id, c) in &ctls {
        if let Some(r) = &c.refused {
            println!("SEAL {id}'s controller refused: {r}");
        }
    }
    for b in bad.iter().take(20) {
        println!("{b}");
    }
    assert!(bad.is_empty(), "{} ticks differ or refused", bad.len());
}
