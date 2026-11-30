//! `CZSealBody::PostPreTick` (seal.cpp, OVL2 0x54AA30) for the player (lane S6): the delayed probes
//! ahead of the step, each ray (`func_0054F410`: from, to -- `to.y` held at `from.y` while `m_1340`
//! slides) built off this side's posed parts (`PartInSpace` of the spine, head, hands and feet,
//! carried onto the world by the node's matrix) and the step `m_f44`. The rays' hits are the
//! collision's (`crate::collide`), the step's walls `crate::step`'s.
//!
//! Written: the held top (func_00588030's anims: the spine's ray along the push, then the head's
//! three, the hands' and the feet's), the blend that stops or finishes (the head's, hands', feet's),
//! and the player's own probes standing or crouched (ahead at the step height, from the head --
//! the fire point's reach or the head's height --, either side). Prone, a prone strafe (the side
//! probes crosswise, `velM.x`'s side) and a roll (each probe turned about its start by `m_260`,
//! ComputeNextPosition's turn), func_0054ECD0's tilt by the root's node. Refused: a carry, an AI's.

use crate::body::Vu0;
use crate::pose::{Parts, named};
use crate::record::ib;

type R<T> = Result<T, &'static str>;
type P = [f32; 3];

/// What PostPreTick reads besides the parts.
#[derive(Clone, Debug)]
pub struct In {
    /// The blend tests (the record's `ib` bits; this side's machine holds them equal).
    pub ib: u32,
    /// `func_00587FE0 && Running(top)`: a finishing blend still running.
    pub notdone: bool,
    pub top_state: i32,
    pub top_flags: u16,
    pub state: i32,
    pub bit_21c_2: bool,
    pub carry: bool,
    pub f44: P,
    pub vel_r_y: f32,
    pub vel_m: P,
    pub dt: f32,
    pub gravity: f32,
    pub step_height: f32,
    /// The node: its rotation (`m_quat`) and its place.
    pub quat: [f32; 4],
    pub node_pos: P,
    pub firept: bool,
    pub firepos: P,
    pub wep_linear: f32,
    pub m_1340: f32,
    /// `data_0064FCE8`: the forward probe's scale while moving ahead.
    pub fwd_scale: f32,
    /// IsCurrentBlend(17), (25) (GetStance's and the fire point's tests).
    pub blend_17: bool,
    pub blend_25: bool,
    /// `m_260`: ComputeNextPosition's turn this frame, `exp(m_velR * 0.5 dT)` (the roll's probes
    /// turn by it).
    pub m_260: [f32; 4],
    /// (lane n4) `IsPlayer() && PushOn()` (PostPreTick's `nopush`): the player's full set of probes; any other
    /// SEAL (a remote one: CRemoteCtrl::IsPlayer is false) asks the one ray ahead at the step's height,
    /// `from + m_f44 + dir`.
    pub nopush: bool,
}

fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn scale(a: P, s: f32) -> P {
    a.map(|v| v * s)
}
/// `CPnt3D::Normalize()`.
fn normalize(v: P) -> P {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len != 0.0 {
        let inv = 1.0 / len;
        v.map(|x| x * inv)
    } else {
        v
    }
}

/// The node's matrix (`m_quat`'s rotation, the node's place).
fn node_matrix(i: &In) -> [f32; 16] {
    let mut m = gamez::chars::IDENTITY;
    gamez::chars::quat_to_matrix(&i.quat, &mut m);
    m[12..15].copy_from_slice(&i.node_pos);
    m
}

/// `CMatrix::Transform(p, 1)` (the port's `_TransformPointXYZ`).
fn transform(m: &[f32; 16], v: P) -> P {
    std::array::from_fn(|k| m[k] * v[0] + m[4 + k] * v[1] + m[8 + k] * v[2] + m[12 + k])
}

