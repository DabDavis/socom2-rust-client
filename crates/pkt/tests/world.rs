//! Op 17 against this crate: `CPipe::RenderWorld` whole -- every kick of the frame in order, byte
//! for byte (pointers by relocation, as tests/oracle.rs), the walk's trace (each atom, node, cell,
//! clutter prop and visual at the kick it starts at), the texture commands by buffer, and the VIF1
//! stream the kicks make. Maps: `WORLD_MAPS` ("all", or comma separated; MP1 and M51 by default),
//! op 15's three cameras each. SKIPs without the oracle or the disc.

use gamez::files::Files;
use oracle::Oracle;
use pkt::frame::Frame;
use pkt::spr::Word;

mod common;
use common::*;

#[test]
fn every_world_frame() {
    let Some(disc) = oracle::disc() else { return };
    let Some(mut o) = Oracle::open() else { return };
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let img = |a: u32| {
        ovl.ftscore
            .at(a, 16)
            .map(|b| std::array::from_fn(|i| u32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap())))
    };
    let image: pkt::vif::Image = &img;
    let mut f = Files::new(disc);
    let mut e = gamez::world::Engine::new();
    let mut n = Counts::default();
    let mut fails = vec![];
    let mut controls = [0u32; 2];
    for game in maps(&f, "WORLD_MAPS") {
        let db = game.rsplit('/').next().unwrap().trim_end_matches(".zdb").to_string();
        f.mount(Some(&game)).unwrap();
        o.package(&game);
        let theirs = o.world(&db).unwrap();
        if !theirs.0 {
            o.package("");
            continue;
        }
        let phase = o.texmgr(&[]).expect("op 16").phase;
        let Some(Some(w)) = e.load_world(&mut f, &db) else {
            panic!("{db}: refused")
        };
        let mut rel = Reloc::default();
        for (ci, (cam, regions)) in cameras(&w).iter().enumerate() {
            let t = o.render_world(cam, 0.0, 0, *regions, 1).expect("op 17 refused");
            let mut fr = match Frame::new(&w, &e.assets, cam, 0.0, *regions) {
                Ok(fr) => fr,
                Err(why) => {
                    fails.push(format!("{db} camera {ci}: {why}"));
                    continue;
                }
            };
            let mine = fr.render_world();
            n.frames += 1;
            if std::env::var("WORLD_DEBUG").is_ok() {
                // the alpha pass's lights packets: each one's model-to-world translation
                let at8 = t.trace.iter().position(|e| e.0 == 8).unwrap_or(0);
                let start = t.trace[at8].1 as usize;
                let tr = |k: &[u8]| {
                    (8..11)
                        .map(|w| f32::from_le_bytes(k[16 * 5 + 4 * (w - 8)..16 * 5 + 4 * (w - 7)].try_into().unwrap()))
                        .collect::<Vec<_>>()
                };
                for (i, k) in t.kicks.kicks.iter().enumerate().skip(start) {
                    if k.len() >= 16 * 6 {
                        let mk = mine.kicks.get(i).map(|m| {
                            (8..11)
                                .map(|w| match m[5][w - 8] {
                                    Word::V(v) => f32::from_bits(v),
                                    _ => f32::NAN,
                                })
                                .collect::<Vec<_>>()
                        });
                        eprintln!("alpha kick {i} ({} qw): theirs {:?} mine {:?}", k.len() / 16, tr(k), mk);
                    }
                }
            }
            if let Err(why) = compare(&w, &e.assets, &mine, &t, &phase, image, &mut rel, &mut n) {
                fails.push(format!("{db} camera {ci}: {why}"));
                continue;
            }
            // negative controls: the camera a hundredth along x; the walk's view a cell over
            let mut m = *cam;
            m[12] += 0.01;
            let mut c0 = Frame::new(&w, &e.assets, &m, 0.0, *regions).unwrap();
            let mut r0 = Reloc::default();
            controls[0] += compare(
                &w,
                &e.assets,
                &c0.render_world(),
                &t,
                &phase,
                image,
                &mut r0,
                &mut Counts::default(),
            )
            .is_err() as u32;
            let mut m = *cam;
            m[12] += w.cells.dim;
            let mut c1 = Frame::new(&w, &e.assets, &m, 0.0, *regions).unwrap();
            let mut r1 = Reloc::default();
            controls[1] += compare(
                &w,
                &e.assets,
                &c1.render_world(),
                &t,
                &phase,
                image,
                &mut r1,
                &mut Counts::default(),
            )
            .is_err() as u32;
        }
        eprintln!("{db}: {} frames so far, {} kicks", n.frames, n.kicks);
        o.package("");
    }
    o.world("");
    eprintln!(
        "op 17: {} frames, {} kicks ({} quadwords), {} VIF1 bytes, {} trace entries, {} cells and {} clutter props drawn, {} texture commands",
        n.frames, n.kicks, n.qw, n.vif, n.trace, n.cells, n.clutter, n.cmds
    );
    eprintln!(
        "negative controls (frames that must differ): the camera moved 0.01 {}, a cell over {}",
        controls[0], controls[1]
    );
    for x in fails.iter().take(20) {
        eprintln!("FAIL {x}");
    }
    assert!(fails.is_empty(), "{} frames differ", fails.len());
    if n.frames > 0 {
        assert!(controls.iter().all(|&c| c > 0), "a negative control never failed: {controls:?}");
    }
}
