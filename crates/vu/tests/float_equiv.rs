//! `vu::float` held to its first form (`tests/reference/float_v0.rs`, frozen) on every operation,
//! bit for bit: the faster forms must be the same function, not a close one. Operands: random bit
//! patterns, near-cancelling sums, close exponents, the special exponents (0, 1, 0xFE, 0xFF and the
//! ones whose products and sums land on the flush and FLT_MAX edges), sums near FLT_MAX (where an
//! error-free sum's intermediate can overflow), and quotients and roots
//! built to be exact (a = q * b, a = s * s with short mantissas, and their neighbours), where the
//! rounding's exactness test is the answer. No recording needed, any host.
//!
//! `VU_FLOAT_N` operands per operation and generator (default 2,000,000: ~10 s in release);
//! `cargo test --release -p vu --test float_equiv -- --nocapture`.

#[path = "reference/float_v0.rs"]
#[allow(dead_code)]
mod reference;

use vu::float;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545F4914F6CDD1D) >> 32) as u32
    }
}

const EXPS: [u32; 16] = [
    0, 1, 2, 0x3F, 0x40, 0x41, 0x7E, 0x7F, 0x80, 0xBD, 0xBE, 0xBF, 0xFD, 0xFE, 0xFF, 0x96,
];
const MANTS: [u32; 6] = [0, 1, 0x7F_FFFF, 0x40_0000, 0x7F_FFFE, 0x00_0002];

/// One operand pair from generator `g`.
fn pair(rng: &mut Rng, g: u32) -> (u32, u32) {
    let a = rng.next();
    match g {
        0 => (a, rng.next()),
        1 => (a, (a ^ 0x8000_0000).wrapping_add(rng.next() & 0xFF).wrapping_sub(0x80)),
        2 => (
            a,
            (a & 0xFF80_0000).wrapping_add((rng.next() & 0x07FF_FFFF).wrapping_sub(0x0400_0000)),
        ),
        3 => (
            a,
            (a & 0xFF80_0000).wrapping_sub((rng.next() & 0x1F) << 23) | (rng.next() & 0x7F_FFFF),
        ),
        4 => {
            // special exponents and mantissas
            let mut s = || {
                let r = rng.next();
                let e = if r & 1 == 0 {
                    EXPS[(r >> 1) as usize % 16]
                } else {
                    (r >> 1) & 0xFF
                };
                let m = if r & 0x100 == 0 {
                    MANTS[(r >> 9) as usize % 6]
                } else {
                    rng.next() & 0x7F_FFFF
                };
                (rng.next() & 0x8000_0000) | (e << 23) | m
            };
            (s(), s())
        }
        5 => {
            // exponents summing near the flush edge (127 - 126) or FLT_MAX (127 + 128)
            let ea = rng.next() % 254 + 1;
            let target = if rng.next() & 1 == 0 { 1 + 127 } else { 254 + 127 };
            let eb = (target - ea as i32 + (rng.next() % 5) as i32 - 2).clamp(1, 254) as u32;
            ((a & 0x807F_FFFF) | (ea << 23), (rng.next() & 0x807F_FFFF) | (eb << 23))
        }
        6 => {
            // sums near FLT_MAX: exponents 0xFC-0xFE (FLT_MAX itself often), either sign
            let mut s = || {
                let r = rng.next();
                let m = if r & 3 == 0 { 0x7F_FFFF } else { rng.next() & 0x7F_FFFF };
                (r & 0x8000_0000) | ((0xFC + (r >> 2) % 3) << 23) | m
            };
            (s(), s())
        }
        _ => {
            // exact quotients: a = q * b with 12-bit mantissas (exact in 24 bits), +-1 ulp
            let short = |r: u32, e: u32| (r & 0x8000_0000) | (e << 23) | (r & 0x7F_F000);
            let q = short(a, rng.next() % 200 + 27);
            let b = short(rng.next(), rng.next() % 200 + 27);
            let p = reference::mul(q, b);
            let nudge = (rng.next() % 3) as i32 - 1;
            ((p as i32).wrapping_add(nudge) as u32, b)
        }
    }
}

