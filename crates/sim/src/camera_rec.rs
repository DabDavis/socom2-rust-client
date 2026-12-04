//! Lane pworld10: the camera's record machinery (moved from `tests/camera_record.rs`, which holds the derivation):
//! a sim record's per-frame inputs for `Camera::tick` -- the followed SEAL (the `e` line, the `Pd` root), the
//! camera's probes and their hits (the `[di]` lines of its `c` group, fed back as asked: [`Fed`]), the `Ac` eye and
//! matrix -- and [`run`], the camera over them with the effects node's matrix per frame the caller's (a mission
//! record's camera_jiggle, `client::mzanim`). [`regions`]: every polygon's region word by node name and index.
use crate::camera::{CamHit, CamWorld, Camera, Followed, KindRule};
use crate::collide::{self, DiLine};
use crate::record::hexf;
use std::collections::{HashMap, VecDeque};

type P = [f32; 3];

/// Every polygon's region word, by node name and index (the world's tree, the libraries' models).
pub fn regions(world: &gamez::world::World, assets: &gamez::world::Assets) -> HashMap<(Vec<u8>, usize), u32> {
    let mut regions: HashMap<(Vec<u8>, usize), u32> = HashMap::new();
    let mut add = |n: &gamez::node::Node| {
        for (i, d) in n.dis.iter().enumerate() {
            regions.entry((n.name.clone(), i)).or_insert(u32::from_le_bytes(d.head[0..4].try_into().unwrap()));
        }
    };
    world.tree.walk(&mut add);
    for l in &assets.libs {
        for m in &l.models {
            m.node.walk(&mut add);
        }
    }
    regions
}

#[derive(Default)]
pub struct Fr {
    /// the `[sim] F` frame and the world frame (`[ms] W`) it follows
    pub n: usize,
    pub w: Option<u32>,
    pub dt: f32,
    pub pos: P,
    pub quat: [f32; 4],
    pub st: i32,
    pub top_state: i32,
    pub aim_pitch: f32,
    pub root: Option<P>,
    pub cam: Vec<DiLine>,
    /// the A line just before the Ac (UpdateCameraRegions in APTeatherCam)
    pub alt: Option<DiLine>,
    pub ac: Option<(P, [f32; 16])>,
    pub e_seen: bool,
    /// an A line after every camera probe of a frame the camera did not tick (CZHudMissionCams::HudTick's
    /// UpdateCameraRegions, the mission's camera placing it)
    pub hud_alt: Option<DiLine>,
    /// (lane ai30) the death camera's lines (cb-die-1 and later combat records): `[cb] Dc` raw (the entry and
    /// return), GetDeadCamPoints' outputs (`[cb] Dp`: the point, the aim point, the rotation, the answer), the other
    /// SEALs' `[ai] N e` (pos, quat, st, top state, aim) and `Pd` roots, and `[cb] h` alive words by SEAL id.
    pub dc: Vec<String>,
    pub dp: Option<(P, P, [f32; 16], u8)>,
    pub others: HashMap<u32, Other>,
    pub alive: Vec<(u32, bool)>,
}

#[derive(Default, Clone, Debug)]
pub struct Other {
    pub pos: P,
    pub quat: [f32; 4],
    pub st: i32,
    pub top_state: i32,
    pub aim_pitch: f32,
    pub root: Option<P>,
}

fn e_fields(t: &[&str]) -> Option<(P, [f32; 4], i32, i32, f32)> {
    let at = |k: &str| t.iter().position(|x| *x == k);
    let h = |i: usize| hexf(t.get(i)?);
    let p = at("pos")?;
    let q = at("quat")?;
    Some((
        [h(p + 1)?, h(p + 2)?, h(p + 3)?],
        [h(q + 1)?, h(q + 2)?, h(q + 3)?, h(q + 4)?],
        t.get(at("st")? + 1)?.parse().ok()?,
        t.get(at("top")? + 2)?.parse().ok()?,
        h(at("aim")? + 1)?,
    ))
}

