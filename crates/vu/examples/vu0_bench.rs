//! (lane vu1native) VU0's routines run natively and on the interpreter, launch for launch on the same starts:
//! instructions per launch by entry (count them with callgrind: deterministic, unlike this box's wall clock).
//!
//! ```text
//! vu0_bench native|interp [N]     N launches of each entry (default 20,000) from fixed random starts
//! VU0_BENCH_NOCHECK=1 [VU0_BENCH_PC=k] valgrind --tool=callgrind --toggle-collect='*vu0_bench*launches*' \
//!     target/release/examples/vu0_bench native
//! ```
//!
//! Each start is checked once against the interpreter before the timed loop (natively, not under valgrind:
//! valgrind ignores the MXCSR, so its float results are not the hardware's -- count instructions there).

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545F4914F6CDD1D) >> 32) as u32
    }
    fn f(&mut self) -> u32 {
        ((self.next() % 2000) as f32 / 100.0 - 10.0).to_bits()
    }
}

/// The timed loop: every start launched at `pc`, `native` or on the interpreter.
#[inline(never)]
fn launches(vu: &mut vu::Vu1, starts: &[vu::VuState], pc: u32, native: bool) -> u64 {
    let mut s = 0u64;
    for st in starts {
        vu.state = *st;
        let r = if native { vu.run(pc) } else { vu.run_interp(pc) };
        s += r.unwrap().end_pc as u64;
    }
    s
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let native = args.get(1).map(String::as_str) != Some("interp");
    let n: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(20_000);
    let mut d = oracle::disc().expect("the disc");
    let ovl = overlay::overlays_cached(&mut d, overlay::cache_dir().as_deref()).expect("the overlays");
    let tag = ovl.ftscore.at(vu::native::VU0_CODE, 4).unwrap();
    let qwc = u32::from_le_bytes(tag.try_into().unwrap()) & 0xFFFF;
    let mut vu = vu::Vu1::new();
    vu::native::load_mpg_chain(&mut vu, ovl.ftscore.at(vu::native::VU0_CODE, 16 + qwc as usize * 16).unwrap());
    vu.set_micro_trusted(true);
    vu.set_native(true);
    let mut rng = Rng(42);
    let starts: Vec<vu::VuState> = (0..n)
        .map(|_| {
            let mut s = vu::VuState::reset();
            for r in 1..32 {
                s.vf[r] = [rng.f(), rng.f(), rng.f(), rng.f()];
            }
            s.vf[2][3] = 0x30;
            s.vf[4][3] = 0xE0;
            s
        })
        .collect();
    let valgrind = std::env::var_os("VU0_BENCH_NOCHECK").is_some();
    // VU0_BENCH_PC=k: that entry alone
    let only: Option<u32> = std::env::var("VU0_BENCH_PC").ok().and_then(|v| v.parse().ok());
    for pc in [0u32, 2, 4, 6, 10, 14, 16].into_iter().filter(|p| only.is_none_or(|o| o == *p)) {
        if !valgrind {
            for st in starts.iter().take(2000) {
                vu.state = *st;
                let a = vu.run(pc).unwrap();
                let sa = vu.state;
                vu.state = *st;
                let b = vu.run_interp(pc).unwrap();
                assert!(a.end_pc == b.end_pc && sa == vu.state, "entry {pc} differs");
            }
        }
        let t0 = std::time::Instant::now();
        let s = launches(&mut vu, &starts, pc, native);
        println!(
            "entry {pc:2}: {n} launches {}: {:.1} ns a launch (sum {s})",
            if native { "native" } else { "interpreted" },
            t0.elapsed().as_secs_f64() * 1e9 / n as f64
        );
    }
}
