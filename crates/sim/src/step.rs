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
    /// `m_groundTouchDistance` (theCharacterDynamics + 0x14: func_0059AD30's air height).
    pub ground_touch: f32,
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
        ground_touch: f(b"ground_touch_distance")?,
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
    /// (lane n4) `seal->IsPlayer()`: the deepest wall's push taken (a remote SEAL's controller says false).
    pub is_player: bool,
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
        let ladder = i.ib & (ib::F587F50 | ib::F587F10 | ib::F588030) != 0;
        let _ = moved;
        if n > 0 {
            let mut step = o.f44;
            for &(k, h) in &hits {
                let mut nrm = h.norm;
                if nrm[1] < d.max_slope_cos {
                    nrm[1] = 0.0;
                }
                normalize(&mut nrm);
                if ladder {
                    // (lane pplayer2) func_00587F50 / func_00587F10 / func_00588030's blends (the
                    // landings, the ladder): the step pushed out by the probe's depth past the hit
                    // along the normal, not slid along it
                    let dd = dot(&sub(&i.probes[k].tip, &h.pos), &nrm);
                    if dd < 0.0 {
                        step = add(&step, &scale(&nrm, -dd));
                    }
                } else {
                    // SlideAlong
                    let dd = dot(&nrm, &step);
                    let s = scale(&nrm, dd);
                    push = add(&push, &s);
                    step = sub(&step, &s);
                }
                // the player's deepest wall (`if (seal->IsPlayer())`)
                if i.is_player {
                    let tip = i.probes[k].tip;
                    let depth = dot(&sub(&tip, &h.pos), &nrm);
                    if !(depth.abs() <= deepest) {
                        deepest = depth.abs();
                        wall = nrm;
                    }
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
                    let mut ray = Set {
                        word0: 0,
                        tail: from,
                        tip: end,
                        buf: 256,
                        mask: u32::MAX,
                        ignore: None,
                        hits: vec![],
                    };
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
                            let mut ray = Set {
                                word0: 0,
                                tail: from,
                                tip: end,
                                buf: 256,
                                mask: u32::MAX,
                                ignore: None,
                                hits: vec![],
                            };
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
        let (Some(c), Some(dl)) = (&f.phases[2], &f.phases[3]) else {
            continue;
        };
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
        let lines: Vec<crate::collide::DiLine> =
            f.di.iter()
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
                && s.hits
                    .iter()
                    .zip(&x.hits)
                    .all(|(a, b)| bits(&a.pos) == bits(&b.pos) && a.flags == b.flags);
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
            is_player: true,
        };
        if let Some(why) = i.refused() {
            *r.refused.entry(why).or_default() += 1;
            continue;
        }
        let o = step(&i, d, m, col, vu0);
        r.probes_ahead += o.probes_ahead;
        let f44_ok = bits(&o.f44) == bits(&dmv.f44);
        let gunner_ok = o
            .gunner_xz
            .is_some_and(|g| bits(&g) == bits(&[dpp.gunner_pos[0], dpp.gunner_pos[2]]));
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

/// What ComputeNextPosition reads after its step is made (`m_f44 = m_next_velw * dT`).
#[derive(Clone, Debug)]
pub struct CnpIn {
    pub pos: P,
    pub f44: P,
    pub dt: f32,
    pub st: i32,
    pub ib: u32,
    pub airborne: bool,
    pub m_1340: f32,
    pub m_1350: P,
    /// `m_2e0` (the frame's time the push's run-down scales by).
    pub m_2e0: f32,
    /// `m_last_altitude`: its polygon's flag word (0: none), its normal.
    pub alt_flags: u32,
    pub alt_pos: P,
    pub alt_norm: P,
    /// `m_1100` (the ground hit held: `None` when its node is clear).
    pub hit_1100: Option<(P, P)>,
    /// `m_1120`'s node set.
    pub hit_1120: bool,
    /// (lane n50) `m_1120`'s point and normal where this side keeps them (live play); `None` with `hit_1120` set: a
    /// record's word alone, refused.
    pub hit_1120_at: Option<(P, P)>,
    pub animset_44d410: bool,
    /// `m_velW` and `m_1344` (the slide's ground normal) as the frame began.
    pub vel_w: P,
    pub m_1344: P,
    /// The player's wall step: its ray's hits (the record's GetIntersects between `a` and `b`: the
    /// ray is func_0054E8F0's, off the item's box -- this side's hits over it), `None` when the
    /// ray was not asked; the weapon's points and sequence (`ws`), `m_curr_firepos`.
    pub wall_ray: Option<Vec<Hit>>,
    pub wall_tail: P,
    /// The top blend's flags.
    pub top_flags: u32,
    pub ws: Option<crate::record::Ws>,
    pub firepos: P,
    /// (lane n6) An online game's CollidePlayers (`theNetwork.m_9`: ComputeNextPosition calls func_0054F7E0 itself,
    /// after HandleSliding and before the m_1100 push; offline it is body_collide_tick's, after every SEAL's
    /// ComputeNextPosition -- the caller's split). None: offline.
    pub online: Option<Online>,
}

/// (lane n6) What ComputeNextPosition's func_0054F7E0 reads in an online game: the SEAL (its motion and `m_1350` are
/// the step's as it stands at the call) and its target list as it stood, with two AIs' share of their radii.
#[derive(Clone, Debug)]
pub struct Online {
    pub me: crate::players::Me,
    pub targets: Vec<crate::players::Target>,
    pub meet: f32,
}

/// `CZSealBody::SealGetAltitude` (seal_env.cpp) and `SealProcessAltitude`'s choice: every ground hit
/// under the point (`CWorld::GetAltitudes`: type 2, no characters, no node ignored), volumetric ones
/// skipped, the highest no more than `f` over the point -- else the lowest -- and none over 20 above
/// the node. A liquid's hit goes to HandleWater (its state is not kept here); the SEALs underfoot are
/// not in this world.
pub fn seal_get_altitude(
    pos: &P,
    f: f32,
    node_y: f32,
    m: &Materials,
    col: &mut Collide,
    vu0: &mut crate::body::Vu0,
) -> Result<Option<Hit>, &'static str> {
    let mut s = Set {
        word0: 2,
        tail: *pos,
        tip: *pos,
        buf: 256,
        mask: u32::MAX,
        ignore: None,
        hits: vec![],
    };
    col.altitude(vu0, &mut s, std::ptr::null());
    process_altitude(&s.hits, pos, f, node_y, m)
}

/// `SealProcessAltitude`'s choice over a set's hits (the side effects -- smoke, gas, the region --
/// change no place).
pub fn process_altitude(hits: &[Hit], pos: &P, f: f32, node_y: f32, m: &Materials) -> Result<Option<Hit>, &'static str> {
    process_altitude_skip(hits, &[], pos, f, node_y, m)
}

