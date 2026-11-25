//! (lane vu1native) The native code held to the interpreter on the game's OWN microcode with random inputs:
//! the disc's micro images kept, what the program reads randomised -- every VF/VI, ACC, Q, P, I, MAC, CLIP,
//! TOP/ITOP, data memory, with raw bit patterns (exponent 255, denormals, -0) among the floats. Each launch
//! the gate passes runs natively on a copy of its start and on the interpreter; the end registers, memory,
//! end pc and kicks must be equal. A launch the gate refuses must also be refused by the native launch
//! itself (gate 2 and the code agree) and is not run on the interpreter (a random list can run it away).
//!
//! * VU0: zMath_Init's image off the disc (`SKIP` without one), every launch pc of the stub table
//!   (0, 2 .. 16), and the polygon's two-entry sequence (entry 2, then entry 4 on what it left).
//! * VU1: the recordings' image (`~/.cache/socom-vu`, `SKIP` without one): launches at 873 with command
//!   lists drawn from every jump-table tag (the end command 66 the native one so far), at 0 and 1656.
//!
//! `VU_NATIVE_FUZZ_N` launches per part (default 50,000);
//! `cargo test --release -p vu --test native_fuzz -- --nocapture` for the counts.

use vu::Vu1;
use vu::native::{self, Image, Refusal};

mod native_common;
use native_common::*;

#[test]
fn vu0_native_runs_as_the_interpreter() {
    let Some(mut vu) = vu0_image() else {
        println!("SKIP: no disc");
        return;
    };
    assert_eq!(native::image(&vu.micro), Ok(Image::Vu0R0001), "the VU0 image's hash");
    let mut cov = vec![0u64; 2048];
    let t = vu0_fuzz(&mut vu, count(), 0x005E_ED0F_7E57, Some(&mut cov));
    t.print("VU0 native fuzz");
    // the pairs no launch reached (NOP/NOP pairs included): the paths the fuzz leaves unheld
    let none: Vec<usize> = (0..418)
        .filter(|&p| cov[p] == 0 && vu.micro[p * 2..p * 2 + 2] != [0x8000_033C, 0x2FF])
        .collect();
    println!(
        "VU0 pairs the interpreter ran: {} of 418; not reached (NOP/NOP left out): {none:?}",
        cov[..418].iter().filter(|&&c| c > 0).count()
    );
    assert_eq!(t.wrong, 0);
}

#[test]
fn vu1_native_runs_as_the_interpreter() {
    let Some(micro) = vu1_image() else {
        println!("SKIP: no VU1 recording for the image");
        return;
    };
    assert_eq!(native::image(&micro), Ok(Image::Vu1R0001), "the VU1 image's hash");
    let mut vu = Vu1::new();
    vu.micro.copy_from_slice(&micro);
    vu.code_changed();
    vu.step_limit = 200_000;
    let mut rng = Rng(0xC0FF_EE11);
    let mut t = Tally::default();
    for _ in 0..count() {
        vu.state = state(&mut rng);
        for w in vu.mem.iter_mut() {
            *w = if rng.below(4) == 0 { rng.next() } else { rng.f() };
        }
        // the list at qw 340: the end command alone, or after random tags (every table entry, odd ones and
        // out-of-table values among them): what reaches a handler not native yet refuses
        let n = rng.below(3);
        for k in 0..n {
            // the clip path's tags rarely here: on random memory their counts run to tens of thousands
            // (`vu1_clip_path_runs_as_the_interpreter` drives them with shaped data)
            let tag = match rng.below(4) {
                0 => rng.next() & 0xFFFF,
                _ => match 2 * rng.below(61) {
                    2 | 4 | 76 | 78 if rng.below(16) != 0 => 66,
                    // (lane vu1pipe) the pipeline's handlers walk random counts over random memory and
                    // kick it (megabytes a launch): `vu1_pipeline_runs_as_the_interpreter` drives them
                    t if PIPE_TAGS.contains(&t) => 66,
                    t => t,
                },
            };

            // (lane vu1rest) nor this lane's handlers (and the continuation a jump to 1656 lands in): they walk
            // random counts over random memory too -- `tests/native_rest.rs` drives them with shaped data
            let tag = if native::vu1::rest::is_rest((tag + 884) & 2047) { 66 } else { tag };
            // (lane vu1pipe) nor a random word that aliases any native handler (the dispatch masks its target
            // to micro memory: 0x0802 is tag 2): with the whole table native, what stays here is the end
            // command and the targets no handler has (odd pcs: refused)
            let tag = match (tag + 884) & 2047 {
                t if t != 950 && native::vu1::native_targets().contains(&t) => 66,
                _ => tag,
            };
            vu.mem[(340 + k as usize) * 4] = tag;
        }
        vu.mem[(340 + n as usize) * 4] = (vu.mem[(340 + n as usize) * 4] & 0xFFFF_0000) | 66;
        let pc = match rng.below(8) {
            0 => 0,
            // (lane vu1rest) 1656 is native: `tests/native_rest.rs` drives it with shaped bones
            1 if !native::vu1::rest::is_rest(1656) => 1656,
            _ => 873,
        };
        if pc == 0 {
            // (lane vu1pipe) the header's copy counts (+0.y, +0.z) small: on random words they copy tens of
            // thousands of quadwords, past this test's step limit (`vu1_pipeline_runs_as_the_interpreter` drives
            // the header with shaped data)
            let top = vu.state.top as usize & 1023;
            vu.mem[top * 4 + 1] &= 0x3F;
            vu.mem[top * 4 + 2] &= 0x3F;
        }
        both(&mut vu, Image::Vu1R0001, pc, &mut t);
    }
    t.print("VU1 native fuzz");
    assert_eq!(t.wrong, 0);
    assert!(t.native.get(&873).copied().unwrap_or(0) > 0, "no native VU1 launch was met");
}

