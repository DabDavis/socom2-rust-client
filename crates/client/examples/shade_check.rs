//! `shade_check NW.txt`: each `[ms] N` line's `a0` (the port's m_socom2_a0) against
//! `client::tick::seal_shade` at the node's translation (lane M7).
fn main() {
    let path = std::env::args().nth(1).expect("a file of [ms] N lines");
    let inside = std::env::var_os("INSIDE").is_some();
    let disc = oracle::disc().expect("disc");
    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with("/m51.zdb"))
        .unwrap();
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).unwrap();
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).unwrap();
    let maps = sim::aimap::AiMaps::load(&mut files, "m51", &ovl.zsealetc).unwrap();
    let (mut eq, mut ne, mut off) = (0, 0, 0);
    let mut shown = 0;
    let mut gate_bad = 0;
    let lag: usize = std::env::var("LAG").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut hist: std::collections::HashMap<String, Vec<[f32; 3]>> = Default::default();
    for l in std::fs::read_to_string(path).unwrap().lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        if w.len() < 21 || w[1] != "N" || w[w.len() - 2] != "a0" {
            continue;
        }
        let a0: i32 = w[w.len() - 1].parse().unwrap();
        let f = |k: usize| f32::from_bits(u32::from_str_radix(w[4 + k], 16).unwrap());
        let h = hist.entry(w[2].to_string()).or_default();
        h.push([f(12), f(13), f(14)]);
        // the gate: the SEAL has moved since its first frame (its tick ran the ground test)
        let moved = h.iter().any(|p| *p != h[0]);
        if std::env::var_os("GATE").is_some() && moved != (a0 != -1) {
            gate_bad += 1;
            if gate_bad < 10 {
                println!("gate: {} frame#{} a0 {a0} moved {moved}", w[2], h.len());
            }
        }
        if a0 == -1 {
            continue;
        }
        if h.len() <= lag {
            continue;
        }
        let pos = h[h.len() - 1 - lag];
        match client::tick::seal_shade(&maps.first, pos, inside) {
            Some(s) if s as i32 == a0 => eq += 1,
            Some(s) => {
                ne += 1;
                if shown < 10 {
                    shown += 1;
                    println!("{} {:?}: port {a0}, here {s}", w[2], pos);
                }
            }
            None => off += 1,
        }
    }
    println!("gate: {gate_bad} lines where moved != shaded");
    println!("{eq} equal, {ne} differ, {off} off the map");
}
