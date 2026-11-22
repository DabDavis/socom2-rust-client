//! Lane M16: a mission record's stream rebuilt (the quiet draws restored) and, on a record with the
//! AI's trace, the AI's AttackTick draws computed by `sim::airand::frame_draws` (M51's gate).
//! `cargo run --release -p client --example aidraws -- ~/.cache/socom-mstart/rec24a`
fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("a record directory"));
    let log = dir.join("run.log");
    let disc = oracle::disc().expect("disc");
    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with("/m51.zdb"))
        .unwrap();
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).unwrap();
    let mut d2 = oracle::disc().expect("disc");
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("overlays");
    // MZ_NC=ainorundown: the model under Neg::no_rundown (a negative control)
    let neg = std::env::var("MZ_NC").is_ok_and(|v| v == "ainorundown").then(|| sim::airand::Neg {
        no_rundown: true,
        ..Default::default()
    });
    let Some(a) = client::aidraws::load_m51(&log, &mut files, &ovl.zsealetc, neg) else {
        let (_, rc) = client::aidraws::stream_log(&log).expect("run.log");
        println!(
            "no AI trace; stream: traced {} restored {} anchors {}/{} overlay {}/{} values bad {} gaps bad {} first bad {:?}",
            rc.traced,
            rc.restored,
            rc.anchors.0,
            rc.anchors.0 + rc.anchors.1,
            rc.overlay.0,
            rc.overlay.0 + rc.overlay.1,
            rc.values_bad,
            rc.gaps_bad,
            rc.first_bad
        );
        return;
    };
    let rc = &a.recon;
    println!(
        "stream: traced {} restored {} anchors {}/{} overlay {}/{} values bad {} gaps bad {} first bad {:?}",
        rc.traced,
        rc.restored,
        rc.anchors.0,
        rc.anchors.0 + rc.anchors.1,
        rc.overlay.0,
        rc.overlay.0 + rc.overlay.1,
        rc.values_bad,
        rc.gaps_bad,
        rc.first_bad
    );
    let (o, f, n): (u64, u64, u64) = a.ticks.iter().fold((0, 0, 0), |s, t| {
        (s.0 + u64::from(t.ours), s.1 + u64::from(t.fed), s.2 + u64::from(t.nd))
    });
    println!(
        "AI: {} At lines, {} frames with draws; model {o} computed + {f} fed, the record's {n}; {} ticks differ: {:?}",
        a.ticks.len(),
        a.frames,
        a.nd_diff,
        a.nd_first_diff
    );
}
