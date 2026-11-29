//! The interpreter's speed on the recorded launches (`tests/replay.rs`'s recordings), one file at a
//! time, single-threaded: each launch's before-state is prepared outside the clock, only
//! `Vu1::run` is timed. Every launch is also checked against the recording (end pc, clocks,
//! registers, memory, packets), so a fast wrong interpreter cannot report a speed.
//!
//! `cargo run --release -p vu --example bench [-- FILE.vu1rec ... ] [--limit N] [--passes N]`
//! (default: `$SOCOM_VU_RECORD` or `$HOME/.cache/socom-vu/*.vu1rec`). Fields/s: launches/s over
//! the recording's own launches per field (the mean over its whole fields: the first and last
//! are cut by the recording's range).

use std::path::PathBuf;
use std::time::Instant;
use vu::rec::{self, Reader, Record};
use vu::{Vu1, VuState};

struct Prepared {
    pc: u32,
    before: VuState,
    mem: Vec<u32>,
    micro_idx: usize,
    end_pc: u32,
    cycle: u32,
    t: u32,
    after: VuState,
    mem_after: Vec<u32>,
    kicks: Vec<(u32, Vec<u32>)>,
}

/// Launches per field in the recording: the mean over its fields but the first and the last.
fn per_field(path: &PathBuf) -> f64 {
    let bytes = std::fs::read(path).expect("read recording");
    let mut per = std::collections::BTreeMap::<u32, u64>::new();
    for r in Reader::new(&bytes).expect("header") {
        if let Ok(Record::Launch(l)) = r {
            *per.entry(l.field).or_default() += 1;
        }
    }
    let v: Vec<u64> = per.values().copied().collect();
    let inner = if v.len() > 2 { &v[1..v.len() - 1] } else { &v[..] };
    inner.iter().sum::<u64>() as f64 / inner.len().max(1) as f64
}

fn prepare(path: &PathBuf, limit: Option<usize>) -> (Vec<Vec<u32>>, Vec<Prepared>) {
    let bytes = std::fs::read(path).expect("read recording");
    let mut shadow = vec![0u32; 4096];
    let mut micros: Vec<Vec<u32>> = Vec::new();
    let mut micro = vec![0u32; 4096];
    let mut out = Vec::new();
    for r in Reader::new(&bytes).expect("header") {
        match r.expect("record") {
            Record::Snap(s) => {
                shadow = s.mem.clone();
                micro = s.micro.clone();
            }
            Record::Micro(m) => micro = m,
            Record::Launch(l) => {
                if limit.is_some_and(|k| out.len() >= k) {
                    break;
                }
                rec::apply(&mut shadow, &l.mem_before);
                let mem = shadow.clone();
                rec::apply(&mut shadow, &l.mem_after);
                if micros.last() != Some(&micro) {
                    micros.push(micro.clone());
                }
                out.push(Prepared {
                    pc: l.pc,
                    before: l.before,
                    mem,
                    micro_idx: micros.len() - 1,
                    end_pc: l.end_pc,
                    cycle: l.cycle,
                    t: l.t,
                    after: l.after,
                    mem_after: shadow.clone(),
                    kicks: l.kicks,
                });
            }
            _ => {}
        }
    }
    (micros, out)
}

fn main() {
    let mut files = Vec::new();
    let mut limit = None;
    let mut passes = 1;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--limit" => limit = args.next().and_then(|s| s.parse().ok()),
            "--passes" => passes = args.next().and_then(|s| s.parse().ok()).unwrap_or(1),
            _ => files.push(PathBuf::from(a)),
        }
    }
    if files.is_empty() {
        let p = std::env::var_os("SOCOM_VU_RECORD")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache/socom-vu")))
            .expect("no recordings");
        if p.is_file() {
            files.push(p);
        } else {
            let mut v: Vec<PathBuf> = std::fs::read_dir(&p)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|f| f.extension().is_some_and(|x| x == "vu1rec"))
                .collect();
            v.sort();
            files.extend(v);
        }
    }
    for f in &files {
        let (micros, launches) = prepare(f, limit);
        let mut vu = Vu1::new();
        // (lane vujit4) micro memory changes here only with code_changed after it: the trusted runs, as the
        // viewer's VU1 thread and the collision's VU0 make them (VU_BENCH_UNTRUSTED=1 the checking runs)
        vu.set_micro_trusted(std::env::var_os("VU_BENCH_UNTRUSTED").is_none());
        let mut cur = usize::MAX;
        let (mut best, mut steps, mut wrong) = (f64::MAX, 0u64, 0u64);
        for pass in 0..passes {
            let mut secs = 0.0;
            for l in &launches {
                if l.micro_idx != cur {
                    vu.micro.copy_from_slice(&micros[l.micro_idx]);
                    vu.code_changed();
                    cur = l.micro_idx;
                }
                vu.state = l.before;
                vu.mem.copy_from_slice(&l.mem);
                let t0 = Instant::now();
                let r = vu.run(l.pc);
                secs += t0.elapsed().as_secs_f64();
                if pass == 0 {
                    let ok = r.as_ref().is_ok_and(|r| {
                        !r.runaway
                            && r.end_pc == l.end_pc
                            && r.cycle == l.cycle
                            && r.t == l.t
                            && r.kicks.len() == l.kicks.len()
                            && r.kicks
                                .iter()
                                .zip(&l.kicks)
                                .all(|(a, (q, w))| a.qw == *q && a.data.len() * 4 == w.len() && a.data.iter().flatten().eq(w.iter()))
                    }) && vu.state == l.after
                        && vu.mem == l.mem_after;
                    wrong += !ok as u64;
                    if let Ok(r) = &r {
                        steps += r.steps as u64;
                    }
                }
            }
            best = best.min(secs);
        }
        if std::env::var_os("VU_BENCH_TRACKED").is_some() {
            tracked(&micros, &launches, vu.plans_trusted());
        }
        let n = launches.len() as f64;
        let pf = per_field(f);
        println!(
            "{}: {} launches, {} pairs, {} wrong: {:.3} s, {:.0} launches/s, {:.1} M pairs/s, {:.1} fields/s ({:.0} launches/field)",
            f.file_name().unwrap().to_string_lossy(),
            launches.len(),
            steps,
            wrong,
            best,
            n / best,
            steps as f64 / best / 1e6,
            n / best / pf,
            pf
        );
    }
}

