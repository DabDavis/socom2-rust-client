//! (lane vu1rest, N4) This lane's VU1 handlers (`vu::native::vu1::{rest, maps, skin}`) held to the interpreter on
//! batches shaped as the EE builds them (decomp `vis_vu.cpp`: `VuBatchProgram`, `VuMapPasses` and its passes,
//! `VuBatchProgram_Decals`, `VuUpdate`): each launch whole both ways where the gate passes it (a native runaway
//! refusal held to the interpreter's runaway), and every handler invocation in it alone
//! ([`native::check_handlers`]; a map pass whose tail -- tag 40's or 42's body -- is not native is compared at
//! its `jr vi06`). Three kinds of scene:
//!
//! * the map passes: a list of 114, passes 48-62 / 118 / 120 (each with its payload: a GIF packet for the
//!   select, then the pass's constants), 116 and the end command, over the batch's vertices or the clip
//!   path's polygon (vi08 40/76/150, vi10 its count);
//! * the skinned mesh: 82 then 102 at 873, and the continuation at 1656 (another bone or the last);
//! * the small ones: 70, 72, 80, 90, 92-98, 0, 68, 74, 114, 116 in random order.
//!
//! The light-map, shadow-map, projected-map, tint, decal (70), 80, 90, 98, 0, 68 and 74 handlers were never
//! dispatched by a recording or a viewer run: they are held by this fuzz only. `VU_NATIVE_FUZZ_N` launches
//! per kind (default 50,000); `cargo test --release -p vu --test native_rest -- --nocapture` for the counts.

use std::sync::atomic::Ordering;
use vu::Vu1;
use vu::native::{self, HandlerTally, Image};

mod native_common;
use native_common::*;

/// The planted faults are a global: the tests here run one at a time.
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

const PASSES: [u32; 10] = [48, 50, 52, 54, 56, 58, 60, 62, 118, 120];
const SMALL: [u32; 14] = [70, 72, 80, 90, 92, 94, 96, 98, 0, 68, 74, 114, 116, 82];

/// The pass's payload length in quadwords after its command (the cursor's step) and whether the command's
/// `.z` is a loop count (detail, specular) or a flag (light: the first light carries the select).
fn payload(tag: u32, z: u32) -> u32 {
    match tag {
        48 | 50 => 8 * z.max(1),
        52 | 54 => 11,
        56 | 58 => 3 + if z != 0 { 6 } else { 0 },
        118 | 120 => 12,
        _ => 14,
    }
}

/// A small GIF packet at `q`: a PACKED tag of one register, NLOOP 1-3, EOP.
fn gif(m: &mut [u32], q: u32) {
    let a = (q as usize & 1023) * 4;
    m[a] = 0x8000 | (1 + (q % 3));
    m[a + 1] = 1 << 28;
    m[a + 2] = 0xE;
    m[a + 3] = 0;
}

/// A packed 16-bit integer word (the skinned mesh's positions and normals, a decal's ITOF0 words).
fn packed(rng: &mut Rng) -> u32 {
    match rng.below(16) {
        0 => rng.next(),
        1 => 0,
        _ => (rng.below(65536) as i32 - 32768) as u32,
    }
}

