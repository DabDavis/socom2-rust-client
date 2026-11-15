//! The interpreter held to its first form (`tests/reference/core_v0.rs` with `float_v0.rs`, frozen)
//! on random programs, bit for bit: the result or the error, the end pc, both clocks, the steps,
//! every register, data memory and every XGKICK packet -- and the state after an error, which the
//! port leaves as far as the failing pair got. The replay holds the interpreter to the port on the
//! pairs the game runs (1,133 of them); this covers every op the tables decode, in any order and
//! any timing: random upper and lower words (any dest, register, broadcast, immediate), the I bit,
//! E bits, branches and jumps (targets inside the program), Q/P/EFU waits, the flag reads, the
//! undecodable and unimplemented ops, and the planted models (VF latency 5, flag delay 3, round to
//! nearest). Each program runs twice: a second launch from where the first stopped carries Q, P,
//! MAC and clip in from the registers.
//!
//! `VU_FUZZ_N` programs (default 10,000: ~20 s in release);
//! `cargo test --release -p vu --test fuzz -- --nocapture`.

#[path = "reference/core_v0.rs"]
#[allow(dead_code, clippy::all)]
mod core_v0;
#[path = "reference/float_v0.rs"]
#[allow(dead_code)]
mod float_v0;

use vu::core::{Model, STATE_WORDS};
use vu::tables::*;
use vu::{Vu1, VuState};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545F4914F6CDD1D) >> 32) as u32
    }
    fn below(&mut self, n: u32) -> u32 {
        self.next() % n
    }
    fn chance(&mut self, percent: u32) -> bool {
        self.below(100) < percent
    }
}

const UNOP: u32 = 0x0000_02FF;
const LNOP: u32 = VU_LOWER_NOP;
const E: u32 = 1 << 30;
/// The lower ops the interpreter refuses (as the port's does).
const UNIMPLEMENTED: [u8; 20] = [
    L_FCSET, L_FSEQ, L_FSSET, L_FSAND, L_FSOR, L_RNEXT, L_RGET, L_RINIT, L_RXOR, L_ESADD, L_EATANXY, L_ESQRT, L_ESIN, L_ERSADD, L_EATANXZ,
    L_ERSQRT, L_EATAN, L_ESUM, L_ERCPR, L_EEXP,
];

fn upper_ok(w: u32) -> bool {
    let op = w & 0x3F;
    let e = if op >= 0x3C {
        VU_UPPER_T3[(((w >> 6) & 31) * 4 + (op & 3)) as usize]
    } else {
        VU_UPPER_MAIN[op as usize]
    };
    e.op != 0
}

fn lower_entry(w: u32) -> LEnt {
    let op = w >> 25;
    if op == 0x40 {
        let sub = w & 0x3F;
        if sub >= 0x3C {
            VU_LOWER_T3[((sub & 3) * 32 + ((w >> 6) & 31)) as usize]
        } else {
            VU_LOWER_OP[sub as usize]
        }
    } else {
        VU_LOWER_MAIN[op as usize]
    }
}

/// A float word: specials (zeros, denormals, exponent 255, FLT_MAX's neighbours) or anything.
fn fword(rng: &mut Rng) -> u32 {
    match rng.below(8) {
        0 => rng.next() & 0x807F_FFFF,                 // exponent 0
        1 => rng.next() | 0x7F80_0000,                 // exponent 255
        2 => (rng.next() & 0x8000_0000) | 0x3F80_0000, // +-1
        3 => rng.below(64),                            // a small integer's bits (VI-like)
        _ => (rng.next() & 0x80FF_FFFF) | ((rng.below(60) + 100) << 23),
    }
}

