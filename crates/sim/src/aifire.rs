//! Lane ai16: an AI SEAL's shot -- from its decision to its round's direction -- written from the decomp's
//! `zseal/seal_ai.cpp` (CSealCtrlAi::AttackTick's firing path, OVL2 0x563E10: the spray func_005659E0, the fire
//! parameters func_0055F3B0, their working-out func_0055F0A0 with its straight shot func_0055ECC0, FireWhenReady
//! 0x563BD0), `zkit/seal_kit.cpp` (CZKit's fire frame for an AI: the direction in the body's frame,
//! CSealCtrlAi::PerturbAimVector 0x5C9250, GetAccuracyFactor 0x5C9270) and `ai/ai_target.cpp`
//! (CAiTarget::ModifyAimDir, OVL2 0x60A000).
//!
//! What a shot is made of: the kit's fire takes the aim point less the fire position, normalised and turned
//! into the body's frame by the conjugate of `m_quat` -- when the aim point is valid and the weapon-up's zoom
//! past 0.9 (or the body in state 2) -- else, for an AI, `m_aim_dir` (`m_1440`, already the body's frame: a spray's
//! `SetAimDirR(unit_nz)`); then ModifyAimDir on the AI's own target: while the target's count `m_40` lasts it is
//! counted down and the shot thrown WIDE (`Rfloat(-25, 25)` across and `Rfloat(-12.5, -25)` down, over the range);
//! else the accuracy (`m_fire.m_spread`, 0 in a spray) saturated -- 1 no noise, any other two draws of
//! `Rfloat(-10, 10)` scaled by the inaccuracy over the range; the noise added, normalised, turned back by `m_quat`.
//! A target's count is set to `m_44` (ceil of a tuning times the difficulty) each time it comes into sight
//! (OnSetVisible) and by a spray (func_0060A2D0): the first shots at a newly seen enemy go wide by design.
//!
//! Refused (`Err`), never guessed: a turret's fire (`m_eb8`), a lobbed shot (flag 0x20000: the arc), a throw
//! (0x40000: ComputeThrowFireParams), a rocket (0x80000 aims from the body's place: written, the trigger's
//! double let-go returned).
use crate::accuracy::normalize;
use crate::body::{Quat, Vu0};

type R<T> = Result<T, &'static str>;
type P = [f32; 3];

/// `Rfloat(min, max)`'s value (zkit.h: `min + (max - min) * 4.656613e-10f * rand()`, the range zero: no draw).
pub fn rfloat(min: f32, max: f32, draw: &mut dyn FnMut() -> i32) -> f32 {
    let range = max - min;
    if range == 0.0 {
        return min;
    }
    let r = 4.656613e-10f32 * draw() as f32;
    min + range * r
}

/// The parts of the AI's own target (`CAiTarget`, the controller's 0x67C) the aim reads.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AimTarget {
    /// CTarget::m_distSq (0x10), m_dist (0x14), m_flags (0x2c: bit 0 the range computed)
    pub dist_sq: f32,
    pub dist: f32,
    pub flags: u32,
    /// the wide shots left (0x40) and their count when the target comes into sight (0x44)
    pub n40: i32,
    pub n44: i32,
    /// m_aim_noise (0x34)
    pub noise: P,
}

impl AimTarget {
    /// CTarget::GetRange: worked out on first use.
    pub fn range(&mut self) -> f32 {
        if self.flags & 1 == 0 {
            self.dist = self.dist_sq.sqrt();
            self.flags |= 1;
        }
        self.dist
    }
}

/// CAiTarget::ModifyAimDir (OVL2 0x60A000): the noise worked out (see the module) and added, normalised. The
/// angle (aiAccuracyAngle) is passed and never read.
pub fn modify_aim_dir(t: &mut AimTarget, v: P, accuracy: f32, draw: &mut dyn FnMut() -> i32) -> P {
    let range = t.range();
    if t.n40 <= 0 {
        let acc = accuracy.clamp(0.0, 1.0);
        let acc = if accuracy.is_nan() { accuracy } else { acc };
        if acc == 1.0 {
            t.noise = [0.0; 3];
        } else if range > 0.0 {
            let x = (1.0 - acc) * rfloat(-10.0, 10.0, draw) / range;
            let y = (1.0 - acc) * rfloat(-10.0, 10.0, draw) / range;
            t.noise = [x, y, 0.0];
        }
    } else {
        t.n40 -= 1;
        if range > 0.0 {
            let x = rfloat(-25.0, 25.0, draw) / range;
            let y = rfloat(-25.0 * 0.5, -25.0, draw) / range;
            t.noise = [x, y, 0.0];
        }
    }
    let s = [v[0] + t.noise[0], v[1] + t.noise[1], v[2] + t.noise[2]];
    normalize(s)
}

