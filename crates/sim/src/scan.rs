//! Lane S19: `CSealCtrl::ScanTick` (gamez/zkit/seal_look.cpp, OVL2 0x600550) -- the look turned to its point and
//! the scan swept -- and CSealCtrlAi::Tick's gate in front of it (m_aibit21 and the top state's CanScan), held to
//! socom-port lane S19's lines: `[ai] <id> i` (the gate), `sc` / `sC` (ScanTick's entry and end: the look's 19
//! words, the scan's side `data_00650DD0`), `sl` (the body's SetLookDir inside), with lane S17's `G` (the
//! SetGoalDir(1, dir) it makes) and `l` lines.
//!
//! Written: the early return (not the SEAL's frame slice and no look flags), the point as a direction in the
//! SEAL's frame (a world point from the head, normalised, too close refused; a world direction; a relative one
//! as it is) through the inverse of the SEAL's quaternion (`CQuat::Apply`, the game's VU0 program), the bias
//! added and the head turned when off by more than the cosine (the rate an Rfloat: a draw), the body told to
//! face the point (SetGoalDir(1)) while the head is not settled or the look's flag 1 asks, the look's timer
//! (ClearLook(AIL_ALL) when it runs out), the scan's timer and its new bias (the draws, the side that flips).
//!
//! Fed: the frame slice (`in`), the SEAL's quaternion and head place (`q`, `hd`: the pose), the body's answer to
//! SetLookDir (`sl ... r`: its head's own turn), the draws' values (the record's `[rand]`, in order).
use crate::goal::{self, DrawSrc, Draws, Look, LookConsts, LookOp};
use crate::record::hexf;

pub type V3 = [f32; 3];

/// ScanTick's constants (OVL2 data): the closest a head-relative point may be, the cosine under which the head
/// turns, the turn rate's ends, the bias's sign (data_00650DA8-0x650DC8).
#[derive(Clone, Copy, Debug)]
pub struct Consts {
    pub min_dist: f32,
    pub cos: f32,
    pub rate_lo: f32,
    pub rate_hi: f32,
    pub side: f32,
    pub look: LookConsts,
}

impl Consts {
    pub fn new(zsealetc: &overlay::Overlay) -> Option<Consts> {
        let w = |va: u32| zsealetc.at(va, 4).map(|b| f32::from_le_bytes(b.try_into().unwrap()));
        Some(Consts {
            min_dist: w(0x0065_0DA8)?,
            cos: w(0x0065_0DB0)?,
            rate_lo: w(0x0065_0DB8)?,
            rate_hi: w(0x0065_0DC0)?,
            side: w(0x0065_0DC8)?,
            look: LookConsts::new(zsealetc)?,
        })
    }
}

/// `CPnt3D::Normalize`: x * (1 / len) each, a zero vector left; the length.
fn normalize(p: &mut V3) -> f32 {
    let l = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
    if l != 0.0 {
        let inv = 1.0 / l;
        *p = [p[0] * inv, p[1] * inv, p[2] * inv];
    }
    l
}

/// What ScanTick reads beyond the look's words.
#[derive(Clone, Copy, Debug)]
pub struct In {
    /// ai_slice0.Has(the SEAL's index)
    pub slice: bool,
    pub quat: crate::body::Quat,
    pub head: V3,
    /// data_00650DD0 (the scan's side, flipped by each centred sweep) and data_0066BB48 (the vertical reach)
    pub side: f32,
    pub reach: f32,
    pub dt: f32,
    /// the body's answer to SetLookDir (the record's)
    pub settled: bool,
}

/// What ScanTick did: the calls it made (the body's SetLookDir: direction and rate; SetGoalDir(1, dir)) and the
/// side after.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Out {
    pub ran: bool,
    pub look_dir: Option<(V3, f32)>,
    pub goal_dir: Option<V3>,
    pub side: f32,
    pub cleared: bool,
}

/// Negative controls.
#[derive(Clone, Copy, Debug, Default)]
pub struct Neg {
    /// the quaternion applied as it is, not inverted
    pub quat_as_is: bool,
    /// the scan's sweep without its side flip
    pub no_flip: bool,
}

/// `CSealCtrl::ScanTick(dT)` on the look's words.
pub fn scan_tick(l: &mut Look, i: &In, k: &Consts, vu0: &mut crate::body::Vu0, d: &mut Draws, neg: Neg) -> Result<Out, &'static str> {
    let settled = i.settled;
    scan_tick_with(l, i, k, vu0, d, neg, &mut |_, _, _| Ok(settled))
}

