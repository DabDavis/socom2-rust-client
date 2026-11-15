//! Every VU1 launch the port recorded (`PLAT_VU1_RECORD`, socom-port's `platform/vu1.c`), replayed
//! here and compared bit for bit: the end pc, the core's two clocks, every register, data memory,
//! and every XGKICK packet. Twice over:
//!
//! * launch level: each launch from its recorded before-state;
//! * VIF level: the recorded VIF1 stream fed to [`Vif1`] from the snapshot, every launch it starts
//!   checked against the recorded before-state (the VIF's own UNPACK/MPG/TOPS work) and after.
//!
//! The recordings are game-derived and never in a repository: `$SOCOM_VU_RECORD` (a file or a
//! directory of `*.vu1rec`), default `$HOME/.cache/socom-vu/`. Without any, the test says SKIP and
//! passes. `cargo test --release -p vu --test replay -- --nocapture` for the counts.
//!
//! The negative controls plant a change in the model (rounding to nearest, a VF latency of 5, a
//! flag delay of 3) or a fault in the interpreter's block plans (each plan's end forgets a ready
//! time) and require the replay to catch it; the default model is untouched.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;
use vu::core::Model;
use vu::rec::{self, Launch, Reader, Record};
use vu::{RunResult, Vif1, VifHost, Vu1, VuError, VuState};

fn recordings() -> Vec<PathBuf> {
    let p = std::env::var_os("SOCOM_VU_RECORD")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache/socom-vu")));
    let Some(p) = p else { return vec![] };
    if p.is_file() {
        return vec![p];
    }
    let mut v: Vec<PathBuf> = std::fs::read_dir(&p)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|f| f.extension().is_some_and(|x| x == "vu1rec"))
        .collect();
    v.sort();
    v
}

fn fnv(words: &[u32]) -> u64 {
    words
        .iter()
        .fold(0xcbf29ce484222325u64, |h, &w| (h ^ w as u64).wrapping_mul(0x100000001b3))
}

/// What one launch got wrong, by part.
#[derive(Default, Debug, Clone, Copy)]
struct Wrong {
    error: bool,
    end: bool,
    clocks: bool,
    regs: bool,
    mem: bool,
    kicks: bool,
}

impl Wrong {
    fn any(&self) -> bool {
        self.error || self.end || self.clocks || self.regs || self.mem || self.kicks
    }
}

fn compare(l: &Launch, r: &Result<RunResult, VuError>, state: &VuState, mem: &[u32], want_mem: &[u32]) -> Wrong {
    let r = match r {
        Ok(r) => r,
        Err(_) => {
            return Wrong {
                error: true,
                ..Default::default()
            };
        }
    };
    Wrong {
        error: r.runaway,
        end: r.end_pc != l.end_pc,
        clocks: r.cycle != l.cycle || r.t != l.t,
        regs: *state != l.after,
        mem: mem != want_mem,
        kicks: r.kicks.len() != l.kicks.len()
            || r.kicks
                .iter()
                .zip(&l.kicks)
                .any(|(a, (q, w))| a.qw != *q || a.data.len() * 4 != w.len() || a.data.iter().flatten().ne(w.iter())),
    }
}

#[derive(Default)]
struct Totals {
    launches: u64,
    kicks: u64,
    kick_qw: u64,
    steps: u64,
    wrong: u64,
    wrong_parts: [u64; 6],
    programs: HashSet<(u64, u32)>,
    pcs: BTreeMap<u32, u64>,
    micro_images: HashSet<u64>,
    loaded_pairs: usize,
    coverage: Vec<u64>,
    run_secs: f64,
    first_wrong: Vec<String>,
}

