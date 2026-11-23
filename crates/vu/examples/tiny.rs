//! (lane vujit5) The per-launch cost on launches of a few pairs (the collision's VU0 programs): one
//! three-pair program run `N` times (default 2,000,000), ns a launch. `cargo run --release -p vu --example tiny [N]`
//! (callgrind: `--toggle-collect='*run_as*'` for the instructions a launch).
use std::time::Instant;

fn main() {
    let n: u32 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(2_000_000);
    const UNOP: u32 = 0x0000_02FF;
    const LNOP: u32 = 0x8000_033C;
    const E: u32 = 1 << 30;
    // ADD.xyzw vf3, vf1, vf2; MUL.xyzw vf4, vf3, vf2; NOP[E]; NOP
    let add = (0xF << 21) | (2 << 16) | (1 << 11) | (3 << 6) | 0x28;
    let mul = (0xF << 21) | (2 << 16) | (3 << 11) | (4 << 6) | 0x2A;
    let mut vu = vu::Vu1::new();
    vu.load_micro(0, &[LNOP, add, LNOP, mul, LNOP, UNOP | E, LNOP, UNOP]);
    vu.set_micro_trusted(true);
    vu.state.vf[1] = [0x3F80_0000; 4];
    vu.state.vf[2] = [0x4000_0000; 4];
    let r = vu.run(0).unwrap();
    assert_eq!((r.steps, vu.state.vf[4][0]), (4, 0x40C0_0000), "the program");
    let t0 = Instant::now();
    let mut s = 0u64;
    for _ in 0..n {
        s += vu.run(0).unwrap().steps as u64;
    }
    let dt = t0.elapsed().as_secs_f64();
    println!("{n} launches of {} pairs: {:.1} ns a launch", s / n as u64, dt * 1e9 / n as f64);
}