/// The scene: `kind` 0 the passes, 1 the skinned mesh, 2 the small ones. The launch pc.
fn scene(rng: &mut Rng, vu: &mut Vu1, kind: u32) -> u32 {
    vu.state = state(rng);
    let top = 480 + rng.below(160);
    vu.state.top = top;
    for w in vu.mem.iter_mut() {
        *w = if rng.below(8) == 0 { rng.next() } else { coord(rng) };
    }
    let st = &mut vu.state;
    st.vi[8] = [40, 76, 150][rng.below(3) as usize];
    st.vi[10] = match rng.below(32) {
        0 => 0,
        _ => 1 + rng.below(8),
    };
    st.vi[9] = 1 + rng.below(8);
    let m = &mut vu.mem;
    let q = |k: u32| (k as usize & 1023) * 4;
    let count = |rng: &mut Rng| match rng.below(64) {
        0 => 0,
        1 => 20 + rng.below(40),
        _ => 1 + rng.below(12),
    };
    // the batch: +1.x the strip's count (bit 15 now and then), +2 the triangle list's offset (.x), the vertex
    // count (.z) and the triangle count (.w); vertices from +4, three quadwords each
    let nvert = 1 + rng.below(24);
    m[q(top + 1)] = count(rng) | (rng.below(4) / 3) << 15;
    m[q(top + 2)] = 4 + 3 * nvert + rng.below(4);
    m[q(top + 2) + 2] = if rng.below(32) == 0 { 0 } else { nvert };
    m[q(top + 2) + 3] = count(rng);
    if rng.below(2) == 0 {
        // packed words for the ITOF0 of a decal (70, 72)
        for v in 0..3 * nvert {
            for c in 0..4 {
                m[q(top + 4 + v) + c] = packed(rng);
            }
        }
    }
    let off = m[q(top + 2)];
    for t in 0..m[q(top + 2) + 3].min(64) {
        let r = q(top + off + 2 * t);
        for c in 0..3 {
            m[r + c] = 3 * rng.below(nvert);
        }
        m[r + 3] = rng.below(4);
    }
    // the statics the handlers read: the vertex buffer's place (37.x), the colour (327), the tint row (328),
    // the skinned mesh's colour (338), sane GIF packets where the tails kick (329's buffers, 330, 423, 112, 32)
    m[q(37)] = 40 + 3 * rng.below(4);
    let (b0, b1) = (700 + rng.below(40), 760 + rng.below(40));
    m[q(329)] = b0;
    m[q(329) + 1] = b1;
    for g in [b0, b1, 330, 423, 112, 32] {
        gif(m, g);
    }
    let mut list = Vec::new();
    let mut pc = 873;
    match kind {
        0 => {
            if rng.below(4) != 0 {
                list.push((114, 1));
            }
            for _ in 0..1 + rng.below(3) {
                let t = PASSES[rng.below(PASSES.len() as u32) as usize];
                let z = match t {
                    56 | 58 => rng.below(2),
                    48 | 50 | 52 | 54 if rng.below(8) == 0 => 2,
                    _ => 1,
                };
                list.push((t, z));
            }
            if rng.below(4) != 0 {
                list.push((116, 1));
            }
        }
        1 => {
            // the bone's batch: the matrix (+0..+3), the header (+4: flags .x, count .w), the pairs from +5
            for k in 0..4 {
                for c in 0..4 {
                    m[q(top + k) + c] = coord(rng);
                }
            }
            let nb = match rng.below(32) {
                0 => 0,
                _ => 1 + rng.below(12),
            };
            m[q(top + 4)] = rng.below(8);
            m[q(top + 4) + 3] = nb;
            for v in 0..nb.max(1) + 1 {
                for c in 0..3 {
                    m[q(top + 5 + 2 * v) + c] = packed(rng);
                    m[q(top + 6 + 2 * v) + c] = packed(rng);
                }
                m[q(top + 5 + 2 * v) + 3] = 3 * rng.below(20);
                m[q(top + 6 + 2 * v) + 3] = packed(rng);
            }
            list.push((82, 0));
            list.push((102, 0));
            if rng.below(2) == 0 {
                // the continuation: the last bone's flags (bit 2: the last), the UVs' count, the cursor at 102
                pc = 1656;
                let s = &mut vu.state;
                s.vi[5] = rng.below(8);
                s.vi[9] = if rng.below(32) == 0 { 0 } else { 1 + rng.below(24) };
                s.vi[14] = 1;
            }
        }
        _ => {
            for _ in 0..1 + rng.below(4) {
                let t = SMALL[rng.below(SMALL.len() as u32) as usize];
                // 68 restarts the list (a runaway unless something ends it): now and then
                if t == 68 && rng.below(8) != 0 {
                    continue;
                }
                list.push((t, 1));
            }
        }
    }
    list.push((66, 0));
    let mut at = 340u32;
    for (t, z) in list {
        m[q(at)] = t;
        m[q(at) + 1] = rng.below(4);
        m[q(at) + 2] = z;
        let n = if PASSES.contains(&t) { payload(t, z) } else { 0 };
        for k in 1..=n {
            // the payload: the pass's constants near the clip volume, a GIF packet where it kicks
            for c in 0..4 {
                m[q(at + k) + c] = coord(rng);
            }
        }
        if n > 0 {
            gif(m, at + 1);
            if matches!(t, 48 | 50) {
                for l in 1..z.max(1) {
                    gif(m, at + 1 + 8 * l);
                }
            }
            if matches!(t, 56 | 58) && z != 0 {
                // the first light's select (six quadwords), then the light at +7
                gif(m, at + 1);
            }
        }
        at += 1 + n;
    }
    pc
}

