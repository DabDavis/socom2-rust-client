//! Lane S25: the AI's alert record (`m_stamp`, the word the move reads as `stamp` on the `p`/`g` lines) carried
//! frame to frame through its writers -- [`sim::alert::carry`]: func_00556370's tick and the raises
//! (func_00558030 / func_00558440) and the states' resets (CAiSAvoid's signals 1 and 2, CAiSPathRecover's 0, on
//! the `P` lines) on ours from one start -- held to every `L` and `A` line's before and every
//! `p`/`g` line's level, amount and m_c. SOCOM_STAMP_RECS (default ~/.cache/socom-ai/s17-meet{C,D},
//! s19-meet{C,D}, s21-meet{C,D}, s27-hide{C,D}; lane S36: s34-refuseC), SOCOM_STAMP_IDS (default 6,8,23,3,4,5,22,24).
//! Lane S36: a push inside func_00556370 (the recovery's: a `P` line right before the SEAL's `L` line) is the
//! tick's own reset, not a second one before it (walker 23 at s34-refuseC frame 4135); its control resets it there.
//! The word's upper bytes (0x9-0xB, the 2.0 and 800.0 of teammates 3 and 4) are CAiStamp's padding:
//! no writer in the game (it reads `m_8` as a byte), the same from the first frame to the last.
use sim::{alert, tick};

#[test]
fn stamp_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_STAMP_RECS").unwrap_or_else(|_| {
        ["s17-meetC", "s17-meetD", "s19-meetC", "s19-meetD", "s21-meetC", "s21-meetD", "s27-hideC", "s27-hideD", "s34-refuseC"]
            .map(|r| format!("{home}/.cache/socom-ai/{r}"))
            .join(":")
    });
    let ids: Vec<u32> = std::env::var("SOCOM_STAMP_IDS")
        .unwrap_or_else(|_| "6,8,23,3,4,5,22,24".into())
        .split(',')
        .filter_map(|x| x.parse().ok())
        .collect();
    let Some(mut disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
    let tk = tick::TickConsts::new(&ovl.zsealetc).expect("the tick's tunings");
    let ak = alert::Consts::new(&ovl.zsealetc).expect("the alert's constants");
    let mut failed = Vec::new();
    let (mut neg_tick_parted, mut neg_raise_parted, mut raised) = (false, false, false);
    let (mut neg_reset_parted, mut reset) = (false, false);
    let (mut neg_push_parted, mut pushed) = (false, false);
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            assert!(std::env::var("SIM_ALLOW_SKIP").is_ok(), "{dir}: no run.log (SIM_ALLOW_SKIP=1 to skip)");
            println!("SKIP: {dir}");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        for &id in &ids {
            let r = alert::carry(&log, id, &tk, &ak, alert::CarryNeg::default());
            if r.checks == 0 {
                continue;
            }
            let nt = alert::carry(&log, id, &tk, &ak, alert::CarryNeg { no_tick: true, ..Default::default() });
            let nr = alert::carry(&log, id, &tk, &ak, alert::CarryNeg { no_raise: true, ..Default::default() });
            let ns = alert::carry(&log, id, &tk, &ak, alert::CarryNeg { no_reset: true, ..Default::default() });
            println!(
                "{dir} seal {id}: the stamp {}/{} (ticks {} raises {} resets {} refused {:?} fed {}) first {:?} | pad {:x?} | negative controls: no tick {}/{} first {:?}; no raise {}/{} first {:?}; no reset {}/{} first {:?}",
                r.same,
                r.checks,
                r.ticks,
                r.raises,
                r.resets,
                r.refused,
                r.fed,
                r.first_diff,
                r.pad,
                nt.same,
                nt.checks,
                nt.first_diff.as_ref().map(|x| x.0),
                nr.same,
                nr.checks,
                nr.first_diff.as_ref().map(|x| x.0),
                ns.same,
                ns.checks,
                ns.first_diff.as_ref().map(|x| x.0)
            );
            if r.same != r.checks {
                failed.push(format!("{dir} seal {id}: {}/{} first {:?}", r.same, r.checks, r.first_diff));
            }
            if !r.refused.is_empty() {
                failed.push(format!("{dir} seal {id}: refused {:?}", r.refused));
            }
            if r.pad.len() > 1 {
                failed.push(format!("{dir} seal {id}: the padding changed {:x?}", r.pad));
            }
            neg_tick_parted |= nt.same != nt.checks;
            neg_raise_parted |= nr.same != nr.checks;
            raised |= r.raises > 0;
            neg_reset_parted |= ns.same != ns.checks;
            reset |= r.resets > 0;
            if r.tick_pushes > 0 {
                let np = alert::carry(&log, id, &tk, &ak, alert::CarryNeg { tick_push_reset: true, ..Default::default() });
                println!(
                    "{dir} seal {id}: pushes inside the tick (lane S36) {}; negative control (reset before the tick) {}/{} first {:?}",
                    r.tick_pushes,
                    np.same,
                    np.checks,
                    np.first_diff.as_ref().map(|x| x.0)
                );
                pushed = true;
                neg_push_parted |= np.same != np.checks;
            }
        }
    }
    if !neg_tick_parted {
        failed.push("the negative control (no tick) agrees everywhere".into());
    }
    if raised && !neg_raise_parted {
        failed.push("the negative control (no raise) agrees everywhere".into());
    }
    if reset && !neg_reset_parted {
        failed.push("the negative control (no reset) agrees everywhere".into());
    }
    if pushed && !neg_push_parted {
        failed.push("the negative control (a push inside the tick reset before it) agrees everywhere".into());
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
