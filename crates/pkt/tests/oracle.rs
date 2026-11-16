//! Op 15 against this crate: a frame's per-visual VU packets, byte for byte, and the VIF1
//! stream they make. Maps: `PKT_MAPS` (comma separated, e.g. "mp1,m51"), `PKT_MAPS=all`
//! for every map; MP1 and M51 by default. SKIPs without the oracle or the disc.
//!
//! A host pointer in a packet is compared by relocation: each [`Ptr`] kind has one base
//! per thing it points into (an archive's data, a texture's select block) or one value (a
//! texture, a blend list's copy), learned at its first sight and held for the whole map.

use gamez::files::Files;
use oracle::{Kicks, Oracle, Record};
use pkt::frame::{Frame, Rec};
use pkt::spr::{Ptr, Q, Word};
use std::collections::HashMap;

fn setup() -> Option<(Oracle, Files)> {
    let disc = oracle::disc()?;
    let o = if vu_on() {
        Oracle::open_env(&[("PLAT_VU1", "1")])?
    } else {
        Oracle::open()?
    };
    Some((o, Files::new(disc)))
}

/// The end-to-end check through VU1 (`PKT_VU=0` skips it).
fn vu_on() -> bool {
    std::env::var("PKT_VU").map(|v| v != "0").unwrap_or(true)
}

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
    let want = std::env::var("PKT_MAPS").unwrap_or_else(|_| "mp1,m51".into());
    if want == "all" {
        return all;
    }
    let names: Vec<&str> = want.split(',').collect();
    all.into_iter()
        .filter(|p| names.iter().any(|n| p.rsplit('/').next().unwrap().trim_end_matches(".zdb") == *n))
        .collect()
}

/// A look-at matrix (rows): row 2 back from the view, row 1 up (Update negates both), row 3 the eye.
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

/// The relocation bases a map's comparisons share.
#[derive(Default)]
struct Reloc {
    base: HashMap<(u8, u32), u32>,
    value: HashMap<u32, (u8, u32)>,
    unknown: u64,
}