fn pd_root(t: &[&str]) -> Option<P> {
    let k = t.windows(2).position(|w| w[0] == "p" && w[1] == "0")?;
    Some([hexf(t.get(k + 3)?)?, hexf(t.get(k + 4)?)?, hexf(t.get(k + 5)?)?])
}

pub fn frames(log: &str) -> Vec<Fr> {
    frames_with(log, false)
}

/// [`frames`]; `untagged`: a record made before the `[di]` lines carried their group (`c player`, rec23s and older
/// mission records) -- an I or B line with the camera flag on (`cam 1`) and no group taken as the camera's (ClipChord's
/// flag-off chord, the peek, is then not told apart: such a frame differs, it is not taken as the camera's), and only
/// before the frame's `Ac` (CheckDIShoot's cast after it carries the flag too).
pub fn frames_with(log: &str, untagged: bool) -> Vec<Fr> {
    let mut v: Vec<Fr> = vec![];
    let mut last_a: Option<DiLine> = None;
    for line in log.lines() {
        if let Some(r) = line.strip_prefix("[sim] F ") {
            let t: Vec<&str> = r.split(' ').collect();
            if let (Some(prev), Some(a)) = (v.last_mut(), last_a.take()) {
                prev.hud_alt = Some(a);
            }
            v.push(Fr { n: t[0].parse().unwrap(), dt: hexf(t[2]).unwrap(), w: t.get(3).and_then(|x| x.parse().ok()), ..Default::default() });
            continue;
        }
        let Some(f) = v.last_mut() else { continue };
        if line.starts_with("[cb] Dc ") {
            f.dc.push(line.to_string());
            continue;
        } else if let Some(r) = line.strip_prefix("[cb] Dp ") {
            let t: Vec<&str> = r.split(' ').collect();
            let h = |i: usize| hexf(t[i]).unwrap();
            f.dp = Some(([h(0), h(1), h(2)], [h(3), h(4), h(5)], std::array::from_fn(|k| h(7 + k)), t[24].parse().unwrap()));
            continue;
        } else if let Some(r) = line.strip_prefix("[cb] h ") {
            let t: Vec<&str> = r.split(' ').collect();
            if let (Ok(id), Some(a)) = (t[0].parse::<u32>(), t.iter().position(|x| *x == "alive")) {
                f.alive.push((id, t[a + 1] == "1"));
            }
            continue;
        } else if let Some(r) = line.strip_prefix("[ai] ") {
            let t: Vec<&str> = r.split(' ').collect();
            let Ok(id) = t[0].parse::<u32>() else { continue };
            if t.get(1) == Some(&"e") {
                if let Some((pos, quat, st, top_state, aim_pitch)) = e_fields(&t) {
                    let o = f.others.entry(id).or_default();
                    (o.pos, o.quat, o.st, o.top_state, o.aim_pitch) = (pos, quat, st, top_state, aim_pitch);
                }
            } else if t.get(1) == Some(&"Pd") {
                f.others.entry(id).or_default().root = pd_root(&t);
            }
            continue;
        }
        if let Some(r) = line.strip_prefix("[sim] e ") {
            let t: Vec<&str> = r.split(' ').collect();
            let at = |k: &str| t.iter().position(|x| *x == k).unwrap();
            let h = |i: usize| hexf(t[i]).unwrap();
            let p = at("pos");
            f.pos = [h(p + 1), h(p + 2), h(p + 3)];
            let q = at("quat");
            f.quat = [h(q + 1), h(q + 2), h(q + 3), h(q + 4)];
            f.st = t[at("st") + 1].parse().unwrap();
            f.top_state = t[at("top") + 2].parse().unwrap();
            f.aim_pitch = h(at("aim") + 1);
            f.e_seen = true;
        } else if let Some(r) = line.strip_prefix("[sim] Pd ") {
            let t: Vec<&str> = r.split(' ').collect();
            if let Some(k) = t.windows(2).position(|w| w[0] == "p" && w[1] == "0") {
                f.root = Some([hexf(t[k + 3]).unwrap(), hexf(t[k + 4]).unwrap(), hexf(t[k + 5]).unwrap()]);
            }
        } else if line.starts_with("[di] ") {
            let d = collide::parse_di(line, false).unwrap_or_else(|| panic!("bad line {line}"));
            let t: Vec<&str> = line.split(' ').collect();
            let ci = t.iter().rposition(|x| *x == "cam");
            let cam = ci.is_some_and(|c| t.get(c + 4) == Some(&"c"))
                || (untagged && f.ac.is_none() && ci.is_some_and(|c| t.get(c + 1) == Some(&"1") && t.get(c + 4).is_none()) && (d.kind == b'I' || d.kind == b'B'));
            if cam {
                f.cam.push(d);
            } else if d.kind == b'A' {
                last_a = Some(d);
            }
        } else if let Some(r) = line.strip_prefix("[sim] Ac ") {
            let t: Vec<&str> = r.split(' ').collect();
            let h = |i: usize| hexf(t[i]).unwrap();
            f.ac = Some(([h(0), h(1), h(2)], std::array::from_fn(|k| h(3 + k))));
            f.alt = last_a.take();
        }
    }
    v
}

