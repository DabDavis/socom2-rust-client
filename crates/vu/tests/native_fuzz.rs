//! (lane vu1native) The native code held to the interpreter on the game's OWN microcode with random inputs:
//! the disc's micro images kept, what the program reads randomised -- every VF/VI, ACC, Q, P, I, MAC, CLIP,
//! TOP/ITOP, data memory, with raw bit patterns (exponent 255, denormals, -0) among the floats. Each launch
//! the gate passes runs natively on a copy of its start and on the interpreter; the end registers, memory,
//! end pc and kicks must be equal. A launch the gate refuses must also be refused by the native launch
//! itself (gate 2 and the code agree) and is not run on the interpreter (a random list can run it away).
//!
//! * VU0: zMath_Init's image off the disc (`SKIP` without one), every launch pc of the stub table
//!   (0, 2 .. 16), and the polygon's two-entry sequence (entry 2, then entry 4 on what it left).
//! * VU1: the recordings' image (`~/.cache/socom-vu`, `SKIP` without one): launches at 873 with command
//!   lists drawn from every jump-table tag (the end command 66 the native one so far), at 0 and 1656.
//!
//! `VU_NATIVE_FUZZ_N` launches per part (default 50,000);
//! `cargo test --release -p vu --test native_fuzz -- --nocapture` for the counts.

use std::collections::BTreeMap;
use vu::native::{self, Image, Refusal};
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
    /// A float's bits: mostly ordinary magnitudes near 1 (where the routines' compares are live), and
    /// the raw patterns the clamp and DAZ act on.
    fn f(&mut self) -> u32 {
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

fn state(rng: &mut Rng) -> VuState {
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

fn count() -> u64 {
    std::env::var("VU_NATIVE_FUZZ_N").ok().and_then(|s| s.parse().ok()).unwrap_or(50_000)
}

#[derive(Default)]
struct Tally {
    native: BTreeMap<u32, u64>,
    refused: BTreeMap<String, u64>,
    wrong: u64,
    first: Vec<String>,
}

impl Tally {
    fn print(&self, what: &str) {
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
fn both(vu: &mut Vu1, img: Image, pc: u32, t: &mut Tally) {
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

fn vu0_image() -> Option<Vu1> {
    let mut d = oracle::disc()?;
    let ovl = overlay::overlays_cached(&mut d, overlay::cache_dir().as_deref()).ok()?;
    let tag = ovl.ftscore.at(native::VU0_CODE, 4)?;
    let qwc = u32::from_le_bytes(tag.try_into().ok()?) & 0xFFFF;
    let mut vu = Vu1::new();
    native::load_mpg_chain(&mut vu, ovl.ftscore.at(native::VU0_CODE, 16 + qwc as usize * 16)?);
    Some(vu)
}

#[test]
fn vu0_native_runs_as_the_interpreter() {
    let Some(mut vu) = vu0_image() else {
        println!("SKIP: no disc");
        return;
    };
    assert_eq!(native::image(&vu.micro), Ok(Image::Vu0R0001), "the VU0 image's hash");
    vu.step_limit = 100_000;
    let mut rng = Rng(0x005E_ED0F_7E57);
    let mut t = Tally::default();
    for k in 0..count() {
        vu.state = state(&mut rng);
        // the masks callers put in w: the box test's back-face word (vf4.w), the polygon's (vf2.w)
        if rng.below(2) == 0 {
            vu.state.vf[4][3] = [0, 0xE0, rng.next() & 0xFF][rng.below(3) as usize];
            vu.state.vf[2][3] = [0, 0x3F80_0000, rng.next() & 0xFF, 0x30][rng.below(4) as usize];
        }
        let pc = 2 * (k as u32 % 9);
        both(&mut vu, Image::Vu0R0001, pc, &mut t);
        // the polygon's edge loop: entry 4 runs on what entry 2 (or the last 4) left
        if pc == 2 {
            for _ in 0..rng.below(4) {
                vu.state.vf[4] = vu.state.vf[5];
                vu.state.vf[5] = [rng.f(), rng.f(), rng.f(), rng.f()];
                both(&mut vu, Image::Vu0R0001, 4, &mut t);
            }
        }
    }
    t.print("VU0 native fuzz");
    assert_eq!(t.wrong, 0);
}

fn vu1_image() -> Option<Vec<u32>> {
    let dir = std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".cache/socom-vu"))?;
    let f = std::fs::read_dir(&dir).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "vu1rec"))?;
    let bytes = std::fs::read(f).ok()?;
    for r in vu::rec::Reader::new(&bytes).ok()? {
        if let Ok(vu::rec::Record::Snap(s)) = r {
            return Some(s.micro);
        }
    }
    None
}

#[test]
fn vu1_native_runs_as_the_interpreter() {
    let Some(micro) = vu1_image() else {
        println!("SKIP: no VU1 recording for the image");
        return;
    };
    assert_eq!(native::image(&micro), Ok(Image::Vu1R0001), "the VU1 image's hash");
    let mut vu = Vu1::new();
    vu.micro.copy_from_slice(&micro);
    vu.code_changed();
    vu.step_limit = 200_000;
    let mut rng = Rng(0xC0FF_EE11);
    let mut t = Tally::default();
    for _ in 0..count() {
        vu.state = state(&mut rng);
        for w in vu.mem.iter_mut() {
            *w = if rng.below(4) == 0 { rng.next() } else { rng.f() };
        }
        // the list at qw 340: the end command alone, or after random tags (every table entry, odd ones and
        // out-of-table values among them) -- the native set so far is the end command
        let n = rng.below(3);
        for k in 0..n {
            let tag = match rng.below(4) {
                0 => rng.next() & 0xFFFF,
                _ => 2 * rng.below(61),
            };
            vu.mem[(340 + k as usize) * 4] = tag;
        }
        vu.mem[(340 + n as usize) * 4] = (vu.mem[(340 + n as usize) * 4] & 0xFFFF_0000) | 66;
        let pc = match rng.below(8) {
            0 => 0,
            1 => 1656,
            _ => 873,
        };
        both(&mut vu, Image::Vu1R0001, pc, &mut t);
    }
    t.print("VU1 native fuzz");
    assert_eq!(t.wrong, 0);
    assert!(t.native.get(&873).copied().unwrap_or(0) > 0, "no native VU1 launch was met");
}

/// The gate in [`Vu1::run`]: a VU0 image with native on runs native where it can and refuses the rest by
/// reason; a micro memory changed by a word refuses by its hash.
#[test]
fn the_gate_refuses_another_image() {
    let Some(mut vu) = vu0_image() else {
        println!("SKIP: no disc");
        return;
    };
    vu.set_micro_trusted(true);
    vu.set_native(true);
    let mut rng = Rng(7);
    for k in 0..200u32 {
        vu.state = state(&mut rng);
        let _ = vu.run(2 * (k % 9));
    }
    let s = vu.native_stats().unwrap();
    println!("the gate on the r0001 VU0 image: {s:?}");
    assert!(s.refused.keys().all(|r| !matches!(r, Refusal::Image(_))));
    // one word changed (through load_micro, so the trusted cache sees it)
    let w = vu.micro[2 * 300];
    vu.load_micro(300 * 8, &[w ^ 1]);
    let _ = vu.run(2);
    let s = vu.native_stats().unwrap();
    assert!(s.refused.keys().any(|r| matches!(r, Refusal::Image(_))), "a changed image must refuse: {s:?}");
}