/// A program of `n` pairs at 0, its branches' targets inside it.
fn program(rng: &mut Rng, n: u32) -> Vec<u32> {
    let mut words = Vec::with_capacity(4096);
    for pc in 0..n {
        let mut up = if rng.chance(40) {
            UNOP | (rng.next() & 0x01FF_F800) // a NOP's other bits
        } else {
            loop {
                let w = rng.next() & 0x3FFF_FFFF;
                if upper_ok(w) {
                    break w;
                }
            }
        };
        if rng.chance(8) || pc + 1 == n {
            up |= E;
        }
        let mut low = if rng.chance(25) {
            LNOP
        } else if rng.chance(3) {
            rng.next() // anything, decodable or not
        } else {
            loop {
                let w = rng.next();
                let name = lower_entry(w).name;
                // the ops the interpreter refuses, now and then (each ends the program)
                if name != 0 && (!UNIMPLEMENTED.contains(&name) || rng.chance(4)) {
                    break w;
                }
            }
        };
        let e = lower_entry(low);
        if low != LNOP && matches!(e.kind, LK_B | LK_BAL | LK_IB1 | LK_IB2) && !rng.chance(3) {
            // a target inside the program, forward mostly
            let target = if rng.chance(90) {
                pc + 1 + rng.below(n - pc)
            } else {
                rng.below(pc + 1)
            };
            low = (low & !0x7FF) | (target.wrapping_sub(pc + 1) & 0x7FF);
            if target <= pc && rng.chance(97) {
                // a loop, ended on its next pass (almost always: a runaway costs 2 M pairs)
                if target == pc {
                    up |= E;
                } else {
                    words[target as usize * 2 + 1] |= E;
                }
            }
        }
        if low != LNOP && matches!(e.kind, LK_JR | LK_JALR) && rng.chance(90) {
            up |= E; // a jump's target is a VI: anywhere, a loop as likely as not
        }
        if rng.chance(5) {
            up |= 1 << 31; // the I bit: the lower word is I's value
            low = fword(rng);
        }
        words.push(low);
        words.push(up);
    }
    // stray execution (a jump out of the program) ends at once
    while words.len() < 4096 {
        words.push(LNOP);
        words.push(UNOP | E);
    }
    words
}

fn state(rng: &mut Rng, n: u32) -> VuState {
    let mut s = VuState::reset();
    for r in 1..32 {
        for c in 0..4 {
            s.vf[r][c] = fword(rng);
        }
    }
    for r in 1..16 {
        s.vi[r] = if rng.chance(60) { rng.below(n + 2) } else { rng.next() & 0xFFFF };
    }
    s.acc = [fword(rng), fword(rng), fword(rng), fword(rng)];
    s.q = fword(rng);
    s.p = fword(rng);
    s.i = fword(rng);
    s.mac = rng.next() & 0xFF;
    s.clip = rng.next() & 0xFF_FFFF;
    s.status = rng.next() & 0xFFF;
    s.top = rng.next() & 0x3FF;
    s.itop = rng.next() & 0x3FF;
    s
}

fn memory(rng: &mut Rng) -> Vec<u32> {
    (0..4096)
        .map(|k| match k % 4 {
            // GIF-tag-like first words now and then: short packets for XGKICK to walk
            0 if rng.chance(30) => rng.below(8) | if rng.chance(50) { 1 << 15 } else { 0 },
            1 if rng.chance(30) => (rng.below(4) << 26) | (rng.below(4) << 28),
            _ => fword(rng),
        })
        .collect()
}

#[derive(Debug, PartialEq)]
struct Outcome {
    result: String,
    state: Vec<u32>,
    mem: Vec<u32>,
}

fn outcome_new(vu: &mut Vu1, pc: u32) -> Outcome {
    let r = vu.run(pc);
    Outcome {
        result: match r {
            Ok(r) => format!(
                "end {} cycle {} t {} steps {} runaway {} kicks {:?}",
                r.end_pc,
                r.cycle,
                r.t,
                r.steps,
                r.runaway,
                r.kicks.iter().map(|k| (k.qw, k.data.clone())).collect::<Vec<_>>()
            ),
            Err(e) => format!("error {e:?}"),
        },
        state: vu.state.to_words().to_vec(),
        mem: vu.mem.clone(),
    }
}

fn outcome_old(vu: &mut core_v0::Vu1, pc: u32) -> Outcome {
    let r = vu.run(pc);
    Outcome {
        result: match r {
            Ok(r) => format!(
                "end {} cycle {} t {} steps {} runaway {} kicks {:?}",
                r.end_pc,
                r.cycle,
                r.t,
                r.steps,
                r.runaway,
                r.kicks.iter().map(|k| (k.qw, k.data.clone())).collect::<Vec<_>>()
            ),
            Err(e) => format!("error {e:?}"),
        },
        state: vu.state.to_words().to_vec(),
        mem: vu.mem.clone(),
    }
}