/// (lane vujit5) `VU_BENCH_TRACKED=1`: every launch run tracked ([`Vu1::run_tracked`]) from its recorded start
/// (must commit, and be the recording) and from a guess -- the launch before's start registers and memory, what
/// changed since that launch ended laid over -- committed only when [`vu::Track::valid`] passes, then held to
/// the recording: registers, memory, end pc, clocks, packets.
fn tracked(micros: &[Vec<u32>], launches: &[Prepared], trusted: bool) {
    let mut vu = Vu1::new();
    vu.set_micro_trusted(trusted);
    let mut cur = usize::MAX;
    let (mut exact_ok, mut exact_bad, mut untracked) = (0u64, 0u64, 0u64);
    let (mut g_ok, mut g_wrong) = (0u64, 0u64);
    let mut refused = std::collections::BTreeMap::<String, u64>::new();
    let same = |vu: &Vu1, r: &vu::RunResult, l: &Prepared| {
        !r.runaway
            && r.end_pc == l.end_pc
            && r.cycle == l.cycle
            && r.t == l.t
            && r.kicks.len() == l.kicks.len()
            && r.kicks
                .iter()
                .zip(&l.kicks)
                .all(|(a, (q, w))| a.qw == *q && a.data.len() * 4 == w.len() && a.data.iter().flatten().eq(w.iter()))
            && vu.state == l.after
            && vu.mem == l.mem_after
    };
    let mut trk = vu::Track::new();
    for (k, l) in launches.iter().enumerate() {
        if l.micro_idx != cur {
            vu.micro.copy_from_slice(&micros[l.micro_idx]);
            vu.code_changed();
            cur = l.micro_idx;
        }
        // the exact start
        trk.reset();
        vu.state = l.before;
        vu.mem.copy_from_slice(&l.mem);
        let Ok(r) = vu.run_tracked(l.pc, &mut trk) else { continue };
        if !trk.ok {
            untracked += 1;
        } else {
            let (mut cs, mut cm) = (l.before, l.mem.clone());
            let ok = trk
                .valid(&l.before, &l.mem, &l.before, &l.mem)
                .and_then(|_| trk.commit(&l.before, &l.mem, &vu.state, &vu.mem, &mut cs, &mut cm));
            let ok = ok.is_ok() && cs == l.after && cm == l.mem_after && same(&vu, &r, l);
            if ok { exact_ok += 1 } else { exact_bad += 1 }
        }
        // the guess: the launch before's start
        if k == 0 || launches[k - 1].micro_idx != l.micro_idx {
            continue;
        }
        let p = &launches[k - 1];
        let mut gs = p.before;
        (gs.top, gs.itop, gs.tpc) = (l.before.top, l.before.itop, l.before.tpc);
        let mut gm = p.mem.clone();
        for i in 0..gm.len() {
            if l.mem[i] != p.mem_after[i] {
                gm[i] = l.mem[i];
            }
        }
        trk.reset();
        vu.state = gs;
        vu.mem.copy_from_slice(&gm);
        let Ok(r) = vu.run_tracked(l.pc, &mut trk) else { continue };
        let (mut cs, mut cm) = (l.before, l.mem.clone());
        match trk
            .valid(&gs, &gm, &l.before, &l.mem)
            .and_then(|_| trk.commit(&gs, &gm, &vu.state, &vu.mem, &mut cs, &mut cm))
        {
            Ok(()) => {
                let s = vu.state;
                let mem = vu.mem.clone();
                (vu.state, vu.mem) = (cs, cm.clone());
                let ok = same(&vu, &r, l);
                (vu.state, vu.mem) = (s, mem);
                if ok { g_ok += 1 } else { g_wrong += 1 }
            }
            Err(e) => *refused.entry(format!("{e:?}")).or_default() += 1,
        }
    }
    println!(
        "  tracked: exact starts {exact_ok} committed and equal, {exact_bad} NOT, {untracked} untracked; the launch before's start: {g_ok} committed and equal, {g_wrong} WRONG; refused {refused:?}"
    );
}
