//! Op 17 against this crate: `CPipe::RenderWorld` whole -- every kick of the frame in order, byte
//! for byte (pointers by relocation, as tests/oracle.rs), the walk's trace (each atom, node, cell,
//! clutter prop and visual at the kick it starts at), the texture commands by buffer, and the VIF1
//! stream the kicks make. Maps: `WORLD_MAPS` ("all", or comma separated; MP1 and M51 by default),
//! op 15's three cameras each. SKIPs without the oracle or the disc.

use gamez::files::Files;
use oracle::Oracle;
use pkt::frame::{Frame, TexCmd};
use pkt::spr::{Ptr, Q, Word};
use std::collections::HashMap;

fn maps(f: &Files) -> Vec<String> {
    let mut all: Vec<String> = f
        .disc
        .entries()
        .iter()
        .map(|e| e.path.clone())
        .filter(|p| p.to_ascii_uppercase().ends_with(".ZDB") && !p.to_ascii_uppercase().ends_with("APACHE00.ZDB"))
        .map(|p| p.to_ascii_lowercase())
        .collect();
    all.sort();
    let want = std::env::var("WORLD_MAPS").unwrap_or_else(|_| "mp1,m51".into());
    if want == "all" {
        return all;
    }
    let names: Vec<&str> = want.split(',').collect();
    all.into_iter()
        .filter(|p| names.iter().any(|n| p.rsplit('/').next().unwrap().trim_end_matches(".zdb") == *n))
        .collect()
}

fn look(eye: [f32; 3], at: [f32; 3]) -> [f32; 16] {
    let sub = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let norm = |v: [f32; 3]| {
        let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        [v[0] / n, v[1] / n, v[2] / n]
    };
    let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let z = norm(sub(eye, at));
    let x = norm(cross([0.0, 1.0, 0.0], z));
    let y = cross(z, x);
    [
        x[0], x[1], x[2], 0.0, y[0], y[1], y[2], 0.0, z[0], z[1], z[2], 0.0, eye[0], eye[1], eye[2], 1.0,
    ]
}

/// Op 15's cameras (tests/oracle.rs): over the atoms' centre from above, inside facing out, high.
pub fn cameras(w: &gamez::world::World) -> Vec<([f32; 16], u32)> {
    let pts: Vec<[f32; 3]> = w
        .tree
        .children
        .iter()
        .filter(|n| n.ty() != 10)
        .map(|n| {
            let m = n.matrix();
            [m[12], m[13], m[14]]
        })
        .collect();
    let k = pts.len().max(1) as f32;
    let c = pts
        .iter()
        .fold([0f32; 3], |a, p| [a[0] + p[0] / k, a[1] + p[1] / k, a[2] + p[2] / k]);
    vec![
        (look([c[0] - 300.0, c[1] + 120.0, c[2] - 300.0], c), 0),
        (
            look([c[0] + 40.0, c[1] + 15.0, c[2] + 25.0], [c[0] + 400.0, c[1], c[2] - 300.0]),
            u32::MAX,
        ),
        (look([c[0] + 200.0, c[1] + 400.0, c[2] + 10.0], [c[0], c[1], c[2]]), u32::MAX),
    ]
}

#[derive(Default)]
struct Reloc {
    base: HashMap<(u8, u32), u32>,
    value: HashMap<u32, (u8, u32)>,
    unknown: u64,
}

impl Reloc {
    fn key(p: &Ptr) -> ((u8, u32), u32) {
        match *p {
            Ptr::Mdl { mdl, pos } => ((0, mdl as u32), pos),
            Ptr::TexBlock { tex, off } => ((1, tex), off),
            Ptr::TexThis(t) => ((2, t), 0),
            Ptr::Blend { mdl, pos } => ((3, (mdl as u32) << 24 | pos), 0),
            Ptr::Saved(off) => ((4, 0), off),
            Ptr::Image(a) => ((5, 0), a),
        }
    }
    fn word(&mut self, mine: Word, theirs: u32) -> Result<(), String> {
        match mine {
            Word::V(v) if v == theirs => Ok(()),
            Word::V(v) => Err(format!("{v:#010x} vs the oracle's {theirs:#010x}")),
            Word::Unknown => {
                self.unknown += 1;
                Ok(())
            }
            Word::P(Ptr::Image(a)) if a == theirs => Ok(()),
            Word::P(Ptr::Image(a)) => Err(format!("image {a:#x} vs the oracle's {theirs:#010x}")),
            Word::P(p) => {
                let (k, off) = Reloc::key(&p);
                let b = theirs.wrapping_sub(off);
                let have = *self.base.entry(k).or_insert(b);
                if have != b {
                    return Err(format!("{p:?}: the oracle's {theirs:#010x}, its base {have:#010x} elsewhere"));
                }
                if k.0 == 2 || k.0 == 3 {
                    let other = *self.value.entry(theirs).or_insert(k);
                    if other != k {
                        return Err(format!("{p:?}: the oracle's {theirs:#010x} is {other:?}'s too"));
                    }
                }
                Ok(())
            }
        }
    }
    fn words(&mut self, mine: &[Word], theirs: &[u8], what: &str) -> Result<(), String> {
        if 4 * mine.len() != theirs.len() {
            return Err(format!("{what}: {} words vs the oracle's {}", mine.len(), theirs.len() / 4));
        }
        for (i, w) in mine.iter().enumerate() {
            let t = u32::from_le_bytes(theirs[4 * i..4 * i + 4].try_into().unwrap());
            self.word(*w, t)
                .map_err(|e| format!("{what}: quadword {} word {}: {e}", i / 4, i % 4))?;
        }
        Ok(())
    }
}

