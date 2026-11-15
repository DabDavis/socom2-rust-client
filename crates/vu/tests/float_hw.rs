//! The software rounding (`vu::float`) against the host's own SSE unit under the port's MXCSR
//! (round toward zero, FTZ, DAZ), on millions of operands: random bit patterns (every exponent,
//! denormals among them), near-cancelling sums, close exponents. x86-64 only; no recording needed.
#![cfg(target_arch = "x86_64")]
#![allow(deprecated)] // _mm_getcsr/_mm_setcsr: the point of the test

use std::arch::x86_64::*;
use vu::float;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u32 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545F4914F6CDD1D) >> 32) as u32
    }
}

/// Runs `f` with the port's MXCSR (vu_core.inc's run(): RC 11, FTZ, DAZ), restoring it after.
fn with_rtz<T>(f: impl FnOnce() -> T) -> T {
    unsafe {
        let csr = _mm_getcsr();
        _mm_setcsr((csr & !0x6000) | 0x6000 | 0x8000 | 0x0040);
        let r = f();
        _mm_setcsr(csr);
        r
    }
}

#[inline(never)]
fn hw(op: u8, a: u32, b: u32) -> u32 {
    unsafe {
        let x = _mm_set_ss(f32::from_bits(float::clamp(a)));
        let y = _mm_set_ss(f32::from_bits(float::clamp(b)));
        let r = match op {
            0 => _mm_add_ss(x, y),
            1 => _mm_sub_ss(x, y),
            2 => _mm_mul_ss(x, y),
            3 => _mm_div_ss(x, y),
            4 => _mm_sqrt_ss(_mm_set_ss(f32::from_bits(float::clamp(a) & 0x7FFF_FFFF))),
            _ => _mm_cvtsi32_ss(_mm_setzero_ps(), a as i32),
        };
        _mm_cvtss_f32(r).to_bits()
    }
}

fn soft(op: u8, a: u32, b: u32) -> u32 {
    match op {
        0 => float::add(a, b),
        1 => float::sub(a, b),
        2 => float::mul(a, b),
        3 => float::div(a, b),
        4 => float::sqrt(a),
        _ => float::itof(a, 0),
    }
}

#[test]
fn soft_rounding_is_the_hosts() {
    let mut rng = Rng(0x9E3779B97F4A7C15);
    let names = ["add", "sub", "mul", "div", "sqrt", "itof"];
    let n = 2_000_000;
    let mut bad = Vec::new();
    with_rtz(|| {
        for op in 0..6u8 {
            for k in 0..n {
                let a = rng.next();
                let b = match k % 4 {
                    0 => rng.next(),
                    // near-cancelling: -a nudged in its last bits
                    1 => (a ^ 0x8000_0000).wrapping_add(rng.next() & 0xFF).wrapping_sub(0x80),
                    // a close exponent, any mantissa
                    2 => (a & 0xFF80_0000).wrapping_add((rng.next() & 0x07FF_FFFF).wrapping_sub(0x0400_0000)),
                    // small exponent difference, same sign
                    _ => (a & 0xFF80_0000).wrapping_sub((rng.next() & 0x1F) << 23) | (rng.next() & 0x7F_FFFF),
                };
                // the cases the interpreter answers before reaching the unit
                if op == 3 && (float::fzero(a) || float::fzero(b)) || op == 4 && float::fzero(a) {
                    continue;
                }
                let (h, s) = (hw(op, a, b), soft(op, a, b));
                if h != s && bad.len() < 20 {
                    bad.push(format!("{} {a:08x} {b:08x}: host {h:08x}, soft {s:08x}", names[op as usize]));
                }
            }
        }
    });
    for b in &bad {
        println!("{b}");
    }
    assert!(bad.is_empty(), "the software rounding differs from the host's");
    // the control: under the default MXCSR (round to nearest) the host must disagree, or the mode
    // switch above did nothing and the comparison proved nothing
    let differ = (0..10_000).filter(|_| {
        let (a, b) = (rng.next(), rng.next());
        hw(2, a, b) != soft(2, a, b)
    });
    assert!(
        differ.count() > 1000,
        "round to nearest agreed with toward zero: the MXCSR was not in effect"
    );
}
