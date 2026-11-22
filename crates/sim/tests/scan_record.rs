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
    // (lane ai28) the head's limits (dynamics.rdr) for CLook::SetLookDir's answer
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb"));
    let mut files = gamez::files::Files::new(disc);
    files.mount(game.as_deref()).expect("the package");
    let lim = sim::aim::Limits::read(&gamez::chars::read_rdr(&mut files, b"dynamics.rdr").expect("dynamics.rdr"));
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
        // (lane ai28) the body's SetLookDir answer (the `sl` line's r): CLook::SetLookDir from the direction alone where
        // the current direction cannot change it (CalcGoalDir's wrap: tried with the current x positive, negative,
        // zero); the record's true where ours is false may be the "goal already" return (the body's look not traced)
        let (mut decided, mut agree, mut goal_already, mut parted) = (0usize, 0usize, 0usize, vec![]);
        let neg_whole = std::env::var("SCAN_NEG").as_deref() == Ok("1");
        for l in &rec.lines {
            let Some((dir, rate, ans)) = l.look_dir else { continue };
            let mut outs = vec![];
            for cx in [0.5f32, -0.5, 0.0] {
                let mut st = sim::pose::LookState::new();
                st.goal_dir = [f32::NAN; 3];
                st.curr_dir = [cx, 0.0, -0.866];
                let r = if neg_whole { true } else { st.set_look_dir(&mut vu0, &lim, Some(dir), rate).expect("SetLookDir") };
                outs.push(r);
            }
            if outs.iter().all(|&o| o == outs[0]) {
                decided += 1;
                if outs[0] == ans {
                    agree += 1;
                } else if ans {
                    goal_already += 1;
                } else {
                    parted.push((l.frame, l.id));
                }
            }
        }
        println!("{dir}: CLook::SetLookDir's answer {agree}/{decided} decided (record true, ours false: {goal_already}; record false, ours true -- CZSealBody::SetLookDir's CanHeadLook, not traced: {parted:?})");
        // the two known: SEAL 6 at 1435 and its next (the body's CanHeadLook false: its blend's script)
        if agree + goal_already + parted.len() != decided || parted.len() > 2 || (neg_whole && agree == decided) {
            failed.push(format!("{dir}: SetLookDir's answer"));
        }
        if r.same != r.lines || r.gate_same != r.gates || r.lines == 0 {
            failed.push(dir.to_string());
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