#[test]
fn faster_floats_are_the_first_ones() {
    let n: u64 = std::env::var("VU_FLOAT_N").ok().and_then(|s| s.parse().ok()).unwrap_or(2_000_000);
    let mut rng = Rng(0x2545F4914F6CDD1D);
    let mut bad: Vec<String> = Vec::new();
    let mut count = 0u64;
    let mut check = |what: &str, a: u32, b: u32, new: u32, old: u32| {
        count += 1;
        if new != old && bad.len() < 20 {
            bad.push(format!("{what} {a:08x} {b:08x}: now {new:08x}, first {old:08x}"));
        }
    };
    for g in 0..8 {
        for _ in 0..n {
            let (a, b) = pair(&mut rng, g);
            check("add", a, b, float::add(a, b), reference::add(a, b));
            check("sub", a, b, float::sub(a, b), reference::sub(a, b));
            check("mul", a, b, float::mul(a, b), reference::mul(a, b));
            check("div", a, b, float::div(a, b), reference::div(a, b));
            // roots: a, and a built as s * s (exact) for the exactness test
            let s = (a & 0x7F_F000) | ((rng.next() % 200 + 27) << 23);
            let sq = (reference::mul(s, s) as i32).wrapping_add((b % 3) as i32 - 1) as u32;
            check("sqrt", a, 0, float::sqrt(a), reference::sqrt(a));
            check("sqrt", sq, 0, float::sqrt(sq), reference::sqrt(sq));
            let sh = [0, 4, 12, 15][(b & 3) as usize];
            check("ftoi", a, sh, float::ftoi(a, sh), reference::ftoi(a, sh));
            check("itof", a, sh, float::itof(a, sh), reference::itof(a, sh));
            check("max", a, b, float::max(a, b), reference::max(a, b));
            check("min", a, b, float::min(a, b), reference::min(a, b));
            check("cmp", a, 0, float::cmp_value(a).to_bits(), reference::cmp_value(a).to_bits());
        }
    }
    // the four-lane forms, lane by lane, on the same generators (an accumulator from each)
    for g in 0..8 {
        for _ in 0..n / 4 {
            let (mut a, mut b, mut acc) = ([0u32; 4], [0u32; 4], [0u32; 4]);
            for c in 0..4 {
                (a[c], b[c]) = pair(&mut rng, g);
                acc[c] = pair(&mut rng, g).0;
            }
            let forms: [(&str, [u32; 4], [u32; 4]); 5] = [
                ("add4", float::add4(a, b), std::array::from_fn(|c| reference::add(a[c], b[c]))),
                ("sub4", float::sub4(a, b), std::array::from_fn(|c| reference::sub(a[c], b[c]))),
                ("mul4", float::mul4(a, b), std::array::from_fn(|c| reference::mul(a[c], b[c]))),
                (
                    "madd4",
                    float::madd4(acc, a, b),
                    std::array::from_fn(|c| reference::add(acc[c], reference::mul(a[c], b[c]))),
                ),
                (
                    "msub4",
                    float::msub4(acc, a, b),
                    std::array::from_fn(|c| reference::sub(acc[c], reference::mul(a[c], b[c]))),
                ),
            ];
            for (what, new, old) in forms {
                for c in 0..4 {
                    check(what, a[c], b[c], new[c], old[c]);
                }
            }
        }
    }
    println!("{count} operations compared");
    for b in &bad {
        println!("{b}");
    }
    assert!(bad.is_empty(), "a faster float differs from the first");
}

/// The control: a planted change in the rounding (round to nearest) must be caught by the same
/// generators, or the comparison above could not see a difference.
#[test]
fn planted_change_is_caught() {
    let mut rng = Rng(7);
    let differ = (0..100_000)
        .filter(|k| {
            let (a, b) = pair(&mut rng, k % 8);
            let (x, y) = (f32::from_bits(float::clamp(a)), f32::from_bits(float::clamp(b)));
            let near = (x + y).to_bits();
            !float::fzero(a) && !float::fzero(b) && (near >> 23) & 0xFF != 0xFF && !float::fzero(near) && near != float::add(a, b)
        })
        .count();
    println!("round to nearest differs on {differ} of 100,000 sums");
    assert!(differ > 1000);
}