/// (lane n50) [`process_altitude`] with the hits on a SEAL's body it passes over (`skip`, by the hit's index; none
/// past its end): SealProcessAltitude takes a SEAL's part (`GetSeal(hit->m_node)`) as ground only when that SEAL is
/// down (m_state 2) or dead (8), and never for a player.
pub fn process_altitude_skip(hits: &[Hit], skip: &[bool], pos: &P, f: f32, node_y: f32, m: &Materials) -> Result<Option<Hit>, &'static str> {
    let top = pos[1] + f;
    let mut best: Option<&Hit> = None;
    let mut lowest: Option<&Hit> = None;
    for (i, h) in hits.iter().enumerate() {
        if skip.get(i).copied().unwrap_or(false) {
            continue;
        }
        let mat = m.ex(m.of_poly(h.material()));
        // a volumetric hit's smoke and gas, a liquid's water (HandleWater: m_inwater, the depth,
        // the ripples) are kept by the game apart: neither is a ground
        if mat.volumetric || mat.liquid {
            continue;
        }
        let y = h.pos[1];
        if y <= top && best.is_none_or(|b| !(y < b.pos[1])) {
            best = Some(h);
        }
        if lowest.is_none_or(|l| !(l.pos[1] < y)) {
            lowest = Some(h);
        }
    }
    let best = best.or(lowest);
    Ok(best.filter(|b| b.pos[1] <= 20.0 + node_y).cloned())
}

/// HandleSliding's slide (OVL2 0x54EDF0): begun (`m_1340` 0) from the velocity across the ground
/// along the slope, grown by gravity as the slope falls; the step down the slope, the ground found
/// below each of the steps from 1 to 10 by 0.1 and the step's y taken to it (its material's
/// FOOT_STEP_OFFSET over it). The slide's anim push (past a quarter of gravity) changes no step here.
fn slide(i: &CnpIn, f44: P, d: &Dyn, m: &Materials, col: &mut Collide, vu0: &mut crate::body::Vu0) -> Result<P, &'static str> {
    slide_with(i, f44, d, m, col, vu0).map(|x| x.0)
}

/// Lane S38: [`slide`] with the slide's speed `m_1340` it leaves (an AI's slide, `crate::ai`, carries it).
pub(crate) fn slide_with(i: &CnpIn, mut f44: P, d: &Dyn, m: &Materials, col: &mut Collide, vu0: &mut crate::body::Vu0) -> Result<(P, f32), &'static str> {
    let g = d.gravity;
    let mut m1340 = i.m_1340;
    if m1340 == 0.0 {
        let mut v = i.vel_w;
        v[1] = 0.0;
        let speed = normalize(&mut v);
        let n = i.m_1344;
        let mut side = [0f32; 3];
        if n[0] != 0.0 && n[2] != 0.0 {
            side[0] = 1.0;
            side[2] = -n[0] / n[2];
            normalize(&mut side);
        } else if n[0] != 0.0 {
            side[2] = 1.0;
        } else {
            side[0] = 1.0;
        }
        // sceVu0OuterProduct(c, side, n)
        let mut c = [
            side[1] * n[2] - n[1] * side[2],
            side[2] * n[0] - n[2] * side[0],
            side[0] * n[1] - n[0] * side[1],
        ];
        if !(c[1] <= 0.0) {
            c = [-c[0], -c[1], -c[2]];
        }
        m1340 = speed * dot(&v, &c);
    }
    m1340 += (1.0 - i.m_1344[1]) * (g * i.dt);
    let fall = m1340 * i.dt;
    let k = fall * i.m_1344[1];
    f44[0] = k * i.m_1344[0];
    f44[2] = k * i.m_1344[2];
    let pos = i.pos;
    let mut step = 1.0f32;
    let mut hit = None;
    while hit.is_none() && step < 10.0 {
        let p = add(&pos, &scale(&f44, step));
        let mut q = p;
        q[1] -= fall;
        hit = seal_get_altitude(&q, fall.abs(), pos[1], m, col, vu0)?;
        step += 0.1;
    }
    if let Some(h) = hit {
        let y = h.pos[1] + m.ex(m.of_poly(h.material())).foot_step_offset;
        f44[1] = y - pos[1];
    }
    Ok((f44, m1340))
}

/// `intersect2d` (int_shapes.cpp): where the vertical through `p` crosses the edge a-b in x and z.
fn intersect2d(p: &P, a: &P, b: &P) -> Option<P> {
    let e = sub(b, a);
    let dd = sub(p, a);
    let s = e[0] * dd[0] + e[2] * dd[2];
    if s < -1e-5 || s <= 0.0 {
        return None;
    }
    let d2 = sub(p, b);
    let t = -(e[0] * d2[0] + e[2] * d2[2]);
    if t < -1e-5 || t <= 0.0 {
        return None;
    }
    Some(add(a, &scale(&sub(b, a), s / (t + s))))
}

