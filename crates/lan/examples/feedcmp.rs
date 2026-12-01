//! (lane n21) `feedcmp RUNLOG FEED`: a play feed (the viewer's PADREC_FEED: `tick hex` lines, the Rust SEAL's SealState
//! after each tick) against the record's own (lan::local::TraceFeed's object after each frame's `b` line), field by field
//! over lan::local::COMPUTED: the frames equal and the first that is not.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let log = String::from_utf8_lossy(&std::fs::read(&a[1]).expect("RUNLOG")).into_owned();
    let feed: Vec<Vec<u8>> = std::fs::read_to_string(&a[2])
        .expect("FEED")
        .lines()
        .filter_map(|l| l.split_once(' ').map(|(_, h)| (0..h.len()).step_by(2).map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap()).collect()))
        .collect();
    let mut tf = lan::local::TraceFeed::new(log.contains("\n[sim] Wf "));
    let mut rec: Vec<Vec<u8>> = vec![];
    for line in log.lines() {
        let b = line.starts_with("[sim] b pos ");
        tf.line(line);
        if b && tf.ready() {
            rec.push(tf.obj.clone());
        }
    }
    println!("record frames {}, feed ticks {}", rec.len(), feed.len());
    for f in lan::local::COMPUTED {
        let r = f.offset..f.offset + f.size;
        let n = rec.len().min(feed.len());
        let eq = (0..n).filter(|&k| rec[k][r.clone()] == feed[k][r.clone()]).count();
        let first = (0..n).find(|&k| rec[k][r.clone()] != feed[k][r.clone()]);
        let show = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        println!(
            "field {:2} @{:#04x}: {eq} of {n} equal{}",
            f.id,
            f.offset,
            first.map_or(String::new(), |k| format!("; first {k}: ours {} record {}", show(&feed[k][r.clone()]), show(&rec[k][r.clone()])))
        );
    }
}