/// (lane n50) What decides how many draws [`modify_aim_dir`] makes, known before the body's Tick: the wide shots left
/// (`n40`), the accuracy at 1 (no noise drawn under the wide shots' count) and the range positive. Each projectile draws
/// two or none, the wide shots counted down as `modify_aim_dir` does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AimCount {
    pub n40: i32,
    pub acc_one: bool,
    pub range_pos: bool,
}

impl AimCount {
    /// From the inputs `modify_aim_dir` reads (the target's distance squared, the wide shots left, the spread).
    pub fn of(dist_sq: f32, n40: i32, accuracy: f32) -> AimCount {
        let acc = accuracy.clamp(0.0, 1.0);
        let acc = if accuracy.is_nan() { accuracy } else { acc };
        AimCount { n40, acc_one: acc == 1.0, range_pos: dist_sq.sqrt() > 0.0 }
    }
    /// The draws `rounds` projectiles make (each [`modify_aim_dir`]'s two Rfloats or none), `n40` counted down.
    pub fn draws(&mut self, rounds: u32) -> u32 {
        let mut d = 0;
        for _ in 0..rounds {
            if self.n40 <= 0 {
                if !self.acc_one && self.range_pos {
                    d += 2;
                }
            } else {
                self.n40 -= 1;
                if self.range_pos {
                    d += 2;
                }
            }
        }
        d
    }
}

/// Where CZKit's fire frame takes an AI's direction from (seal_kit.cpp's fire, no turret).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DirSrc {
    /// the aim point (`m_1458`) less the fire position, normalised, turned into the body's frame
    Point(P),
    /// `m_aim_dir` (`m_1440`), the body's frame already
    DirM(P),
}

/// The fire frame's choice: the aim point valid and (the zoom past 0.9 or the body in state 2) -- else an AI's
/// `m_aim_dir`. A turret (`m_eb8`) refused.
pub fn dir_src(aim_point_valid: bool, zoom: f32, state: u32, aim_point: P, aim_dir: P, turret: bool) -> R<DirSrc> {
    if turret {
        return Err("a turret's fire (m_eb8: Virtual60/68, not written)");
    }
    Ok(if aim_point_valid && (zoom > 0.9 || state == 2) { DirSrc::Point(aim_point) } else { DirSrc::DirM(aim_dir) })
}

/// An AI's round's direction (CZKit's fire frame for an AI, one projectile): the body's-frame direction, thrown off
/// by CSealCtrlAi::PerturbAimVector (`m_target.ModifyAimDir(v, m_fire.m_spread, aiAccuracyAngle)`), turned back by
/// `m_quat` on VU0. Returns (the body's-frame direction before the noise, the world direction).
pub fn fire_dir(
    vu0: &mut Vu0,
    quat: &Quat,
    src: DirSrc,
    fp: P,
    t: &mut AimTarget,
    spread: f32,
    draw: &mut dyn FnMut() -> i32,
) -> R<(P, P)> {
    let local = match src {
        DirSrc::Point(pt) => {
            let v = normalize([pt[0] - fp[0], pt[1] - fp[1], pt[2] - fp[2]]);
            let q = quat.0;
            let c = Quat([-q[0], -q[1], -q[2], q[3]]);
            vu0.apply(&c, v).ok_or("CQuat::Apply's VU0 run")?
        }
        DirSrc::DirM(d) => d,
    };
    let p = modify_aim_dir(t, local, spread, draw);
    let w = vu0.apply(quat, p).ok_or("CQuat::Apply's VU0 run")?;
    Ok((local, w))
}

/// What func_005659E0 (the spray kept up) did to the controller.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spray {
    /// it fired (AttackTick returns WillFireWeapon then)
    pub fired: bool,
    /// m_spraytimer after
    pub timer: f32,
}