fn rest_fuzz(vu: &mut Vu1, n: u64, seed: u64, kinds: &[u32], mut cov: Option<&mut Vec<u64>>) -> (Tally, HandlerTally) {
    vu.step_limit = vu::core::MAX_STEPS;
    vu.coverage = None;
    let mut rng = Rng(seed);
    let mut t = Tally::default();
    let mut h = HandlerTally::default();
    for k in 0..n {
        let pc = scene(&mut rng, vu, kinds[k as usize % kinds.len()]);
        let (st0, mem0) = (vu.state, vu.mem.clone());
        // a probe: does the launch end within 100,000 pairs, kicking under a million words? A runaway (68
        // restarting the list, a wrapped count, a store over a GIF tag a tail kicks) can pile up gigabytes of
        // packets over the interpreter's 2 M pairs, both ways: such a launch is not run whole
        vu.step_limit = 100_000;
        let bounded = vu
            .run_interp(pc)
            .is_ok_and(|r| !r.runaway && r.kicks.iter().map(|k| k.data.len()).sum::<usize>() < 1 << 20);
        vu.step_limit = vu::core::MAX_STEPS;
        vu.state = st0;
        vu.mem.copy_from_slice(&mem0);
        if bounded {
            both(vu, Image::Vu1R0001, pc, &mut t);
            vu.state = st0;
            vu.mem.copy_from_slice(&mem0);
            let _ = native::check_handlers(vu, pc, &mut h);
        } else {
            *t.refused
                .entry("(not run whole: over 100,000 pairs or 1 M kicked words)".into())
                .or_default() += 1;
            // its first 5,000 pairs stepped: the invocations that leave within them compared, the last not
            vu.step_limit = 5_000;
            let _ = native::check_handlers(vu, pc, &mut h);
        }
        vu.step_limit = 100_000;
        if let Some(c) = cov.as_deref_mut() {
            vu.state = st0;
            vu.mem.copy_from_slice(&mem0);
            vu.coverage = Some(vec![0; 2048]);
            let _ = vu.run_interp(pc);
            vu.step_limit = vu::core::MAX_STEPS;
            for (a, b) in c.iter_mut().zip(vu.coverage.take().unwrap()) {
                *a += b;
            }
        }
    }
    (t, h)
}

fn image() -> Option<Vu1> {
    let micro = vu1_image()?;
    let mut vu = Vu1::new();
    vu.micro.copy_from_slice(&micro);
    vu.code_changed();
    Some(vu)
}

/// Every handler of this lane on shaped scenes, whole launches and each invocation alone; the pairs of its
/// ranges no launch reached are printed.
#[test]
fn vu1_rest_runs_as_the_interpreter() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(mut vu) = image() else {
        println!("SKIP: no VU1 recording for the image");
        return;
    };
    let mut cov = vec![0u64; 2048];
    let n = count();
    let (t, h) = rest_fuzz(&mut vu, n, 0x4E57_0F4E, &[0, 1, 2], Some(&mut cov));
    t.print("VU1 rest fuzz (whole launches)");
    println!("VU1 rest fuzz (each handler): {}", h.summary());
    for f in &h.first {
        println!("  WRONG {f}");
    }
    let ranges = [(155u32, 186u32), (206, 211), (233, 355), (1101, 1509), (1568, 1683)];
    let none: Vec<u32> = ranges
        .iter()
        .flat_map(|&(a, b)| a..=b)
        .filter(|&p| cov[p as usize] == 0 && vu.micro[p as usize * 2..p as usize * 2 + 2] != [0x8000_033C, 0x2FF])
        .collect();
    println!("this lane's pairs not reached (NOP/NOP left out): {none:?}");
    assert_eq!(t.wrong, 0);
    assert_eq!(h.wrong(), 0);
    // every handler met and equal
    for tag in [
        0u32, 48, 50, 52, 54, 56, 58, 60, 62, 68, 70, 72, 74, 80, 82, 90, 92, 94, 96, 98, 102, 114, 116, 118, 120,
    ] {
        assert!(h.equal.get(&(884 + tag)).copied().unwrap_or(0) > 0, "tag {tag} never compared");
    }
    assert!(h.equal.get(&1656).copied().unwrap_or(0) > 0, "the continuation never compared");
}

/// The planted faults (`vu::native::vu1::rest::PLANT`) are each caught: the FMAND's source, the double write's
/// order, the I register's load, a MINI dropped, a store's order.
#[test]
fn the_rest_fuzz_catches_planted_faults() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(mut vu) = image() else {
        println!("SKIP: no VU1 recording for the image");
        return;
    };
    for (plant, kinds) in [(1u8, [0u32]), (2, [0]), (3, [1]), (4, [0]), (5, [2])] {
        native::vu1::rest::PLANT.store(plant, Ordering::Relaxed);
        let (t, h) = rest_fuzz(&mut vu, 3000, 0x9_1A47 + plant as u64, &kinds, None);
        native::vu1::rest::PLANT.store(0, Ordering::Relaxed);
        println!("plant {plant}: {} launches wrong, handlers wrong {:?}", t.wrong, h.wrong_by);
        assert!(t.wrong + h.wrong() > 0, "planted fault {plant} not caught");
    }
}
