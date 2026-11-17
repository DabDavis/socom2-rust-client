//! The grenade's throw (lane S23), written from the decomp's `zseal/seal_body.cpp`
//! (CZSealBody::GetThrowAnim, BeginThrowItem), `zseal/seal.cpp` (func_005499E0: whether the throw is
//! clear), `zseal/seal_throw.h` (CDynGrenade::Initalize), `zseal/seal_control.cpp` (CDynGrenade's
//! ComputeMaxVel, ComputeElevOfs, ComputeTimeToImpact), `ai/ai_util.cpp` (ai::quadratic, elevate)
//! and `zseal/seal_dyn.cpp` (dynamics.rdr's THROW_PARAMS).
//!
//! The controller's pull (CSealCtrl::PreTick's `m_throwing`, the power eased from the fire button's
//! pressure, the let-go) and the kit's part (HandleFireWeapon's throw, TickExplosives' wait and
//! launch) are `crate::kit`'s; this module is the geometry they read.
//!
//! Lane S26: a peeking SEAL's toss (statePeek: TossGrenadePeekRight under blend 30 or 32 -- the
//! fraction 0.55 from the right lean's point --, TossGrenadePeekLeft under 29 or 31 at 0.87 from the
//! left's); func_005499E0 asks no segment of a peek (clear without a look).
//! Refused: GetThrowAnim's none (any other state, a peek under none of the four: the kit then
//! clears its wait -- not met).

type R<T> = Result<T, &'static str>;
type P = [f32; 3];

/// `CharacterDynamics::m_throw_params` (dynamics.rdr's THROW_PARAMS, the constructor's defaults
/// under it): the abort threshold, the reach standing and crouched, the toss's power threshold and
/// its aim threshold (the sine of the record's degrees when given).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThrowParams {
    pub abort: f32,
    pub dist_stand: f32,
    pub dist_crouch: f32,
    pub toss_power: f32,
    pub toss_aim: f32,
}

impl ThrowParams {
    /// CharacterDynamics's reader: each tag found over the constructor's value; the toss's aim
    /// threshold made `sinf(DEG2RAD * x)` only when the record has it.
    pub fn read(r: &gamez::rdr::Value) -> ThrowParams {
        let mut t = ThrowParams { abort: 0.15, dist_stand: 600.0, dist_crouch: 300.0, toss_power: 0.6, toss_aim: 0.3 };
        let Some(b) = gamez::rdr::findtag(r, b"THROW_PARAMS").and_then(|f| f.value()) else {
            return t;
        };
        let get = |tag: &[u8], d: &mut f32| -> bool {
            let mut v = [*d];
            let ok = gamez::rdr::find_real(b, tag, &mut v);
            if ok {
                *d = v[0];
            }
            ok
        };
        get(b"abort_threshold", &mut t.abort);
        get(b"max_distance_stand", &mut t.dist_stand);
        get(b"max_distance_crouch", &mut t.dist_crouch);
        get(b"toss_power_threshold", &mut t.toss_power);
        if get(b"toss_aim_threshold", &mut t.toss_aim) {
            t.toss_aim = (0.017453292f32 * t.toss_aim).sin();
        }
        t
    }
}

/// What GetThrowAnim reads of the SEAL.
#[derive(Clone, Copy, Debug)]
pub struct Thrower {
    /// `m_state` (0 stand, 1 crouch, 2 prone, 3 peek).
    pub state: i32,
    pub vel_m: P,
    /// `m_aim_goal.y`.
    pub aim_y: f32,
    /// (lane S26) a peek's lean as GetThrowAnim asks IsCurrentBlend: 1 under 30 or 32 (right), -1
    /// under 29 or 31 (left), 0 under neither (read only in state 3).
    pub lean: i32,
}

/// GetThrowAnim's answer: the anim's `AnimTypes` name, the fraction into it the item leaves at and
/// the point it leaves from (the body's space).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThrowAnim {
    pub anim: &'static str,
    pub frac: f32,
    pub p: P,
}