/// (lane ai28) ScanTick with the body's SetLookDir made by `settle(direction, rate)` (its answer: live, the body's
/// `CZSealBody::SetLookDir` on its CLook -- [`crate::pose::LookState::seal_set_look_dir`]).
pub fn scan_tick_with(
    l: &mut Look,
    i: &In,
    k: &Consts,
    vu0: &mut crate::body::Vu0,
    d: &mut dyn DrawSrc,
    neg: Neg,
    settle: &mut dyn FnMut(&mut crate::body::Vu0, V3, f32) -> Result<bool, &'static str>,
) -> Result<Out, &'static str> {
    let mut o = Out { side: i.side, ..Out::default() };
    if !i.slice && l.flags == 0 {
        return Ok(o);
    }
    o.ran = true;
    let inv = if neg.quat_as_is { i.quat } else { crate::body::Quat([-i.quat.0[0], -i.quat.0[1], -i.quat.0[2], i.quat.0[3]]) };
    let mut have = false;
    let mut out: V3 = [0.0; 3];
    let mut dir: V3 = [0.0; 3];
    match l.kind {
        goal::LOOK_POSW => {
            dir = [l.data[0] - i.head[0], l.data[1] - i.head[1], l.data[2] - i.head[2]];
            if normalize(&mut dir) >= k.min_dist {
                out = vu0.apply(&inv, dir).ok_or("CQuat::Apply (VU0)")?;
                have = true;
                l.flags |= 0x80;
            }
        }
        goal::LOOK_DIRW => {
            dir = l.data;
            out = vu0.apply(&inv, dir).ok_or("CQuat::Apply (VU0)")?;
            have = true;
            l.flags |= 0x80;
        }
        goal::LOOK_DIRR => {
            have = true;
            out = l.data;
        }
        _ => {}
    }
    if have && l.flags & 0x80 != 0 {
        l.flags &= !0x80;
        out = [out[0] + l.bias[0], out[1] + l.bias[1], out[2] + l.bias[2]];
        normalize(&mut out);
        let mut settled = true;
        if out[0] * l.mdir[0] + out[1] * l.mdir[1] + out[2] * l.mdir[2] < k.cos {
            let r = d.rfloat(l.rate[0], l.rate[1])?;
            let rate = k.rate_lo * (1.0 - r) + k.rate_hi * r;
            o.look_dir = Some((out, rate));
            settled = settle(vu0, out, rate)?;
            l.mdir = out;
        }
        if l.kind != goal::LOOK_DIRR && ((!settled && l.flags & 2 == 0) || l.flags & 1 != 0) {
            o.goal_dir = Some(dir);
        }
    }
    if l.timer != k.look.infinite {
        l.timer -= i.dt;
        if l.timer <= 0.0 {
            goal::look_call(l, &k.look, -1, &LookOp::Clear, d)?;
            o.cleared = true;
        }
    }
    if l.flags & 0xc != 0 {
        // ScanTimerTick
        let t = &mut l.scan_timer;
        let mut fired = false;
        if t[2] != k.look.infinite {
            t[2] -= i.dt;
            fired = t[2] != k.look.infinite && t[2] <= 0.0;
            if fired {
                t[2] = d.rfloat(t[0], t[1])?;
            }
        }
        if fired {
            let mut v: V3 = [0.0; 3];
            if i.reach != 0.0 {
                v[1] = d.rfloat(-i.reach, i.reach - -i.reach)?;
            }
            let sa = l.scan_angle;
            let angle = if l.flags & 8 != 0 {
                d.rfloat(-sa, sa - -sa)?
            } else {
                let kk = d.rfloat(0.8, 1.1f32 - 0.8f32)?;
                if l.bias[0] == 0.0 {
                    let a = o.side * (sa * kk);
                    if !neg.no_flip {
                        o.side = -o.side;
                    }
                    a
                } else if l.bias[0] >= 0.0 {
                    k.side * (-sa * kk)
                } else {
                    k.side * (sa * kk)
                }
            };
            v[0] = angle.sin();
            v[2] = angle.cos();
            v[2] = -v[2];
            if v[1] != 0.0 {
                normalize(&mut v);
            }
            l.bias = [v[0] - 0.0, v[1] - 0.0, v[2] - -1.0];
            l.flags |= 0x80;
        }
    }
    Ok(o)
}