impl Totals {
    fn note(&mut self, file: &str, l: &Launch, w: Wrong) {
        if !w.any() {
            return;
        }
        self.wrong += 1;
        for (k, b) in [w.error, w.end, w.clocks, w.regs, w.mem, w.kicks].into_iter().enumerate() {
            self.wrong_parts[k] += b as u64;
        }
        if self.first_wrong.len() < 8 {
            self.first_wrong
                .push(format!("{file}: launch {} (field {}, pc {:#x}): {w:?}", l.index, l.field, l.pc * 8));
        }
    }
    fn parts(&self) -> String {
        let n = ["error", "end", "clocks", "regs", "mem", "kicks"];
        n.iter()
            .zip(self.wrong_parts)
            .filter(|(_, c)| *c > 0)
            .map(|(n, c)| format!("{n} {c}"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// The launch-level replay of one file: each launch from its recorded before-state. `limit`:
/// launches to replay (None: all). Returns the totals.
fn replay_launches(path: &PathBuf, model: Model, limit: Option<u64>, t: &mut Totals) {
    let bytes = std::fs::read(path).expect("read recording");
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    let mut vu = Vu1::new();
    vu.model = model;
    vu.coverage = Some(vec![0; 2048]);
    let mut shadow = vec![0u32; 4096];
    let mut micro = vec![0u32; 4096];
    let mut micro_hash = 0u64;
    let mut n = 0u64;
    for r in Reader::new(&bytes).expect("header") {
        match r.expect("record") {
            Record::Snap(s) => {
                shadow = s.mem.clone();
                micro = s.micro.clone();
                micro_hash = fnv(&micro);
            }
            Record::Micro(m) => {
                micro = m;
                micro_hash = fnv(&micro);
            }
            Record::Launch(l) => {
                if limit.is_some_and(|k| n >= k) {
                    break;
                }
                n += 1;
                rec::apply(&mut shadow, &l.mem_before);
                vu.state = l.before;
                vu.mem.copy_from_slice(&shadow);
                if vu.micro != micro {
                    vu.micro.copy_from_slice(&micro);
                    vu.code_changed();
                }
                let t0 = Instant::now();
                let r = vu.run(l.pc);
                t.run_secs += t0.elapsed().as_secs_f64();
                rec::apply(&mut shadow, &l.mem_after);
                let w = compare(&l, &r, &vu.state, &vu.mem, &shadow);
                t.launches += 1;
                t.kicks += l.kicks.len() as u64;
                t.kick_qw += l.kicks.iter().map(|k| k.1.len() as u64 / 4).sum::<u64>();
                if let Ok(r) = &r {
                    t.steps += r.steps as u64;
                }
                t.programs.insert((micro_hash, l.pc & 2047));
                t.micro_images.insert(micro_hash);
                *t.pcs.entry(l.pc & 2047).or_default() += 1;
                t.note(&name, &l, w);
            }
            _ => {}
        }
    }
    t.loaded_pairs = t.loaded_pairs.max(micro.chunks(2).filter(|p| p != &[0, 0]).count());
    let cov = vu.coverage.take().unwrap();
    t.coverage.resize(2048, 0);
    for (a, b) in t.coverage.iter_mut().zip(cov) {
        *a += b;
    }
}

/// The VIF-level replay's host: the launch the VIF starts, kept until its LAUNCH record arrives.
#[derive(Default)]
struct Catch {
    before: Option<(VuState, Vec<u32>, Vec<u32>, u32)>,
    result: Option<Result<RunResult, VuError>>,
    launches: u32,
}

impl VifHost for Catch {
    fn before_launch(&mut self, vu: &mut Vu1, pc: u32) {
        self.launches += 1;
        self.before = Some((vu.state, vu.mem.clone(), vu.micro.clone(), pc));
    }
    fn after_launch(&mut self, _vu: &mut Vu1, result: Result<RunResult, VuError>) {
        self.result = Some(result);
    }
}

#[derive(Default)]
struct VifTotals {
    launches: u64,
    vif_words: u64,
    ee_writes: u64,
    before_wrong: [u64; 4], // regs, mem, micro, pc
    missing: u64,
    after_wrong: u64,
    first: Vec<String>,
}

fn replay_vif(path: &PathBuf, t: &mut VifTotals) {
    let bytes = std::fs::read(path).expect("read recording");
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    let mut vu = Vu1::new();
    let mut vif = Vif1::new();
    let mut host = Catch::default();
    let mut shadow = vec![0u32; 4096];
    let mut micro = vec![0u32; 4096];
    for r in Reader::new(&bytes).expect("header") {
        match r.expect("record") {
            Record::Snap(s) => {
                vif = Vif1::from_state_words(&s.vif).expect("vif state");
                vu.state = s.state;
                vu.mem.copy_from_slice(&s.mem);
                vu.micro.copy_from_slice(&s.micro);
                vu.code_changed();
                shadow = s.mem.clone();
                micro = s.micro.clone();
            }
            Record::Vif(w) => {
                t.vif_words += w.len() as u64;
                vif.feed(&w, &mut vu, &mut host);
            }
            Record::VifReset => vif.reset_code(),
            Record::VuReset => vu.state = VuState::reset(),
            Record::Micro(m) => micro = m,
            Record::EeMem(d) => {
                t.ee_writes += 1;
                rec::apply(&mut vu.mem, &d);
            }
            Record::EeMicro(m) => {
                t.ee_writes += 1;
                vu.micro.copy_from_slice(&m);
                vu.code_changed();
            }
            Record::Launch(l) => {
                t.launches += 1;
                rec::apply(&mut shadow, &l.mem_before);
                let (Some((st, mem, mic, pc)), Some(res)) = (host.before.take(), host.result.take()) else {
                    t.missing += 1;
                    if t.first.len() < 8 {
                        t.first.push(format!("{name}: launch {}: the VIF started no launch", l.index));
                    }
                    // resync: the recorded state after
                    vu.state = l.after;
                    rec::apply(&mut shadow, &l.mem_after);
                    vu.mem.copy_from_slice(&shadow);
                    vu.micro.copy_from_slice(&micro);
                    vu.code_changed();
                    continue;
                };
                let bw = [st != l.before, mem != shadow, mic != micro, pc != (l.pc & 2047)];
                for (k, b) in bw.iter().enumerate() {
                    t.before_wrong[k] += *b as u64;
                }
                if bw[1] && std::env::var_os("VU_DEBUG").is_some() {
                    let d: Vec<usize> = (0..1024).filter(|&q| mem[q * 4..q * 4 + 4] != shadow[q * 4..q * 4 + 4]).collect();
                    eprintln!(
                        "launch {}: {} quadwords differ, first {:?}: ours {:x?} port {:x?}",
                        l.index,
                        d.len(),
                        &d[..d.len().min(8)],
                        &mem[d[0] * 4..d[0] * 4 + 4],
                        &shadow[d[0] * 4..d[0] * 4 + 4]
                    );
                }
                if bw.iter().any(|b| *b) && t.first.len() < 8 {
                    t.first.push(format!(
                        "{name}: launch {} (field {}): before-state differs (regs, mem, micro, pc) {bw:?}",
                        l.index, l.field
                    ));
                }
                rec::apply(&mut shadow, &l.mem_after);
                if !bw.iter().any(|b| *b) {
                    let w = compare(&l, &res, &vu.state, &vu.mem, &shadow);
                    if w.any() {
                        t.after_wrong += 1;
                    }
                }
                // resync either way: what the port's VU1 held after the launch
                if vu.state != l.after || vu.mem != shadow || vu.micro != micro {
                    vu.state = l.after;
                    vu.mem.copy_from_slice(&shadow);
                    vu.micro.copy_from_slice(&micro);
                    vu.code_changed();
                }
            }
            _ => {}
        }
    }
}

#[test]
fn replay() {
    let files = recordings();
    if files.is_empty() {
        println!("SKIP: no VU1 recordings ($SOCOM_VU_RECORD, or $HOME/.cache/socom-vu/*.vu1rec): record with socom-port's PLAT_VU1_RECORD");
        return;
    }
    let mut t = Totals::default();
    let t0 = Instant::now();
    for f in &files {
        let mut ft = Totals::default();
        replay_launches(f, Model::default(), None, &mut ft);
        println!(
            "{}: {} launches, {} programs, {} packets ({} quadwords), {} mismatches",
            f.display(),
            ft.launches,
            ft.programs.len(),
            ft.kicks,
            ft.kick_qw,
            ft.wrong
        );
        t.launches += ft.launches;
        t.kicks += ft.kicks;
        t.kick_qw += ft.kick_qw;
        t.steps += ft.steps;
        t.wrong += ft.wrong;
        for k in 0..6 {
            t.wrong_parts[k] += ft.wrong_parts[k];
        }
        t.programs.extend(ft.programs);
        t.micro_images.extend(ft.micro_images);
        t.loaded_pairs = t.loaded_pairs.max(ft.loaded_pairs);
        t.run_secs += ft.run_secs;
        t.coverage.resize(2048, 0);
        for (a, b) in t.coverage.iter_mut().zip(&ft.coverage) {
            *a += b;
        }
        for (pc, c) in ft.pcs {
            *t.pcs.entry(pc).or_default() += c;
        }
        t.first_wrong.extend(ft.first_wrong);
    }
    let secs = t0.elapsed().as_secs_f64();
    println!(
        "launch level: {} launches ({} instruction pairs), {} distinct programs (micro image, start), {} packets ({} quadwords): {} mismatches{}",
        t.launches,
        t.steps,
        t.programs.len(),
        t.kicks,
        t.kick_qw,
        t.wrong,
        if t.wrong > 0 { format!(" ({})", t.parts()) } else { String::new() }
    );
    println!(
        "  start pcs: {}",
        t.pcs
            .iter()
            .map(|(pc, c)| format!("{:#06x} x{c}", pc * 8))
            .collect::<Vec<_>>()
            .join(", ")
    );
    println!(
        "  {} micro images; {} distinct instruction pairs executed, of {} non-zero pairs loaded",
        t.micro_images.len(),
        t.coverage.iter().filter(|&&c| c > 0).count(),
        t.loaded_pairs
    );
    println!(
        "  {:.1} s with reading; the interpreter alone {:.2} s: {:.0} launches/s, {:.1} M pairs/s",
        secs,
        t.run_secs,
        t.launches as f64 / t.run_secs,
        t.steps as f64 / t.run_secs / 1e6
    );
    for s in &t.first_wrong {
        println!("  {s}");
    }

    let mut v = VifTotals::default();
    let t1 = Instant::now();
    for f in &files {
        replay_vif(f, &mut v);
    }
    println!(
        "VIF level: {} VIF1 words, {} EE writes to VU1 memory, {} launches: before-state differs {} (regs {}, mem {}, micro {}, pc {}), no launch {}, after differs {}  ({:.1} s)",
        v.vif_words,
        v.ee_writes,
        v.launches,
        v.before_wrong.iter().max().unwrap(),
        v.before_wrong[0],
        v.before_wrong[1],
        v.before_wrong[2],
        v.before_wrong[3],
        v.missing,
        v.after_wrong,
        t1.elapsed().as_secs_f64()
    );
    for s in &v.first {
        println!("  {s}");
    }
    assert!(t.launches > 0, "recordings with no launches");
    assert_eq!(t.wrong, 0, "launches that differ from the port's");
    assert_eq!(
        v.missing + v.after_wrong + v.before_wrong.iter().sum::<u64>(),
        0,
        "the VIF replay differs from the port's"
    );
}

/// The planted changes: each must be caught on the recordings' first launches.
#[test]
fn negative_controls() {
    let files = recordings();
    if files.is_empty() {
        println!("SKIP: no VU1 recordings");
        return;
    }
    let controls = [
        (
            "round to nearest",
            Model {
                round_nearest: true,
                ..Model::default()
            },
        ),
        (
            "VF latency 5",
            Model {
                vf_latency: 5,
                ..Model::default()
            },
        ),
        (
            "flag delay 3",
            Model {
                flag_delay: 3,
                ..Model::default()
            },
        ),
        (
            "a fault planted in the block plans",
            Model {
                plan_fault: true,
                ..Model::default()
            },
        ),
    ];
    for (what, m) in controls {
        let mut t = Totals::default();
        for f in &files {
            replay_launches(f, m, Some(3000), &mut t);
        }
        println!("control {what}: {} of {} launches differ ({})", t.wrong, t.launches, t.parts());
        assert!(t.wrong > 0, "the planted change ({what}) was not caught");
    }
    // and the model restored: the same launches agree
    let mut t = Totals::default();
    for f in &files {
        replay_launches(f, Model::default(), Some(3000), &mut t);
    }
    println!("restored: {} of {} launches differ", t.wrong, t.launches);
    assert_eq!(t.wrong, 0);
}