fn toss(tp: &ThrowParams, power: f32, aim_y: f32) -> bool {
    power < tp.toss_power && aim_y < tp.toss_aim
}

/// `CZSealBody::GetThrowAnim(power, ...)`: by the state -- standing a throw or (below both toss
/// thresholds) a toss; crouched a throw, standing's when moving (velM squared past 225); prone a
/// throw or a toss; peeking the side's toss by the lean (lane S26). `None`: any other state, or a
/// peek under none of the lean's blends (GetThrowAnim's false).
pub fn throw_anim(tp: &ThrowParams, s: &Thrower, power: f32) -> R<Option<ThrowAnim>> {
    let toss = toss(tp, power, s.aim_y);
    const STAND_THROW: P = [3.343816, 19.34775, 3.913763];
    const STAND_TOSS: P = [3.13, 13.8, -10.5];
    const CROUCH_THROW: P = [6.05, 15.59, 1.96];
    const PRONE_THROW: P = [6.29, 15.05, -0.97];
    const PRONE_TOSS: P = [2.39, 7.87, -8.53];
    let v = s.vel_m;
    let moving = v[0] * v[0] + v[1] * v[1] + v[2] * v[2] > 225.0;
    Ok(Some(match s.state {
        0 => {
            if toss {
                ThrowAnim { anim: "TossGrenade", frac: 0.69, p: STAND_TOSS }
            } else {
                ThrowAnim { anim: "ThrowGrenade", frac: 0.46, p: STAND_THROW }
            }
        }
        1 => {
            if moving {
                ThrowAnim { anim: "ThrowGrenade", frac: 0.46, p: STAND_THROW }
            } else {
                ThrowAnim { anim: "CrouchThrowGrenade", frac: 0.7, p: CROUCH_THROW }
            }
        }
        2 => {
            if toss {
                ThrowAnim { anim: "ProneTossGrenade", frac: 0.56, p: PRONE_TOSS }
            } else {
                ThrowAnim { anim: "ProneThrowGrenade", frac: 0.66, p: PRONE_THROW }
            }
        }
        3 => match s.lean {
            1 => ThrowAnim {
                anim: "TossGrenadePeekRight",
                frac: 0.55,
                p: [7.8, 10.13, -5.31],
            },
            -1 => ThrowAnim {
                anim: "TossGrenadePeekLeft",
                frac: 0.87,
                p: [-8.83, 11.47, -6.48],
            },
            _ => return Ok(None),
        },
        _ => return Ok(None),
    }))
}

/// `CMatrix::Transform(p)` (the port's `_TransformPointXYZ`), the matrix's rows the axes.
pub fn transform(m: &[f32; 16], v: P) -> P {
    std::array::from_fn(|k| m[k] * v[0] + m[4 + k] * v[1] + m[8 + k] * v[2] + m[12 + k])
}

/// `TransformVectors(m, p)`: the rows' 3x3 part.
pub fn rotate(m: &[f32; 16], v: P) -> P {
    std::array::from_fn(|k| {
        let a = v[0] * m[k];
        let b = v[1] * m[4 + k];
        let d = v[2] * m[8 + k];
        a + b + d
    })
}

/// The node's matrix: `m_quat`'s rotation and the node's place.
pub fn node_matrix(quat: &[f32; 4], pos: P) -> [f32; 16] {
    let mut m = gamez::chars::IDENTITY;
    gamez::chars::quat_to_matrix(quat, &mut m);
    m[12..15].copy_from_slice(&pos);
    m
}