/// One ScanTick as its lines show it.
#[derive(Clone, Debug)]
pub struct Line {
    pub frame: usize,
    pub id: u32,
    pub inp: In,
    pub before: [u32; 19],
    pub after: [u32; 19],
    pub side_after: f32,
    pub draws: Vec<i32>,
    /// the body's SetLookDir inside (dir, rate, answer)
    pub look_dir: Option<(V3, f32, bool)>,
    /// SetGoalDir(1) inside (its direction argument)
    pub goal_dir: Option<V3>,
    pub cleared: bool,
}

/// The gate's lines and ScanTick's, per SEAL.
#[derive(Clone, Debug, Default)]
pub struct Record {
    pub lines: Vec<Line>,
    /// `i` lines: (frame, id, m_aibit21, CanScan, ScanTick followed)
    pub gates: Vec<(usize, u32, bool, i32, bool)>,
}

fn words(t: &[&str]) -> Option<[u32; 19]> {
    let mut w = [0u32; 19];
    for (i, x) in w.iter_mut().enumerate() {
        *x = u32::from_str_radix(t.get(i)?, 16).ok()?;
    }
    Some(w)
}

pub fn parse(log: &str) -> Record {
    let mut r = Record::default();
    let mut frame = 0usize;
    let mut dt = 0.0f32;
    let mut rands: Vec<i32> = Vec::new();
    let mut open: std::collections::HashMap<u32, Line> = Default::default();
    let mut gate_open: std::collections::HashMap<u32, usize> = Default::default();
    for line in log.lines() {
        if let Some(rest) = line.strip_prefix("[sim] F ") {
            let v: Vec<&str> = rest.split_whitespace().collect();
            frame = v.first().and_then(|x| x.parse().ok()).unwrap_or(frame);
            dt = v.get(2).and_then(|x| hexf(x)).unwrap_or(dt);
            continue;
        }
        if let Some(rest) = line.strip_prefix("[rand] ") {
            let mut it = rest.split_whitespace();
            if it.next() != Some("seed")
                && let Some(v) = it.next().and_then(|x| x.parse().ok())
            {
                rands.push(v);
                if rands.len() > 4096 {
                    rands.drain(..2048);
                }
            }
            continue;
        }
        let Some(rest) = line.strip_prefix("[ai] ") else { continue };
        let t: Vec<&str> = rest.split_whitespace().collect();
        let (Some(id), Some(kind)) = (t.first().and_then(|x| x.parse::<u32>().ok()), t.get(1)) else {
            continue;
        };
        let at = |k: &str| t.iter().position(|x| *x == k);
        let f = |i: usize| t.get(i).and_then(|x| hexf(x));
        match *kind {
            "i" => {
                gate_open.insert(id, r.gates.len());
                r.gates.push((frame, id, t.get(2) == Some(&"1"), t.get(3).and_then(|x| x.parse().ok()).unwrap_or(-1), false));
            }
            "p" => {
                gate_open.remove(&id);
            }
            "sc" => {
                if let Some(g) = gate_open.remove(&id) {
                    r.gates[g].4 = true;
                }
                let p = || -> Option<Line> {
                    let q = at("q")?;
                    let hd = at("hd")?;
                    Some(Line {
                        frame,
                        id,
                        inp: In {
                            slice: t.get(at("in")? + 1)? == &"1",
                            quat: crate::body::Quat([f(q + 1)?, f(q + 2)?, f(q + 3)?, f(q + 4)?]),
                            head: [f(hd + 1)?, f(hd + 2)?, f(hd + 3)?],
                            side: f(at("dd")? + 1)?,
                            reach: f(at("bb")? + 1)?,
                            dt,
                            settled: true,
                        },
                        before: words(&t[at("lk")? + 1..])?,
                        after: [0; 19],
                        side_after: 0.0,
                        draws: Vec::new(),
                        look_dir: None,
                        goal_dir: None,
                        cleared: false,
                    })
                };
                if let Some(l) = p() {
                    open.insert(id, l);
                }
            }
            "sl" => {
                if let Some(l) = open.get_mut(&id)
                    && at("dp").and_then(|i| t.get(i + 1)) == Some(&"1")
                    && let (Some(x), Some(y), Some(z), Some(rt)) = (f(2), f(3), f(4), f(5))
                {
                    let ans = t.get(at("r").unwrap_or(0) + 1) == Some(&"1");
                    l.look_dir = Some(([x, y, z], rt, ans));
                    l.inp.settled = ans;
                }
            }
            "G" => {
                if let Some(l) = open.get_mut(&id)
                    && t.get(2) == Some(&"1")
                    && at("dp").and_then(|i| t.get(i + 1)) == Some(&"0")
                    && let (Some(x), Some(y), Some(z)) = (f(4), f(5), f(6))
                {
                    l.goal_dir = Some([x, y, z]);
                }
            }
            "l" => {
                if let Some(l) = open.get_mut(&id)
                    && t.get(2) == Some(&"X")
                    && at("dp").and_then(|i| t.get(i + 1)) == Some(&"0")
                {
                    l.cleared = true;
                }
            }
            "sC" => {
                if let Some(mut l) = open.remove(&id) {
                    let p = || -> Option<([u32; 19], f32, usize)> {
                        Some((words(&t[at("lk")? + 1..])?, f(at("dd")? + 1)?, t.get(at("nd")? + 1)?.parse().ok()?))
                    };
                    if let Some((after, dd, nd)) = p() {
                        l.after = after;
                        l.side_after = dd;
                        l.draws = rands.get(rands.len().saturating_sub(nd)..).unwrap_or(&[]).to_vec();
                        r.lines.push(l);
                    }
                }
            }
            _ => {}
        }
    }
    r
}