fn bits(p: P) -> [u32; 3] {
    p.map(f32::to_bits)
}

/// The record's answers, the probes' ends compared as they are asked.
pub struct Fed<'a> {
    lines: VecDeque<&'a DiLine>,
    alt: Option<&'a DiLine>,
    regions: &'a HashMap<(Vec<u8>, usize), u32>,
    first: Option<String>,
    asked: usize,
}

impl<'a> Fed<'a> {
    /// (lane ai30) the camera's probes of a frame, fed back as asked.
    pub fn new(lines: &'a [DiLine], alt: Option<&'a DiLine>, regions: &'a HashMap<(Vec<u8>, usize), u32>) -> Fed<'a> {
        Fed { lines: lines.iter().collect(), alt, regions, first: None, asked: 0 }
    }
    /// The first probe that differed, and how many are left unasked.
    pub fn first(&self) -> (Option<&String>, usize) {
        (self.first.as_ref(), self.lines.len())
    }
}

impl Fed<'_> {
    fn hits(&self, d: &DiLine) -> Vec<CamHit> {
        d.hits
            .iter()
            .map(|h| {
                let r = self.regions.get(&(h.node.clone(), h.index)).copied();
                CamHit { pos: h.pos, region: r.unwrap_or(0), flags: h.flags, seal: r.is_none() }
            })
            .collect()
    }
    fn note(&mut self, s: String) {
        self.first.get_or_insert(s);
    }
}