/// func_005499E0's segment (OVL2 0x5499E0): the throw's point GetThrowAnim gives (its z held at 0
/// or more) to a point ahead by the state (a toss's nearer), both through the node's matrix --
/// `None` for a state with none (the throw clear without a look) or no throw anim (not clear:
/// `Some(None)` is never made; the caller treats GetThrowAnim's none as not clear).
pub fn clear_segment(tp: &ThrowParams, s: &Thrower, power: f32, m: &[f32; 16]) -> R<Option<Option<(P, P)>>> {
    let Some(a) = throw_anim(tp, s, power)? else {
        return Ok(Some(None));
    };
    let toss = toss(tp, power, s.aim_y);
    let ahead: P = [1.155273, 13.35443, -15.75];
    let to = match s.state {
        0 => {
            if toss {
                [3.457066, 12.454332, -10.0]
            } else {
                ahead
            }
        }
        1 => [0.924411, 10.631366, -12.1],
        2 => {
            if toss {
                [1.819537, 5.580177, -10.6]
            } else {
                [0.59401, 9.082238, -6.75]
            }
        }
        _ => return Ok(None),
    };
    let mut from = a.p;
    if from[2] < 0.0 {
        from[2] = 0.0;
    }
    Ok(Some(Some((transform(m, from), transform(m, to)))))
}

/// `ai::quadratic(a, b, c)`: the real roots, none when the discriminant is negative (or a and b
/// both 0); the linear case's root in r2 alone.
fn quadratic(a: f32, b: f32, c: f32) -> Option<(f32, f32)> {
    if a != 0.0 {
        let d = b * b - 4.0 * a * c;
        let inv = 1.0f32 / (2.0 * a);
        if d > 0.0 {
            let d = d.sqrt();
            Some((inv * (-b + d), inv * (-b - d)))
        } else if d < 0.0 {
            None
        } else {
            let r = -b * inv;
            Some((r, r))
        }
    } else {
        // (never with a = -49)
        None
    }
}

/// A thrown grenade's launch (`CDynGrenade`): its place and velocity, and `m_18` (the time to
/// impact the solve found).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Launch {
    pub pos: P,
    pub vel: P,
    pub t: f32,
}

/// `CDynGrenade::Initalize(m, aim, dist, power, p)` (seal_throw.h): ComputeMaxVel's answer (its
/// time, named the most speed), the aim's elevation held to [0, 0.9599311] plus the power's offset
/// (10 to 12 degrees), the speed lerped from 5% of it, the time to impact; from the range (the
/// static is true): the speed from the time and the point, held to [0, max], the direction toward
/// the point the reach leaves, elevated; turned into the world by the matrix, the point through it.
pub fn initalize(m: &[f32; 16], aim: P, dist: f32, power: f32, p: P) -> Launch {
    let height = p[1];
    // ComputeMaxVel(dist, height): v = sqrt(2 (height + 1 * dist) / 98), t = dist / (0.707107 v)
    let g = -98.0f32;
    let v = (2.0f32 * (height + 1.0f32 * dist) / -g).sqrt();
    let maxvel = dist / (0.707107f32 * v);
    let mut elev = aim[1].asin();
    if elev > 0.9599311 {
        elev = 0.9599311;
    } else if elev < 0.0 {
        elev = 0.0;
    }
    // ComputeElevOfs(power)
    let mut d = 10.0f32 * (1.0 - power) + 12.0f32 * power;
    d *= 0.017453292;
    elev += d;
    let (s, c) = (elev.sin(), elev.cos());
    let mut speed = (0.05f32 * maxvel) * (1.0 - power) + maxvel * power;
    // ComputeTimeToImpact(speed * c, speed * s, height)
    let scale = speed * c;
    let t = scale * quadratic(-49.0, speed * s, height).map_or(0.0, |(t0, t1)| if t0 >= t1 { t0 } else { t1 });
    speed = (t * t + (p[0] * p[0] + p[2] * p[2]) + 2.0f32 * t * p[2]).sqrt();
    if speed > maxvel {
        speed = maxvel;
    } else if speed < 0.0 {
        speed = 0.0;
    }
    let mut vel = [-p[0], 0.0, -(t + p[2])];
    let len = (vel[0] * vel[0] + vel[1] * vel[1] + vel[2] * vel[2]).sqrt();
    if len != 0.0 {
        let inv = 1.0f32 / len;
        vel = vel.map(|x| x * inv);
    }
    // ai::elevate(vel, s, c)
    vel[0] *= c;
    vel[2] *= c;
    vel[1] = s;
    let vel = rotate(m, vel);
    let q = transform(m, p);
    Launch { pos: q, vel: vel.map(|x| x * speed), t }
}
