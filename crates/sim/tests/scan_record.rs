//! Lane S19: CSealCtrl::ScanTick and its gate ([`sim::scan`]) held to socom-port lane S19's `i`, `sc`, `sC`,
//! `sl` lines and lane S17's `G`/`l` lines inside: the look's words after, the scan's side, the body's
//! SetLookDir (direction and rate), SetGoalDir(1)'s direction, the ClearLook and the draws, every ScanTick bit
//! for bit. SOCOM_SCAN_RECS (default ~/.cache/socom-ai/s19-meet{C,D}). Negative controls: the quaternion not
//! inverted, the sweep's side never flipped.
mod common;
use sim::scan;

#[test]
fn ai_scan() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_SCAN_RECS")
        .unwrap_or_else(|_| ["s19-meetC", "s19-meetD"].map(|r| format!("{home}/.cache/socom-ai/{r}")).join(":"));
    common::require_records("ai_scan", &recs);
    let Some(mut disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
    let k = scan::Consts::new(&ovl.zsealetc).expect("the scan's constants");
    let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
    let mut failed = Vec::new();
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else { continue };
        let log = String::from_utf8_lossy(&log);
        let rec = scan::parse(&log);
        let r = scan::check(&rec, &k, &mut vu0, scan::Neg::default());
        let n1 = scan::check(&rec, &k, &mut vu0, scan::Neg { quat_as_is: true, ..Default::default() });
        let n2 = scan::check(&rec, &k, &mut vu0, scan::Neg { no_flip: true, ..Default::default() });
        println!(
            "{dir}: ScanTick {}/{} (ran {}, SetLookDir {}, SetGoalDir(1) {}, ClearLook {}, sweeps {}) refused {:?} | the gate {}/{} | first {:?} || negative controls: the quaternion as is {}/{}, no side flip {}/{}",
            r.same, r.lines, r.ran, r.look_dirs, r.goal_dirs, r.clears, r.sweeps, r.refused, r.gate_same, r.gates, r.first_diff,
            n1.same, n1.lines, n2.same, n2.lines
        );
        if r.same != r.lines || r.gate_same != r.gates || r.lines == 0 {
            failed.push(dir.to_string());
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
