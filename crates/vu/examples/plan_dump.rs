//! (lane vu1native) The timing facts a native translation encodes, per pair, as the interpreter's own model
//! settles them -- the dev tool behind `vu::native`. Game-agnostic: the microcode is read at run time (from the
//! disc or a recording) and the output is printed, never committed.
//!
//! ```text
//! plan_dump vu0 [PC ...] [--starts N]   VU0's image off the disc (zMath_Init's MPG chain); each launch pc
//!                                       (default the stub table's 0, 2 .. 16) traced from N random starts
//! plan_dump vu1 FILE.vu1rec [--launches N] [--from K] [--plans]
//!                                       every recorded launch (or N from the K-th) traced from its recorded
//!                                       start; --plans also lists the block plans the interpreter made
//! ```
//!
//! Per pair met, each distinct combination of: the stall before it; for a flag read (FMxxx, FCxxx), the
//! pair whose MAC/clip instance it saw (`start`: the launch's carried-in value); whether a Q read (Q
//! pending > 0 at issue) or an MFP sees the OLD value; for a conditional branch, the VIs it read as their
//! value before a recent write (`analyzeBranchVI`). A pair with more than one combination is marked `*`:
//! its native code must tell the paths apart (or show the difference cannot matter).

use std::collections::BTreeMap;
use vu::{TraceRow, Vu1, VuState};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545F4914F6CDD1D) >> 32) as u32
    }
    fn f(&mut self) -> u32 {
        match self.next() % 8 {
            0 => 0,
            1 => self.next() & 0x8000_0000,
            _ => (self.next() & 0x80FF_FFFF) | ((self.next() % 20 + 117) << 23),
        }
    }
}

/// One pair's facts on one path.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Fact {
    stall: i32,
    flag_src: Option<i32>,
    q_old: bool,
    p_old: bool,
    delayed: u16,
}

#[derive(Default)]
struct Facts {
    by_pc: BTreeMap<u16, BTreeMap<Fact, u64>>,
    ends: BTreeMap<(u32, u32), u64>,
}

impl Facts {
    fn add(&mut self, trace: &[TraceRow], pc: u32, end: u32) {
        *self.ends.entry((pc, end)).or_default() += 1;
        for t in trace {
            let f = Fact {
                stall: t.stall,
                flag_src: t.flag_src.map(|s| if s < 0 { -1 } else { trace[s as usize].pc as i32 }),
                q_old: t.reads_q && t.q_pending > 0,
                p_old: t.reads_p && t.p_pending > 0,
                delayed: t.branch.map(|b| b.0).unwrap_or(0),
            };
            *self.by_pc.entry(t.pc).or_default().entry(f).or_default() += 1;
        }
    }

    fn print(&self) {
        println!("launches (pc -> end pc): {:?}", self.ends);
        for (pc, fs) in &self.by_pc {
            let mark = if fs.len() > 1 { "*" } else { " " };
            let s: Vec<String> = fs
                .iter()
                .map(|(f, n)| {
                    let mut v = vec![format!("stall {}", f.stall)];
                    match f.flag_src {
                        Some(-1) => v.push("flags start".into()),
                        Some(p) => v.push(format!("flags {p}")),
                        None => {}
                    }
                    if f.q_old {
                        v.push("Q OLD".into());
                    }
                    if f.p_old {
                        v.push("P OLD".into());
                    }
                    if f.delayed != 0 {
                        v.push(format!("branch reads OLD vi {:#06x}", f.delayed));
                    }
                    format!("[{}] x{n}", v.join(", "))
                })
                .collect();
            println!("{pc:5}{mark} {}", s.join("  "));
        }
    }
}

