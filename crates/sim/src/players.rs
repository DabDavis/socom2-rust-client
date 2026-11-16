//! Lane S9: CollidePlayers -- the SEALs kept out of each other (seal.cpp's func_0054F7E0, SOCOM 1's
//! `CollidePlayers__10CZSealBodyFR6CPnt3D`, run for each SEAL by the scheduler's "body_collide_tick",
//! func_0054F570, between entity_tick and entity_preposttick: after every SEAL's ComputeNextPosition
//! has set its motion `m_f44`, before PrePostTick steps it) and the cylinder sweep it calls
//! (func_00550330, SOCOM 1's `collideCylinders`).
//!
//! The inputs are what the port's `[ai] C` line carries (socom-port lane S9, `PLAT_AI_TRACE`): the
//! SEAL's motion, turn, held velocity `m_1350`, state, weapon weight, node place and fire point, and
//! its target list as it stood -- each target's `m_distSq` (the round robin's, possibly stale: taken),
//! and for a SEAL target its node's place, state, weight and whether an AI drives it. The answers are
//! the `[ai] D` line's: the motion and `m_1350` after, whether it moved, `m_altitude_characters`.
//!
//! Written: the gates (the motion all but stopped, dead, unchecked), the radii and heights by state,
//! the weapon's 1.75, the player's reach and its push out of a cylinder it stands in, two AIs' 0.65
//! (OVL2 data 0x64FCC0), the box tests on the motion, the sweep, the cut of the motion and of `m_1350`
//! along the normal; the alerts the meeting raises are said (who tells whom: func_00558440 with the
//! amount 0x64FCC8) but their record is not kept here. Refused: a SEAL on a ladder (its blend's bit
//! 0x20 and func_0057F5B0's pop), a carry.
use crate::record::hexf;

pub const STATE_CROUCH: i32 = 1;
pub const STATE_PRONE: i32 = 2;
pub const STATE_CLIMB_LADDER: i32 = 5;
pub const STATE_DEAD: i32 = 8;
pub const STATE_CARRIED: i32 = 10;

/// The colliding SEAL as CollidePlayers reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Me {
    pub id: u32,
    pub f44: [f32; 3],
    pub t23c: f32,
    pub m1350: [f32; 3],
    pub alive: bool,
    pub check: bool,
    pub state: i32,
    /// the top blend's state, IsCurrentBlend(46), the top blend's flags
    pub top_state: i32,
    pub cur46: bool,
    pub top_flags: u32,
    /// m_wep_seq.Weight()
    pub weight: f32,
    /// the node matrix's translation
    pub pos: [f32; 3],
    pub firepos: [f32; 3],
    pub player: bool,
    pub ai: bool,
}