/// `IntersectStruct::GetIntersectedEdgePoints`: the hit taken into its node's frame (BuildMTW's
/// inverse), the polygon's edges the vertical through it crosses (`CDI::GetEdgeIntersects`: the
/// highest and the lowest), back to the world. `None` where BuildMTW answers none or no edge is
/// crossed.
pub fn edge_points(h: &Hit) -> Option<(P, P)> {
    let mtw = h.mtw?;
    let inv = pkt::vu0::inverse_uniform_scale(&mtw);
    let p = pkt::vu0::transform3(&inv, &h.pos);
    let n = h.points.len();
    if n < 3 {
        return None;
    }
    let pt = |k: usize| [h.points[k][0], h.points[k][1], h.points[k][2]];
    let mut pts = vec![];
    let mut prev = n - 1;
    for i in 0..n {
        if let Some(q) = intersect2d(&p, &pt(prev), &pt(i)) {
            pts.push(q);
        }
        prev = i;
    }
    let (mut hi, mut lo) = (*pts.first()?, *pts.first()?);
    for q in &pts[1..] {
        if q[1] > hi[1] {
            hi = *q;
        }
        if q[1] < lo[1] {
            lo = *q;
        }
    }
    Some((pkt::vu0::transform3(&mtw, &hi), pkt::vu0::transform3(&mtw, &lo)))
}

/// `func_0054F330`: whether a ground hit stops the SEAL (its kind `m_bits28`, 4 with no polygon;
/// kind 1 never; too steep: unless its edge drops under 4 for a SEAL not prone).
pub(crate) fn ground_stops(flags: u32, norm: &P, hit: Option<&Hit>, st: i32, d: &Dyn) -> Result<bool, &'static str> {
    let kind = if flags == 0 { 4 } else { (flags >> 28) & 7 };
    if kind == 1 {
        return Ok(false);
    }
    if norm[1] < d.max_slope_cos {
        let Some(h) = hit else {
            return Err("a ground too steep, its polygon not found");
        };
        if let Some((a, b)) = edge_points(h)
            && st != 2
            && a[1] - b[1] < 4.0
        {
            return Ok(false);
        }
        return Ok(true);
    }
    Ok(kind == 0)
}

/// ComputeNextPosition after the step is made, up to the player's wall step: the push `m_1350`
/// (airborne, held by a landing anim, 0x3DEF08 or 0x587F10), HandleSliding off a slide (the slide
/// itself refused), the ground hit's push (`func_0054A6D0` on `m_1100`, 6 a standing SEAL's step).
/// The step `m_f44` after them, or why not.
pub fn cnp_tail(i: &CnpIn, d: &Dyn, m: &Materials, col: &mut Collide, vu0: &mut crate::body::Vu0) -> Result<P, &'static str> {
    let held = i.ib & (ib::B8 | ib::B9 | ib::F588030) != 0;
    if (i.airborne || held || i.ib & (ib::EF08 | ib::F587F10) != 0) && i.m_1350 != [0.0; 3] {
        return Err("the push m_1350");
    }
    Ok(cnp_tail_push(i, d, m, col, vu0)?.f44)
}

/// [`cnp_tail`]'s answer with the push run (lane pplayer2): the step, `m_1350` after it and
/// `m_next_velw`'s x and z when the push set them.
pub struct CnpTail {
    pub f44: P,
    pub m_1350: P,
    pub next_velw_xz: Option<[f32; 2]>,
    /// (lane pplayer5) func_00549F30 / func_00549C30 cleared m_258's bit 0 (`Set258(seal, false)`:
    /// the fire or aim point behind a wall steeper than the slope limit -- the shot withheld).
    pub clear_258: bool,
    /// (lane n6) the online CollidePlayers' answer (`CnpIn::online`): m_altitude_characters, and whether it moved
    /// the motion.
    pub alt_chars: Option<bool>,
    pub collided: bool,
    /// (lane n50) func_0054A3D0 ran on m_1120: `Some((cut, let_go))` -- whether the plane cut within 1.3 (the caller
    /// then puts the weapon in state 2 and runs the controller's weapon timer out) and whether the hit is let go after
    /// (the push under 0.1, or nothing cut off).
    pub push_1120: Option<(bool, bool)>,
}