impl CamWorld for Fed<'_> {
    fn intersects(&mut self, from: P, to: P, chars: bool, camera_flag: bool) -> Vec<CamHit> {
        self.asked += 1;
        let Some(d) = self.lines.pop_front() else {
            self.note(format!("a chord asked {from:?} -> {to:?}, none in the record"));
            return vec![];
        };
        if d.kind != b'I' || bits(d.set.tail) != bits(from) || bits(d.set.tip) != bits(to) || d.set.ray_chars() != chars || d.cam != Some(camera_flag) {
            self.note(format!("the chord {from:?} -> {to:?} (chars {chars}, flag {camera_flag}), the record's {} {:?} -> {:?} (cam {:?})", d.kind as char, d.set.tail, d.set.tip, d.cam));
        }
        self.hits(d)
    }
    fn feelers(&mut self, tail: P, tips: [P; 4], mask: u32, chars: bool, camera_flag: bool) -> [Vec<CamHit>; 4] {
        std::array::from_fn(|k| {
            self.asked += 1;
            let Some(d) = self.lines.pop_front() else {
                self.note(format!("feeler {k} asked, none in the record"));
                return vec![];
            };
            if d.kind != b'B' || bits(d.set.tail) != bits(tail) || bits(d.set.tip) != bits(tips[k]) || d.set.mask != mask || d.set.ray_chars() != chars || d.cam != Some(camera_flag) {
                self.note(format!("feeler {k}: {tail:?} -> {:?} mask {mask:x}, the record's {} {:?} -> {:?} mask {:x}", tips[k], d.kind as char, d.set.tail, d.set.tip, d.set.mask));
            }
            self.hits(d)
        })
    }
    fn altitude(&mut self, p: P) -> Vec<CamHit> {
        let Some(d) = self.alt.take() else {
            self.note("UpdateCameraRegions' altitude: no A line before the Ac".into());
            return vec![];
        };
        if d.set.tail[0].to_bits() != p[0].to_bits() || d.set.tail[2].to_bits() != p[2].to_bits() {
            self.note(format!("the camera's ground probe at {p:?}, the record's {:?}", d.set.tail));
        }
        self.hits(d)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ctl {
    None,
    NoEase,
    NoEffects,
    Ps2Kind,
    ZeroOffset,
}

pub struct Out {
    pub ticks: usize,
    pub same: usize,
    pub first: Option<String>,
    /// frames the player peeked (the chord's camera flag off in the record: peekCur not 0) -- not compared:
    /// the peek's ease reads T0_COUNT (the port's host clock) and the record has neither it nor m_desiredPeek
    pub peek: usize,
    /// frames after a peek, not equal (the short tether's state carried from the peek's frames)
    pub after_peek: usize,
    /// ticks whose eye and matrix agree whatever the probes (a record whose probes are not told apart: `frames_with`)
    pub view_same: usize,
    /// those whose probes differed, the first
    pub probe_only: Option<String>,
}

pub fn run(frs: &[Fr], regions: &HashMap<(Vec<u8>, usize), u32>, vu0: &mut crate::body::Vu0, effects: &dyn Fn(&Fr) -> Option<[f32; 16]>, peek: f32, ctl: Ctl, verbose: bool) -> Out {
    let mut cam = Camera::new(peek, if ctl == Ctl::Ps2Kind { KindRule::Ps2 } else { KindRule::Port });
    // the port's host stack under APTeatherCam's CamOffset.z (the records were made before the decomp's
    // Z_PORT fix): 1.875, measured
    cam.offset_z_garbage = if ctl == Ctl::ZeroOffset { 0.0 } else { 1.875 };
    let mut out = Out { ticks: 0, same: 0, first: None, peek: 0, after_peek: 0, view_same: 0, probe_only: None };
    let mut peeked = false;
    let mut gap = true;
    let mut shown = 0;
    for f in frs {
        let Some((eye, mat)) = f.ac else {
            gap = true;
            // HudTick's UpdateCameraRegions under the mission's camera: its place the record's column (fed)
            if let Some(a) = &f.hud_alt {
                cam.matrix[12] = a.set.tail[0];
                cam.matrix[13] = f32::MAX;
                cam.matrix[14] = a.set.tail[2];
                let mut w = Fed { lines: VecDeque::new(), alt: Some(a), regions, first: None, asked: 0 };
                cam.update_regions(&mut w);
            }
            continue;
        };
        // the camera's place before its first tick, and after frames the dynamics did not hold it (the
        // mission's cameras placed it): the record's ground probe's column, its highest hit taken (fed)
        if gap && let Some(a) = &f.alt {
            cam.matrix[12] = a.set.tail[0];
            cam.matrix[13] = f32::MAX;
            cam.matrix[14] = a.set.tail[2];
        }
        gap = false;
        let Some(root) = f.root else {
            out.first.get_or_insert(format!("frame {}: no pose line (the skeleton root)", f.n));
            continue;
        };
        let fl = Followed {
            node: crate::throw::node_matrix(&f.quat, f.pos),
            pos_w: f.pos,
            root,
            aim_pitch: f.aim_pitch,
            head_pitch: None,
            state: f.st,
            top_state: f.top_state,
            desired_peek: 2,
            is_player: true,
            alive: true,
            inwater: false,
            mounted_or_ladder: false,
            m_1344: [0.0, 1.0, 0.0],
            aim_point: [0.0; 3],
            fp_no_pullback: None,
        };
        let mut w = Fed { lines: f.cam.iter().collect(), alt: f.alt.as_ref(), regions, first: None, asked: 0 };
        let mut tr = crate::camera::Trace::default();
        if ctl == Ctl::NoEase {
            cam.save_short = 10000.0;
        }
        let eff = if ctl == Ctl::NoEffects { None } else { effects(f) };
        out.ticks += 1;
        let r = cam.tick(vu0, &fl, &mut w, eff.as_ref(), f.dt, 0.0, &mut tr);
        let m = match r {
            Ok(m) => m,
            Err(e) => {
                out.first.get_or_insert(format!("frame {}: refused: {e}", f.n));
                continue;
            }
        };
        if !w.lines.is_empty() {
            w.note(format!("{} probes left unasked", w.lines.len()));
        }
        // the effects node's matrix the record implies: rec = eff * ours, eff = rec * ours^-1 (rigid)
        if verbose && shown < 6 && (out.ticks == 1 || out.ticks % 400 == 0) {
            shown += 1;
            let e = implied(&m, &mat);
            println!("  frame {}: the implied effects matrix {:?}", f.n, e.map(|x| (x * 1e6).round() / 1e6));
        }
        let mbits: Vec<u32> = m.iter().map(|x| x.to_bits()).collect();
        let rbits: Vec<u32> = mat.iter().map(|x| x.to_bits()).collect();
        // the matrix: bit for bit with the effects node's matrix known (CAM_EFFECTS, or a mission record's
        // camera_jiggle -- `client::mzanim`); else (a sim record: the jiggle's ZAnim not run) the eye bit for
        // bit and the implied effects matrix a rotation within 1e-3 of the unit with no translation
        let matrix_ok = if eff.is_some() {
            mbits == rbits
        } else {
            let e = implied(&m, &mat);
            (0..16).all(|k| (e[k] - UNIT[k]).abs() < 1e-3) && e[12] == 0.0 && e[13] == 0.0 && e[14] == 0.0 && mbits[12..15] == rbits[12..15]
        };
        let ok = w.first.is_none() && bits(tr.eye) == bits(eye) && matrix_ok;
        if bits(tr.eye) == bits(eye) && matrix_ok {
            out.view_same += 1;
            if let Some(p) = &w.first {
                out.probe_only.get_or_insert(format!("frame {}: {p}", f.n));
            }
        }
        // the chord's flag (ClipCameraChord's I line: the one with the camera flag on or a 0.75 pull)
        let peeking = f.cam.iter().filter(|d| d.kind == b'I').last().is_some_and(|d| d.cam == Some(false))
            && f.cam.iter().filter(|d| d.kind == b'I').count() == 1;
        if peeking {
            out.peek += 1;
            peeked = true;
            out.ticks -= 1;
            continue;
        }
        if peeked && !ok {
            out.after_peek += 1;
            out.ticks -= 1;
            continue;
        }
        if ok {
            out.same += 1;
        } else if out.first.is_none() {
            let s = format!(
                "frame {}: probes {:?}; eye {:?} vs {:?}; matrix {:?} vs the record's {:?}",
                f.n, w.first, tr.eye, eye, m, mat
            );
            if verbose {
                println!("  first difference: {s}");
            }
            out.first = Some(s);
        }
    }
    out
}

pub const UNIT: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// The effects matrix the record implies: rec = eff * ours, so eff = rec * ours^-1 (ours rigid).
pub fn implied(ours: &[f32; 16], rec: &[f32; 16]) -> [f32; 16] {
    let m = ours;
    let mut o = [0f32; 16];
    for i in 0..3 {
        for j in 0..3 {
            o[4 * i + j] = m[4 * j + i];
        }
    }
    for j in 0..3 {
        o[12 + j] = -(m[12] * o[j] + m[13] * o[4 + j] + m[14] * o[8 + j]);
    }
    o[15] = 1.0;
    let mut e = crate::camera::mul_matrix(&o, rec);
    // the translation row comes out as rounding: the rec's eye less ours through the inverse
    for k in 12..15 {
        if e[k].abs() < 1e-3 {
            e[k] = 0.0;
        }
    }
    e
}