/// Another SEAL in the target list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Other {
    pub active: bool,
    pub state: i32,
    pub weight: f32,
    pub pos: [f32; 3],
    pub ai: bool,
    /// the colliding SEAL is this one's m_carry, or this one the colliding SEAL's
    pub carries_me: bool,
    pub carried_by_me: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Target {
    pub id: u32,
    pub ty: i32,
    pub dist_sq: f32,
    /// a SEAL's fields; None for another kind of entity (AsSeal: skipped)
    pub seal: Option<Other>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Out {
    pub moved: bool,
    pub f44: [f32; 3],
    pub m1350: [f32; 3],
    pub alt_chars: bool,
    /// the alerts raised (func_00558440): (the AI told, the SEAL it met), in order
    pub alerts: Vec<(u32, u32)>,
}

fn len3(p: [f32; 3]) -> f32 {
    (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt()
}

/// CPnt3D::Normalize: x * (1 / len) each, nothing for a zero vector.
fn normalize(p: [f32; 3]) -> [f32; 3] {
    let l = len3(p);
    if l != 0.0 {
        let inv = 1.0 / l;
        [p[0] * inv, p[1] * inv, p[2] * inv]
    } else {
        p
    }
}

/// The radius of a SEAL's cylinder by its state (prone 8, crouched 7, else 6), and its height.
fn radius(state: i32) -> f32 {
    if state == STATE_PRONE {
        8.0
    } else if state == STATE_CROUCH {
        7.0
    } else {
        6.0
    }
}
fn height(state: i32) -> f32 {
    if state == STATE_PRONE {
        6.0
    } else if state == STATE_CROUCH {
        15.0
    } else {
        19.1
    }
}

/// func_00550330: an upright cylinder at `p` (radius `r2`, height `h2`) moved by `d` swept against a
/// standing one at `c` (radius `r`, height `h`): the hit point and the unit way out of the standing
/// one's axis, level -- or None.
#[allow(clippy::too_many_arguments)]
pub fn sweep(c: [f32; 3], r: f32, h: f32, p: [f32; 3], r2: f32, h2: f32, d: [f32; 3]) -> Option<([f32; 3], [f32; 3])> {
    let (cx, cy, cz) = (c[0], c[1], c[2]);
    let (px, py, pz) = (p[0], p[1], p[2]);
    let (dx, dy, dz) = (d[0], d[1], d[2]);
    let mut t0 = 0.0f32;
    let mut t1;
    if dy == 0.0 {
        if !(py <= cy + h) || !(cy <= py + h2) {
            return None;
        }
        t1 = 1.0;
    } else {
        let inv = 1.0 / dy;
        if dy > 0.0 {
            t0 = inv * (cy - py - h2);
            t1 = inv * (cy + h - py);
        } else {
            t0 = inv * (cy + h - py);
            t1 = inv * (cy - py - h2);
        }
        if t1 < 0.0 || t0 > 1.0 {
            return None;
        }
        if t0 < 0.0 {
            t0 = 0.0;
        }
        if t1 > 1.0 {
            t1 = 1.0;
        }
    }
    let rr = r + r2;
    let ox = cx - px;
    let oz = cz - pz;
    let a = dx * dx + dz * dz;
    let b = ox * dx + oz * dz;
    let cc = ox * ox + oz * oz - rr * rr;
    // SolveQuadratic: the roots of a t^2 - 2 b t + c
    let disc = b * b - a * cc;
    if disc < 0.0 {
        return None;
    }
    let inv = 1.0 / a;
    let s = disc.sqrt();
    let ta = inv * (b - s);
    let tb = inv * (b + s);
    if t0 > tb || t1 < ta {
        return None;
    }
    let t = if t0 <= ta { ta } else { t0 };
    let hit = [px + t * dx, py + t * dy, pz + t * dz];
    let n = normalize([hit[0] - cx, 0.0, hit[2] - cz]);
    Some((hit, n))
}

/// func_0054F7E0 over the SEAL and its target list. `meet` is OVL2 data 0x64FCC0 (two AIs' share of
/// their radii).
pub fn collide_players(me: &Me, targets: &[Target], meet: f32) -> Result<Out, &'static str> {
    let mut o = Out {
        f44: me.f44,
        m1350: me.m1350,
        ..Out::default()
    };
    let mut vel = me.f44;
    // m_altitude_characters is cleared first
    o.alt_chars = false;
    if vel[0] * vel[0] + vel[1] * vel[1] + vel[2] * vel[2] <= 0.0002 && me.t23c.abs() <= 0.001 {
        return Ok(o);
    }
    if !me.alive || !me.check {
        return Ok(o);
    }
    if me.state == STATE_CLIMB_LADDER || me.top_state == STATE_CLIMB_LADDER || me.cur46 {
        return Err("a SEAL on a ladder (the blend's bit 0x20, func_0057F5B0)");
    }
    let [x, y, z] = me.pos;
    let mut r = radius(me.state);
    let h = height(me.state);
    if !(me.weight <= 0.05) {
        r *= 1.75;
    }
    let reach = if me.player {
        me.firepos[0] * me.firepos[0] + me.firepos[2] * me.firepos[2]
    } else {
        0.0
    };
    let upright = !(me.top_state == STATE_DEAD || me.state == STATE_PRONE || me.state == STATE_DEAD || me.state == 10);
    let mut moved = false;
    for t in targets {
        let Some(other) = &t.seal else { continue };
        if !other.active || other.carries_me || other.carried_by_me {
            continue;
        }
        let prone = other.state == STATE_PRONE || other.state == STATE_DEAD;
        if prone && upright {
            o.alt_chars = true;
            continue;
        }
        let mut r2 = if prone {
            8.0
        } else if other.state == STATE_CROUCH {
            7.0
        } else {
            6.0
        };
        if !(other.weight <= 0.05) {
            r2 *= 1.75;
        }
        let near = (r + r2) * (r + r2);
        if !(t.dist_sq < 2.5 * (near + reach)) {
            continue;
        }
        let opos = other.pos;
        let mut both = false;
        let mut ai_other = false;
        let mut r1 = r;
        let mut ai_self = false;
        if me.player {
            let mut p = [
                me.pos[0] + me.firepos[0] + vel[0],
                me.pos[1] + me.firepos[1] + vel[1],
                me.pos[2] + me.firepos[2] + vel[2],
            ];
            p[1] = opos[1];
            p = [p[0] - opos[0], p[1] - opos[1], p[2] - opos[2]];
            let d = len3(p);
            if d < r2 {
                let push = r2 - d;
                let mut dir = [me.pos[0] - opos[0], 0.0, me.pos[2] - opos[2]];
                let len = (dir[0] * dir[0] + dir[2] * dir[2]).sqrt();
                if len != 0.0 {
                    let inv = 1.0 / len;
                    dir[0] *= inv;
                    dir[2] *= inv;
                }
                vel = [vel[0] + dir[0] * push, vel[1] + dir[1] * push, vel[2] + dir[2] * push];
                moved = true;
            }
            ai_other = other.ai;
        } else if me.ai {
            if other.ai {
                both = true;
                r2 *= meet;
                r1 *= meet;
            } else {
                ai_self = true;
            }
        }
        if t.dist_sq < near {
            let [ox, _, oz] = opos;
            let [vx, _, vz] = vel;
            let rr = r2 + r1;
            if vx > 0.0 && (ox < x - rr || !(ox <= rr + (x + vx))) {
                continue;
            }
            if vx < 0.0 && (ox < x + (vx - rr) || !(ox <= x + rr)) {
                continue;
            }
            if vz > 0.0 && (oz < z - rr || !(oz <= rr + (z + vz))) {
                continue;
            }
            if vz < 0.0 && (oz < z + (vz - rr) || !(oz <= z + rr)) {
                continue;
            }
            let Some((_, n)) = sweep(opos, r2, height(other.state), [x, y, z], r1, h, vel) else {
                continue;
            };
            let d = vel[0] * n[0] + vel[1] * n[1] + vel[2] * n[2];
            if d < 0.0 {
                vel = [vel[0] - n[0] * d, vel[1] - n[1] * d, vel[2] - n[2] * d];
            }
            let m = o.m1350;
            let d = m[0] * n[0] + m[1] * n[1] + m[2] * n[2];
            if d < 0.0 {
                o.m1350 = [m[0] - n[0] * d, m[1] - n[1] * d, m[2] - n[2] * d];
            }
            moved = true;
        }
        if moved && (ai_self || both || ai_other) {
            if ai_self {
                o.alerts.push((me.id, t.id));
            } else if both {
                o.alerts.push((me.id, t.id));
                o.alerts.push((t.id, me.id));
            } else {
                o.alerts.push((t.id, me.id));
            }
        }
    }
    o.moved = moved;
    o.f44 = vel;
    Ok(o)
}

/// OVL2 data 0x64FCC0 (two AIs' share of their radii) and 0x64FCC8 (the alert's amount).
pub fn meet_consts(zsealetc: &overlay::Overlay) -> Option<(f32, f32)> {
    let w = |va: u32| zsealetc.at(va, 4).map(|b| f32::from_le_bytes(b.try_into().unwrap()));
    Some((w(0x0064_FCC0)?, w(0x0064_FCC8)?))
}

fn f3(t: &[&str], i: usize) -> Option<[f32; 3]> {
    Some([hexf(t.get(i)?)?, hexf(t.get(i + 1)?)?, hexf(t.get(i + 2)?)?])
}

/// An `[ai] C <id> ...` line (after the prefix `[ai] C `).
pub fn parse_c(rest: &str) -> Option<(Me, Vec<Target>)> {
    let t: Vec<&str> = rest.split_whitespace().collect();
    let at = |k: &str| t.iter().position(|x| *x == k);
    let int = |i: usize| t.get(i).and_then(|x| x.parse::<i64>().ok());
    let a = at("a")?;
    let me = Me {
        id: t.first()?.parse().ok()?,
        f44: f3(&t, at("f44")? + 1)?,
        t23c: hexf(t.get(at("t")? + 1)?)?,
        m1350: f3(&t, at("m")? + 1)?,
        alive: int(a + 1)? != 0,
        check: int(a + 2)? != 0,
        state: int(a + 3)? as i32,
        top_state: int(a + 4)? as i32,
        cur46: int(a + 5)? != 0,
        top_flags: u32::from_str_radix(t.get(a + 6)?, 16).ok()?,
        weight: hexf(t.get(at("w")? + 1)?)?,
        pos: f3(&t, at("p")? + 1)?,
        firepos: f3(&t, at("fp")? + 1)?,
        player: int(at("pl")? + 1)? != 0,
        ai: int(at("ai")? + 1)? != 0,
    };
    let n_at = at("n")?;
    let n = int(n_at + 1)? as usize;
    let mut k = n_at + 2;
    let mut ts = Vec::with_capacity(n);
    for _ in 0..n {
        let id = t.get(k)?.parse().ok()?;
        let ty = t.get(k + 1)?.parse().ok()?;
        let dist_sq = hexf(t.get(k + 2)?)?;
        k += 3;
        let seal = if t.get(k) == Some(&"-") {
            k += 1;
            None
        } else {
            let i = |j: usize| t.get(k + j).and_then(|x| x.parse::<i64>().ok());
            let s = Other {
                active: i(0)? != 0,
                state: i(1)? as i32,
                weight: hexf(t.get(k + 2)?)?,
                pos: f3(&t, k + 3)?,
                ai: i(6)? != 0,
                carries_me: i(7)? != 0,
                carried_by_me: i(8)? != 0,
            };
            k += 9;
            Some(s)
        };
        ts.push(Target { id, ty, dist_sq, seal });
    }
    Some((me, ts))
}

/// An `[ai] D <id> <moved> f44 <xyz> m <xyz> ac <b>` line (after `[ai] D `): (id, the answer).
pub fn parse_d(rest: &str) -> Option<(u32, Out)> {
    let t: Vec<&str> = rest.split_whitespace().collect();
    let at = |k: &str| t.iter().position(|x| *x == k);
    Some((
        t.first()?.parse().ok()?,
        Out {
            moved: t.get(1)? == &"1",
            f44: f3(&t, at("f44")? + 1)?,
            m1350: f3(&t, at("m")? + 1)?,
            alt_chars: t.get(at("ac")? + 1)? == &"1",
            alerts: Vec::new(),
        },
    ))
}

/// One CollidePlayers call of a record: its frame, inputs, the answer and the level-1 alerts
/// (`[ai] A 1 <ai> <who> ...`) logged inside it.
#[derive(Clone, Debug)]
pub struct Call {
    pub frame: usize,
    pub me: Me,
    pub targets: Vec<Target>,
    pub out: Out,
}

/// Every C/D pair of a record, in order (the A 1 lines between them as the answer's alerts).
pub fn calls(log: &str) -> Vec<Call> {
    let mut v = Vec::new();
    let mut frame = 0usize;
    let mut open: Option<(Me, Vec<Target>, Vec<(u32, u32)>)> = None;
    for line in log.lines() {
        if let Some(rest) = line.strip_prefix("[sim] F ") {
            frame = rest.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(frame);
        } else if let Some(rest) = line.strip_prefix("[ai] C ") {
            open = parse_c(rest).map(|(m, t)| (m, t, Vec::new()));
        } else if let Some(rest) = line.strip_prefix("[ai] A 1 ") {
            if let Some(o) = open.as_mut() {
                let t: Vec<&str> = rest.split_whitespace().collect();
                if let (Some(a), Some(b)) = (t.first().and_then(|x| x.parse().ok()), t.get(1).and_then(|x| x.parse().ok())) {
                    o.2.push((a, b));
                }
            }
        } else if let Some(rest) = line.strip_prefix("[ai] D ") {
            if let (Some((me, targets, alerts)), Some((id, mut out))) = (open.take(), parse_d(rest))
                && id == me.id
            {
                out.alerts = alerts;
                v.push(Call { frame, me, targets, out });
            }
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweep_head_on() {
        // a mover of radius 6 at the origin moving +x by 10 against one of radius 6 at x = 14: it
        // touches when its centre is 12 away, at t = 0.2
        let (hit, n) = sweep([14.0, 0.0, 0.0], 6.0, 19.1, [0.0, 0.0, 0.0], 6.0, 19.1, [10.0, 0.0, 0.0]).unwrap();
        assert!((hit[0] - 2.0).abs() < 1e-5 && hit[1] == 0.0 && hit[2] == 0.0);
        assert_eq!(n, [-1.0, 0.0, 0.0]);
        // above it: no overlap in height
        assert!(sweep([14.0, 0.0, 0.0], 6.0, 19.1, [0.0, 30.0, 0.0], 6.0, 19.1, [10.0, 0.0, 0.0]).is_none());
    }
}