/// [`cnp_tail`] with the push `m_1350` run (seal.cpp's ComputeNextPosition, lane pplayer2): airborne,
/// held by a landing anim (8, 9, func_00588030's), 0x3DEF08 or func_00587F10 -- `m_next_velw`'s x and
/// z the push's, the step carried by it over dT; on the ground and not held, the push run down by
/// 150 a second along its own flat direction (RunDown: a component that would cross zero is zero).
pub fn cnp_tail_push(i: &CnpIn, d: &Dyn, m: &Materials, col: &mut Collide, vu0: &mut crate::body::Vu0) -> Result<CnpTail, &'static str> {
    let mut f44 = i.f44;
    let mut m_1350 = i.m_1350;
    let mut next_velw_xz = None;
    let mut clear_258 = false;
    let held = i.ib & (ib::B8 | ib::B9 | ib::F588030) != 0;
    if i.airborne || held || i.ib & (ib::EF08 | ib::F587F10) != 0 {
        next_velw_xz = Some([m_1350[0], m_1350[2]]);
        f44[0] += m_1350[0] * i.dt;
        f44[2] += m_1350[2] * i.dt;
        if !i.airborne && !held {
            let mut dd = m_1350;
            let len = (dd[0] * dd[0] + dd[2] * dd[2]).sqrt();
            if len != 0.0 {
                let inv = 1.0 / len;
                dd[0] *= inv;
                dd[2] *= inv;
            }
            let k = 150.0 * i.m_2e0;
            dd = [dd[0] * k, dd[1] * k, dd[2] * k];
            for c in [0, 2] {
                let v = m_1350[c];
                m_1350[c] = if (v > 0.0 && !(dd[c] <= v)) || (v < 0.0 && dd[c] < v) { 0.0 } else { v - dd[c] };
            }
        }
    }
    if i.ib & ib::CLIMB_OVER == 0 && !i.airborne {
        if i.alt_flags != 0 || i.alt_norm != [0.0; 3] {
            // the altitude's hit found again (the vertical through it, the hit at its point)
            let mut q = Set {
                word0: 2,
                tail: i.alt_pos,
                tip: i.alt_pos,
                buf: 256,
                mask: u32::MAX,
                ignore: None,
                hits: vec![],
            };
            col.altitude(vu0, &mut q, std::ptr::null());
            let found = q.hits.iter().find(|h| bits(&h.pos) == bits(&i.alt_pos) && h.flags == i.alt_flags);
            if ground_stops(i.alt_flags, &i.alt_norm, found, i.st, d)? {
                f44 = slide(i, f44, d, m, col, vu0)?;
            } else if i.ib & ib::EAD8 != 0 {
                return Err("the slide's anim popped");
            } else if i.m_1340 != 0.0 {
                return Err("a landing off a slide (m_1340)");
            }
        } else if i.ib & ib::EAD8 != 0 {
            return Err("the slide's anim popped");
        } else if i.m_1340 != 0.0 {
            return Err("a landing off a slide (m_1340)");
        }
    } else if i.ib & ib::CLIMB_OVER == 0 && i.ib & ib::EAD8 != 0 {
        return Err("the slide's anim popped");
    }
    // (lane n6) an online game's func_0054F7E0 (m_gunner_pos, NextPos before it, is the caller's)
    let mut alt_chars = None;
    let mut collided = false;
    if let Some(on) = &i.online {
        let mut me = on.me.clone();
        me.f44 = f44;
        me.m1350 = m_1350;
        let o = crate::players::collide_players(&me, &on.targets, on.meet)?;
        if !o.alerts.is_empty() {
            return Err("an online CollidePlayers' AI alert (func_00558440): not written");
        }
        f44 = o.f44;
        m_1350 = o.m1350;
        alt_chars = Some(o.alt_chars);
        collided = o.moved;
    }
    if let Some((hp, hn)) = i.hit_1100 {
        if i.st == 2 {
            return Err("the prone's ground push (the node's matrix)");
        }
        let p = add(&i.pos, &f44);
        let r = 6.0f32;
        let n = scale(&hn, -r);
        let mut q = add(&p, &n);
        q[1] = p[1];
        // LineIntersectPlane(PlaneConstant(n, hit), n, p, q)
        let dc = -(hn[0] * hp[0] + hn[1] * hp[1] + hn[2] * hp[2]);
        let t =
            (-dc - (hn[0] * p[0] + hn[1] * p[1] + hn[2] * p[2])) / (hn[0] * (q[0] - p[0]) + hn[1] * (q[1] - p[1]) + hn[2] * (q[2] - p[2]));
        if t < 1.0 {
            let push = scale(&hn, 0.7 * (r * (1.0 - t)));
            for k in [0, 2] {
                let v = push[k];
                if v >= 0.0 {
                    if f44[k] < v {
                        f44[k] = v;
                    }
                } else if v < 0.0 && f44[k] > v {
                    f44[k] = v;
                }
            }
        }
    }
    // (lane n50) func_0054A3D0 on m_1120 (seal.cpp): the push off a wall ahead -- the next place raised 5, a step of 10
    // into the hit's plane; what the plane cuts off within 1.3, 0.6 of it along the normal, PushOut into m_f44's x and z
    // (func_005B3890(seal, 1) when either moved: the wall hold m_1090 dropped -- not kept here), then the weapon put in
    // state 2 and the controller's weapon timer restarted and run out; the hit let go when the push is under 0.1 or
    // nothing is cut off. p11-dive-hf 1167: SEAL 3's hips ahead of SEAL 4 pushed it 4.7 back
    let mut push_1120 = None;
    if i.hit_1120 || i.hit_1120_at.is_some() {
        let Some((hp, hn)) = i.hit_1120_at else {
            return Err("the held wall m_1120 (func_0054A3D0): the record's word alone (no point, no normal)");
        };
        let mut p = add(&i.pos, &f44);
        p[1] += 5.0;
        let r = 10.0f32;
        let n = scale(&hn, -r);
        let mut q = add(&p, &n);
        q[1] = p[1];
        // LineIntersectPlane(PlaneConstant(n, hit), n, p, q)
        let dc = -(hn[0] * hp[0] + hn[1] * hp[1] + hn[2] * hp[2]);
        let t =
            (-dc - (hn[0] * p[0] + hn[1] * p[1] + hn[2] * p[2])) / (hn[0] * (q[0] - p[0]) + hn[1] * (q[1] - p[1]) + hn[2] * (q[2] - p[2]));
        if t < 1.3 {
            let push = scale(&hn, r * (1.3 - t) * 0.6);
            for k in [0, 2] {
                let v = push[k];
                if v >= 0.0 {
                    if f44[k] < v {
                        f44[k] = v;
                    }
                } else if v < 0.0 && f44[k] > v {
                    f44[k] = v;
                }
            }
            let small = push[0] * push[0] + push[1] * push[1] + push[2] * push[2] < 0.01;
            push_1120 = Some((true, small));
        } else {
            push_1120 = Some((false, true));
        }
    }
    // the player's step against the nearest solid wall across the item's line
    if i.m_1340 == 0.0
        && !i.animset_44d410
        && let Some(hits) = &i.wall_ray
    {
        let best = nearest_solid(hits, &i.wall_tail, m);
        // a record without the ws group (made before it was traced) cannot say the wall step's
        // gates: the step is left as it is (a wall step that moved it shows as a difference)
        if let (Some(h), Some(ws)) = (best, i.ws.as_ref()) {
            let p = add(&i.pos, &f44);
            clear_258 |= wall_step_f30(i, ws, &p, &h, &mut f44, d);
            let p = add(&i.pos, &f44);
            clear_258 |= wall_step_c30(i, ws, &p, &h, &mut f44, d);
        }
    }
    Ok(CnpTail { f44, m_1350, next_velw_xz, clear_258, alt_chars, collided, push_1120 })
}

/// GetIntersects' hits nearest the ray's tail that are no volumetric or liquid material's.
fn nearest_solid(hits: &[Hit], tail: &P, m: &Materials) -> Option<Hit> {
    let mut best: Option<&Hit> = None;
    let mut bestd = 10000000.0f32;
    for h in hits {
        let mat = m.ex(m.of_poly(h.material()));
        if !(mat.volumetric || mat.liquid) {
            let v = sub(&h.pos, tail);
            let dd = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
            if dd < bestd {
                bestd = dd;
                best = Some(h);
            }
        }
    }
    best.cloned()
}