/// What [`check`] found.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub lines: usize,
    pub ran: usize,
    /// the look's words after, the side, the calls (SetLookDir's direction and rate, SetGoalDir(1)'s
    /// direction, ClearLook) and the draws used: all ours
    pub same: usize,
    pub look_dirs: usize,
    pub goal_dirs: usize,
    pub clears: usize,
    pub sweeps: usize,
    pub refused: std::collections::BTreeMap<&'static str, usize>,
    pub first_diff: Option<String>,
    /// the gate: i lines, ScanTick followed exactly when bit 21 and CanScan
    pub gates: usize,
    pub gate_same: usize,
}

pub fn check(rec: &Record, k: &Consts, vu0: &mut crate::body::Vu0, neg: Neg) -> Report {
    let mut r = Report::default();
    for &(f, id, b21, cs, followed) in &rec.gates {
        r.gates += 1;
        if (b21 && cs == 1) == followed {
            r.gate_same += 1;
        } else if r.first_diff.is_none() {
            r.first_diff = Some(format!("{f} seal {id}: the gate b21 {b21} CanScan {cs}, ScanTick {followed}"));
        }
    }
    for line in &rec.lines {
        r.lines += 1;
        let mut l = Look::from_words(&line.before);
        let mut d = Draws { v: &line.draws, used: 0 };
        let o = match scan_tick(&mut l, &line.inp, k, vu0, &mut d, neg) {
            Ok(o) => o,
            Err(e) => {
                *r.refused.entry(e).or_default() += 1;
                continue;
            }
        };
        if o.ran {
            r.ran += 1;
        }
        let bits = |v: V3| v.map(f32::to_bits);
        let ld = match (o.look_dir, line.look_dir) {
            (None, None) => true,
            (Some((a, ra)), Some((b, rb, _))) => bits(a) == bits(b) && ra.to_bits() == rb.to_bits(),
            _ => false,
        };
        let gd = match (o.goal_dir, line.goal_dir) {
            (None, None) => true,
            (Some(a), Some(b)) => bits(a) == bits(b),
            _ => false,
        };
        r.look_dirs += o.look_dir.is_some() as usize;
        r.goal_dirs += o.goal_dir.is_some() as usize;
        r.clears += o.cleared as usize;
        r.sweeps += (l.bias != Look::from_words(&line.before).bias) as usize;
        let same = l.words() == line.after
            && o.side.to_bits() == line.side_after.to_bits()
            && ld
            && gd
            && o.cleared == line.cleared
            && d.used == line.draws.len();
        if same {
            r.same += 1;
        } else if r.first_diff.is_none() {
            r.first_diff = Some(format!(
                "{} seal {}: words {:x?} vs {:x?}, side {} vs {}, look {:?} vs {:?}, goal {:?} vs {:?}, cleared {} vs {}, draws {}/{}",
                line.frame,
                line.id,
                l.words(),
                line.after,
                o.side,
                line.side_after,
                o.look_dir,
                line.look_dir,
                o.goal_dir,
                line.goal_dir,
                o.cleared,
                line.cleared,
                d.used,
                line.draws.len()
            ));
        }
    }
    r
}
