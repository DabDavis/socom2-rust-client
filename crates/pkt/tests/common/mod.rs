//! What the op 17 tests share: the maps, op 15's cameras, the comparison by relocation.
#![allow(dead_code)]
use gamez::files::Files;
use pkt::frame::TexCmd;
use pkt::spr::{Ptr, Q, Word};
use std::collections::HashMap;

pub fn maps(f: &Files, var: &str) -> Vec<String> {
    let mut all: Vec<String> = f
        .disc
        .entries()
        .iter()
        .map(|e| e.path.clone())
        .filter(|p| p.to_ascii_uppercase().ends_with(".ZDB") && !p.to_ascii_uppercase().ends_with("APACHE00.ZDB"))
        .map(|p| p.to_ascii_lowercase())
        .collect();
    all.sort();
    let want = std::env::var(var).unwrap_or_else(|_| "mp1,m51".into());
    if want == "all" {
        return all;
    }
    let names: Vec<&str> = want.split(',').collect();
    all.into_iter()
        .filter(|p| names.iter().any(|n| p.rsplit('/').next().unwrap().trim_end_matches(".zdb") == *n))
        .collect()
}

pub fn look(eye: [f32; 3], at: [f32; 3]) -> [f32; 16] {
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
pub struct Reloc {
    base: HashMap<(u8, u32), u32>,
    value: HashMap<u32, (u8, u32)>,
    pub unknown: u64,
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
            Word::P(Ptr::Image(a)) if a == theirs => Ok(()),
            Word::P(Ptr::Image(a)) => Err(format!("image {a:#x} vs the oracle's {theirs:#010x}")),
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
    pub fn words(&mut self, mine: &[Word], theirs: &[u8], what: &str) -> Result<(), String> {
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
pub struct Counts {
    pub frames: u64,
    pub kicks: u64,
    pub qw: u64,
    pub vif: u64,
    pub trace: u64,
    pub cells: u64,
    pub clutter: u64,
    pub cmds: u64,
}

/// One frame against the oracle's: `Err` at the first difference.
pub fn compare(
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
            TexCmd::LoadSet(b, _) => (false, b as i32, -1),
            TexCmd::SignalSet(b) => (false, -1, b as i32),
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
    match pkt::vif::stream_world(w, a, &mine.kicks, None, Some(image), Some(&mine.palettes)) {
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