/// func_005659E0 (OVL2 0x5659E0): none for a Navy SEAL or with the timer out; the item in hand empty stops it;
/// else the timer run down by dT (stopped at 0), and -- the caller's effects when `fired` -- `m_fire.m_spread` 0,
/// the target's wide count reset (func_0060A2D0: `m_40 = m_44`), the kit on AUTOFIRE, SetTrigger(true, 0).
pub fn spray(navy: bool, timer: f32, cur_item_has_ammo: bool, dt: f32) -> Spray {
    if navy || !(timer > 0.0) {
        return Spray { fired: false, timer };
    }
    if !cur_item_has_ammo {
        return Spray { fired: false, timer: 0.0 };
    }
    let mut t = timer - dt;
    if t <= 0.0 {
        t = 0.0;
    }
    Spray { fired: true, timer: t }
}

/// AI_FIREPARAMS' flags and the members the shot reads (zseal.h).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FireParams {
    pub flags: u32,
    pub item: u8,
    pub target_pos: P,
    pub target_vel: P,
    pub look_dir_w: P,
    pub aim_point_w: P,
    pub aim_dir_m: P,
    pub timeout: f32,
    pub dist: f32,
    pub spread: f32,
    pub delay: f32,
}

fn launcher_id(id: u8) -> bool {
    (121..=128).contains(&id)
}
fn rocket_id(id: u8) -> bool {
    matches!(id, 151..=153)
}
fn automatic_id(id: u8) -> bool {
    matches!(id, 142 | 143 | 171..=179)
}

/// func_0055F3B0 (OVL2 0x55F3B0): the fire parameters set up from the kit for a target, unless flag 0x4000000 holds
/// them -- reset (the fields this module carries zeroed), the item, the target's spot and velocity, `flags | 0x10000`;
/// a launcher 0x60000 + 0x40 with a 0.5 s delay, a rocket 0x80000, an automatic on a fire mode past 3 0x20000 + 0x40
/// with the delay. Whether it set them up.
pub fn setup(p: &mut FireParams, item: u8, fire_mode: i32, pos: P, vel: P, flags: u32) -> bool {
    if p.flags & 0x4000000 != 0 {
        return false;
    }
    *p = FireParams { item, target_pos: pos, target_vel: vel, flags: flags | 0x10000, ..FireParams::default() };
    if launcher_id(item) {
        p.flags |= 0x60000;
        p.delay = 0.5;
        p.flags |= 0x40;
    } else if rocket_id(item) {
        p.flags |= 0x80000;
    } else if automatic_id(item) && fire_mode > 3 {
        p.flags |= 0x20000;
        p.delay = 0.5;
        p.flags |= 0x40;
    }
    true
}

