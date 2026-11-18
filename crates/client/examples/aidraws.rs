//! Lane M16: a mission record's stream rebuilt (the quiet draws restored) and, on a record with the
//! AI's trace, the AI's AttackTick draws computed by `sim::airand::frame_draws`.
//! `cargo run --release -p client --example aidraws -- ~/.cache/socom-mstart/rec24a`
fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("a record directory"));
    let log = dir.join("run.log");
    let (_, rc) = client::aidraws::stream_log(&log).expect("run.log");
    println!(
        "stream: traced {} restored {} anchors {}/{} overlay {}/{} values bad {} gaps bad {} At lines {} first bad {:?}",
        rc.traced, rc.restored, rc.anchors.0, rc.anchors.0 + rc.anchors.1, rc.overlay.0, rc.overlay.0 + rc.overlay.1, rc.values_bad, rc.gaps_bad, rc.at.len(), rc.first_bad
    );
}