/// Runs `count` random programs through both; returns (programs that differ, the first few).
fn compare(count: u64, seed: u64, plant: Option<Model>) -> (u64, Vec<String>, [u64; 3]) {
    let mut rng = Rng(seed);
    let (mut differ, mut first) = (0u64, Vec::new());
    let mut seen = [0u64; 3]; // runs that ended, errors, runaways
    for k in 0..count {
        let n = 8 + rng.below(56);
        let micro = program(&mut rng, n);
        let st = state(&mut rng, n);
        let mem = memory(&mut rng);
        let model = match rng.below(6) {
            0 => Model {
                vf_latency: 5,
                ..Model::default()
            },
            1 => Model {
                flag_delay: 3,
                ..Model::default()
            },
            2 => Model {
                round_nearest: true,
                ..Model::default()
            },
            _ => Model::default(),
        };
        let mut new = Vu1::new();
        new.micro.copy_from_slice(&micro);
        new.code_changed();
        new.mem.copy_from_slice(&mem);
        new.state = st;
        new.model = plant.unwrap_or(model);
        let mut old = core_v0::Vu1::new();
        old.micro.copy_from_slice(&micro);
        old.code_changed();
        old.mem.copy_from_slice(&mem);
        let w: [u32; STATE_WORDS] = st.to_words();
        old.state = core_v0::VuState::from_words(&w);
        // the reference runs the port's model the new one runs (a planted plan fault aside), or
        // the random one when the plant is a model change in the new one only
        let m = match plant {
            Some(p) if p.plan_fault => p,
            _ => model,
        };
        old.model = core_v0::Model {
            vf_latency: m.vf_latency,
            flag_delay: m.flag_delay,
            round_nearest: m.round_nearest,
        };
        let mut pc = 0;
        for launch in 0..2 {
            let (a, b) = (outcome_new(&mut new, pc), outcome_old(&mut old, pc));
            let r = &b.result;
            seen[if r.starts_with("error") {
                1
            } else if r.contains("runaway true") {
                2
            } else {
                0
            }] += 1;
            if a != b {
                differ += 1;
                if first.len() < 4 {
                    first.push(format!(
                        "program {k} launch {launch} ({n} pairs, {model:?}):\n  now   {}\n  first {}\n  state differs {}, mem differs {}",
                        a.result,
                        b.result,
                        a.state != b.state,
                        a.mem != b.mem
                    ));
                }
                break;
            }
            if r.starts_with("error") {
                break;
            }
            pc = new.state.tpc;
        }
    }
    (differ, first, seen)
}

#[test]
fn random_programs_run_as_the_first_interpreter() {
    let n: u64 = std::env::var("VU_FUZZ_N").ok().and_then(|s| s.parse().ok()).unwrap_or(10_000);
    let (differ, first, seen) = compare(n, 0x005E_ED0F_F022, None);
    println!(
        "{n} programs (two launches each): {} runs ended, {} errors, {} runaways; {differ} differ",
        seen[0], seen[1], seen[2]
    );
    for f in &first {
        println!("{f}");
    }
    assert!(seen[0] > n && seen[1] > n / 100, "the programs exercise too little");
    assert_eq!(differ, 0, "the interpreter differs from its first form");
}

/// The controls: a model planted in the new interpreter only (VF latency 3 against the
/// reference's own), and a fault planted in its block plans, must be caught.
#[test]
fn a_planted_change_is_caught() {
    let (differ, _, _) = compare(
        500,
        7,
        Some(Model {
            vf_latency: 3,
            ..Model::default()
        }),
    );
    println!("VF latency 3 in the new interpreter only: {differ} of 500 programs differ");
    assert!(differ > 50);
    let (differ, _, _) = compare(
        2000,
        11,
        Some(Model {
            plan_fault: true,
            ..Model::default()
        }),
    );
    println!("a fault planted in the block plans: {differ} of 2000 programs differ");
    assert!(differ > 5, "the planted plan fault was not caught");
}