fn close_enough(a: f32, b: f32, eps: f32) -> bool {
    let dd = a - b;
    dd >= -eps && dd <= eps
}

/// `func_00549F30`: the line from the aim to the fire point, moved to the step, cut by the wall's plane.
/// True when it cleared m_258's bit 0 (a wall steeper than the slope limit cutting the line before
/// the fire point: `Set258(seal, false)`).
fn wall_step_f30(i: &CnpIn, ws: &crate::record::Ws, pos: &P, h: &Hit, f44: &mut P, d: &Dyn) -> bool {
    if !close_enough(dot(&h.norm, &h.norm), 1.0, 0.0001) || !ws.aimpt || !ws.firept || !(ws.interp1 <= 0.0) {
        return false;
    }
    let push = h.norm[1] <= d.max_slope_cos;
    if i.top_flags & 0x40 == 0 && i.ib & ib::EF08 == 0 {
        return false;
    }
    if i.st == 5 || i.st == 4 {
        return false;
    }
    let aim = add(&ws.aimpos, pos);
    let fire = add(&i.firepos, pos);
    let mut dir = sub(&fire, &aim);
    let len = normalize(&mut dir);
    let da = sub(&aim, &h.pos);
    let df = sub(&fire, &h.pos);
    if dot(&h.norm, &da) > 0.29999998 && dot(&h.norm, &df) > 0.29999998 {
        return false;
    }
    let n = h.norm;
    let dc = -(n[0] * h.pos[0] + n[1] * h.pos[1] + n[2] * h.pos[2]);
    let t = (-dc - (n[0] * aim[0] + n[1] * aim[1] + n[2] * aim[2]))
        / (n[0] * (fire[0] - aim[0]) + n[1] * (fire[1] - aim[1]) + n[2] * (fire[2] - aim[2]));
    let lim = 1.0 + 0.29999998 / len;
    let cut = t < lim && i.ib & ib::EC58 == 0;
    if cut {
        if i.st == 2 && t < 0.0 && push {
            *f44 = [0.0; 3];
        } else {
            if i.st == 2 && ws.wep_weight < 1.0 && !push {
                return false;
            }
            if ws.wep_weight < 0.5 && i.ib & ib::EF08 == 0 {
                return false;
            }
            if push {
                let v = scale(&dir, len * (lim - t));
                let dd = dot(&v, &n);
                if dd < 0.0 {
                    *f44 = add(f44, &scale(&n, 0.85 * -dd));
                }
            } else if t < 1.0 {
                return true;
            }
        }
    }
    false
}

/// `func_00549C30`: the fire and aim points, moved to the step, pushed back out of the wall. True
/// when it cleared m_258's bit 0 (a point behind a wall steeper than the slope limit).
fn wall_step_c30(i: &CnpIn, ws: &crate::record::Ws, off: &P, h: &Hit, f44: &mut P, d: &Dyn) -> bool {
    if !close_enough(dot(&h.norm, &h.norm), 1.0, 0.0001) || !ws.aimpt || !ws.firept {
        return false;
    }
    let push = h.norm[1] <= d.max_slope_cos;
    if i.top_flags & 0x40 == 0 || i.st == 2 || i.st == 5 || i.st == 4 {
        return false;
    }
    let aim = add(&ws.aimpos, off);
    let fire = add(&i.firepos, off);
    if ws.wep_weight < 0.5 {
        return false;
    }
    let mut cleared = false;
    for p in [fire, aim] {
        let dd = dot(&sub(&p, &h.pos), &h.norm);
        if !(dd < 0.0) {
            return cleared;
        }
        if push {
            *f44 = add(f44, &scale(&h.norm, 0.85 * -dd));
        } else {
            cleared = true;
        }
    }
    cleared
}

/// The move chained (lane S3): on each frame the body ticked, the step `m_next_velw * dT` (the
/// record's velM through the next quaternion on the VU0 program) through ComputeNextPosition's tail
/// ([`cnp_tail`], against the `b` line's `m_f44`), then PrePostTick's step ([`step`], this side's
/// collision over the frame's batch) onto the node -- against the `d` line's `m_gunner_pos` x and z.
/// Tick's gate: the controllers' switch off (`sw` 0: a mission camera playing), CSealCtrl::Tick
/// answers false and the body's Tick returns before its anim step, `m_f40` clear: PrePostTick does
/// nothing (the position held).
#[derive(Debug, Default)]
pub struct ChainReport {
    pub frames: usize,
    /// frames the body's Tick returned at the controllers' switch (`m_f40` predicted clear)
    pub switch_off: usize,
    pub f40_same: usize,
    pub f40_first_diff: Option<(usize, String)>,
    pub cnp_same: usize,
    /// frames the foot was pinned through a turn (func_0054EA80: not written, the record's step taken)
    pub foot_pins: usize,
    pub cnp_first_diff: Option<(usize, String)>,
    pub pos_same: usize,
    pub pos_first_diff: Option<(usize, String)>,
    pub held_same: usize,
    /// the height: `m_gunner_pos.y = func_0059AFD0` -- `m_alt` on the plain path (not 0x3DEF08, no
    /// bit 9, not 0x57B510, no `m_fix_skel_y`); the record's `m_alt` as PostPreTick left it
    pub y_same: usize,
    pub y_other_path: usize,
    pub y_first_diff: Option<(usize, String)>,
    /// PostTick's ground answer (func_005B0420 on the player's down probe: SealProcessAltitude,
    /// func_0059AD30's ground probe func_0054A8B0 into `m_1100`, the landed SEAL's `m_alt`) against
    /// the `e` line's `m_alt` and `m_1100`
    pub alt_same: usize,
    pub alt_first_diff: Option<(usize, String)>,
    pub held_1100_same: usize,
    pub held_1100_first_diff: Option<(usize, String)>,
    pub ground_probes: usize,
    pub refused: std::collections::BTreeMap<&'static str, usize>,
    pub first_refused: Option<(usize, &'static str)>,
    /// Lane S6 ([`run_chain_posed`]): frames whose probes were this side's rays, and pinned frames
    /// whose step was this side's pin and equal to the record's.
    pub rays_mine: usize,
    pub pins_mine: usize,
}

/// `drop_hits`: the negative control -- the delayed probes' hits thrown away (the walls unmet).
pub fn run_chain(
    rec: &crate::record::Record,
    d: &Dyn,
    m: &Materials,
    col: &mut Collide,
    vu0: &mut crate::body::Vu0,
    drop_hits: bool,
) -> ChainReport {
    run_chain_vel(rec, d, m, col, vu0, drop_hits, None)
}

/// [`run_chain`] with `m_velM` given by frame (lane S4: the blend machine's, `crate::mrun`) in
/// place of the record's; a ticked frame without one is refused.
pub fn run_chain_vel(
    rec: &crate::record::Record,
    d: &Dyn,
    m: &Materials,
    col: &mut Collide,
    vu0: &mut crate::body::Vu0,
    drop_hits: bool,
    vel: Option<&std::collections::BTreeMap<usize, [f32; 3]>>,
) -> ChainReport {
    run_chain_posed(rec, d, m, col, vu0, drop_hits, vel, None)
}

/// What lane S6's pose gives the step in place of the record's: PostPreTick's rays (`crate::ppt`,
/// the player's probe sets' tails and tips, in order) and the foot pin's step (func_0054EA80 on
/// this side's parts, `crate::pose::foot_pin`), by frame.
pub struct Posed<'a> {
    pub rays: &'a std::collections::BTreeMap<usize, Vec<([f32; 3], [f32; 3])>>,
    pub pins: &'a std::collections::BTreeMap<usize, [f32; 3]>,
}

