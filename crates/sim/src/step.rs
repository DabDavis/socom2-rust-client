//! The SEAL's step after its move (lane S3): `func_005483D0` (OVL2 0x5483D0, PrePostTick's: SOCOM
//! 1's PostComputeNextPosition) for the player -- the delayed probes' nearest hits gathered and the
//! passable ones dropped, the step slid along each wall and pushed back out of the deepest, the
//! push `m_1350` run off each wall, then the probe ahead from the node at the step height by the
//! step plus a reach (the stand's, the crouch's, the prone's, the fire point's) and from each hit
//! back along the step: a solid wall stops the step (and the turn, prone or crouched). The step
//! taken onto the node (`m_gunner_pos`), unless the special animset holds blend 1.
//!
//! **Inputs** ([`StepIn`]): the state PostPreTick left (the record's `c` line: the step `m_f44`, the
//! node's place, the turn `m_23c`, the blend tests, `m_1340`, `m_1350`, the fire point) and the
//! delayed probes' sets with their hits -- the rays are PostPreTick's (its 31 probes off the posed
//! skeleton: not written here, taken from the record), their hits this side's ([`crate::collide`]).
//!
//! **Not written** (refused, [`StepIn::refused`] says which): a ladder's step (func_00587F50/F10/
//! 588030), an AI's (the alert stamp), the special animset's blend-1 hold (the step not taken),
//! the AI map's repel (`m_do_aimap_collide`: the player's is not traced). The wall holds the step
//! keeps (`m_1090` via func_005B0D30/005B3890, `m_2bc`) change nothing of this frame's step and are
//! not kept. The height (`func_0059AFD0`: the altitude) is the record's `m_alt`.

use crate::collide::{Collide, Hit, Set};
use crate::material::Materials;
use crate::record::ib;

/// `CharacterDynamics::Load`'s values the step reads (dynamics.rdr).
#[derive(Clone, Copy, Debug)]
pub struct Dyn {
    /// `cosf(DEG2RAD * max_slope)`.
    pub max_slope_cos: f32,
    pub step_height: f32,
    pub gravity: f32,
}

/// dynamics.rdr's `max_slope`, `step_height`, `gravity`; `None` without the tags (the constructor's
/// values are not known here).
pub fn dynamics(files: &mut gamez::files::Files) -> Option<Dyn> {
    let r = gamez::chars::read_rdr(files, b"dynamics.rdr")?;
    let mut v = [0f32];
    let mut f = |t: &[u8]| gamez::rdr::find_real(&r, t, &mut v).then_some(v[0]);
    let slope = f(b"max_slope")?;
    Some(Dyn {
        max_slope_cos: (0.017453292f32 * slope).cos(),
        step_height: f(b"step_height")?,
        gravity: f(b"gravity")?,
    })
}

type P = [f32; 3];