/// Whether PostPreTick's own probes run as a prone strafe's and as a roll's (the blends, and a
/// prone SEAL turning: `m_velR.y` not 0).
pub fn crosswise(i: &In) -> (bool, bool) {
    let cur = |b: u32| i.ib & b != 0;
    let strafe = cur(ib::PRONE_R_STRAFE) || cur(ib::PRONE_L_STRAFE);
    let roll = cur(ib::EC58);
    let prone = cur(ib::B26) || cur(ib::B27) || roll || strafe || i.state == 2;
    (strafe, roll || (prone && i.vel_r_y != 0.0))
}

/// The rays PostPreTick registers for the player, in order: (from, to).
pub fn rays(parts: &Parts, vu0: &mut Vu0, i: &In) -> R<Vec<(P, P)>> {
    let mut out: Vec<(P, P)> = vec![];
    let mut reg = |from: P, mut to: P| {
        if i.m_1340 != 0.0 {
            to[1] = from[1];
        }
        out.push((from, to));
        out.len() < 50
    };
    let cur = |b: u32| i.ib & b != 0;
    let top = cur(ib::F588030);
    let held = cur(ib::B8) || cur(ib::B9) || top;
    let still = i.f44.iter().all(|v| v.abs() < 0.0005);
    if i.state == 8 {
        return Ok(vec![]);
    }
    if i.carry {
        return Err("PostPreTick with a carry: not written");
    }
    if cur(ib::CLIMB_OVER) || (cur(ib::B46) && i.top_flags & 32 != 0) {
        return Ok(vec![]);
    }
    if !(!cur(ib::F57B510) || held || cur(ib::B36)) {
        return Ok(vec![]);
    }
    let strafe = cur(ib::PRONE_R_STRAFE) || cur(ib::PRONE_L_STRAFE);
    let mut roll = cur(ib::EC58);
    let prone = cur(ib::B26) || cur(ib::B27) || roll || strafe || i.state == 2;
    if prone && i.vel_r_y != 0.0 {
        roll = true;
    }
    // GetStance(true)
    let stance = 'st: {
        if i.top_flags & 0x40 == 0 {
            let b = i.top_flags & 0x20 != 0;
            if i.blend_17 {
                break 'st if b { 1 } else { 0 };
            }
            if cur(ib::B19) {
                break 'st if b { 2 } else { 1 };
            }
            if i.blend_25 {
                break 'st if b { 2 } else { 0 };
            }
        }
        if i.state == 1 && i.bit_21c_2 { 0 } else { i.state }
    };
    let (reach, rise): (f32, f32) = match stance {
        1 => (3.5, 15.0),
        2 if prone => (8.0, 6.0),
        _ => (3.5, 19.1),
    };
    let m = node_matrix(i);
    let pos = i.node_pos;
    let mut dir = if still || strafe {
        // -(the node's row 2)
        scale([m[8], m[9], m[10]], -1.0)
    } else {
        i.f44
    };
    dir = normalize(dir);
    let (nx, ny, nz) = (dir[0], dir[1], dir[2]);
    dir = scale(dir, 1.4 * reach);
    let fire = i.firepos;
    let mut step = i.step_height;
    let level = 0.0f32;
    let side = if still || strafe {
        [-dir[2], level, dir[0]]
    } else {
        [-i.f44[2], level, i.f44[0]]
    };
    let side = scale(normalize(side), reach);
    let a = scale(side, 0.3);
    let mut b = if strafe { scale(scale(side, 1.2), 1.3) } else { scale(side, 1.2) };
    if prone {
        step = 0.5 * rise;
        b = scale(b, 0.5);
    }
    // func_0054ECD0 by the root's node (its rotation as the last frame's PrePostTick left it)
    let root_m = {
        let q = named(parts, "skel_root")
            .and_then(|r| parts.parts[r].as_ref())
            .and_then(|p| p.node_r)
            .ok_or("the root's node")?;
        let mut m = gamez::chars::IDENTITY;
        gamez::chars::quat_to_matrix(&q, &mut m);
        m
    };
    let tilt = |dir: P, a: P, b: P| -> f32 {
        let d = sub(b, a);
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let r = scale(dir, len);
        let acc = root_m[1] * r[0];
        let acc = acc + root_m[5] * r[1];
        acc + root_m[9] * r[2]
    };
    let mut fwd = scale(dir, 1.1);
    let stopped = i.top_state == 8;
    let part = |name: &str| named(parts, name).ok_or("a part the body lacks");
    let in_space = |vu0: &mut Vu0, name: &str, off: Option<P>| -> R<P> { Ok(parts.part_in_space(vu0, part(name)?, off)?.0) };
    if top || stopped || i.notdone {
        let mut push = i.f44;
        if push[1] < level {
            push[1] += i.dt * (i.gravity * i.dt);
            if push[1] > level {
                push[1] = level;
            }
        }
        push = add(push, dir);
        let from = transform(&m, in_space(vu0, "spinelo", None)?);
        // the held top's ray along the push from the spine (the finishing blend's arm has none)
        if top && !reg(from, add(from, push)) {
            return Ok(out);
        }
        // (the finishing arm probes the head once: its first offset)
        let heads: &[P] = if top {
            &[[2.25, 0.0, 0.0], [2.25, 0.0, -4.0], [2.25, 0.0, 4.0]]
        } else {
            &[[2.25, 0.0, 0.0]]
        };
        let mut probe = |vu0: &mut Vu0, name: &str, off: P| -> R<bool> {
            let p = transform(&m, in_space(vu0, name, Some(off))?);
            Ok(reg(from, add(p, push)))
        };
        for &off in heads {
            if !probe(vu0, "head", off)? {
                return Ok(out);
            }
        }
        for (n, off) in [
            ("lhand", [2.0, 0.0, 0.0]),
            ("rhand", [2.0, 0.0, 0.0]),
            ("lfoot", [1.1, 0.0, 0.0]),
            ("rfoot", [1.1, 0.0, 0.0]),
        ] {
            if named(parts, n).is_none() {
                return Err("a SEAL without its hands or feet");
            }
            if !probe(vu0, n, off)? {
                return Ok(out);
            }
        }
        return Ok(out);
    }
    if !i.nopush {
        // (lane n4) `else if (!nopush)`: NodePos, `to = from + m_f44 + dir`, both raised by the step
        let mut from = pos;
        let mut to = add(add(from, i.f44), dir);
        from[1] += step;
        to[1] += step;
        reg(from, to);
        return Ok(out);
    }
    // the player's own (nopush: noWeaponWallPush off)
    let mut lean = [0.0f32; 3];
    if prone {
        let q = crate::body::Quat([-i.quat[0], -i.quat[1], -i.quat[2], i.quat[3]]);
        lean = vu0.apply(&q, i.f44).ok_or("CQuat::Apply")?;
        if strafe || lean[0] * lean[0] + lean[2] * lean[2] < 0.001 {
            lean[2] = -1.0;
        }
        lean[1] = level;
        lean = normalize(lean);
    }
    if (i.state == 1 || i.state == 0) && i.vel_m[2] > 0.01 {
        fwd = scale(fwd, i.fwd_scale);
    } else if i.state == 1 && !i.bit_21c_2 && i.vel_m[2] < level {
        fwd = scale(fwd, i.fwd_scale);
    }
    let q260 = crate::body::Quat(i.m_260);
    // the roll turns each probe about its start by m_260
    let turn = |vu0: &mut Vu0, from: P, to: P| -> R<P> {
        let d = sub(to, from);
        Ok(add(vu0.apply(&q260, d).ok_or("CQuat::Apply")?, from))
    };
    let mut from = pos;
    let mut to;
    if strafe {
        let mut s = scale(normalize([-dir[2], 0.0, dir[0]]), 5.0);
        if i.vel_m[0] < 0.0 {
            s = scale(s, -1.0);
        }
        to = add(add(from, s), i.f44);
    } else {
        to = add(add(from, fwd), i.f44);
    }
    from[1] += step;
    to[1] += step;
    if roll {
        to = turn(vu0, from, to)?;
    }
    if prone {
        to[1] += tilt(lean, from, to);
    }
    if !reg(from, to) {
        return Ok(out);
    }
    let mut from = pos;
    let mut to;
    if i.firept {
        let mut head = in_space(vu0, "head", None)?;
        head[1] += 2.0;
        from[1] += head[1];
        let z = [m[8], m[9], m[10]];
        let lim = if strafe { -0.2 } else { level };
        if z[0] * nx + z[1] * ny + z[2] * nz >= lim && !still {
            to = add(from, dir);
        } else {
            let f = scale(fire, 1.1);
            if (i.top_flags & 64 != 0 && i.wep_linear > level && i.state != 5) || i.state == 2 || i.blend_17 || cur(ib::B19) || i.blend_25 {
                let k = z[0] * f[0] + z[1] * f[1] + z[2] * f[2];
                to = add(from, scale(z, k));
            } else {
                to = add(from, dir);
            }
        }
        to = add(to, i.f44);
    } else {
        let mut head = in_space(vu0, "head", None)?;
        head[1] += 2.0;
        from[1] += head[1];
        to = add(add(from, dir), i.f44);
    }
    if roll {
        to = turn(vu0, from, to)?;
    }
    if prone {
        to[1] += tilt(lean, from, to);
    }
    if !reg(from, to) {
        return Ok(out);
    }
    if i.state == 9 {
        return Err("a carrying SEAL's probe (func_0054E760): not written");
    }
    // the left side, then the right: standing and crouched beside the body; prone along it, each
    // end tilted by half the ground's rise; a strafe's and a roll's crosswise
    for sgn in [1.0f32, -1.0] {
        let left = sgn > 0.0;
        let sa = scale(a, sgn);
        let la = scale(scale(a, 1.3), sgn);
        if !prone {
            let mut from = add(pos, sa);
            let mut to = add(add(add(pos, scale(b, sgn)), dir), i.f44);
            from[1] += step;
            to[1] += step;
            if !reg(from, to) {
                return Ok(out);
            }
        }
        if prone && !strafe && !roll {
            let mut from = sub(add(pos, la), dir);
            let mut to = add(add(add(pos, la), dir), i.f44);
            from[1] += step;
            to[1] += step;
            let h = tilt(lean, from, to) * 0.5;
            from[1] -= h;
            to[1] += h;
            if !reg(from, to) {
                return Ok(out);
            }
        }
        if strafe {
            // the side the strafe goes to: a and 1.3a on it (left), or on the other (velM.x < 0)
            let k = if i.vel_m[0] >= level { 1.0 } else { -1.0 };
            let (ka, kla) = (scale(a, k), scale(scale(a, 1.3), k));
            let (mut from, mut to) = if left {
                (sub(add(pos, ka), dir), add(add(add(pos, kla), dir), i.f44))
            } else {
                (add(add(pos, ka), dir), add(sub(add(pos, kla), dir), i.f44))
            };
            from[1] += step;
            to[1] += step;
            let h = tilt(lean, from, to) * 0.5;
            if left {
                from[1] -= h;
                to[1] += h;
            } else {
                from[1] += h;
                to[1] -= h;
            }
            if !reg(from, to) {
                return Ok(out);
            }
        }
        if roll {
            let sb = scale(b, sgn);
            let pos_y = i.m_260[1] >= level;
            // left: m_260.y >= 0 -> forward-back, not up; right: m_260.y >= 0 -> back-forward, up
            let fwd_first = if left { pos_y } else { !pos_y };
            let up = if left { !pos_y } else { pos_y };
            let (mut from, mut to) = if fwd_first {
                (add(add(pos, sa), dir), add(sub(add(pos, sb), dir), i.f44))
            } else {
                (sub(add(pos, sa), dir), add(add(add(pos, sb), dir), i.f44))
            };
            from[1] += step;
            to[1] += step;
            to = turn(vu0, from, to)?;
            let h = tilt(lean, from, to) * 0.5;
            if up {
                from[1] -= h;
                to[1] += h;
            } else {
                from[1] += h;
                to[1] -= h;
            }
            if !reg(from, to) {
                return Ok(out);
            }
        }
    }
    Ok(out)
}