/// [`run_chain_vel`] with the probes' rays and the foot pin this side's ([`Posed`]): a frame without
/// them (the pose's start) takes the record's (`rays_mine` counts the others); a pinned frame takes
/// this side's pin.
#[allow(clippy::too_many_arguments)]
pub fn run_chain_posed(
    rec: &crate::record::Record,
    d: &Dyn,
    m: &Materials,
    col: &mut Collide,
    vu0: &mut crate::body::Vu0,
    drop_hits: bool,
    vel: Option<&std::collections::BTreeMap<usize, [f32; 3]>>,
    posed: Option<Posed>,
) -> ChainReport {
    let mut r = ChainReport::default();
    let refuse = |r: &mut ChainReport, n: usize, why: &'static str| {
        *r.refused.entry(why).or_default() += 1;
        r.first_refused.get_or_insert((n, why));
    };
    for f in &rec.frames {
        let (Some(a), Some(b), Some(c), Some(dl)) = (&f.phases[0], &f.phases[1], &f.phases[2], &f.phases[3]) else {
            continue;
        };
        let (Some(bpp), Some(cpp), Some(dpp), Some(cpq), Some(bmv), Some(cmv), Some(bq), Some(ibits), Some(sw)) =
            (&b.pp, &c.pp, &dl.pp, &c.pq, &b.mv, &c.mv, &b.quad, b.ib, b.switch)
        else {
            continue;
        };
        r.frames += 1;
        // Tick's gates before its anim step: m_doPostTick, the controller, its switch, a dead SEAL
        let ticked = b.do_post_tick == Some(true) && sw && b.st != 8;
        if !ticked && b.do_post_tick == Some(true) && !sw {
            r.switch_off += 1;
        }
        if ticked == bpp.f40 {
            r.f40_same += 1;
        } else if r.f40_first_diff.is_none() {
            r.f40_first_diff = Some((f.n, format!("ticked {ticked}, the port's m_f40 {} (st {})", bpp.f40, b.st)));
        }
        if !bpp.f40 {
            // PrePostTick did nothing: the place held
            if bits(&dpp.gunner_pos) == bits(&a.pp.as_ref().map_or([0.0; 3], |p| p.gunner_pos)) {
                r.held_same += 1;
            }
            continue;
        }
        if bq.skip_move {
            refuse(&mut r, f.n, "ComputeNextPosition skipped (m_1060_bit11)");
            continue;
        }
        let vel_m = match vel {
            None => b.vel_m,
            Some(v) => match v.get(&f.n) {
                Some(x) => *x,
                None => {
                    refuse(&mut r, f.n, "no velM from the machine (a frame it refused)");
                    continue;
                }
            },
        };
        let Some(nv) = vu0.apply(&crate::body::Quat(bmv.next_quat), vel_m) else {
            refuse(&mut r, f.n, "the VU0 program did not run");
            continue;
        };
        if bits(&nv) != bits(&bmv.next_velw) {
            refuse(&mut r, f.n, "m_next_velw not the record's (a fudge, a hold, the push)");
            continue;
        }
        let f44 = nv.map(|x| x * f.dt);
        let Some(apq) = &a.pq else { continue };
        let ci = CnpIn {
            pos: a.pos,
            f44,
            dt: f.dt,
            st: b.st,
            ib: ibits,
            airborne: apq.airborne,
            m_1340: a.pp.as_ref().map_or(0.0, |p| p.m_1340),
            m_1350: a.mv.as_ref().map_or([0.0; 3], |v| v.m_1350),
            m_2e0: bmv.m_2e0,
            alt_flags: apq.alt_flags,
            alt_pos: a.alt_pos,
            alt_norm: a.alt_norm,
            hit_1100: a.pp.as_ref().filter(|p| p.held[0]).map(|_| (apq.m_1100_pos, apq.m_1100_norm)),
            hit_1120: a.pp.as_ref().is_some_and(|p| p.held[1]),
            hit_1120_at: None,
            animset_44d410: bpp.animset_44d410,
            vel_w: a.vel_w,
            m_1344: apq.m_1344,
            wall_ray: None,
            wall_tail: [0.0; 3],
            top_flags: b.top.as_ref().map_or(0, |t| t.flags),
            ws: b.ws.clone(),
            firepos: b.pq.as_ref().map_or([0.0; 3], |q| q.firepos),
            online: None,
        };
        let mut ci = ci;
        // the wall step's ray: the I line ComputeNextPosition asked (after the a line), its hits ours
        if let Some(x) =
            f.di.iter()
                .filter(|(seen, _)| *seen == 1)
                .filter_map(|(_, l)| crate::collide::parse_di(l, false))
                .find(|x| x.kind == b'I')
        {
            let mut s = x.set.clone();
            col.intersect(vu0, &mut s, std::ptr::null());
            ci.wall_tail = s.tail;
            ci.wall_ray = Some(s.hits);
        }
        let f44 = match cnp_tail(&ci, d, m, col, vu0) {
            Ok(v) => v,
            Err(why) => {
                refuse(&mut r, f.n, why);
                continue;
            }
        };
        // func_0054EA80, the foot pinned through a turn in place (m_animate_footsteps, a looping top
        // blend, m_is_turning, standing, no weapon drawn): the step made what keeps the foot's spot
        // (PartInSpace off the posed skeleton: not written). Its gate's other terms are not traced:
        // a frame whose step differs on that gate's visible terms is counted as the pin, and the
        // record's step taken on
        let pin_gate = match &b.ws {
            // the gate itself (m_lfoot and m_rfoot are a SEAL's own)
            Some(w) => {
                w.animate_footsteps
                    && b.top.as_ref().is_some_and(|t| t.flags & 0x40 != 0)
                    && w.is_turning
                    && b.st == 0
                    && w.weapon_id == 0
                    && w.wep_linear_weight == 0.0
            }
            None => b.st == 0 && b.top.as_ref().is_some_and(|t| t.flags & 0x40 != 0) && b.sthr[0] != 0.0,
        };
        let mine = posed.as_ref().and_then(|p| p.pins.get(&f.n));
        let f44 = if let Some(pin) = mine {
            // this side's pin (its gate opened on this side's machine): compared with the record's
            if bits(pin) == bits(&bmv.f44) {
                r.cnp_same += 1;
                r.pins_mine += 1;
            } else if r.cnp_first_diff.is_none() {
                r.cnp_first_diff = Some((f.n, format!("the foot pin's f44 {pin:?}, the port's {:?}", bmv.f44)));
            }
            *pin
        } else if bits(&f44) == bits(&bmv.f44) {
            r.cnp_same += 1;
            f44
        } else if pin_gate {
            r.foot_pins += 1;
            bmv.f44
        } else {
            if r.cnp_first_diff.is_none() {
                r.cnp_first_diff = Some((
                    f.n,
                    format!("f44 {f44:?}, the port's {:?} (vu {:?})", bmv.f44, nv.map(|x| x * f.dt)),
                ));
            }
            f44
        };
        // PostPreTick may halt the step (m_f44 zeroed): its c line's f44 taken when it differs
        let f44 = if bits(&cmv.f44) != bits(&bmv.f44) { cmv.f44 } else { f44 };
        let lines: Vec<crate::collide::DiLine> =
            f.di.iter()
                .filter(|(seen, _)| *seen == 3)
                .filter_map(|(_, l)| crate::collide::parse_di(l, false))
                .filter(|x| x.kind == b'B')
                .collect();
        let mut sets: Vec<Set> = lines.iter().map(|x| x.set.clone()).collect();
        // the player's probe sets' rays this side's (the other SEALs' sets the record's; a frame
        // the pose did not run -- the record's first, its start -- the record's)
        if let Some(p) = &posed
            && let Some(mine) = p.rays.get(&f.n)
        {
            let idx: Vec<usize> = (0..sets.len())
                .filter(|&k| sets[k].ty() == 2 && sets[k].ignore.as_deref() == Some(b"player".as_slice()))
                .collect();
            if idx.len() != mine.len() {
                refuse(&mut r, f.n, "this side's PostPreTick rays differ in number from the record's sets");
                continue;
            }
            for (&k, (tail, tip)) in idx.iter().zip(mine) {
                sets[k].tail = *tail;
                sets[k].tip = *tip;
            }
            r.rays_mine += 1;
        }
        let ign: Vec<*const gamez::node::Node> = sets.iter().map(|_| std::ptr::null()).collect();
        col.batch(vu0, &mut sets, &ign);
        if drop_hits {
            sets.iter_mut().for_each(|s| s.hits.clear());
        }
        let probes: Vec<Set> = sets
            .into_iter()
            .filter(|s| s.ty() == 2 && s.ignore.as_deref() == Some(b"player".as_slice()))
            .collect();
        let i = StepIn {
            node_pos: c.pos,
            f44,
            m_23c: c.sthr[0],
            st: c.st,
            ib: c.ib.unwrap_or(ibits),
            animset_44d410: cpp.animset_44d410,
            m_1340: cpp.m_1340,
            m_1350: cmv.m_1350,
            firepos: cpq.firepos,
            bit_21c_2: cpq.bit_21c_2,
            quat: c.quat,
            next_quat: cmv.next_quat,
            skip: false,
            probes,
            is_player: true,
        };
        if let Some(why) = i.refused() {
            refuse(&mut r, f.n, why);
            continue;
        }
        let o = step(&i, d, m, col, vu0);
        let plain = i.ib & (ib::EF08 | ib::F57B510) == 0 && !cpp.bit9 && !cpp.fix_skel_y;
        if !plain {
            r.y_other_path += 1;
        } else if dpp.gunner_pos[1].to_bits() == cpp.alt.to_bits() {
            r.y_same += 1;
        } else if r.y_first_diff.is_none() {
            r.y_first_diff = Some((f.n, format!("m_alt {}, the port's y {}", cpp.alt, dpp.gunner_pos[1])));
        }
        // PostTick's ground answer
        let (Some(e), Some(dpq)) = (&f.phases[4], &dl.pq) else { continue };
        let (Some(epp), Some(epq)) = (&e.pp, &e.pq) else { continue };
        // the down probes' batch runs after PrePostTick (its [di] B lines after the d line)
        let dlines: Vec<crate::collide::DiLine> =
            f.di.iter()
                .filter(|(seen, _)| *seen == 4)
                .filter_map(|(_, l)| crate::collide::parse_di(l, false))
                .filter(|x| x.kind == b'B')
                .collect();
        let mut dsets: Vec<Set> = dlines.iter().map(|x| x.set.clone()).collect();
        let dign: Vec<*const gamez::node::Node> = dsets.iter().map(|_| std::ptr::null()).collect();
        col.batch(vu0, &mut dsets, &dign);
        let down: Vec<&Set> = dsets
            .iter()
            .filter(|s| s.ty() == 1 && s.ignore.as_deref() == Some(b"player".as_slice()))
            .collect();
        match ground_answer(down.first().copied(), dl, dpp, dpq, &i.ib, d, m, col, vu0) {
            Err(why) => refuse(&mut r, f.n, why),
            Ok((alt, h1100)) => {
                if alt.to_bits() == epp.alt.to_bits() {
                    r.alt_same += 1;
                } else if r.alt_first_diff.is_none() {
                    r.alt_first_diff = Some((f.n, format!("m_alt {alt}, the port's {}", epp.alt)));
                }
                r.ground_probes += h1100.1 as usize;
                let ok = match h1100.0 {
                    None => !epp.held[0],
                    Some((p, n)) => epp.held[0] && bits(&p) == bits(&epq.m_1100_pos) && bits(&n) == bits(&epq.m_1100_norm),
                };
                if ok {
                    r.held_1100_same += 1;
                } else if r.held_1100_first_diff.is_none() {
                    r.held_1100_first_diff = Some((
                        f.n,
                        format!(
                            "m_1100 {:?}, the port's {} {:?} {:?}",
                            h1100.0, epp.held[0], epq.m_1100_pos, epq.m_1100_norm
                        ),
                    ));
                }
            }
        }
        if o.gunner_xz
            .is_some_and(|g| bits(&g) == bits(&[dpp.gunner_pos[0], dpp.gunner_pos[2]]))
        {
            r.pos_same += 1;
        } else if r.pos_first_diff.is_none() {
            r.pos_first_diff = Some((
                f.n,
                format!(
                    "gunner {:?}, the port's {:?} (f44 {:?} -> {:?})",
                    o.gunner_xz, dpp.gunner_pos, f44, o.f44
                ),
            ));
        }
    }
    r
}