fn dot(a: &P, b: &P) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn add(a: &P, b: &P) -> P {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: &P, b: &P) -> P {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn scale(a: &P, s: f32) -> P {
    [a[0] * s, a[1] * s, a[2] * s]
}
/// `CPnt3D::Normalize`.
fn normalize(a: &mut P) -> f32 {
    let len = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    if len != 0.0 {
        let inv = 1.0 / len;
        a[0] *= inv;
        a[1] *= inv;
        a[2] *= inv;
    }
    len
}
/// `CPnt3D::Interp(b, t)`: a * (1 - t) + b * t (the ends exact).
fn interp(a: &P, b: &P, t: f32) -> P {
    if t == 0.0 {
        return *a;
    }
    if t == 1.0 {
        return *b;
    }
    add(&scale(a, 1.0 - t), &scale(b, t))
}

/// `PassThrough`: a wall no steeper than the slope limit, or of a volumetric or liquid material.
pub fn pass_through(h: &Hit, d: &Dyn, m: &Materials) -> bool {
    if !(h.norm[1] <= d.max_slope_cos) {
        return true;
    }
    let mat = m.ex(m.of_poly(h.material()));
    mat.volumetric || mat.liquid
}

/// What the step reads.
#[derive(Clone, Debug)]
pub struct StepIn {
    /// The node's place (its matrix's row 3).
    pub node_pos: P,
    pub f44: P,
    pub m_23c: f32,
    /// `m_state` (0 stand, 1 crouch, 2 prone).
    pub st: i32,
    /// The record's `ib` blend bits.
    pub ib: u32,
    pub animset_44d410: bool,
    pub m_1340: f32,
    pub m_1350: P,
    pub firepos: P,
    pub bit_21c_2: bool,
    pub quat: [f32; 4],
    pub next_quat: [f32; 4],
    /// `m_1060_bit11`: the step skipped.
    pub skip: bool,
    /// The SEAL's delayed sets, `m_ef4` on, `m_ef8` of them, with their hits.
    pub probes: Vec<Set>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StepOut {
    pub f44: P,
    pub next_quat: [f32; 4],
    pub m_1350: P,
    pub m_1340: f32,
    /// `m_gunner_pos`'s x and z (its y is the altitude's).
    pub gunner_xz: Option<[f32; 2]>,
    /// The forward probes asked (this side's collision).
    pub probes_ahead: usize,
}

impl StepIn {
    /// Why this side cannot take the step, if it cannot.
    pub fn refused(&self) -> Option<&'static str> {
        if self.ib & (ib::F587F50 | ib::F587F10 | ib::F588030) != 0 {
            return Some("a ladder's step");
        }
        if self.animset_44d410 && self.ib & ib::B1 != 0 {
            return Some("the special animset's blend-1 hold");
        }
        None
    }
}

/// `func_005483D0` for the player, up to the step taken onto the node.
pub fn step(i: &StepIn, d: &Dyn, m: &Materials, col: &mut Collide, vu0: &mut crate::body::Vu0) -> StepOut {
    let mut o = StepOut {
        f44: i.f44,
        next_quat: i.next_quat,
        m_1350: i.m_1350,
        m_1340: i.m_1340,
        gunner_xz: None,
        probes_ahead: 0,
    };
    if i.skip {
        return o;
    }
    let pass = |h: &Hit| pass_through(h, d, m);
    if !i.probes.is_empty() {
        // the nearest hit of each set that has any (GetNearestIntersect for more than one), 64 at most
        let mut hits: Vec<(usize, &Hit)> = vec![];
        for (k, s) in i.probes.iter().enumerate() {
            if hits.len() >= 64 {
                break;
            }
            if !s.hits.is_empty() {
                let h = if s.hits.len() > 1 { s.nearest().unwrap() } else { &s.hits[0] };
                hits.push((k, h));
            }
        }
        let mut n = hits.len();
        for k in (0..n).rev() {
            if pass(hits[k].1) {
                if k != n - 1 {
                    hits[k] = hits[n - 1];
                }
                n -= 1;
            }
        }
        hits.truncate(n);
        let moved = dot(&o.f44, &o.f44) > 0.00002;
        let turning = i.m_23c.abs() > 0.000001;
        let saved = o.f44;
        let mut push = [0f32; 3];
        let mut deepest = 0f32;
        let strafe = i.ib & (ib::PRONE_R_STRAFE | ib::PRONE_L_STRAFE) != 0;
        let prone = i.ib & (ib::B26 | ib::B27 | ib::B28) != 0 || strafe || i.st == 2;
        let mut wall = [0f32; 3];
        let _ = moved;
        if n > 0 {
            let mut step = o.f44;
            for &(k, h) in &hits {
                let mut nrm = h.norm;
                if nrm[1] < d.max_slope_cos {
                    nrm[1] = 0.0;
                }
                normalize(&mut nrm);
                // SlideAlong
                let dd = dot(&nrm, &step);
                let s = scale(&nrm, dd);
                push = add(&push, &s);
                step = sub(&step, &s);
                // the player's deepest wall
                let tip = i.probes[k].tip;
                let depth = dot(&sub(&tip, &h.pos), &nrm);
                if !(depth.abs() <= deepest) {
                    deepest = depth.abs();
                    wall = nrm;
                }
                let kk = dot(&o.m_1350, &nrm);
                if kk < 0.0 {
                    o.m_1350 = sub(&o.m_1350, &scale(&nrm, kk));
                }
            }
            o.f44 = step;
            if !(deepest <= 1.0) {
                if prone || n > 2 {
                    o.next_quat = i.quat;
                    o.f44 = [0.0; 3];
                } else {
                    deepest -= 1.0;
                    o.f44 = add(&o.f44, &scale(&wall, deepest));
                }
            }
            let mut dir = o.f44;
            let mut blocked = false;
            if i.m_1340 == 0.0 {
                let len = (dir[0] * dir[0] + dir[2] * dir[2]).sqrt();
                if prone && turning {
                    o.next_quat = i.quat;
                    o.f44 = [0.0; 3];
                } else if !(len <= 0.000001) {
                    normalize(&mut dir);
                    let reach = if prone {
                        11.460001
                    } else {
                        let mut reach = if i.st == 1 { 10.5f32 } else { 5.25 };
                        let (mut ax, mut az) = (i.firepos[0], i.firepos[2]);
                        let mut al = (ax * ax + az * az).sqrt();
                        if al != 0.0 {
                            let inv = 1.0 / al;
                            ax *= inv;
                            az *= inv;
                        }
                        al *= dir[0] * ax + dir[2] * az;
                        if reach < al {
                            reach = al;
                        }
                        reach
                    };
                    let dir = scale(&dir, reach + len);
                    let mut from = i.node_pos;
                    let mut end = add(&from, &dir);
                    from[1] += d.step_height;
                    end[1] += d.step_height;
                    let mut ray = Set { word0: 0, tail: from, tip: end, buf: 256, mask: u32::MAX, ignore: None, hits: vec![] };
                    col.intersect(vu0, &mut ray, std::ptr::null());
                    o.probes_ahead += 1;
                    if let Some(h) = ray.nearest()
                        && !pass(h)
                    {
                        if turning && (prone || (i.st == 1 && !i.bit_21c_2)) {
                            o.next_quat = i.quat;
                        }
                        blocked = true;
                        o.f44 = [0.0; 3];
                    }
                    if !blocked {
                        for &(k, h) in &hits {
                            if blocked {
                                break;
                            }
                            let from = interp(&h.pos, &i.probes[k].tail, 0.1);
                            let mut end = o.f44;
                            if end[0] * end[0] + end[2] * end[2] < 4.0 {
                                end = scale(&end, 2.0 / (end[0] * end[0] + end[1] * end[1] + end[2] * end[2]).sqrt());
                            }
                            let end = add(&end, &from);
                            let mut ray = Set { word0: 0, tail: from, tip: end, buf: 256, mask: u32::MAX, ignore: None, hits: vec![] };
                            col.intersect(vu0, &mut ray, std::ptr::null());
                            o.probes_ahead += 1;
                            if let Some(h) = ray.nearest()
                                && !pass(h)
                            {
                                if turning && (prone || i.st == 1) {
                                    o.next_quat = i.quat;
                                }
                                blocked = true;
                                o.f44 = [0.0; 3];
                            }
                        }
                    }
                }
            }
        }
        if i.animset_44d410 {
            o.f44 = saved;
        }
    }
    if !i.animset_44d410 || i.ib & ib::B1 == 0 {
        if !(o.f44[1] < 0.0) && o.f44[1] < 0.01 {
            o.m_1340 = 0.0;
        }
        o.gunner_xz = Some([i.node_pos[0] + o.f44[0], i.node_pos[2] + o.f44[2]]);
    }
    o
}

/// The step replayed over a record (`record::parse_with_di`): each frame whose PrePostTick ran
/// (`m_f40` on the `c` line), the `c` line's state and the frame's batch (its `[di] B` lines after
/// `c`) asked of this side's collision, the player's sets taken (`m_ef4`, `m_ef8`); against the `d`
/// line's `m_f44`, `m_1350`, `m_gunner_pos` x and z.
#[derive(Debug, Default)]
pub struct Report {
    pub frames: usize,
    pub ran: usize,
    pub with_hits: usize,
    pub probes_ahead: usize,
    /// the frame's batch: sets whose hits agree with the record's, and those that do not
    pub batch_same: usize,
    pub batch_diff: usize,
    pub f44_same: usize,
    pub gunner_same: usize,
    /// frames the step changed (`m_f44` at `d` not the `c` line's): the walls met
    pub changed: usize,
    pub changed_same: usize,
    pub first_diff: Option<(usize, String)>,
    pub refused: std::collections::BTreeMap<&'static str, usize>,
}

fn bits(p: &[f32]) -> Vec<u32> {
    p.iter().map(|x| x.to_bits()).collect()
}

pub fn run(
    rec: &crate::record::Record,
    d: &Dyn,
    m: &Materials,
    col: &mut Collide,
    vu0: &mut crate::body::Vu0,
    hits_from_record: bool,
) -> Report {
    let mut r = Report::default();
    for f in &rec.frames {
        let (Some(c), Some(dl)) = (&f.phases[2], &f.phases[3]) else { continue };
        r.frames += 1;
        let (Some(pp), Some(pq), Some(ibits), Some(mv), Some(quad), Some(dpp), Some(dmv)) =
            (&c.pp, &c.pq, c.ib, &c.mv, &c.quad, &dl.pp, &dl.mv)
        else {
            *r.refused.entry("a record without the S3 groups").or_default() += 1;
            continue;
        };
        if !pp.f40 {
            continue;
        }
        r.ran += 1;
        // the frame's batch after PostPreTick: every set, the player's picked out
        let lines: Vec<crate::collide::DiLine> = f
            .di
            .iter()
            .filter(|(seen, _)| *seen == 3)
            .filter_map(|(_, l)| crate::collide::parse_di(l, false))
            .filter(|x| x.kind == b'B')
            .collect();
        let mut sets: Vec<Set> = lines.iter().map(|x| x.set.clone()).collect();
        if !hits_from_record {
            let ign: Vec<*const gamez::node::Node> = sets.iter().map(|_| std::ptr::null()).collect();
            col.batch(vu0, &mut sets, &ign);
        }
        for (s, x) in sets.iter_mut().zip(&lines) {
            let same = s.hits.len() == x.hits.len()
                && s.hits.iter().zip(&x.hits).all(|(a, b)| bits(&a.pos) == bits(&b.pos) && a.flags == b.flags);
            if hits_from_record {
                s.hits = x.hits.clone();
            } else if same {
                r.batch_same += 1;
            } else {
                r.batch_diff += 1;
            }
        }
        let probes: Vec<Set> = sets
            .into_iter()
            .filter(|s| s.ty() == 2 && s.ignore.as_deref() == Some(b"player".as_slice()))
            .collect();
        let want = if pp.ef4 < 0 { 0 } else { pp.ef8 as usize };
        if probes.len() != want {
            *r.refused.entry("the player's sets not the record's count (m_ef8)").or_default() += 1;
            continue;
        }
        if probes.iter().any(|s| !s.hits.is_empty()) {
            r.with_hits += 1;
        }
        let i = StepIn {
            node_pos: c.pos,
            f44: mv.f44,
            m_23c: c.sthr[0],
            st: c.st,
            ib: ibits,
            animset_44d410: pp.animset_44d410,
            m_1340: pp.m_1340,
            m_1350: mv.m_1350,
            firepos: pq.firepos,
            bit_21c_2: pq.bit_21c_2,
            quat: c.quat,
            next_quat: mv.next_quat,
            skip: quad.skip_move,
            probes,
        };
        if let Some(why) = i.refused() {
            *r.refused.entry(why).or_default() += 1;
            continue;
        }
        let o = step(&i, d, m, col, vu0);
        r.probes_ahead += o.probes_ahead;
        let f44_ok = bits(&o.f44) == bits(&dmv.f44);
        let gunner_ok = o.gunner_xz.is_some_and(|g| bits(&g) == bits(&[dpp.gunner_pos[0], dpp.gunner_pos[2]]));
        let changed = bits(&mv.f44) != bits(&dmv.f44);
        r.f44_same += f44_ok as usize;
        r.gunner_same += gunner_ok as usize;
        if changed {
            r.changed += 1;
            r.changed_same += (f44_ok && gunner_ok) as usize;
        }
        if (!f44_ok || !gunner_ok) && r.first_diff.is_none() {
            r.first_diff = Some((
                f.n,
                format!(
                    "f44 {:?} -> here {:?}, port {:?}; gunner here {:?} port {:?}; st {} ib {:x} sets {} hits {}",
                    mv.f44,
                    o.f44,
                    dmv.f44,
                    o.gunner_xz,
                    dpp.gunner_pos,
                    c.st,
                    ibits,
                    i.probes.len(),
                    i.probes.iter().filter(|s| !s.hits.is_empty()).count()
                ),
            ));
        }
    }
    r
}
