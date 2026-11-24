//! (lane vu1native) What `native_fuzz.rs` and `native_plant.rs` share: the random inputs, the both-ways launch,
//! the game's VU0 image off the disc, and the VU0 fuzz loop.
#![allow(dead_code)]

use std::collections::BTreeMap;
use vu::native::{self, Image, Refusal};
use vu::{Vu1, VuState};

pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545F4914F6CDD1D) >> 32) as u32
    }
    pub fn below(&mut self, n: u32) -> u32 {
        self.next() % n
    }
    /// A float's bits: mostly ordinary magnitudes near 1 (where the routines' compares are live), and
    /// the raw patterns the clamp and DAZ act on.
    pub fn f(&mut self) -> u32 {
        match self.below(16) {
            0 => self.next() & 0x807F_FFFF,                 // exponent 0: denormals and +-0
            1 => self.next() | 0x7F80_0000,                 // exponent 255
            2 => (self.next() & 0x8000_0000) | 0x3F80_0000, // +-1
            3 => self.next(),                               // anything
            4 => 0,
            _ => (self.next() & 0x80FF_FFFF) | ((self.below(24) + 115) << 23),
        }
    }
}

pub fn state(rng: &mut Rng) -> VuState {
    let mut s = VuState::reset();
    for r in 1..32 {
        for c in 0..4 {
            s.vf[r][c] = rng.f();
        }
    }
    for r in 1..16 {
        s.vi[r] = rng.next() & 0xFFFF;
    }
    s.acc = [rng.f(), rng.f(), rng.f(), rng.f()];
    s.q = rng.f();
    s.p = rng.f();
    s.i = rng.f();
    s.mac = rng.next() & 0xFF;
    s.clip = rng.next() & 0xFF_FFFF;
    s.status = rng.next() & 0xFFF;
    s.top = rng.next() & 0x3FF;
    s.itop = rng.next() & 0x3FF;
    s.tpc = rng.next() & 2047;
    s
}

pub fn count() -> u64 {
    std::env::var("VU_NATIVE_FUZZ_N").ok().and_then(|s| s.parse().ok()).unwrap_or(50_000)
}

#[derive(Default)]
pub struct Tally {
    pub native: BTreeMap<u32, u64>,
    pub refused: BTreeMap<String, u64>,
    pub wrong: u64,
    pub first: Vec<String>,
}

impl Tally {
    pub fn print(&self, what: &str) {
        println!("{what}: native launches by pc {:?}, {} wrong", self.native, self.wrong);
        for (k, n) in &self.refused {
            println!("  refused: {k}: {n}");
        }
        for f in &self.first {
            println!("  WRONG {f}");
        }
    }
}

/// One launch both ways from the interpreter's current start; the interpreter's end is kept on `vu` (left
/// at the start when the gate refuses).
pub fn both(vu: &mut Vu1, img: Image, pc: u32, t: &mut Tally) {
    let (st0, mem0) = (vu.state, vu.mem.clone());
    let gate = native::covers(img, &st0, &mem0, pc);
    let (mut st, mut mem, mut kicks) = (st0, mem0.clone(), Vec::new());
    let n = native::launch(img, &mut st, &mut mem, pc, &mut kicks);
    // the interpreter runs what the gate passes (a refused random list can run it away for millions of
    // pairs, packets piling up); a refused launch is held to refuse natively too
    let want = if gate.is_ok() { vu.run_interp(pc) } else { Err(vu::VuError::BadOp { pc, low: 0, up: 0 }) };
    match (gate, n) {
        (Err(g), Err(_)) => {
            let k = match g {
                Refusal::Handler { .. } => "Handler (any target)".to_string(),
                g => format!("{g:?}"),
            };
            *t.refused.entry(k).or_default() += 1
        }
        (Err(g), Ok(_)) => {
            t.wrong += 1;
            if t.first.len() < 8 {
                t.first.push(format!("pc {pc}: the gate refused ({g:?}) but the launch ran"));
            }
        }
        (Ok(()), Err(why)) => *t.refused.entry(format!("mid-launch {why:?}")).or_default() += 1,
        (Ok(()), Ok(end)) => {
            *t.native.entry(pc).or_default() += 1;
            if let Some(d) = native::difference(&want, &vu.state, &vu.mem, end, &kicks, &st, &mem) {
                t.wrong += 1;
                if t.first.len() < 8 {
                    t.first.push(format!("pc {pc}: {d}\n    start {}", native::show(&st0)));
                }
            }
        }
    }
}

pub fn vu0_image() -> Option<Vu1> {
    let mut d = oracle::disc()?;
    let ovl = overlay::overlays_cached(&mut d, overlay::cache_dir().as_deref()).ok()?;
    let tag = ovl.ftscore.at(native::VU0_CODE, 4)?;
    let qwc = u32::from_le_bytes(tag.try_into().ok()?) & 0xFFFF;
    let mut vu = Vu1::new();
    native::load_mpg_chain(&mut vu, ovl.ftscore.at(native::VU0_CODE, 16 + qwc as usize * 16)?);
    Some(vu)
}


/// `n` VU0 launches at every stub-table entry from random starts (and the polygon's entry-2-then-4 sequence),
/// native against the interpreter. With `cov`, the interpreter's per-pair coverage is summed there.
pub fn vu0_fuzz(vu: &mut Vu1, n: u64, seed: u64, cov: Option<&mut Vec<u64>>) -> Tally {
    vu.step_limit = 100_000;
    vu.coverage = cov.as_ref().map(|_| vec![0; 2048]);
    let mut rng = Rng(seed);
    let mut t = Tally::default();
    for k in 0..n {
        vu.state = state(&mut rng);
        // the masks callers put in w: the box test's back-face word (vf4.w), the polygon's (vf2.w)
        if rng.below(2) == 0 {
            vu.state.vf[4][3] = [0, 0xE0, rng.next() & 0xFF][rng.below(3) as usize];
            vu.state.vf[2][3] = [0, 0x3F80_0000, rng.next() & 0xFF, 0x30][rng.below(4) as usize];
        }
        // the box test from a segment that crosses the box (the face code is reached past its skips)
        if rng.below(2) == 0 {
            let r = |rng: &mut Rng| ((rng.below(2000) as f32 - 1000.0) / 100.0).to_bits();
            for c in 0..3 {
                let (a, b) = (f32::from_bits(r(&mut rng)), f32::from_bits(r(&mut rng)));
                vu.state.vf[3][c] = a.min(b).to_bits();
                vu.state.vf[4][c] = a.max(b).to_bits();
                vu.state.vf[1][c] = r(&mut rng);
                vu.state.vf[2][c] = r(&mut rng);
            }
        }
        let pc = 2 * (k as u32 % 9);
        both(vu, Image::Vu0R0001, pc, &mut t);
        // the polygon's edge loop: entry 4 runs on what entry 2 (or the last 4) left
        if pc == 2 {
            for _ in 0..rng.below(4) {
                vu.state.vf[4] = vu.state.vf[5];
                vu.state.vf[5] = [rng.f(), rng.f(), rng.f(), rng.f()];
                both(vu, Image::Vu0R0001, 4, &mut t);
            }
        }
    }
    if let (Some(c), Some(got)) = (cov, vu.coverage.take()) {
        for (a, b) in c.iter_mut().zip(got) {
            *a += b;
        }
    }
    t
}