/// (lane vu1clip) The clip path (tags 2/76, 4/78 and their subroutines) on shaped batches
/// ([`clip_scene`]): triangles and line strips straddling, inside and outside each plane, degenerate ones,
/// random plane bits and raw float patterns. Each launch whole (native against the interpreter, a native
/// runaway refusal held to the interpreter's runaway), and every handler invocation in it compared alone
/// ([`native::check_handlers`]). `VU_NATIVE_FUZZ_N` launches (default 50,000).
#[test]
fn vu1_clip_path_runs_as_the_interpreter() {
    let Some(micro) = vu1_image() else {
        println!("SKIP: no VU1 recording for the image");
        return;
    };
    let mut vu = Vu1::new();
    vu.micro.copy_from_slice(&micro);
    vu.code_changed();
    let mut cov = vec![0u64; 2048];
    let n = count();
    let (t, h) = vu1_clip_fuzz(&mut vu, n, 0x0C11_9A7E, Some(&mut cov));
    t.print("VU1 clip-path fuzz (whole launches)");
    println!("VU1 clip-path fuzz (each handler): {}", h.summary());
    for f in &h.first {
        println!("  WRONG {f}");
    }
    let ranges = [(886u32, 889u32), (960, 963), (1006, 1100), (1510, 1567), (1684, 1956)];
    let none: Vec<u32> = ranges
        .iter()
        .flat_map(|&(a, b)| a..=b)
        .filter(|&p| cov[p as usize] == 0 && vu.micro[p as usize * 2..p as usize * 2 + 2] != [0x8000_033C, 0x2FF])
        .collect();
    println!("clip-path pairs not reached (NOP/NOP left out): {none:?}");
    assert_eq!(t.wrong, 0);
    assert_eq!(h.wrong(), 0);
    assert!(t.native.get(&873).copied().unwrap_or(0) > n / 2, "too few native launches");
}

/// The gate in [`Vu1::run`]: a VU0 image with native on runs native where it can and refuses the rest by
/// reason; a micro memory changed by a word refuses by its hash.
#[test]
fn the_gate_refuses_another_image() {
    let Some(mut vu) = vu0_image() else {
        println!("SKIP: no disc");
        return;
    };
    vu.set_micro_trusted(true);
    vu.set_native(true);
    let mut rng = Rng(7);
    for k in 0..200u32 {
        vu.state = state(&mut rng);
        let _ = vu.run(2 * (k % 9));
    }
    let s = vu.native_stats().unwrap();
    println!("the gate on the r0001 VU0 image: {s:?}");
    assert!(s.refused.keys().all(|r| !matches!(r, Refusal::Image(_))));
    // one word changed (through load_micro, so the trusted cache sees it)
    let w = vu.micro[2 * 300];
    vu.load_micro(300 * 8, &[w ^ 1]);
    let _ = vu.run(2);
    let s = vu.native_stats().unwrap();
    assert!(
        s.refused.keys().any(|r| matches!(r, Refusal::Image(_))),
        "a changed image must refuse: {s:?}"
    );
}

/// (lane vu1pipe) The common pipeline (tags 6-46, 64, 84-88, 100, 104-112) and the header at pc 0 on shaped
/// batches ([`pipe_scene`]): whole launches native against the interpreter (a native runaway refusal held to
/// the interpreter's runaway), and each handler invocation alone. `VU_NATIVE_FUZZ_N` launches (default
/// 50,000). The pipeline's pairs no launch reached are printed: the paths the fuzz leaves unheld.
#[test]
fn vu1_pipeline_runs_as_the_interpreter() {
    let Some(micro) = vu1_image() else {
        println!("SKIP: no VU1 recording for the image");
        return;
    };
    let mut vu = Vu1::new();
    vu.micro.copy_from_slice(&micro);
    vu.code_changed();
    let mut cov = vec![0u64; 2048];
    let n = count();
    let (t, h) = vu1_pipe_fuzz(&mut vu, n, 0x91BE_11E5, Some(&mut cov));
    t.print("VU1 pipeline fuzz (whole launches)");
    println!("VU1 pipeline fuzz (each handler): {}", h.summary());
    for f in &h.first {
        println!("  WRONG {f}");
    }
    let ranges = [
        (0u32, 154u32),
        (187, 205),
        (356, 871),
        (890, 891),
        (892, 931),
        (948, 949),
        (968, 973),
        (984, 997),
    ];
    let none: Vec<u32> = ranges
        .iter()
        .flat_map(|&(a, b)| a..=b)
        .filter(|&p| cov[p as usize] == 0 && vu.micro[p as usize * 2..p as usize * 2 + 2] != [0x8000_033C, 0x2FF])
        .collect();
    println!("pipeline pairs not reached (NOP/NOP left out): {none:?}");
    assert_eq!(t.wrong, 0);
    assert_eq!(h.wrong(), 0);
    assert!(t.native.get(&873).copied().unwrap_or(0) > n / 2, "too few native launches");
}
