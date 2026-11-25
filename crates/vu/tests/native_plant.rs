//! (lane vu1native) The negative controls for the native VU0 code: each planted fault
//! (`vu::native::vu0::PLANT`: a FMAND reading the wrong FMAC, a delay slot skipped, the end MAC one FMAC early,
//! an I-bit delay slot skipped on a taken branch, a WAITQ's Q unseen) must be caught by the fuzz that holds the
//! clean code (`native_fuzz.rs`). Its own binary: the plant is process-wide.

mod native_common;
use native_common::*;
use std::sync::atomic::Ordering;

/// (lane vu1pipe) The plants are process-wide statics and the clip path's and the pipeline's fuzzes run each
/// other's handlers: the tests that plant take this lock (cargo runs tests on threads).
static PLANTING: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn every_planted_fault_is_caught() {
    let _one = PLANTING.lock().unwrap_or_else(|e| e.into_inner());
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

/// (lane vu1clip) The clip path's planted faults (`vu::native::vu1::clip::PLANT`): the edge clipper's FMAND
/// reading the wrong FMAC, the triangle clipper honouring 27.x's plane bits, the line clipper's first test
/// reading vi08's new value, the branch-in-a-delay-slot skipping 1874's load, the end MAC one FMAC early --
/// each must be caught by the clip-path fuzz (`native_fuzz.rs`).
#[test]
fn every_planted_clip_fault_is_caught() {
    let _one = PLANTING.lock().unwrap_or_else(|e| e.into_inner());
    let Some(micro) = vu1_image() else {
        println!("SKIP: no VU1 recording for the image");
        return;
    };
    let mut vu = vu::Vu1::new();
    vu.micro.copy_from_slice(&micro);
    vu.code_changed();
    for plant in 1..=5u8 {
        vu::native::vu1::clip::PLANT.store(plant, Ordering::Relaxed);
        let (t, h) = vu1_clip_fuzz(&mut vu, 2_000, 0x5EED_C11B, None);
        println!(
            "plant {plant}: {} of {:?} launches wrong; handlers wrong {:?}",
            t.wrong, t.native, h.wrong_by
        );
        assert!(t.wrong > 0 && h.wrong() > 0, "planted clip fault {plant} not caught");
    }
    vu::native::vu1::clip::PLANT.store(0, Ordering::Relaxed);
    let (t, h) = vu1_clip_fuzz(&mut vu, 2_000, 0x5EED_C11B, None);
    assert_eq!(t.wrong + h.wrong(), 0, "the clean code after the plants");
}

/// (lane vu1pipe) The pipeline's planted faults (`vu::native::vu1::pipe::PLANT`): 739's FMAND reading 734's
/// MAC, tag 104's `itof15.w` reading its own pair's load, tag 8's 476 reading the Q before 468's DIV, tag 32's
/// MFP reading the P before the last ERLENG, tag 40's MAC left at 755's -- each must be caught by the pipeline
/// fuzz (`native_fuzz.rs`), whole launches and handler by handler.
#[test]
fn every_planted_pipeline_fault_is_caught() {
    let _one = PLANTING.lock().unwrap_or_else(|e| e.into_inner());
    let Some(micro) = vu1_image() else {
        println!("SKIP: no VU1 recording for the image");
        return;
    };
    let mut vu = vu::Vu1::new();
    vu.micro.copy_from_slice(&micro);
    vu.code_changed();
    for plant in 1..=5u8 {
        vu::native::vu1::pipe::PLANT.store(plant, Ordering::Relaxed);
        let (t, h) = vu1_pipe_fuzz(&mut vu, 2_000, 0x5EED_919E, None);
        println!(
            "plant {plant}: {} of {:?} launches wrong; handlers wrong {:?}",
            t.wrong, t.native, h.wrong_by
        );
        assert!(t.wrong > 0 && h.wrong() > 0, "planted pipeline fault {plant} not caught");
    }
    vu::native::vu1::pipe::PLANT.store(0, Ordering::Relaxed);
    let (t, h) = vu1_pipe_fuzz(&mut vu, 2_000, 0x5EED_919E, None);
    assert_eq!(t.wrong + h.wrong(), 0, "the clean code after the plants");
}