fn vu0(args: &[String]) {
    let mut starts = 2000u32;
    let mut pcs = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--starts" {
            starts = args[i + 1].parse().unwrap();
            i += 2;
        } else {
            pcs.push(args[i].parse::<u32>().unwrap());
            i += 1;
        }
    }
    if pcs.is_empty() {
        pcs = (0..=16).step_by(2).collect();
    }
    let mut d = oracle::disc().expect("the disc");
    let ovl = overlay::overlays_cached(&mut d, overlay::cache_dir().as_deref()).expect("the overlays");
    let tag = ovl.ftscore.at(vu::native::VU0_CODE, 4).expect("vu0_CodeSegment");
    let qwc = u32::from_le_bytes(tag.try_into().unwrap()) & 0xFFFF;
    let chain = ovl.ftscore.at(vu::native::VU0_CODE, 16 + qwc as usize * 16).unwrap();
    let mut vu = Vu1::new();
    let n = vu::native::load_mpg_chain(&mut vu, chain);
    println!("VU0: {n} pairs, image {:?}", vu::native::image(&vu.micro));
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for pc in pcs {
        let mut facts = Facts::default();
        for _ in 0..starts {
            let mut s = VuState::reset();
            for r in 1..32 {
                for c in 0..4 {
                    s.vf[r][c] = rng.f();
                }
            }
            for r in 1..16 {
                s.vi[r] = rng.next() & 0xFFFF;
            }
            // vf4.w / vf2.w carry masks (the box test's back-face word, the polygon's): bits as callers set them
            s.vf[4][3] = [0, 0xE0, 224, rng.next() & 0xFF][rng.next() as usize % 4];
            s.vf[2][3] = [0, 0x3F80_0000, rng.next() & 0xFF][rng.next() as usize % 3];
            s.acc = [rng.f(), rng.f(), rng.f(), rng.f()];
            s.mac = rng.next() & 0xFF;
            vu.state = s;
            vu.trace = Some(Vec::new());
            let r = vu.run_interp(pc).expect("a VU0 launch");
            let tr = vu.trace.take().unwrap();
            facts.add(&tr, pc, r.end_pc);
        }
        println!("== VU0 launch pc {pc} ({starts} random starts)");
        facts.print();
    }
}

fn vu1(args: &[String]) {
    let path = &args[0];
    let (mut limit, mut from, mut plans) = (u64::MAX, 0u64, false);
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--launches" => {
                limit = args[i + 1].parse().unwrap();
                i += 2;
            }
            "--from" => {
                from = args[i + 1].parse().unwrap();
                i += 2;
            }
            "--plans" => {
                plans = true;
                i += 1;
            }
            a => panic!("unknown argument {a}"),
        }
    }
    let bytes = std::fs::read(path).expect("the recording");
    let mut vu = Vu1::new();
    let mut planned = Vu1::new();
    let mut shadow = vec![0u32; 4096];
    let mut facts = Facts::default();
    let (mut k, mut done) = (0u64, 0u64);
    for r in vu::rec::Reader::new(&bytes).expect("a recording") {
        match r.expect("a record") {
            vu::rec::Record::Snap(s) => {
                shadow = s.mem.clone();
                vu.micro.copy_from_slice(&s.micro);
                vu.code_changed();
                planned.micro.copy_from_slice(&s.micro);
                planned.code_changed();
            }
            vu::rec::Record::Micro(m) => {
                vu.micro.copy_from_slice(&m);
                vu.code_changed();
                planned.micro.copy_from_slice(&m);
                planned.code_changed();
            }
            vu::rec::Record::Launch(l) => {
                vu::rec::apply(&mut shadow, &l.mem_before);
                let at = k;
                k += 1;
                if at >= from && done < limit {
                    done += 1;
                    vu.state = l.before;
                    vu.mem.copy_from_slice(&shadow);
                    vu.trace = Some(Vec::new());
                    let res = vu.run_interp(l.pc).expect("a launch");
                    let tr = vu.trace.take().unwrap();
                    assert_eq!(vu.state, l.after, "launch {} traced differs from the recording", l.index);
                    facts.add(&tr, l.pc, res.end_pc);
                    if plans {
                        planned.state = l.before;
                        planned.mem.copy_from_slice(&shadow);
                        let _ = planned.run_interp(l.pc);
                    }
                }
                vu::rec::apply(&mut shadow, &l.mem_after);
            }
            _ => {}
        }
        if done >= limit {
            break;
        }
    }
    println!(
        "== VU1 {path}: {done} launches traced (from launch {from}), image {:?}",
        vu::native::image(&vu.micro)
    );
    facts.print();
    if plans {
        let (ps, un) = planned.plans();
        println!("== block plans: {}; unplannable starts {un:?}", ps.len());
        for p in ps {
            let pairs: Vec<String> = p
                .pairs
                .iter()
                .enumerate()
                .filter(|(_, x)| x.0 != 0 || x.2 != 0)
                .map(|(k, x)| format!("{}:stall {} ev {}", p.start as usize + k, x.0, x.2))
                .collect();
            println!(
                "{:5} len {:3} sig {:?} exit {:?} dt {} dcycle {}{} {}",
                p.start,
                p.len,
                p.sig,
                p.exit,
                p.dt,
                p.dcycle,
                if p.ends { " ENDS" } else { "" },
                pairs.join(" ")
            );
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("vu0") => vu0(&args[1..]),
        Some("vu1") => vu1(&args[1..]),
        _ => eprintln!("plan_dump vu0 [PC ...] [--starts N] | plan_dump vu1 FILE.vu1rec [--launches N] [--from K] [--plans]"),
    }
}