fn name(n: &Option<Vec<u8>>) -> String {
    n.as_deref().map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default()
}

/// The trace around a kick, both sides'.
fn context(mine: &[(u8, usize, Option<Vec<u8>>)], theirs: &[(u8, u32, Option<Vec<u8>>)], k: usize) -> String {
    let pick = |v: Vec<(u8, usize, String)>| {
        let i = v.iter().position(|e| e.1 >= k).unwrap_or(v.len());
        v[i.saturating_sub(6)..(i + 3).min(v.len())]
            .iter()
            .map(|e| format!("{}@{} {}", e.0, e.1, e.2))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let m = pick(mine.iter().map(|e| (e.0, e.1, name(&e.2))).collect());
    let t = pick(theirs.iter().map(|e| (e.0, e.1 as usize, name(&e.2))).collect());
    format!("\n  mine:   {m}\n  theirs: {t}")
}

#[derive(Default, Debug)]
struct Counts {
    frames: u64,
    kicks: u64,
    qw: u64,
    vif: u64,
    trace: u64,
    cells: u64,
    clutter: u64,
    cmds: u64,
}

/// One frame against the oracle's: `Err` at the first difference.
fn compare(
    w: &gamez::world::World,
    a: &gamez::world::Assets,
    mine: &pkt::frame::WorldFrame,
    t: &oracle::OracleWorldFrame,
    phase: &[[i32; 3]; 19],
    image: pkt::vif::Image,
    rel: &mut Reloc,
    n: &mut Counts,
) -> Result<(), String> {
    if let Some(why) = &mine.refused {
        return Err(format!("refused: {why}"));
    }
    for (k, (m, th)) in mine.kicks.iter().zip(&t.kicks.kicks).enumerate() {
        let flat: Vec<Word> = m.iter().flatten().copied().collect();
        rel.words(&flat, th, &format!("kick {k}"))
            .map_err(|e| format!("{e}{}", context(&mine.trace, &t.trace, k)))?;
    }
    if mine.kicks.len() != t.kicks.kicks.len() {
        let k = mine.kicks.len().min(t.kicks.kicks.len());
        return Err(format!(
            "{} kicks vs the oracle's {}{}",
            mine.kicks.len(),
            t.kicks.kicks.len(),
            context(&mine.trace, &t.trace, k)
        ));
    }
    let tt: Vec<(u8, usize, Option<Vec<u8>>)> = t.trace.iter().map(|e| (e.0, e.1 as usize, e.2.clone())).collect();
    if mine.trace != tt {
        let i = mine
            .trace
            .iter()
            .zip(&tt)
            .position(|(x, y)| x != y)
            .unwrap_or(mine.trace.len().min(tt.len()));
        return Err(format!(
            "the trace differs at entry {i} (lengths {} {}){}",
            mine.trace.len(),
            tt.len(),
            context(&mine.trace, &t.trace, mine.trace.get(i).map(|e| e.1).unwrap_or(0))
        ));
    }
    let cmds: Vec<(bool, i32, i32)> = mine
        .cmds
        .iter()
        .map(|(c, _)| match *c {
            TexCmd::Load(p, s) => (false, phase[p][s], -1),
            TexCmd::Signal(p, s) => (false, -1, phase[p][s]),
        })
        .collect();
    if cmds != t.cmds {
        return Err(format!("the texture commands {cmds:?} vs the oracle's {:?}", t.cmds));
    }
    if (mine.cells_drawn, mine.clutter_drawn) != (t.cells_drawn, t.clutter_drawn) {
        return Err(format!(
            "cells {} props {} vs the oracle's {} {}",
            mine.cells_drawn, mine.clutter_drawn, t.cells_drawn, t.clutter_drawn
        ));
    }
    let q: Vec<Q> = mine.kicks.iter().flatten().copied().collect();
    n.qw += q.len() as u64;
    match pkt::vif::stream_full(w, a, &mine.kicks, None, Some(image)) {
        Ok(v) => {
            if t.kicks.status != 0 {
                return Err(format!("the VIF walk: the oracle's status {}", t.kicks.status));
            }
            rel.words(&v, &t.kicks.vif, "the VIF1 stream")?;
            n.vif += t.kicks.vif.len() as u64;
        }
        Err(st) if st == t.kicks.status => {}
        Err(st) => return Err(format!("the VIF walk: {st} vs the oracle's {}", t.kicks.status)),
    }
    n.kicks += mine.kicks.len() as u64;
    n.trace += mine.trace.len() as u64;
    n.cells += mine.cells_drawn as u64;
    n.clutter += mine.clutter_drawn as u64;
    n.cmds += mine.cmds.len() as u64;
    Ok(())
}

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
    for game in maps(&f) {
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