/// PostTick's ground answer (`func_005B0420`) for the plain walk: the down probe's hit chosen
/// (SealProcessAltitude at its tail, 1 over), `func_0059AD30` over it -- off the ground (`m_alt`
/// under the hit by the touch distance) airborne, else the ground probe (`func_0054A8B0`) when the
/// ground rises more than 5 (3 prone) -- and a landed SEAL's `m_alt` the hit's height and its
/// material's FOOT_STEP_OFFSET (`m_1100` let go unless prone). The `m_alt` and `m_1100` after it, and
/// whether the ground probe was asked.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn ground_answer(
    down: Option<&Set>,
    dl: &crate::record::Phase,
    dpp: &crate::record::Pp,
    dpq: &crate::record::Pq,
    ibits: &u32,
    d: &Dyn,
    m: &Materials,
    col: &mut Collide,
    vu0: &mut crate::body::Vu0,
) -> Result<(f32, (Option<(P, P)>, bool)), &'static str> {
    let mut alt = dpp.alt;
    let mut h1100 = dpp.held[0].then_some((dpq.m_1100_pos, dpq.m_1100_norm));
    if dl.quad.as_ref().is_some_and(|q| q.skip_move) {
        return Err("the ground answer skipped (m_1060_bit11)");
    }
    let Some(down) = down else {
        return Err("no down probe (m_down_di)");
    };
    let node_y = dpp.gunner_pos[1];
    // no ground found (the probe's region mask -- its last ground polygon's region word -- can leave
    // every node out): m_alt and m_1100 kept (the lost ground's alert is an AI's)
    let Some(hit) = process_altitude(&down.hits, &down.tail, 1.0, node_y, m)? else {
        return Ok((alt, (h1100, false)));
    };
    if ibits & ib::EF08 != 0 || dpp.bit9 {
        return Err("the fall's landing (0x3DEF08, bit 9)");
    }
    let landed = dpq.landed;
    let mut probed = false;
    if !dpq.airborne {
        let pos = hit.pos;
        if !(alt < pos[1] + d.ground_touch) {
            return Err("off the ground (airborne)");
        } else if ibits & ib::F57B510 == 0 {
            let dd = if dl.st == 2 { 3.0 } else { 5.0 };
            if !(alt <= pos[1] + dd) {
                // func_0054A8B0: from 2.5 under the SEAL along its step flat (five long when all but
                // none), 1.5 of it back
                probed = true;
                let mut from = dl.pos;
                from[1] -= 2.5;
                let mut dir = dl.mv.as_ref().ok_or("no step")?.f44;
                dir[1] = 0.0;
                if dir[0] * dir[0] + dir[2] * dir[2] < 0.099999994 {
                    normalize(&mut dir);
                    dir = scale(&dir, 5.0);
                }
                from = add(&from, &dir);
                let dir = scale(&dir, -1.5);
                let to = add(&from, &dir);
                let mut ray = Set {
                    word0: 0,
                    tail: from,
                    tip: to,
                    buf: 256,
                    mask: u32::MAX,
                    ignore: None,
                    hits: vec![],
                };
                col.intersect(vu0, &mut ray, std::ptr::null());
                if let Some(h) = ray.nearest() {
                    h1100 = Some((h.pos, h.norm));
                }
            }
        }
    } else {
        return Err("airborne");
    }
    if landed {
        alt = hit.pos[1] + m.ex(m.of_poly(hit.material())).foot_step_offset;
        if dl.st != 2 {
            h1100 = None;
        }
    }
    Ok((alt, (h1100, probed)))
}