/// func_0055ECC0's straight shot (OVL2 0x55ECC0, flag 0x20000 clear): from the SEAL's target spot (`GetTargetPosW`)
/// at the target's spot -- led under flag 2 ([`lead_target_g`] with the SEAL's m_velW and the weapon's muzzle
/// velocity) --, the look along it, the aim point the
/// spot, the model's aim down -z, flags 0xC00000 then 0x1000000 (item 11: 0x2000000 set, 0x800000 cleared), the
/// distance. A lob (0x20000) refused.
pub fn straight(p: &mut FireParams, from: P, from_vel: P, muzzle: f32) -> R<bool> {
    if p.flags & 0x20000 != 0 {
        return Err("func_0055ECC0's lob (flag 0x20000: the arc, not written)");
    }
    let target = if p.flags & 2 != 0 {
        // (no meeting: `target` is the stack's leftovers in the game -- refused)
        lead_target_g(from, from_vel, muzzle, p.target_pos, p.target_vel).ok_or("func_0055ECC0's lead met no root (the target left unset)")?
    } else {
        p.target_pos
    };
    let d = [target[0] - from[0], target[1] - from[1], target[2] - from[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let dn = if len != 0.0 {
        let inv = 1.0f32 / len;
        [d[0] * inv, d[1] * inv, d[2] * inv]
    } else {
        d
    };
    p.aim_point_w = target;
    p.look_dir_w = dn;
    p.aim_dir_m = [0.0, 0.0, -1.0];
    p.flags |= 0xC00000;
    p.dist = len;
    p.flags |= 0x1000000;
    if p.item == 11 {
        p.flags = (p.flags & !0x800000) | 0x2000000;
    }
    Ok(true)
}

fn dot(a: P, b: P) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// CAi::LeadTargetG (ai/ai_util.cpp): where to aim from `a` moving at `b` with a shot of speed `t` to meet `c` moving
/// at `d` -- the two over the time as velocities, the meeting a root of their quadratic; None without one (t 0, or
/// `1 - v.v <= 0`).
pub fn lead_target_g(a: P, b: P, t: f32, c: P, d: P) -> Option<P> {
    if t == 0.0 {
        return None;
    }
    let inv = 1.0f32 / t;
    let w = [(c[0] - a[0]) * inv, (c[1] - a[1]) * inv, (c[2] - a[2]) * inv];
    let u = [d[0] - b[0], d[1] - b[1], d[2] - b[2]];
    let v = [u[0] * inv, u[1] * inv, u[2] * inv];
    let k = 1.0 - dot(v, v);
    if k <= 0.0 {
        return None;
    }
    let vw = dot(v, w);
    let s = (vw + (k * dot(w, w) + vw * vw).sqrt()) / k;
    let v = [u[0] * s, u[1] * s, u[2] * s];
    Some([c[0] + v[0], c[1] + v[1], c[2] + v[2]])
}

/// What func_0055F0A0's spread reads: the weapon's accuracy at the distance (CAiWepHint::GetWeaponAccuracy, or 1
/// in AI state 4), the row's first figure (`data_0064FE60[difficulty][0]`; a Navy SEAL's 1.5), the target's SEAL
/// down (state 2: halved, not for a Navy SEAL), GetAccuracyFactor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpreadIn {
    pub weapon_acc: f32,
    pub row: f32,
    pub navy: bool,
    pub target_down: bool,
    pub acc_factor: f32,
}

/// func_0055F0A0's spread: `f * (acc * GetAccuracyFactor())` held to [0, 1], acc held to [0.25, 1] first.
pub fn spread(i: &SpreadIn) -> f32 {
    let acc = i.weapon_acc.clamp(0.25, 1.0);
    let mut f = if i.navy { 1.5 } else { i.row };
    if !i.navy && i.target_down {
        f *= 0.5;
    }
    (f * (acc * i.acc_factor)).clamp(0.0, 1.0)
}

/// CSealCtrlAi::GetAccuracyFactor (OVL2 0x5C9270): `m_d4`, x1.25 crouched, x1.5 prone, x0.7 moving faster than 25
/// (`ai::is_moving(velW, 625)`: the squared speed past 625), x `m_70c`. Stance: 0 stand, 1 crouch, 2 prone.
pub fn accuracy_factor(d4: f32, stance: u8, vel_w: P, m70c: f32) -> f32 {
    let mut f = d4;
    match stance {
        2 => f *= 1.5,
        1 => f *= 1.25,
        _ => {}
    }
    if vel_w[0] * vel_w[0] + vel_w[1] * vel_w[1] + vel_w[2] * vel_w[2] > 625.0 {
        f *= 0.7;
    }
    f * m70c
}

/// func_0055F0A0 (OVL2 0x55F0A0) on a held-off shot (flag 0x4000000 clear): the straight shot worked out, flag
/// 0x200000 set and the timeout cleared, the spread; whether 0x200000 is on. `from` the SEAL's GetTargetPosW.
pub fn work_out(p: &mut FireParams, from: P, from_vel: P, muzzle: f32, si: Option<&SpreadIn>) -> R<bool> {
    if p.flags & 0x4000000 == 0 {
        if p.flags & 0x40000 != 0 {
            return Err("func_0055F0A0's throw (ComputeThrowFireParams: not written)");
        }
        if p.flags & 0x80000 != 0 {
            return Err("func_0055F0A0's rocket (func_0055EBE0 with the trigger let go twice: not wired)");
        }
        if straight(p, from, from_vel, muzzle)? {
            if p.flags & 0x2000000 != 0 && p.look_dir_w[1] != 0.0 {
                p.look_dir_w[1] = 0.0;
                let l = (p.look_dir_w[0] * p.look_dir_w[0] + p.look_dir_w[2] * p.look_dir_w[2]).sqrt();
                if l != 0.0 {
                    let inv = 1.0 / l;
                    p.look_dir_w[0] *= inv;
                    p.look_dir_w[2] *= inv;
                }
            }
            p.flags |= 0x200000;
            p.timeout = 0.0;
            p.spread = spread(si.ok_or("func_0055F0A0's spread (the weapon's AI accuracy, the difficulty row)")?);
        }
    }
    Ok(p.flags & 0x200000 != 0)
}

/// What FireWhenReady (OVL2 0x563BD0) reads besides the parameters, each its callee's answer: the body's facing
/// along the look (`-m_matrix[2] . look`, flag 0x2000000), CanFire(true, true), ai::CheckLineOfFire (8 of slack,
/// flag 0x800000), the aim set (func_0060F9F0 under 0x100000, func_0060FA90 under 0x400000), the aim's dot
/// (func_0060F9B0) and the weapon's state after SetWeaponState(1) (flag 0x1000000).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReadyIn {
    pub facing_dot: f32,
    pub can_fire: bool,
    pub line_of_fire: bool,
    pub aim_set: bool,
    pub aim_dot: f32,
    pub weapon_state: u32,
}

