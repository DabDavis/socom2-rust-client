//! The body past the controller (lane S2, `sim::mreplay`) held to the port's mission records:
//! PreTick's throttle cuts, Tick's turn cut, velR and the quaternion run free. SOCOM_SIM_RECS as
//! sim_record.rs, default ~/.cache/socom-sim/{walk,turn,move,stance}{1,2}.
mod common;
use sim::{body, mreplay, record};

#[test]
fn body_records() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_SIM_RECS").unwrap_or_else(|_| {
        ["s8-walk-1", "s8-walk-2", "s8-turn-1", "s8-turn-2", "s8-move-1", "s8-move-2", "s8-stance-1", "s8-stance-2"]
            .map(|r| format!("{home}/.cache/socom-sim/{r}"))
            .join(":")
    });
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let mut files = gamez::files::Files::new(disc);
    let rate = body::turn_max_rate(&mut files).expect("dynamics.rdr");
    let motion = gamez::motion::Motion::load(&mut files, "m51").expect("the motion archives");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let mut vu0 = body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
    println!("turn_maxrate {rate}");
    common::require_records("body_record", &recs);
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir} (no run.log)");
            continue;
        };
        let rec = record::parse(&String::from_utf8_lossy(&log));
        let r = mreplay::run_with(&rec, rate, Some(&motion), Some(&mut vu0));
        println!("{dir}: {r:#?}");
        assert!(r.refused.is_none(), "{dir}: refused {:?}", r.refused);
        assert_eq!(r.cut_same, r.frames, "{dir}: cuts");
        assert_eq!(r.tick_same, r.frames, "{dir}: tick turn");
        assert_eq!(r.velr_same, r.frames, "{dir}: velR");
        assert_eq!(r.quat_same, r.frames, "{dir}: quat");
        assert_eq!(r.scripts_same, r.scripts, "{dir}: the scripts' frames and times");
        assert!(
            r.stance_first_diff.is_none() && r.stance_refused.is_none(),
            "{dir}: the stance button"
        );
        // velocity, step and position are reported, not asserted: the opening camera's first frame
        // (Tick returned before the anim step with m_doPostTick set -- m_f40 would say) and the step
        // and wall probes (Hit1100/Hit1120, func_005483D0: not written) differ
        // negative control: the turn rate off by one ulp moves the quaternion
        let n = mreplay::run(&rec, f32::from_bits(rate.to_bits() + 1));
        if r.turning > 0 {
            assert!(n.quat_same < n.frames, "{dir}: the turn rate made no difference");
        }
        println!("{dir}: negative control (turn rate + 1 ulp): quat {} of {}", n.quat_same, n.frames);
    }
}
