//! (lane vu1native) The negative controls for the native VU0 code: each planted fault
//! (`vu::native::vu0::PLANT`: a FMAND reading the wrong FMAC, a delay slot skipped, the end MAC one FMAC early,
//! an I-bit delay slot skipped on a taken branch, a WAITQ's Q unseen) must be caught by the fuzz that holds the
//! clean code (`native_fuzz.rs`). Its own binary: the plant is process-wide.

mod native_common;
use native_common::*;
use std::sync::atomic::Ordering;

#[test]
fn every_planted_fault_is_caught() {
    let Some(mut vu) = vu0_image() else {
        println!("SKIP: no disc");
        return;
    };
    for plant in 1..=5u8 {
        vu::native::vu0::PLANT.store(plant, Ordering::Relaxed);
        let t = vu0_fuzz(&mut vu, 20_000, 0x0123_4567_89AB, None);
        println!("plant {plant}: {} of {:?} launches wrong", t.wrong, t.native);
        assert!(t.wrong > 0, "planted fault {plant} not caught");
    }
    vu::native::vu0::PLANT.store(0, Ordering::Relaxed);
    let t = vu0_fuzz(&mut vu, 20_000, 0x0123_4567_89AB, None);
    assert_eq!(t.wrong, 0, "the clean code after the plants");
}