/// FireWhenReady: the time run up; the facing within acos 0.92 under 0x2000000; CanFire and the line of fire; the
/// aim set by its flag (neither: the two aim flags dropped, the time restarted, no shot); under 0x1000000 the aim
/// within acos 0.98 with the weapon's state 1; under 0x40 the delay run down first. Whether to fire.
pub fn fire_when_ready(p: &mut FireParams, i: &ReadyIn, dt: f32) -> bool {
    p.timeout += dt;
    if p.flags & 0x2000000 != 0 && i.facing_dot < 0.92 {
        return false;
    }
    let mut fire = i.can_fire && (p.flags & 0x800000 == 0 || i.line_of_fire);
    if fire {
        if p.flags & 0x100000 != 0 || p.flags & 0x400000 != 0 {
            fire = i.aim_set;
        } else {
            p.flags &= !0x4200000;
            p.timeout = 0.0;
            fire = false;
        }
        if fire && p.flags & 0x1000000 != 0 {
            fire = i.aim_dot > 0.98 && i.weapon_state == 1;
        }
        if fire && p.flags & 0x40 != 0 {
            p.delay -= dt;
            fire = p.delay <= 0.0;
        }
    }
    fire
}

/// One entry of the shooter's target list as ai::CheckLineOfFire reads it: whether it is the target's own entity,
/// whether its entity lives and shares a side with the shooter (`m_team & m_team`), its place (`m_posW`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LofEntry {
    pub is_target: bool,
    pub alive: bool,
    pub friend: bool,
    pub pos: P,
}

/// ai::CheckLineOfFire (ai/ai_target.cpp, OVL2 0x609DF0): no target (or none with an entity) is clear; else the
/// shooter's target list walked in its order -- the target's own entry met first is clear, a live friend before it
/// standing within `radius` of the line from the shooter to the target (each place raised by half of 18;
/// `CPnt3D::DistToVector`'s on-the-segment answer, an endpoint's not counted) is not; a list without the target is
/// not clear. No ray: a friend in the way, not the world.
pub fn check_line_of_fire(target: Option<P>, shooter: P, list: &[LofEntry], radius: f32) -> bool {
    let Some(t) = target else { return true };
    let half = 0.5f32 * 18.0f32;
    let from = [shooter[0], shooter[1] + half, shooter[2]];
    let to = [t[0], t[1] + half, t[2]];
    for e in list {
        if e.is_target {
            return true;
        }
        if e.alive && e.friend {
            let p = [e.pos[0], e.pos[1] + half, e.pos[2]];
            let (on, _, d) = crate::ai::dist_to_vector(p, from, to);
            if on && d < radius {
                return false;
            }
        }
    }
    false
}

/// DropAim (seal_ai.cpp's inline): the two aim flags off (0x4200000), the time restarted.
pub fn drop_aim(p: &mut FireParams) {
    p.flags &= !0x4200000;
    p.timeout = 0.0;
}

