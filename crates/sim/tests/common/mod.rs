//! What the record tests share (lane S8).

/// The records a test runs over must exist: none of them found FAILS the test (the records are
/// game-derived and live outside the repository, ~/.cache/socom-sim -- see each test's header for
/// how they are made), unless SIM_ALLOW_SKIP=1 lets it pass as a skip.
pub fn require_records(test: &str, recs: &str) {
    let found = recs.split(':').filter(|d| std::path::Path::new(&format!("{d}/run.log")).exists()).count();
    if found == 0 {
        if std::env::var("SIM_ALLOW_SKIP").as_deref() == Ok("1") {
            println!("SKIP: {test}: none of its records ({recs}) exist (SIM_ALLOW_SKIP=1)");
            return;
        }
        panic!("{test}: none of its records exist ({recs}); make them (socom-port tools/sim_record.sh, see the test's header) or set SIM_ALLOW_SKIP=1");
    }
}