impl Reloc {
    /// The pointer's key and offset: one base per key.
    fn key(p: &Ptr) -> ((u8, u32), u32) {
        match *p {
            Ptr::Mdl { mdl, pos } => ((0, mdl as u32), pos),
            Ptr::TexBlock { tex, off } => ((1, tex), off),
            Ptr::TexThis(t) => ((2, t), 0),
            Ptr::Blend { mdl, pos } => ((3, (mdl as u32) << 24 | pos), 0),
            Ptr::Saved(off) => ((4, 0), off),
            Ptr::Image(a) => ((5, 0), a),
            Ptr::Palette { seal, idx } => ((6, (seal as u32) << 16 | idx as u32), 0),
            Ptr::RenderMap { map, .. } => ((7, map as u32), 0),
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
            Word::P(p) => {
                let (k, off) = Reloc::key(&p);
                let b = theirs.wrapping_sub(off);
                let have = *self.base.entry(k).or_insert(b);
                if have != b {
                    return Err(format!("{p:?}: the oracle's {theirs:#010x}, its base {have:#010x} elsewhere"));
                }
                if k.0 == 2 || k.0 == 3 || k.0 == 6 {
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
    fn kicks(
        &mut self,
        w: &gamez::world::World,
        a: &gamez::world::Assets,
        mine: &[Vec<Q>],
        theirs: &Kicks,
        n: &mut Counts,
    ) -> Result<(), String> {
        if mine.len() != theirs.kicks.len() {
            return Err(format!("{} kicks vs the oracle's {}", mine.len(), theirs.kicks.len()));
        }
        for (k, (m, t)) in mine.iter().zip(&theirs.kicks).enumerate() {
            let flat: Vec<Word> = m.iter().flatten().copied().collect();
            self.words(&flat, t, &format!("kick {k}"))?;
            n.kicks += 1;
            n.qw += m.len() as u64;
        }
        match pkt::vif::stream(w, a, mine) {
            Ok(v) => {
                if theirs.status != 0 {
                    return Err(format!("the VIF walk: the oracle's status {}", theirs.status));
                }
                self.words(&v, &theirs.vif, "the VIF1 stream")?;
                n.vif += theirs.vif.len() as u64;
            }
            Err(st) if st == theirs.status => {}
            Err(st) => return Err(format!("the VIF walk: {st} vs the oracle's {}", theirs.status)),
        }
        Ok(())
    }
}

#[derive(Default, Debug)]
struct Counts {
    frames: u64,
    atoms: u64,
    nodes: u64,
    visuals: u64,
    alpha: u64,
    kicks: u64,
    qw: u64,
    vif: u64,
    gif: u64,
    gif_qw: u64,
    vu_stopped: u64,
    unknown: u64,
    refused: HashMap<String, u64>,
}

fn same_f(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
}

/// One frame's records against the oracle's: `Err` at the first difference.
fn compare(fr: &Frame, theirs: &oracle::OracleRender, mine_frame: &[Vec<Q>], rel: &mut Reloc, n: &mut Counts) -> Result<(), String> {
    let c = &theirs.camera;
    let cam = &fr.cam;
    let trig: Vec<f32> = [cam.sin, cam.cos, cam.tan, cam.cot].concat();
    if !same_f(&trig, &c.trig) {
        return Err(format!("the camera's trigonometry {trig:?} vs {:?}", c.trig));
    }
    if cam.scrz.to_bits() != c.scrz.to_bits() {
        return Err(format!("scrZ {} vs {}", cam.scrz, c.scrz));
    }
    let set = [cam.w2v, cam.w2clip_fov, cam.v2clip, cam.v2screen].concat();
    if !same_f(&set, &c.mtxset) {
        return Err("the camera's matrix set".into());
    }
    if !same_f(&cam.clipset.concat(), &c.clipset) {
        return Err("the camera's clip planes".into());
    }
    if !same_f(&[cam.fog_alt, cam.lm_fog_alt].concat().concat(), &c.fog_alt)
        || !same_f(&[cam.vu_fog_alt, cam.vu_lm_fog_alt].concat().concat(), &c.vu_fog_alt)
    {
        return Err("the camera's altitude fog".into());
    }
    if c.region_test != pkt::camera::REGION_TEST || c.see_regions != cam.see_regions {
        return Err(format!("the region test {} regions {:#x}", c.region_test, c.see_regions));
    }
    let mut cn = Counts::default();
    rel.kicks(fr.world, fr.assets, mine_frame, &theirs.frame, &mut cn)
        .map_err(|e| format!("the camera block: {e}"))?;
    let mut ti = theirs.records.iter();
    for (i, m) in fr.recs.iter().enumerate() {
        if let Rec::Refused(why) = m {
            *n.refused.entry(why.clone()).or_default() += 1;
            return Ok(());
        }
        let t = ti.next().ok_or_else(|| format!("record {i}: the oracle's ended"))?;
        let here = format!("record {i} ({m:?})").chars().take(160).collect::<String>();
        match (m, t) {
            (
                Rec::Atom {
                    atom,
                    fog,
                    fov_mask,
                    status,
                },
                Record::Atom {
                    atom: a2,
                    fog: f2,
                    fov_mask: m2,
                    status: s2,
                },
            ) => {
                if (atom, fog, status) != (a2, f2, s2) || (*fog >= 0 && fov_mask != m2) {
                    return Err(format!("{here}: the oracle's atom {a2} fog {f2} mask {m2} status {s2}"));
                }
                n.atoms += 1;
            }
            (
                Rec::Node {
                    atom,
                    depth,
                    name,
                    status,
                    fov,
                    clip,
                    matrix,
                    opacity,
                },
                Record::Node {
                    atom: a2,
                    depth: d2,
                    name: n2,
                    status: s2,
                    fov: f2,
                    clip: c2,
                    matrix: m2,
                    opacity: o2,
                },
            ) => {
                if (atom, depth, name, status) != (a2, d2, n2, s2) {
                    return Err(format!(
                        "{here}: the oracle's node {a2}/{d2} {:?} status {s2}",
                        String::from_utf8_lossy(n2)
                    ));
                }
                if (*status == 0 || *status == 3) && (fov != f2 || clip != c2) {
                    return Err(format!("{here}: fov {fov} clip {clip:#x} vs the oracle's {f2} {c2:#x}"));
                }
                if *status == 0 && (!same_f(matrix, m2) || opacity.to_bits() != o2.to_bits()) {
                    return Err(format!("{here}: the stack's top {matrix:?} vs {m2:?}"));
                }
                n.nodes += (*status == 0) as u64;
            }
            (
                Rec::Visual {
                    index,
                    state,
                    fog,
                    range,
                    detail,
                    setup,
                    kicks,
                },
                Record::Visual(d),
            ) => {
                if (index, state) != (&d.index, &d.state) {
                    return Err(format!("{here}: the oracle's visual {} state {}", d.index, d.state));
                }
                if *state == 1 {
                    if (fog, detail) != (&d.fog, &d.detail) || range.to_bits() != d.range.to_bits() {
                        return Err(format!("{here}: fog/detail/range vs {} {} {}", d.fog, d.detail, d.range));
                    }
                    match (setup, &d.setup) {
                        (None, None) => {}
                        (Some(s), Some(o)) => {
                            if !same_f(&s.w2m, &o.w2m) || s.lighting != o.lighting || s.light_scale.to_bits() != o.light_scale.to_bits() {
                                return Err(format!("{here}: the set-up's matrix or lighting"));
                            }
                            rel.kicks(fr.world, fr.assets, &s.kicks, &o.kicks, n)
                                .map_err(|e| format!("{here}: the lights' packet: {e}"))?;
                        }
                        _ => return Err(format!("{here}: a set-up on one side only")),
                    }
                    rel.kicks(fr.world, fr.assets, kicks, &d.kicks, n)
                        .map_err(|e| format!("{here}: {e}"))?;
                    n.visuals += 1;
                }
            }
            (
                Rec::Alpha {
                    atom,
                    node,
                    index,
                    fog,
                    lighting,
                    vid,
                    matrix,
                    w2m,
                    setup,
                    kicks,
                    ..
                },
                Record::Alpha {
                    atom: a2,
                    node: n2,
                    index: i2,
                    fog: f2,
                    lighting: l2,
                    vid: v2,
                    matrix: m2,
                    w2m: w2,
                    setup: s2,
                    kicks: k2,
                    ..
                },
            ) => {
                if (atom, node, index, fog, lighting, vid) != (a2, n2, i2, f2, l2, v2) || !same_f(matrix, m2) || !same_f(w2m, w2) {
                    return Err(format!("{here}: the alpha record"));
                }
                rel.kicks(fr.world, fr.assets, setup, s2, n)
                    .map_err(|e| format!("{here}: the lights' packet: {e}"))?;
                rel.kicks(fr.world, fr.assets, kicks, k2, n).map_err(|e| format!("{here}: {e}"))?;
                n.alpha += 1;
            }
            _ => return Err(format!("{here}: the oracle's {t:?}").chars().take(400).collect()),
        }
    }
    if let Some(t) = ti.next() {
        return Err(format!("the oracle has more: {t:?}").chars().take(300).collect());
    }
    Ok(())
}

impl Reloc {
    /// A word as the port's memory holds it: a pointer by the base its comparison learned.
    fn concrete(&self, w: Word) -> Option<u32> {
        match w {
            Word::V(v) => Some(v),
            Word::Unknown => None,
            Word::P(p) => {
                let (k, off) = Reloc::key(&p);
                Some(self.base.get(&k)?.wrapping_add(off))
            }
        }
    }
}

/// The XGKICKs of a VIF1 feed.
#[derive(Default)]
struct Gif(Vec<(u32, Vec<[u32; 4]>)>);
impl vu::VifHost for Gif {
    fn after_launch(&mut self, _vu: &mut vu::Vu1, r: Result<vu::RunResult, vu::VuError>) {
        if let Ok(r) = r {
            self.0.extend(r.kicks.into_iter().map(|p| (p.qw, p.data)));
        }
    }
}

/// The frame's VIF1 stream, group by group, through this side's VIF1 and VU1 from the
/// oracle's snapshot -- the game's own microcode -- against the port's XGKICKs of the same
/// groups: (packets, quadwords) that agree, or the first difference.
/// `perturb` (a negative control): the camera block's world-to-screen matrix's first element
/// a thousandth larger in the stream fed.
fn vu_frame(fr: &Frame, t: &oracle::OracleRender, frame: &[Vec<Q>], rel: &Reloc, perturb: bool) -> Result<(u64, u64, bool), String> {
    let s = t.vu.as_ref().ok_or("no VU snapshot")?;
    let mut vif = vu::Vif1::from_state_words(&s.vif).ok_or("a short VIF1 state")?;
    let mut v = vu::Vu1::new();
    v.state = vu::VuState::from_words(&s.regs[..].try_into().map_err(|_| "VU1's registers")?);
    v.mem.copy_from_slice(&s.mem);
    v.micro.copy_from_slice(&s.micro);
    v.code_changed();
    let mut mine: Vec<&[Vec<Q>]> = vec![frame];
    let mut theirs: Vec<&Kicks> = vec![&t.frame];
    for (m, o) in fr.recs.iter().zip(&t.records) {
        match (m, o) {
            (
                Rec::Visual {
                    setup, kicks, state: 1, ..
                },
                Record::Visual(d),
            ) => {
                if let (Some(s), Some(o)) = (setup, &d.setup) {
                    mine.push(&s.kicks);
                    theirs.push(&o.kicks);
                }
                mine.push(kicks);
                theirs.push(&d.kicks);
            }
            (Rec::Alpha { setup, kicks, .. }, Record::Alpha { setup: s2, kicks: k2, .. }) => {
                mine.push(setup);
                theirs.push(s2);
                mine.push(kicks);
                theirs.push(k2);
            }
            (Rec::Refused(_), _) => break,
            _ => {}
        }
    }
    let (mut np, mut nq) = (0u64, 0u64);
    for (g, (m, o)) in mine.iter().zip(theirs).enumerate() {
        let stream = pkt::vif::stream(fr.world, fr.assets, m).map_err(|e| format!("group {g}: the VIF walk {e}"))?;
        if stream.contains(&Word::Unknown) {
            // a word this side cannot know (the specular frame's stack leftovers): VU1 from
            // here on is not this side's to follow
            return Ok((np, nq, true));
        }
        let words: Option<Vec<u32>> = stream.iter().map(|w| rel.concrete(*w)).collect();
        let mut words = words.ok_or_else(|| format!("group {g}: a pointer no comparison placed"))?;
        if perturb && g == 0 {
            // the block: its tag's upper half, the VIF tag, then the matrices
            words[6] = (f32::from_bits(words[6]) * 1.001).to_bits();
        }
        let mut host = Gif::default();
        vif.feed(&words, &mut v, &mut host);
        if host.0.len() != o.gif.len() {
            return Err(format!("group {g}: {} XGKICKs vs the port's {}", host.0.len(), o.gif.len()));
        }
        for (k, ((q, data), (q2, d2))) in host.0.iter().zip(&o.gif).enumerate() {
            let flat: Vec<u8> = data.iter().flatten().flat_map(|w| w.to_le_bytes()).collect();
            if q != q2 || &flat != d2 {
                let at = flat.iter().zip(d2).position(|(a, b)| a != b).unwrap_or(0);
                return Err(format!(
                    "group {g} XGKICK {k}: at quadword {q} ({} qw) vs the port's {q2} ({} qw), first byte apart {at}",
                    data.len(),
                    d2.len() / 16
                ));
            }
            np += 1;
            nq += data.len() as u64;
        }
    }
    Ok((np, nq, false))
}

/// The cameras a map is drawn from, with the regions each may see: over the world's
/// atoms' centre looking at it from above (the outdoors alone), from inside facing out and
/// from high over it (every region).
fn cameras(w: &gamez::world::World) -> Vec<([f32; 16], u32)> {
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

/// A negative control's frame: this side built otherwise, compared to the oracle's.
fn control(w: &gamez::world::World, a: &gamez::world::Assets, cam: &[f32; 16], regions: u32, t: &oracle::OracleRender, how: u32) -> bool {
    let mut m = *cam;
    if how == 0 {
        m[12] += 0.01; // the camera a hundredth of a unit along x
    }
    let Ok(mut fr) = Frame::new(w, a, &m, 0.0, regions) else {
        return false;
    };
    match how {
        1 => fr.spr.forget = true,
        2 => fr.clip = pkt::vu0::Clip(0x15),
        _ => {}
    }
    let (frame, _, _) = fr.render(2, 0, -1);
    let mut rel = Reloc::default();
    let mut n = Counts::default();
    compare(&fr, t, &frame, &mut rel, &mut n).is_err()
}

#[test]
fn every_frame() {
    let Some((mut o, mut f)) = setup() else { return };
    let mut e = gamez::world::Engine::new();
    let mut n = Counts::default();
    let mut fails = vec![];
    let mut controls = [0u32; 3];
    let mut vu_control = 0u32;
    let per_atom = std::env::var("PKT_PER_ATOM").map(|v| v != "0").unwrap_or(true);
    for game in maps(&f) {
        let db = game.rsplit('/').next().unwrap().trim_end_matches(".zdb").to_string();
        f.mount(Some(&game)).unwrap();
        o.package(&game);
        let theirs = o.world(&db).unwrap();
        if !theirs.0 {
            o.package("");
            continue;
        }
        let Some(Some(w)) = e.load_world(&mut f, &db) else {
            panic!("{db}: refused")
        };
        let mut rel = Reloc::default();
        let before = (n.visuals, n.alpha, n.kicks);
        'cams: for (ci, (cam, regions)) in cameras(&w).iter().enumerate() {
            let t = o
                .render(cam, 0.0, if vu_on() { 6 } else { 2 }, 0, -1, *regions)
                .expect("op 15 refused");
            let mut fr = match Frame::new(&w, &e.assets, cam, 0.0, *regions) {
                Ok(fr) => fr,
                Err(why) => {
                    *n.refused.entry(why).or_default() += 1;
                    break 'cams;
                }
            };
            let (frame, _, _) = fr.render(2, 0, -1);
            n.frames += 1;
            if let Err(why) = compare(&fr, &t, &frame, &mut rel, &mut n) {
                fails.push(format!("{db} camera {ci} (the whole frame): {why}"));
                continue;
            }
            if t.vu.is_some() {
                vu_control += vu_frame(&fr, &t, &frame, &rel, true).is_err() as u32;
                match vu_frame(&fr, &t, &frame, &rel, false) {
                    Ok((p, q, stopped)) => {
                        n.gif += p;
                        n.gif_qw += q;
                        n.vu_stopped += stopped as u64;
                    }
                    Err(why) => fails.push(format!("{db} camera {ci} through VU1: {why}")),
                }
            }
            for (k, c) in controls.iter_mut().enumerate() {
                *c += control(&w, &e.assets, cam, *regions, &t, k as u32) as u32;
            }
            if per_atom {
                for a in 0..t.atoms as i32 {
                    let t = o.render(cam, 0.0, 2, a, 1, *regions).unwrap();
                    let mut fr = Frame::new(&w, &e.assets, cam, 0.0, *regions).unwrap();
                    let (frame, _, _) = fr.render(2, a, 1);
                    n.frames += 1;
                    if let Err(why) = compare(&fr, &t, &frame, &mut rel, &mut n) {
                        fails.push(format!("{db} camera {ci} atom {a}: {why}"));
                        break;
                    }
                }
            }
        }
        n.unknown += rel.unknown;
        eprintln!(
            "{db}: {} visuals, {} translucent, {} kicks",
            n.visuals - before.0,
            n.alpha - before.1,
            n.kicks - before.2
        );
        o.package("");
    }
    o.world("");
    eprintln!(
        "op 15: {} frames, {} atoms, {} nodes drawn, {} visuals, {} translucent; {} kicks ({} quadwords), {} VIF1 bytes",
        n.frames, n.atoms, n.nodes, n.visuals, n.alpha, n.kicks, n.qw, n.vif
    );
    eprintln!(
        "through VU1 (the game's microcode, this side's VIF1 + VU1 against the port's): {} XGKICKs, {} quadwords ({} frames followed only to a word this side cannot know); negative control (the camera block's matrix 0.1% off) differs on {} frames",
        n.gif, n.gif_qw, n.vu_stopped, vu_control
    );
    eprintln!("words not compared (the specular frame's stack leftovers): {}", n.unknown);
    let mut r: Vec<_> = n.refused.iter().collect();
    r.sort();
    for (why, k) in r {
        eprintln!("  refused {k}x: {why}");
    }
    eprintln!(
        "negative controls (whole frames that must differ): the camera moved 0.01 {}, the scratchpad's history forgotten {}, the clip register's history 0x15 {}",
        controls[0], controls[1], controls[2]
    );
    for x in fails.iter().take(20) {
        eprintln!("FAIL {x}");
    }
    assert!(fails.is_empty(), "{} frames differ", fails.len());
    if n.frames > 0 {
        assert!(controls.iter().all(|&c| c > 0), "a negative control never failed: {controls:?}");
        assert!(!vu_on() || vu_control > 0, "the VU1 negative control never failed");
    }
}