/// What AttackTick's firing tail reads (from `fp = &m_fire` on, the gate passed): the target entity's
/// GetTargetPosW and m_velW, the item in hand and its fire mode, the SEAL's own spot and velocity, the weapon's
/// muzzle velocity, func_0055F0A0's spread inputs, and FireWhenReady's answers ([`ReadyIn`]: the body's facing, its
/// CanFire, the line of fire, SetAimPointW's answer, the aim's dot after SetWeaponState(1), the weapon's state).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TailIn {
    pub dt: f32,
    pub target_pos: P,
    pub target_vel: P,
    pub item: u8,
    pub fire_mode: i32,
    pub from: P,
    pub from_vel: P,
    pub muzzle: f32,
    pub spread: Option<SpreadIn>,
}

/// What the tail did: whether func_0055F0A0 ran (the timer expired: `m_744 > m_748` before the run-down), its
/// answer, FireWhenReady's (None when not asked), the trigger AttackTick set (`SetTrigger(f)`), whether the aim was
/// dropped, whether the timer ran out (func_00565D30 then the two rolled: the caller's, [`crate::airand`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TailOut {
    pub worked_out: bool,
    pub ok: bool,
    pub ready: Option<bool>,
    pub trigger: bool,
    pub dropped: bool,
    pub timer_out: bool,
}

/// CSealCtrlAi::AttackTick's firing tail (seal_ai.cpp, OVL2 0x563E10, after the aim cone): a held aim
/// (0x4000000) past 3 s dropped and the trigger words rolled (`roll`); not held, func_0055F3B0's setup with flag 6
/// (LeadTargetG: every AI shot led), `m_744` run down by dT and -- only when it was past `m_748` before -- the
/// parameters worked out ([`work_out`]); held, `m_744` run down and func_0055EAA0 (the throw asked, 0x40000: refused,
/// ComputeThrowFireParams not written; without 0x40000 it answers false). Then FireWhenReady (`ready`, called only when the aim is ok: it is handed the parameters to fill its
/// answers in) sets the trigger, else the trigger let go and the aim dropped; `m_744 <= 0` reported for the caller's
/// func_00565D30 and rolls. `tr` is airand's [`crate::airand::Trigger`].
pub fn attack_tail(
    p: &mut FireParams,
    tr: &mut crate::airand::Trigger,
    i: &TailIn,
    roll: &mut dyn FnMut(&mut crate::airand::Trigger),
    ready: &mut dyn FnMut(&mut FireParams) -> R<bool>,
) -> R<TailOut> {
    let mut o = TailOut::default();
    if p.flags & 0x4000000 != 0 && !(p.timeout <= 3.0) {
        drop_aim(p);
        roll(tr);
    }
    if p.flags & 0x4000000 == 0 {
        setup(p, i.item, i.fire_mode, i.target_pos, i.target_vel, 6);
        let expired = tr.m744 > tr.m748;
        tr.m744 -= i.dt;
        o.worked_out = expired;
        o.ok = expired && work_out(p, i.from, i.from_vel, i.muzzle, i.spread.as_ref())?;
    } else {
        tr.m744 -= i.dt;
        // func_0055EAA0(ai, fp, false) (seal_ai.cpp, OVL2 0x55EAA0): a shot asked for (0x4000000) answers only with
        // 0x40000 (the throw) too -- its ComputeThrowFireParams and FireWhenReady(fp, 0) not written; without it false
        if p.flags & 0x40000 != 0 {
            return Err("func_0055EAA0's throw (flags 0x4000000 + 0x40000: ComputeThrowFireParams): not written");
        }
        o.ok = false;
    }
    if o.ok {
        let f = ready(p)?;
        o.ready = Some(f);
        o.trigger = f;
    } else {
        o.trigger = false;
        drop_aim(p);
        o.dropped = true;
    }
    o.timer_out = tr.m744 <= 0.0;
    Ok(o)
}

/// A state's `CanAttack` (ai_states.h's virtual +0x24, seal_aistate.cpp's overrides): false for DEPLOY, SURRENDER,
/// CQBATTACK, PATHRECOVER, RESCUED, SUSPENDED, RELOAD, NOAMMO, HOSTAGE and STUNRESPONSE; ACTION's `m_84 == 0`, PURSUE's
/// `!(m_flags & 1)`, EVENT's `!(m_flags & 0xc)`; every other kind (CAiState's, SCRIPT's, FLEE's) true. `flags` the
/// state's m_flags where known; ACTION's m_84 is not carried: refused.
pub fn can_attack(kind: i32, flags: Option<u32>) -> R<bool> {
    Ok(match kind {
        4 | 6 | 14 | 16 | 17 | 18 | 20 | 21 | 23 | 28 => false,
        11 => return Err("CAiSAction::CanAttack (its m_84: the action's object, not carried)"),
        12 => flags.ok_or("CAiSPursue::CanAttack (its m_flags)")? & 1 == 0,
        25 => flags.ok_or("CAiSEvent::CanAttack (its m_flags)")? & 0xc == 0,
        _ => true,
    })
}

