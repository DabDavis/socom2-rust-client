//! (lane n29) rt_udp's silence held against a LAN clock record (socom-port `PLAT_NET_CLOCK=2`): `rt_silence RECORD`
//! prints every change `ui::netclock::silence` finds -- silent past 30 s (state 2), closed (event 6: the peer's leave),
//! freed -- with the update's field and `tLastRecv`'s age at its tNow. On ctc4/1 (the host gone after 15061): silent at
//! 16855, closed at 16856, the record's own leave (`[ai] o`, the remote SEAL's OnDeath) in 16856's update. A record
//! whose peer never goes silent prints no change.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let log = String::from_utf8_lossy(&gamez::runlog::read(&a[1]).expect("the record")).into_owned();
    let key = {
        let mut disc = oracle::disc().expect("the disc");
        let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
        net::crypt::KeyPair::software(|va: u32, n: usize| ovl.zsealetc.at(va, n).map(|s| s.to_vec()))
    };
    let s = ui::netclock::silence(&log, key.as_ref()).expect("the record's boot lines (a clock record)");
    if s.intervals.0 != s.intervals.1 + 1 {
        eprintln!("rt_silence: {} intervals, {} `time net` lines: the fields below are by order and may be off", s.intervals.0, s.intervals.1);
    }
    for (field, sw, age) in &s.changes {
        println!("{field}: {sw:?} (tLastRecv {age} ms old at tNow)");
    }
    println!(
        "rt_silence: {} connected updates, {} changes; tLastRecv oldest {} ms at {}, last stamped at {}",
        s.updates,
        s.changes.len(),
        s.oldest.0,
        s.oldest.1,
        s.last_stamp
    );
}
