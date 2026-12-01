//! (lane n13) RT's random words from the port's trace: `netmt RUNLOG` reads a run with `PLAT_NET_TRACE>=3`
//! (socom-port lane n13: `[net] F call seedMTUsingArray(64) W0 .. W63` at each seed, `[net] F call randomMT -> X (draw
//! D)` at each draw) and draws [`net::mt::Mt`] from each seed array: every draw the game made must be the generator's.
fn main() {
    let path = std::env::args().nth(1).expect("netmt RUNLOG");
    let text = String::from_utf8_lossy(&std::fs::read(&path).expect("the record")).into_owned();
    let (mut mt, mut seeds, mut same, mut diff) = (None, 0, 0, 0);
    for l in text.lines() {
        if let Some(r) = l.split(" call seedMTUsingArray(").nth(1) {
            let words: Vec<u32> = r.split(' ').skip(1).filter_map(|w| u32::from_str_radix(w, 16).ok()).collect();
            mt = Some(net::mt::Mt::from_array(&words));
            seeds += 1;
        } else if let Some(r) = l.split(" call randomMT -> ").nth(1) {
            let x = u32::from_str_radix(&r[..8], 16).unwrap();
            match mt.as_mut().map(|m| m.draw()) {
                Some(y) if y == x => same += 1,
                y => {
                    diff += 1;
                    if diff <= 5 {
                        println!("{l}: the generator {y:08x?}");
                    }
                }
            }
        }
    }
    println!("netmt: {seeds} seeds, {same} draws the generator's, {diff} not");
}