/// func_005F7470's bit 1 of `m_14` ("may attack", OVL2 0x5F7470): set, then cleared by any state on the stack (bottom
/// up) whose `CanAttack` answers false. `states` the stack's (kind, m_flags), the top first. The word is brought up to
/// date only when the stack is marked (bit 0: a push, a pop, a signal) -- the caller's.
pub fn may_attack(states: &[(i32, Option<u32>)]) -> R<bool> {
    let mut m = true;
    for &(k, f) in states.iter().rev() {
        if !can_attack(k, f)? {
            m = false;
        }
    }
    Ok(m)
}

/// func_00565B80 (OVL2 0x565B80): an attack let go -- out of a turret the body's weapon put in `state` and the aim
/// point dropped (func_0060FA90(0): the caller's, [`LetGo`]), the two trigger times rolled (`roll`: m_748 the first's,
/// m_744 that plus the second's -- [`crate::airand::Trigger::roll`], the game's stream), GOAL_SHOOT cleared,
/// SetTrigger(false).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LetGo {
    pub weapon_state: u32,
}

/// What AttackTick's head reads, each its callee's answer: the stack's "may attack" bit (`m_14 & 2`), the kit's item
/// in hand (`GetCurItem`'s id), the entity's team bit 0x40000 (a no-pistol team: item 11 refused), the weapon state's
/// three tests (`m_4c & 0x20`, the unit's `m_a4`, `m_aibit11`: any gives state 1, else 2), the own target
/// (func_0060A850: valid; TargetHeld: `m_6a8 & 0x200`; GetTimeSinceLastSighting) and `b` (the DI pool's budget left).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeadIn {
    pub may_attack: bool,
    pub item: Option<u8>,
    pub team_40000: bool,
    pub ws_one: bool,
    pub target: Option<(bool, f32)>,
    pub b: bool,
}

/// Where AttackTick's head left the tick (after the spray, which the caller runs first: [`spray`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Head {
    /// func_00565B80 with the state, returned false
    LetGo(LetGo),
    /// no item in hand, or item 11 on a 0x40000 team: returned false, nothing changed
    Out,
    /// the target held and the budget given: the body's weapon state set to 1, on to the weapon's choice
    Gate,
}

/// CSealCtrlAi::AttackTick's head (seal_ai.cpp, OVL2 0x563E10) after the spray: the stack's bit 2 clear -- let go in the
/// body's own weapon state (`body_ws`); no item -- out; a target not found (none, or not held and unseen past 3 s) --
/// let go in state 1 or 2 ([`HeadIn::ws_one`]); else the weapon state set to 1, and a target not held or no budget --
/// let go in state 1; else on ([`Head::Gate`]).
pub fn attack_head(i: &HeadIn, body_ws: u32) -> Head {
    if !i.may_attack {
        return Head::LetGo(LetGo { weapon_state: body_ws });
    }
    let Some(item) = i.item else { return Head::Out };
    if i.team_40000 && item == 11 {
        return Head::Out;
    }
    let ws = if i.ws_one { 1 } else { 2 };
    let found = match i.target {
        Some((held, since)) => held || !(since > 3.0),
        None => false,
    };
    if !found {
        return Head::LetGo(LetGo { weapon_state: ws });
    }
    if !i.target.is_some_and(|t| t.0) || !i.b {
        return Head::LetGo(LetGo { weapon_state: 1 });
    }
    Head::Gate
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_count_runs_down() {
        let mut t = AimTarget { dist_sq: 100.0, n40: 1, n44: 1, ..Default::default() };
        let mut d = || 1 << 30;
        let v = modify_aim_dir(&mut t, [0.0, 0.0, -1.0], 0.0, &mut d);
        assert_eq!(t.n40, 0);
        assert!(v[1] < 0.0, "a wide shot drops");
        assert_eq!(t.range(), 10.0);
    }
}
