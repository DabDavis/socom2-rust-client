//! The AI SEALs' controller (lane S5): `CSealCtrlAi`'s frame -- what turns an AI SEAL's brain into
//! the throttles its body reads, the way the pad drives the player's -- written from the decomp
//! (`gamez/zseal/seal_ai.cpp`, `ai/seal_aifollow.cpp`) and held to the port's `[ai]` record
//! (socom-port `PLAT_AI_TRACE=1 SIM=2 tools/sim_record.sh`; `PLAT_RAND_TRACE=1` adds the draws).
//!
//! The record, per awake AI SEAL and frame: `[ai] <id> p ...` (the controller on PreTick's entry),
//! `[ai] <id> g ...` (on its return), and the player's five phase lines as `[ai] <id> a..e`.
//!
//! Written:
//! - [`approach`]: the throttles run toward the goals the brain asked (`func_0056C550`, the end of
//!   `CSealCtrlAi::PreTick`: `ApproachThrottle` per axis at the mode's rate, the look's scale);
//! - [`creep`]: `CSealCtrl::CreepTick` (OVL2 0x566DC0) -- the goal point's critically damped pull
//!   along and across, the goal direction's turn (`CSealCtrlAi::ComputeTurnThrottle`: the alert
//!   band's and the look's slowing) -- the throttle goals;
//! - [`Lcg`]: newlib's rand (the port's, since socom-port c6a59a9; the game's one source of
//!   nondeterminism) and the RTC's seed;
//! - [`seal_record`]: an AI SEAL's phase lines as a [`crate::record::Record`], so the body's replay
//!   (`crate::mreplay`) runs on it unchanged -- with the record's `thr` or this side's.
//!
//! - [`path_follow_tick`] (lane S7): `PathFollowTick` from the path's points on -- the point's gates,
//!   the line walk ([`seal_line_walk`]), the leg walk, RouteLegBack over [`crate::aimap`]'s centres;
//!   [`drive_with`] runs it with a [`Brain`] and adds ComputeNextPosition's AI-map repel.
//!
//! Not written (refused where a frame needs them): the brain above the throttles' goals -- the AI
//! state stack's ticks (`StateTick`), the follow state (`CAiSFollow::Tick`), the path planner (A*
//! over AIMAPS.MPS), the points' actions (kinds 1, 4, 7), the alerts a line walk raises, the AI
//! map's line walk in `CSealCtrlAi::CreepTick`, CollidePlayers (func_0054F7E0), the perception
//! (`SensorPreTick`), the events.

use crate::record::{Record, hexf};

/// The AI's tunings (OVL2 data, r0001): the throttle ramp's and the creep's.
#[derive(Clone, Debug)]
pub struct Consts {
    /// data_006500A0: the ramp's factor by AI mode (`m_3f4`)
    pub mode_k: [f32; 9],
    /// data_0064FFB0 / 0064FFC0: each axis's rate rising (the goal the larger) and falling
    pub up: [f32; 3],
    pub down: [f32; 3],
    /// data_0064FFD0: close enough to snap
    pub eps: f32,
    /// data_006500D0: the goals' scale; data_006500E0: the walk's two at look mode 9
    pub scale: [f32; 4],
    pub look9: f32,
    /// data_00650128..34: the creep's pulls -- across (k, damping), along (k, damping)
    pub across_k: f32,
    pub across_d: f32,
    pub along_k: f32,
    pub along_d: f32,
    /// data_0064FDA0: the side throttle's cap
    pub side_max: f32,
    /// data_006501D8: nearer than this the goal point is not yet "arrived" for the turn
    pub near: f32,
    /// data_006501E0 / 006501E8: the turn's goal and its tolerance (the direction dropped)
    pub dir_goal: f32,
    pub dir_eps: f32,
    /// data_0064FD98: the AI's turn rate
    pub turn_max: f32,
    /// data_0065C700: the alert bands' ceilings
    pub bands: [f32; 5],
    /// lane S21: CAiTimer::infinite (OVL2 data 0x65A858): the goal timer ClearGoal leaves, never run down
    pub timer_infinite: f32,
    /// PathFollowTick's: data_006501B0 (a leg's near end), 006501B8 (a point reached), 006501C0 /
    /// 006501C8 (the pull's cone and reach), 006501D0 (the facing-away cap), 00650138 (PullTo's k),
    /// 0064FDA8 (the fudge push's cap), 0064FDC0 (a Navy SEAL's slow speed)
    pub leg_near: f32,
    /// (lane n46) the push's own near: PathFollowTick's function-local `static float near = 0.5f + data_006501B0`
    /// (5.5: the target's guarded init at 0x66B1E0, `lui 0x3f00` + `add.s`), NOT `leg_near` -- the leg's end test
    /// reads data_006501B0 bare, the push this static. With 5.0 a SEAL 5.0-5.5 off its leg was pushed back at the
    /// cap (cb-shoot-3's SEAL 4 at 1019: t 5.02, our fv.x -5, the record's `g` line fv 0)
    pub push_near: f32,
    /// lane S13: the side step's limits (func_005698A0: data_00650180 the leg left under which it stops,
    /// 00650188 the time between picks, 00650190 / 00650198 its least and greatest size)
    pub strafe_end: f32,
    pub strafe_wait: f32,
    pub strafe_lo: f32,
    pub strafe_hi: f32,
    pub reached: f32,
    pub pull_cone: f32,
    pub pull_reach: f32,
    pub away_cap: f32,
    pub pull_to_k: f32,
    pub push_cap: f32,
    pub slow_speed: f32,
}

fn f32s<const N: usize>(o: &overlay::Overlay, va: u32) -> Option<[f32; N]> {
    let b = o.at(va, 4 * N)?;
    let mut r = [0.0; N];
    for (i, c) in b.chunks_exact(4).enumerate() {
        r[i] = f32::from_le_bytes(c.try_into().ok()?);
    }
    Some(r)
}

impl Consts {
    /// From OVL2 (`ZSealEtc.bin`, r0001).
    pub fn new(zsealetc: &overlay::Overlay) -> Option<Consts> {
        let one = |va| f32s::<1>(zsealetc, va).map(|v| v[0]);
        let c = f32s::<4>(zsealetc, 0x0065_0128)?;
        Some(Consts {
            mode_k: f32s(zsealetc, 0x0065_00A0)?,
            up: f32s(zsealetc, 0x0064_FFB0)?,
            down: f32s(zsealetc, 0x0064_FFC0)?,
            eps: one(0x0064_FFD0)?,
            scale: f32s(zsealetc, 0x0065_00D0)?,
            look9: one(0x0065_00E0)?,
            across_k: c[0],
            across_d: c[1],
            along_k: c[2],
            along_d: c[3],
            side_max: one(0x0064_FDA0)?,
            near: one(0x0065_01D8)?,
            dir_goal: one(0x0065_01E0)?,
            dir_eps: one(0x0065_01E8)?,
            turn_max: one(0x0064_FD98)?,
            bands: f32s(zsealetc, 0x0065_C700)?,
            timer_infinite: one(0x0065_A858)?,
            leg_near: one(0x0065_01B0)?,
            push_near: 0.5f32 + one(0x0065_01B0)?,
            strafe_end: one(0x0065_0180)?,
            strafe_wait: one(0x0065_0188)?,
            strafe_lo: one(0x0065_0190)?,
            strafe_hi: one(0x0065_0198)?,
            reached: one(0x0065_01B8)?,
            pull_cone: one(0x0065_01C0)?,
            pull_reach: one(0x0065_01C8)?,
            away_cap: one(0x0065_01D0)?,
            pull_to_k: one(0x0065_0138)?,
            push_cap: one(0x0064_FDA8)?,
            slow_speed: one(0x0064_FDC0)?,
        })
    }
}

/// `_close_enough<f>`: `d >= -eps && d <= eps`.
fn close(a: f32, b: f32, eps: f32) -> bool {
    let d = a - b;
    d >= -eps && d <= eps
}

fn saturate(v: f32, lo: f32, hi: f32) -> f32 {
    if v > hi {
        hi
    } else if v < lo {
        lo
    } else {
        v
    }
}

/// One axis's `ApproachThrottle` (func_0056C550's inline): the throttle moved toward its goal by the
/// axis's rate -- rising when the goal is the larger in size -- times the mode's factor and the
/// frame's time, never past it; at once with no rate; snapped once close enough.
pub fn approach_axis(c: &Consts, mode: u8, axis: usize, cur: f32, goal: f32, dt: f32) -> f32 {
    let d = goal - cur;
    if d == 0.0 {
        return cur;
    }
    let k = c.mode_k[mode as usize];
    let rate = if goal.abs() >= cur.abs() { c.up[axis] } else { c.down[axis] };
    if rate <= 0.0 {
        return goal;
    }
    let sign = if d >= 0.0 { 1.0 } else { -1.0 };
    let mut step = dt * (rate * k) * sign;
    step = if step.abs() <= d.abs() { step } else { d };
    let t = cur + step;
    if close(t, goal, c.eps) { goal } else { t }
}

/// What func_0056C550 reads besides the throttles.
#[derive(Clone, Debug, Default)]
pub struct ApproachIn {
    pub mode: u8,
    /// the AI state's kind (`GetJumpFlag`: 9 the follow)
    pub state: i32,
    pub look_mode: i32,
    /// the controller's `m_throttle[0..3]` as the brain left them
    pub thr: [f32; 4],
    /// `m_throttle_goal[0..2]` and the fourth throttle (`m_260`, copied)
    pub goal: [f32; 3],
    pub thr3: f32,
}

/// func_0056C550 (OVL2): the AI's throttles run toward the goals it asked. Refused: an AI anim
/// holding them (func_005712F0), a leaning SEAL (state 4), the creep's stamp (bit 0 of m_stamp.m_8),
/// a restrained prone SEAL (not traced).
pub fn approach(c: &Consts, i: &ApproachIn, dt: f32) -> [f32; 4] {
    let mut scale = c.scale;
    if i.state != 9 && i.look_mode == 9 {
        scale[0] = c.look9;
        scale[1] = c.look9;
    }
    let x = approach_axis(c, i.mode, 0, i.thr[0], i.goal[0] * scale[0], dt);
    let y = approach_axis(c, i.mode, 1, i.thr[1], i.goal[1] * scale[1], dt);
    let z = approach_axis(c, i.mode, 2, i.thr[2], i.goal[2] * scale[2], dt);
    [x, y, z, i.thr3]
}

/// What `CSealCtrl::CreepTick` reads.
#[derive(Clone, Debug, Default)]
pub struct CreepIn {
    pub pos_valid: bool,
    pub dir_valid: bool,
    pub goal_pos: [f32; 3],
    pub goal_dir: [f32; 3],
    pub tolerance: f32,
    pub speed: f32,
    /// the SEAL's place (`m_posW`) and its node's facing (`-m_matrix[2]` x and z)
    pub pos: [f32; 3],
    pub face: [f32; 2],
    /// `m_throttle[0]`, `[1]`
    pub thr: [f32; 2],
    /// asked to walk at the goal point
    pub walk: bool,
    /// the AI's mode (7 turns while walking)
    pub mode: u8,
    /// what CSealCtrlAi::ComputeTurnThrottle reads: the alertness (m_aware's value), the look mode
    pub alert: f32,
    pub look_mode: i32,
    pub navy_seal: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CreepOut {
    /// the three throttle goals set (none when there was no goal)
    pub goal: Option<[f32; 3]>,
    pub pos_valid: bool,
    pub dir_valid: bool,
}

/// `CVector::Normalize` on (x, 0, z) (the game's: 1/sqrt times each).
fn normalize_xz(x: f32, z: f32) -> (f32, f32) {
    let l = (x * x + 0.0 * 0.0 + z * z).sqrt();
    if l == 0.0 {
        return (x, z);
    }
    let inv = 1.0 / l;
    (x * inv, z * inv)
}

/// The free `ComputeTurnThrottle` (seal_ai.cpp's inline): none past the dead zone, the cross product
/// times 1.25 within 20 degrees (held to `max`), the whole rate by its sign beyond. Returns the turn
/// and the dot product.
pub fn turn_throttle(dir: [f32; 2], goal: [f32; 3], max: f32) -> (f32, f32) {
    let dot = dir[0] * goal[0] + dir[1] * goal[2];
    let cross = dir[1] * goal[0] - dir[0] * goal[2];
    let turn = if dot > 1.0 {
        0.0
    } else if dot > 0.939_689_99_f32 {
        saturate(cross * 1.25, -max, max)
    } else {
        max * if cross >= 0.0 { 1.0 } else { -1.0 }
    };
    (turn, dot)
}

/// `CSealCtrlAi::ComputeTurnThrottle` (OVL2, slot 0x9C): the AI's rate, slowed by its speed in the
/// two lowest alert bands or at look mode 9 -- not for a Navy SEAL in mode 6.
pub fn ai_turn_throttle(c: &Consts, i: &CreepIn, dir: [f32; 2]) -> (f32, f32) {
    turn_throttle(dir, i.goal_dir, ai_turn_max(c, i.mode, i.navy_seal, i.alert, i.look_mode, i.speed))
}

/// The AI's turn rate as `CSealCtrlAi::ComputeTurnThrottle` sets it.
pub fn ai_turn_max(c: &Consts, mode: u8, navy_seal: bool, alert: f32, look_mode: i32, speed: f32) -> f32 {
    let mut max = c.turn_max;
    if !(mode == 6 && navy_seal) {
        let band = (0..5).find(|&b| alert < c.bands[b]).unwrap_or(4);
        let slow = band <= 1 || look_mode == 9;
        if slow {
            max *= 0.35 * (1.0 - speed) + 1.0 * speed;
        }
    }
    max
}

/// `CSealCtrl::CreepTick` past its goal timer (OVL2 0x566DC0): the goal point's pulls and the goal
/// direction's turn, the three throttle goals set. `dt` is the frame's (data_0066B0F8, PreTick's).
pub fn creep(c: &Consts, i: &CreepIn, dt: f32) -> CreepOut {
    let mut o = CreepOut {
        goal: None,
        pos_valid: i.pos_valid,
        dir_valid: i.dir_valid,
    };
    if !(i.pos_valid || i.dir_valid) {
        return o;
    }
    let (fx, fz) = normalize_xz(i.face[0], i.face[1]);
    let (rx, rz) = (-fz, fx);
    let mut t = [0.0f32; 3];
    let mut arrived = true;
    if i.pos_valid && i.walk {
        let mut dx = i.goal_pos[0] - i.pos[0];
        let mut dz = i.goal_pos[2] - i.pos[2];
        let dist = (dx * dx + dz * dz).sqrt();
        if dist != 0.0 {
            let inv = 1.0 / dist;
            dx *= inv;
            dz *= inv;
        }
        // DotP: a.x*b.x + a.y*b.y + a.z*b.z, the y terms zero
        let along = fx * dx + 0.0 * 0.0 + fz * dz;
        let across = rx * dx + 0.0 * 0.0 + rz * dz;
        if dist < c.near {
            arrived = false;
        }
        let vx = i.thr[0];
        let mut x = c.along_k * 0.0 - (c.along_k * (-dist * along) + c.along_d * vx);
        x *= dt;
        x += vx;
        t[0] = saturate(x, -i.speed, i.speed);
        let vz = i.thr[1];
        let top = if i.speed < c.side_max { i.speed } else { c.side_max };
        let mut z = c.across_k * 0.0 - (c.across_k * (-dist * across) + c.across_d * vz);
        z *= dt;
        z += vz;
        t[1] = saturate(z, -top, top);
        if dist <= i.tolerance {
            o.pos_valid = false;
            arrived = true;
        }
    }
    let turn = !o.pos_valid || arrived || i.mode == 7;
    if i.dir_valid && turn {
        let (tt, _) = ai_turn_throttle(c, i, [fx, fz]);
        t[2] = tt;
        if close(t[2], c.dir_goal, c.dir_eps) {
            o.dir_valid = false;
        }
    }
    o.goal = Some(t);
    o
}

type V3 = [f32; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `CPnt3D::DistToVector(a, b, &nearest, &dist)` (zmath_pnt3d.cpp): the distance to an endpoint
/// (0) when the point lies beyond it, else to the line (1) through two VU0 cross products (the
/// port's sceVu0OuterProduct and sceVu0Normalize), the nearest point of the segment.
pub fn dist_to_vector(p: V3, a: V3, b: V3) -> (bool, Option<V3>, f32) {
    let ab = sub(b, a);
    let ap = sub(p, a);
    let d1 = dot(ab, ap);
    if d1 <= 0.0 {
        return (false, None, dot(ap, ap).sqrt());
    }
    let ba = sub(a, b);
    let ap = sub(p, b);
    let d2 = dot(ba, ap);
    if d2 <= 0.0 {
        return (false, None, dot(ap, ap).sqrt());
    }
    let outer = |v1: V3, v2: V3| -> V3 {
        [
            v1[1] * v2[2] - v2[1] * v1[2],
            v1[2] * v2[0] - v2[2] * v1[0],
            v1[0] * v2[1] - v2[0] * v1[1],
        ]
    };
    let c = outer(ap, ba);
    let n = outer(ba, c);
    let mut x = n[0] * n[0];
    let y = n[1] * n[1];
    let z = n[2] * n[2];
    x += y;
    x += z;
    let q = 1.0 / (0.0 + x.sqrt());
    let n = [n[0] * q, n[1] * q, n[2] * q];
    let sum = d1 + d2;
    let dist = n[0] * ap[0] + n[1] * ap[1] + n[2] * ap[2];
    let mut nearest = None;
    if sum > 0.0 {
        let k = d1 / sum;
        nearest = Some([a[0] + ab[0] * k, a[1] + ab[1] * k, a[2] + ab[2] * k]);
    }
    (true, nearest, dist)
}

/// What the leg's walk in `CSealCtrlAi::PathFollowTick` reads.
#[derive(Clone, Debug, Default)]
pub struct LegIn {
    pub pos: V3,
    pub face: [f32; 2],
    pub leg_from: V3,
    pub leg_to: V3,
    pub leg_len: f32,
    pub leg_done: f32,
    pub leg_dot: f32,
    pub strafe_time: f32,
    pub speed: f32,
    pub thr: [f32; 2],
    /// the path's one point left, the current point's width and flags
    pub last: bool,
    pub cur_width: u8,
    pub cur_flags: u8,
    pub mode: u8,
    pub path_tolerance: f32,
    pub goal_type: i32,
    pub pos_valid: bool,
    pub dir_valid: bool,
    pub goal_dir: V3,
    /// m_stateStack.m_14, the 0x264 bits (bit 1 a Navy SEAL, 2 and 3 the turn's and the strafe's)
    pub ss: u32,
    pub bits: u32,
    pub look_mode: i32,
    pub stance: i32,
    pub alert: f32,
    /// m_stamp.m_8 (the alert's), the body's m_state
    pub stamp: u32,
    pub body_state: i32,
    /// data_0066B200 and data_0066B1E8 (runtime globals)
    pub dot_limit: f32,
    pub strafe_switch: bool,
    /// the passed leg's test past the facing (`delta <= 1 || CanTravelLine(here, next)`), when the
    /// caller has it: None refuses there
    pub pass_back: Option<bool>,
    /// lane S13: m_strafe (the side step's size) as the walk finds it, and the side step's pick when one is
    /// made -- the record's (`g`'s m_strafe): func_005698A0 draws it from rand, whose stream the renderer
    /// shares (the pick's timing and its form are this side's; None refuses a pick)
    pub strafe: f32,
    pub strafe_pick: Option<f32>,
}

/// The leg walked on: the throttles' goals and what it leaves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LegOut {
    pub thg: V3,
    pub leg_dot: f32,
    pub leg_done: f32,
    pub strafe_time: f32,
    /// the fudge velocity's push back onto the leg (added to m_fudge_velM.x)
    pub push: Option<f32>,
    /// lane S13: m_strafe after the walk (the side step's size)
    pub strafe: f32,
}

/// `CSealCtrlAi::PathFollowTick` (OVL2 0x567900) from its line walk on: the leg from `m_leg_from`
/// to `m_leg_to` walked -- the pulls along it (or toward the speed limit), the turn toward it, the
/// facing-away cap, the push back onto it. Refused, by name: the leg ending (RouteLegBack: the next
/// point, a recursion), the facing past the leg's end where only the AI map can say (GetLocationDelta /
/// CanTravelLine), the side step (func_005698A0: rand). The gates before -- planning, the actions,
/// the ladder, the line walk's block and the alert -- are the caller's to have passed.
/// lane ai27: the walk's refusal for a side step pick not given (the caller may draw it and walk again)
pub const STRAFE_PICK: &str = "the side step's pick (func_005698A0: rand)";

pub fn path_follow_leg(c: &Consts, i: &LegIn, dt: f32) -> Result<LegOut, &'static str> {
    let inv_dt = if dt > 0.0 { 1.0 / dt } else { 0.0 };
    let (fx, fz) = normalize_xz(i.face[0], i.face[1]);
    let face = [fx, 0.0, fz];
    let right = [-fz, 0.0, fx];
    let mut d = sub(i.leg_to, i.pos);
    let dist = (d[0] * d[0] + d[2] * d[2]).sqrt();
    if dist != 0.0 {
        let inv = 1.0 / dist;
        d[0] *= inv;
        d[2] *= inv;
    }
    let mut t = 0.0f32;
    let mut side = 0.0f32;
    let along = dot(face, d);
    let flat = [i.pos[0], 0.0, i.pos[2]];
    let (mut on_leg, nearest, td) = dist_to_vector(flat, i.leg_from, i.leg_to);
    let mut leg_done = i.leg_done;
    let mut proj = [0.0f32; 3];
    if on_leg {
        t = td;
        // the nearest point is written only when d1 + d2 > 0 (else the caller's stays: a zero proj)
        proj = nearest.unwrap_or([0.0; 3]);
        if t == 0.0 {
            on_leg = false;
        } else {
            let v = sub(proj, flat);
            let s = 1.0 / t;
            let v = [v[0] * s, v[1] * s, v[2] * s];
            side = -dot(right, v);
            let w = sub(i.leg_from, proj);
            leg_done = (w[0] * w[0] + w[2] * w[2]).sqrt();
        }
    }
    if on_leg && 0.1 * dist < i.cur_width as f32 && t <= c.leg_near {
        return Err("the leg's end (RouteLegBack: on the leg near its end)");
    }
    if (i.last && dist <= i.path_tolerance) || dist < c.reached {
        return Err("the leg's end (RouteLegBack: the point reached)");
    }
    if i.leg_dot != 0.0 && i.leg_dot > 0.0 && along < 0.0 {
        match i.pass_back {
            None => return Err("the leg passed (the AI map's GetLocationDelta / CanTravelLine)"),
            Some(true) => return Err("the leg's end (RouteLegBack: the leg passed)"),
            Some(false) => {}
        }
    }
    let mut limit = i.speed;
    if i.last && i.mode != 6 {
        limit = 0.0;
    } else if i.cur_flags & 1 != 0 {
        limit = 0.0;
    } else if i.cur_flags & 2 != 0 {
        limit = 0.35;
    }
    let mut thr = [0.0f32; 3];
    let alerted = i.stamp != 0;
    let navy = i.bits & 2 != 0;
    let slow = navy && i.look_mode == 9 && i.speed <= c.slow_speed && i.stance != 2;
    let mut turn = true;
    if !(i.bits & 4 != 0 || slow) {
        let v = i.goal_type == 4 && (i.dir_valid || i.pos_valid) && i.ss & 2 != 0;
        if !v {
            turn = false;
        }
    }
    let strafe = !alerted && (i.bits & 8 != 0 || i.strafe_switch) && on_leg;
    let mut strafe_val = i.strafe;
    let mut strafe_time = i.strafe_time + dt;
    let mut strafe_thr1 = None;
    let max = ai_turn_max(c, i.mode, navy, i.alert, i.look_mode, i.speed);
    let pull_along = |pos: f32, v: f32| -> f32 {
        let mut x = c.along_k * 0.0 - (c.along_k * -pos + c.along_d * v);
        x *= dt;
        x += v;
        saturate(x, -i.speed, i.speed)
    };
    let pull_across_to = |goal: f32, pos: f32, v: f32| -> f32 {
        let top = if i.speed < c.side_max { i.speed } else { c.side_max };
        let mut z = c.across_k * goal - (c.across_k * pos + c.across_d * v);
        z *= dt;
        z += v;
        saturate(z, -top, top)
    };
    let pull_across = |pos: f32, v: f32| pull_across_to(0.0, pos, v);
    if strafe {
        // func_005698A0: the side step -- none near the leg's end; past its time a pick (rand: the
        // record's value, held to the forms the function can make), the time restarted
        if !(i.leg_len - leg_done <= c.strafe_end) {
            if !(strafe_time <= c.strafe_wait) {
                let pick = i.strafe_pick.ok_or(STRAFE_PICK)?;
                let side = if strafe_val >= 0.0 { 1.0f32 } else { -1.0 };
                let ok = if strafe_val == 0.0 {
                    pick == c.strafe_hi || pick == -c.strafe_hi
                } else {
                    let m = -side * pick;
                    pick == 0.0 || (m >= c.strafe_lo && m <= c.strafe_hi)
                };
                if !ok {
                    return Err("a side step's pick func_005698A0 cannot make");
                }
                strafe_val = pick;
                strafe_time = 0.0;
            }
        } else {
            strafe_val = 0.0;
        }
        let off = t * if side >= 0.0 { 1.0 } else { -1.0 };
        strafe_thr1 = Some(side.abs() * pull_across_to(strafe_val, off, i.thr[1]));
        let len = i.leg_len - leg_done;
        let mut nd = sub(i.leg_to, proj);
        nd[1] = 0.0;
        if len != 0.0 {
            let k = 1.0 / len;
            nd = [nd[0] * k, nd[1] * k, nd[2] * k];
        }
        d = nd;
        on_leg = false;
    }
    if let Some(v) = strafe_thr1 {
        thr[1] = v;
    }
    let mut push = None;
    if turn && i.dir_valid {
        let ahead = dist * along;
        let across = dist * dot(right, d);
        thr[0] = pull_along(ahead, i.thr[0]);
        thr[1] = pull_across(-across, i.thr[1]);
        thr[2] = turn_throttle([fx, fz], i.goal_dir, max).0;
    } else {
        let (tt, dt_dot) = turn_throttle([fx, fz], d, max);
        thr[2] = tt;
        if !(dist <= c.pull_reach) || !(along < c.pull_cone) || i.body_state == 4 {
            if limit == 0.0 {
                thr[0] = pull_along(dist, i.thr[0]);
            } else {
                let mut x = -c.pull_to_k * (i.thr[0] - limit);
                x *= dt;
                x += i.thr[0];
                thr[0] = saturate(x, -i.speed, i.speed);
            }
        }
        if dt_dot < i.dot_limit {
            thr[0] = saturate(thr[0], -c.away_cap, c.away_cap);
        }
        if on_leg && !(t <= c.push_near) {
            let dir = sub(proj, i.pos);
            let (dx, dz) = normalize_xz(dir[0], dir[2]);
            let p = inv_dt * (dot(right, [dx, 0.0, dz]) * t);
            push = Some(saturate(p, -c.push_cap, c.push_cap));
        }
    }
    Ok(LegOut {
        thg: thr,
        leg_dot: along,
        leg_done,
        strafe_time,
        push,
        strafe: strafe_val,
    })
}

/// What `PathFollowTick` reads besides the leg ([`LegIn`]): the path's last two points (the record
/// prints no more: the planner's output), the SEAL's cell, its facing's height, the AI state, the
/// body's ladder tests, the AI map and its occupied cells.
pub struct TickIn<'a> {
    pub leg: LegIn,
    pub path_len: usize,
    /// the path's last point first: (loc word, width, flags)
    pub tail: Vec<(u32, u8, u8)>,
    /// m_mapLocValid (PathFollowTick's `here`; the line walk starts from m_mapLoc, the same cell on
    /// traversable ground)
    pub here: crate::aimap::Loc,
    /// m_mapLoc (the line walk's start), where the record has it (`ml`); else `here`
    pub map_loc: Option<crate::aimap::Loc>,
    /// the SEAL's m_restrained where the record has it (the follow's line walk reads it)
    pub restrained: Option<bool>,
    /// the stamp's m_amount and m_c where the record has them (AlertHeld)
    pub alert_rec: Option<(f32, i32)>,
    /// the AI state's kind (GetJumpFlag), the body's m_state and its top blend's state and anim type
    pub ai_state: i32,
    pub body_state: i32,
    pub top_state: i32,
    pub top_anim: i32,
    /// data_003DEF40/50/60 (OVL1): the climb's anim types func_0054F6E0 tests, and 46
    pub ladder_anims: [i32; 3],
    pub maps: &'a crate::aimap::AiMaps,
    /// the first map's occupied cells by index (`[ai] o`: CAiMaps::SetOccupied)
    pub occupied: &'a dyn Fn(usize) -> bool,
    /// func_0056A760's answers the record carries for this PreTick (`[ai] v`, tell false: the line
    /// walk's), consumed in order; None for a record without them
    pub vehicles: Option<&'a std::cell::RefCell<std::collections::VecDeque<u32>>>,
    /// w->m_ai is set (always, from func_0056A130)
    pub ai_present: bool,
    /// lane S9: the raises the record has this AI make this frame and the alert's constants -- the
    /// line walk met or blocked raises one (func_00558440 / func_00558030) on the record before it
    /// (func_00556370's tick, which leaves that state, is not written); None refuses there
    pub alert: Option<(&'a [crate::alert::Raise], &'a crate::alert::Consts)>,
    /// the frame's dT (the raise's amount)
    pub dt: f32,
    /// lane S29's negative control: RouteLegBack's zeroed m_leg_dot and m_strafe not written (the next leg's
    /// pass test on the old leg's dot)
    pub neg_last_refused: bool,
    /// lane ai11: the alert record carried by the caller (no record): the line walk's raise computed on it
    /// (func_00558030 / func_00558440) and AlertHeld read from it; `alert` and `alert_rec` then unread
    pub live: Option<&'a std::cell::RefCell<LiveAlert<'a>>>,
}

/// Lane ai11: what the line walk's raise reads with no record -- the AI's own alert record (m_stamp), its mode
/// (m_3f4), the game clock, and func_00569AA0 (the living, awake SEAL of the AI's target list whose
/// m_mapLocValid is the cell met): its id (any nonzero id naming it: the record holds a pointer), its loc word
/// and ShouldAvoid(me, it, data_00651028)'s answer.
pub struct LiveAlert<'a> {
    pub a: crate::alert::Alert,
    pub mode: u8,
    pub clock: f32,
    pub k: &'a crate::alert::Consts,
    pub me: u32,
    #[allow(clippy::type_complexity)]
    pub at_cell: &'a dyn Fn(crate::aimap::Loc) -> Result<Option<(u32, u32, bool)>, &'static str>,
}

/// What `PathFollowTick` ended in.
#[derive(Clone, Debug, PartialEq)]
pub enum TickOut {
    /// the leg walked: its goals, and the legs RouteLegBack set on the way (the last one's
    /// from, to and length; leg_done and the strafe's time start again)
    Leg {
        out: LegOut,
        popped: usize,
        leg: Option<(V3, V3, f32)>,
    },
    /// StopThrottles(keep): the goals zero, the throttles too unless kept; `mode1` the path ran out
    /// (SetAiMode(1)). (lane n50) `walked`: the leg as the points popped before the stop left it (RouteLegBack's new
    /// leg and its resets) -- the controller keeps it (p11-dive-hf 1492: bravo2 reaches its point and stops on the
    /// alert hold with the leg (968, 1048) -> (938, 1098) already set; the old leg kept turned it a frame late)
    Stop { keep: bool, mode1: bool, popped: usize, walked: Option<StopLeg> },
}

/// (lane n50) What RouteLegBack wrote on the leg before a stop: the new leg (if one was set) and the words it resets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StopLeg {
    pub leg: Option<(V3, V3, f32)>,
    pub leg_dot: f32,
    pub leg_done: f32,
    pub strafe: f32,
    pub strafe_time: f32,
}

impl StopLeg {
    fn of(popped: usize, set: Option<(V3, V3, f32)>, leg: &LegIn) -> Option<StopLeg> {
        (popped > 0).then_some(StopLeg { leg: set, leg_dot: leg.leg_dot, leg_done: leg.leg_done, strafe: leg.strafe, strafe_time: leg.strafe_time })
    }

    /// Applied on the controller's leg (control N50_NO_STOP_LEG=1: dropped, as before).
    pub fn apply(w: Option<StopLeg>, leg: &mut LegIn) -> bool {
        let Some(w) = w.filter(|_| std::env::var_os("N50_NO_STOP_LEG").is_none()) else { return false };
        if let Some((from, to, len)) = w.leg {
            leg.leg_from = from;
            leg.leg_to = to;
            leg.leg_len = len;
        }
        leg.leg_dot = w.leg_dot;
        leg.leg_done = w.leg_done;
        leg.strafe = w.strafe;
        leg.strafe_time = w.strafe_time;
        w.leg.is_some()
    }
}

/// The SEAL's line walk toward its point (OVL2 0x56A130 with its callback 0x56A2E0, a reach of 30):
/// Ok(None) clear, Ok(Some(cell)) an entity met or a cell blocked (the alert follows: not written);
/// refused where the walk reads what the record lacks (a vehicle's cell, soil 3; the facing's height
/// on a turn onto an action or soil 6; a restrained follower).
pub fn seal_line_walk(t: &TickIn, to: crate::aimap::Loc, reach: f32) -> Result<Option<(crate::aimap::Loc, bool)>, &'static str> {
    use crate::aimap::Loc;
    let from = t.map_loc.unwrap_or(t.here);
    if to.map != from.map {
        return Ok(None);
    }
    let Some(map) = t.maps.map(from.map) else {
        return Err("the line walk on a map after the first");
    };
    // the follow state offline carries the SEAL's restraint into the walk (theNetwork.m_9 taken 0:
    // the single-player mission); a restrained walk's extra marks are not written
    if t.ai_state == 9 {
        match t.restrained {
            None => return Err("the line walk of a follower (m_restrained, not recorded)"),
            Some(true) => return Err("the line walk of a restrained follower"),
            Some(false) => {}
        }
    }
    let back = [t.leg.face[0], t.leg.face[1]];
    let mut scale = 1.0f32;
    let mut met: Option<Loc> = None;
    let mut blocked: Option<Loc> = None;
    let mut refused: Option<&'static str> = None;
    map.walk_line(from, Ok(to), 0.2, t.maps.action_offset, &mut |s| {
        if s.loc == s.start {
            // back.y unknown: dir.y is the centres' height apart -- kept apart below
            scale = back[0] * s.dir[0] + back[1] * s.dir[2];
            if s.dir[1] != 0.0 {
                scale = f32::NAN;
            }
            return true;
        }
        if s.loc == to {
            return false;
        }
        if !(s.dist < reach) {
            return false;
        }
        if s.cell & 0x100 != 0 {
            return false;
        }
        let soil = s.cell & 0x1f;
        let six = soil == 6;
        let trav = !matches!(soil, 0 | 10 | 8 | 9);
        if (t.occupied)(s.index) && s.start != s.loc {
            met = Some(s.loc);
            return false;
        }
        if soil == 3 && t.ai_present {
            // MetVehicle: the record's answer (its point is MAP_LINEWALK_STRUCT::m_pos, which
            // CAiMap::WalkLine never writes)
            match t.vehicles.and_then(|q| q.borrow_mut().pop_front()) {
                None => {
                    refused = Some("the line walk over soil 3 (a vehicle's cell: func_0056A760)");
                    return false;
                }
                Some(id) if id != u32::MAX => {
                    refused = Some("a vehicle met in the line walk (func_00569550)");
                    return false;
                }
                Some(_) => {}
            }
        }
        if trav {
            let turn = s.cell & 0x80 != 0 || six;
            if turn && scale.is_nan() {
                refused = Some("the line walk's turn test (the facing's height not recorded)");
                return false;
            }
            if !(scale < 0.9 && turn) {
                return true;
            }
        }
        blocked = Some(s.loc);
        false
    });
    if let Some(r) = refused {
        return Err(r);
    }
    Ok(met.map(|l| (l, true)).or(blocked.map(|l| (l, false))))
}

/// `CSealCtrlAi::PathFollowTick` (OVL2 0x567900) from the path's points on: the point's cell and
/// action, the ladder, the cell reached (RouteLegBack, again), the line walk to the point (30
/// units), the leg walked ([`path_follow_leg`]) and each leg's end popping the next point
/// (RouteLegBack: func_0056C080's leg between the two centres) and walking again. Refused, by name:
/// the planner's path (IsPlanning), a point's action of kind 1, 4 or 7 (a node action, a ladder, a
/// door's state), m_61c's action (set by kind 1 only), the ladder's climb, a walk met or blocked
/// (the alert: func_00558030/00558440), a held alert (m_stamp), a point past the record's two.
pub fn path_follow_tick(c: &Consts, t: &TickIn, dt: f32) -> Result<TickOut, &'static str> {
    use crate::aimap::Loc;
    let mut leg = t.leg.clone();
    let mut tail: Vec<Option<(u32, u8, u8)>> = t.tail.iter().copied().map(Some).collect();
    let mut len = t.path_len;
    let mut popped = 0usize;
    let mut set: Option<(V3, V3, f32)> = None;
    if [t.body_state, t.top_state].contains(&5) || t.top_anim == 46 || t.ladder_anims.contains(&t.top_anim) {
        return Err("the ladder (func_0054F6E0: the SEAL holds on)");
    }
    loop {
        if len == 0 {
            return Ok(TickOut::Stop {
                keep: false,
                mode1: true,
                popped,
                walked: StopLeg::of(popped, set, &leg),
            });
        }
        let Some(Some(cur)) = tail.first().copied() else {
            return Err("a point past the record's last two");
        };
        let cur_loc = Loc::from_word(cur.0);
        let next = if len >= 2 { tail.get(1).copied().flatten() } else { None };
        let last = len == 1;
        let Some(cell) = t.maps.map(cur_loc.map).and_then(|m| m.cell(cur_loc)) else {
            return Err("a point off the first map (Clear, or a map not read)");
        };
        if cur_loc.map != t.here.map {
            return Err("a point on another map (GetLocationDelta's TransformTo)");
        }
        let delta = cur_loc.x.abs_diff(t.here.x) + cur_loc.y.abs_diff(t.here.y);
        if cell & 0x80 != 0 && !last {
            let Some(a) = t.maps.first.action(cur_loc) else {
                return Err("an action bit with no action");
            };
            match a.kind {
                1 | 4 | 7 => return Err("the point's action (kind 1, 4 or 7)"),
                _ => {}
            }
        }
        let route_back =
            |leg: &mut LegIn, tail: &mut Vec<Option<(u32, u8, u8)>>, len: &mut usize| -> Result<Option<(V3, V3, f32)>, &'static str> {
                // RouteLegBack: the last point popped (func_0056C080 from it to the new last)
                let to = tail
                    .remove(0)
                    .map(|p| Loc::from_word(p.0))
                    .ok_or("a point past the record's last two")?;
                tail.push(None);
                *len -= 1;
                leg.strafe_time = 0.0;
                // lane S29: func_0056C080 zeroes m_60c -- the union's m_leg_dot -- and m_strafe, whichever arm: the
                // next leg's pass test (m_leg_dot > 0) is off in the tick that set it (teammate 3 at s29-meetC 2197:
                // passed again here, RouteLegBack twice where the port's once)
                if !t.neg_last_refused {
                    leg.leg_dot = 0.0;
                    leg.strafe = 0.0;
                }
                if *len == 0 {
                    return Ok(None);
                }
                let back = tail.first().copied().flatten().ok_or("a point past the record's last two")?;
                let (Some(f), Some(b)) = (t.maps.cell_center(to), t.maps.cell_center(Loc::from_word(back.0))) else {
                    return Err("a leg's centre off the first map");
                };
                let (f, b) = ([f[0], 0.0, f[2]], [b[0], 0.0, b[2]]);
                let d = [b[0] - f[0], 0.0, b[2] - f[2]];
                let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                leg.leg_from = f;
                leg.leg_to = b;
                leg.leg_len = l;
                leg.leg_done = 0.0;
                leg.last = *len == 1;
                leg.cur_width = back.1;
                leg.cur_flags = back.2;
                Ok(Some((f, b, l)))
            };
        if delta == 0 {
            popped += 1;
            if let Some(x) = route_back(&mut leg, &mut tail, &mut len)? {
                set = Some(x);
            }
            continue;
        }
        let walk = seal_line_walk(t, cur_loc, 30.0)?;
        if let Some(live) = t.live {
            // lane ai11: the raise on the carried record -- blocked: func_00558030(&w.m_metloc, true, dT); met (and
            // data_0066B2C8 clear: OVL2 .bss, no writer in the decomp): func_00558440 on the SEAL at the cell (none:
            // no raise), avoid asked; then AlertHeld && m_amount < 1 stops the throttles, kept
            let mut l = live.borrow_mut();
            let (mode, clock, dt, k, me) = (l.mode, l.clock, t.dt, l.k, l.me);
            match walk {
                Some((at, false)) => {
                    l.a.cell(Some(mode), at.word(), true, dt, clock, k);
                }
                Some((at, true)) => {
                    if let Some((who, who_loc, sa)) = (l.at_cell)(at)? {
                        l.a.seal(Some(mode), me, who, who_loc, dt, true, Some(sa), clock, k)?;
                    }
                }
                None => {}
            }
            // (lane n50) PathFollowTick's `alerted = Masked(m_stamp.m_8, 0)` reads the record after this raise: an alerted
            // SEAL takes no side step (sn5-meet6B 2736: SEAL 23's walk `stamp 2`, thr[1] 0; ours walked with the leg's
            // stamp 0 and pulled across, -0.0327). Control N78_LIVE_STAMP_ZERO=1 (delete at merge)
            if std::env::var_os("N78_LIVE_STAMP_ZERO").is_none() {
                leg.stamp = l.a.level as u32;
            }
            if l.a.held(1) && l.a.amount < 1.0 {
                return Ok(TickOut::Stop {
                    keep: true,
                    mode1: false,
                    popped,
                    walked: StopLeg::of(popped, set, &leg),
                });
            }
        } else if let Some((at, met)) = walk {
            // the alert: func_00558030 (blocked, the flag set) or func_00558440 (the SEAL at the cell,
            // func_00569AA0, asked to avoid) for dT, on the record's state before the raise
            let Some((raises, k)) = t.alert else {
                return Err(if met {
                    "the line walk met a SEAL (the alert's raise and func_00556370's tick: not written)"
                } else {
                    "the line walk blocked (the alert's raise and func_00556370's tick: not written)"
                });
            };
            let level = if met { 1 } else { 2 };
            let Some(x) = raises
                .iter()
                .find(|x| x.level == level && x.flag && x.amount.to_bits() == t.dt.to_bits())
            else {
                return Err(if met {
                    "the line walk met, no raise (no awake SEAL at the cell, or data_0066B2C8)"
                } else {
                    "the line walk blocked, no raise in the record"
                });
            };
            let mut a = x.before;
            if met {
                a.seal(Some(x.mode), x.ai, x.arg, x.who_loc, t.dt, true, x.should_avoid, x.clock, k)?;
            } else {
                if x.arg != at.word() {
                    return Err("the line walk blocked at another cell than the record's");
                }
                a.cell(Some(x.mode), at.word(), true, t.dt, x.clock, k);
            }
            if a != x.after || a.amount.to_bits() != x.after.amount.to_bits() {
                return Err("the line walk's alert raise differs from the record's after");
            }
            if a.held(1) && a.amount < 1.0 {
                return Ok(TickOut::Stop {
                    keep: true,
                    mode1: false,
                    popped,
                    walked: StopLeg::of(popped, set, &leg),
                });
            }
        } else if leg.stamp != 0 {
            // AlertHeld (m_c == 0, m_level == 1) with m_amount under 1: StopThrottles(true)
            let Some((amount, cnt)) = t.alert_rec else {
                return Err("the alert (m_stamp) held");
            };
            if cnt == 0 && leg.stamp & 0xff == 1 && amount < 1.0 {
                return Ok(TickOut::Stop {
                    keep: true,
                    mode1: false,
                    popped,
                    walked: StopLeg::of(popped, set, &leg),
                });
            }
        }
        leg.last = last;
        leg.cur_width = cur.1;
        leg.cur_flags = cur.2;
        // `delta <= 1 || (next && CanTravelLine(here, next))`: with no next point (the path's last, lane S29:
        // teammate 3 at s29-meetC 2197, past its last leg's end, two cells off) no RouteLegBack -- refused only
        // where a next point exists the record does not show
        leg.pass_back = if delta <= 1 {
            Some(true)
        } else if len < 2 {
            Some(false)
        } else {
            next.map(|n| t.maps.first.can_travel_line(t.here, Loc::from_word(n.0), t.maps.action_offset))
        };
        match path_follow_leg(c, &leg, dt) {
            Ok(out) => return Ok(TickOut::Leg { out, popped, leg: set }),
            Err(e) if e.starts_with("the leg's end") => {
                popped += 1;
                if let Some(x) = route_back(&mut leg, &mut tail, &mut len)? {
                    set = Some(x);
                }
            }
            Err(e) => return Err(e),
        }
    }
}

/// newlib's rand (stdlib/rand.c): the 64-bit LCG, Knuth's multiplier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lcg(pub u64);

impl Lcg {
    pub fn srand(seed: u32) -> Lcg {
        Lcg(seed as u64)
    }
    pub fn rand(&mut self) -> i32 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        ((self.0 >> 32) & 0x7fff_ffff) as i32
    }
    /// zsys_init.cpp's seed from the RTC (`sceCdReadClock`'s BCD fields, as read):
    /// srand(year + month + day + hour * 100 + minute * 10000 + second), then srand(rand()).
    pub fn from_rtc(bcd: [u8; 6]) -> (u32, Lcg) {
        let [ss, mm, hh, dd, mo, yy] = bcd.map(|b| b as u32);
        let seed = yy + mo + dd + hh * 100 + mm * 10000 + ss;
        let mut g = Lcg::srand(seed);
        let r = g.rand() as u32;
        (seed, Lcg::srand(r))
    }
    /// The RTC's BCD fields (second, minute, hour, day, month, year) of a Unix time, UTC -- the
    /// port's PLAT_CLOCK.
    pub fn bcd_of_unix(t: u64) -> [u8; 6] {
        let days = (t / 86400) as i64;
        let s = t % 86400;
        // civil from days (Howard Hinnant's algorithm)
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        let y = (if m <= 2 { y + 1 } else { y }) as u32;
        let bcd = |v: u32| ((v / 10) << 4 | (v % 10)) as u8;
        [
            bcd((s % 60) as u32),
            bcd((s / 60 % 60) as u32),
            bcd((s / 3600) as u32),
            bcd(d),
            bcd(m),
            bcd(y % 100),
        ]
    }
}

/// CTMove::Begin's goal timer (seal_tasks.cpp: its `static float timeout = 0.4f`) and CAiSAction::Tick's
/// first step's (seal_aistate.cpp: 0.25) -- the two setters of mode 5.
pub const SLIDE_TIMEOUT_MOVE: f32 = 0.4;
pub const SLIDE_TIMEOUT_ACTION: f32 = 0.25;

/// TickGoalTimer (seal_ai.cpp's inline): a timer other than CAiTimer::infinite run down by dT, expired
/// once at or under 0.
pub fn tick_goal_timer(timer: &mut f32, infinite: f32, dt: f32) -> bool {
    if *timer != infinite {
        *timer -= dt;
        *timer <= 0.0
    } else {
        false
    }
}

/// Lane S21: CSealCtrl::SlideTick's push (seal_ai.cpp, OVL2 0x566CF0's base): the goal timer run down
/// (TickGoalTimer: `left` read first; done once run out, or when `left` < dT -- CAiTimer::infinite among them, a
/// cleared goal's), the
/// scale dT / left (1 when done), and with a goal point the fudge velW across the ground toward it,
/// `unit(goal - pos) * (1/dT * (dist * scale))` -- the whole way over the time left. Returns the push
/// (None with no goal point: m_fudge_velW not written) and whether the slide ended. The turn (the goal
/// direction's m_fudge_velR) is not written here: the drive takes the record's velR where a fudge rides
/// on it.
pub fn slide_tick(timer: &mut f32, infinite: f32, goal: Option<[f32; 3]>, pos: [f32; 3], dt: f32) -> (Option<[f32; 3]>, bool) {
    let inv_dt = 1.0f32 / dt;
    let left = *timer;
    let expired = tick_goal_timer(timer, infinite, dt);
    let (scale, done) = if expired || left < dt { (1.0f32, true) } else { (dt / left, false) };
    let push = goal.map(|g| {
        let mut d = [g[0] - pos[0], 0.0f32, g[2] - pos[2]];
        let dist = (d[0] * d[0] + d[2] * d[2]).sqrt();
        if dist != 0.0 {
            let inv = 1.0 / dist;
            d[0] *= inv;
            d[2] *= inv;
        }
        let k = inv_dt * (dist * scale);
        [d[0] * k, d[1] * k, d[2] * k]
    });
    (push, done)
}

/// The controller's state as an `[ai] <id> p|g` line prints it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub mode: u8,
    pub mode_prev: u8,
    pub state: i32,
    pub bits: u32,
    pub thg: [f32; 4],
    pub goal_type: i32,
    pub pos_valid: bool,
    pub dir_valid: bool,
    pub goal_pos: [f32; 3],
    pub goal_dir: [f32; 3],
    pub tolerance: f32,
    pub speed: f32,
    pub stance: i32,
    pub stance_asked: i32,
    pub look_mode: i32,
    pub aware: [f32; 2],
    /// the path's points and its last two (loc word, width, flags), the last first
    pub path_len: usize,
    pub path_tail: Vec<(u32, u8, u8)>,
    pub leg_from: [f32; 3],
    pub leg_to: [f32; 3],
    pub leg_dot: f32,
    pub leg_done: f32,
    pub path_tolerance: f32,
    pub strafe_time: f32,
    pub strafe: f32,
    pub here: u32,
    pub face: [f32; 2],
    pub thr: [f32; 4],
    pub stamp: u32,
    pub ss: u32,
    /// m_leg_len, m_fudge_velM, data_0066B200, data_0066B1E8 (records after socom-port's `ll` group)
    pub leg_len: Option<f32>,
    pub fudge_vel_m: [f32; 3],
    pub dot_limit: f32,
    pub strafe_switch: bool,
    /// lane S7's `col` group: m_do_aimap_collide, m_bit16, m_mapLoc's word, data_0066AFE8 (None in
    /// older records)
    pub col: Option<(bool, bool, u32, i32)>,
    /// the SEAL's m_restrained (`rs`, after `col`)
    pub restrained: Option<bool>,
    /// the stamp's alert record (`al`): m_amount, m_c
    pub alert_rec: Option<(f32, i32)>,
}

pub fn group(t: &[&str]) -> Option<Group> {
    let at = |k: &str| t.iter().position(|x| *x == k).map(|i| &t[i + 1..]);
    let fs = |s: &[&str], n: usize| -> Option<Vec<f32>> { (0..n).map(|i| hexf(s.get(i)?)).collect() };
    let int = |s: &str| s.parse::<i64>().ok();
    let hex = |s: &str| u32::from_str_radix(s, 16).ok();
    let m = at("mode")?;
    let gl = at("gl")?;
    let stn = at("stn")?;
    let path = at("path")?;
    let path_len = int(path.first()?)? as usize;
    let mut path_tail = Vec::new();
    for k in 0..path_len.min(2) {
        let b = 1 + 3 * k;
        path_tail.push((hex(path.get(b)?)?, int(path.get(b + 1)?)? as u8, int(path.get(b + 2)?)? as u8));
    }
    let leg = fs(at("leg")?, 11)?;
    let face = fs(at("face")?, 2)?;
    let thr = fs(at("thr")?, 4)?;
    let thg = fs(at("thg")?, 4)?;
    let glf = fs(&gl[3..], 8)?;
    let aw = fs(at("aw")?, 2)?;
    Some(Group {
        mode: int(m.first()?)? as u8,
        mode_prev: int(m.get(1)?)? as u8,
        state: int(at("as")?.first()?)? as i32,
        bits: hex(at("bits")?.first()?)?,
        thg: [thg[0], thg[1], thg[2], thg[3]],
        goal_type: int(gl.first()?)? as i32,
        pos_valid: gl.get(1)? == &"1",
        dir_valid: gl.get(2)? == &"1",
        goal_pos: [glf[0], glf[1], glf[2]],
        goal_dir: [glf[3], glf[4], glf[5]],
        tolerance: glf[6],
        speed: glf[7],
        stance: int(stn.first()?)? as i32,
        stance_asked: int(stn.get(1)?)? as i32,
        look_mode: int(at("look")?.first()?)? as i32,
        aware: [aw[0], aw[1]],
        path_len,
        path_tail,
        leg_from: [leg[0], leg[1], leg[2]],
        leg_to: [leg[3], leg[4], leg[5]],
        leg_dot: leg[6],
        leg_done: leg[7],
        path_tolerance: leg[8],
        strafe_time: leg[9],
        strafe: leg[10],
        here: hex(at("here")?.first()?)?,
        face: [face[0], face[1]],
        thr: [thr[0], thr[1], thr[2], thr[3]],
        stamp: hex(at("stamp")?.first()?)?,
        ss: hex(at("ss")?.first()?)?,
        leg_len: at("ll").and_then(|v| hexf(v.first()?)),
        fudge_vel_m: at("fv")
            .and_then(|v| Some([hexf(v.first()?)?, hexf(v.get(1)?)?, hexf(v.get(2)?)?]))
            .unwrap_or_default(),
        dot_limit: at("gx").and_then(|v| hexf(v.first()?)).unwrap_or(0.0),
        strafe_switch: at("gx").and_then(|v| v.get(1).copied()) == Some("1"),
        col: (|| {
            let c = at("col")?;
            let ml = at("ml")?;
            let veh = at("veh")?;
            Some((c.first()? == &"1", c.get(1)? == &"1", hex(ml.first()?)?, int(veh.first()?)? as i32))
        })(),
        restrained: at("rs").and_then(|v| v.first()).map(|v| *v == "1"),
        alert_rec: at("al").and_then(|v| Some((hexf(v.first()?)?, int(v.get(1)?)? as i32))),
    })
}

/// One AI SEAL's controller on one frame.
#[derive(Clone, Debug, Default)]
pub struct SealFrame {
    pub p: Option<Group>,
    pub g: Option<Group>,
    /// the body's place on its `a` line (after its PreTick, the controller's inside it)
    pub pos_a: Option<[f32; 3]>,
    pub st_a: Option<i32>,
    /// the base CSealCtrl::CreepTick's first entry this frame (`K`: after the AI map's line walk and
    /// the follow's sight test): walk, goal point valid, goal direction valid, m_posW
    pub creep_base: Option<(bool, bool, bool, [f32; 3])>,
    /// how many times the base creep ran this frame
    pub creeps: usize,
    /// the AI map's occupied cells (their loc words) as the `p` line found them (`[ai] o`)
    pub occ: Vec<u32>,
    /// how many times CSealCtrlAi::CreepTick ran this frame (`k`: a path still planning, the
    /// follow's own creep)
    pub ai_creeps: usize,
    /// func_0056A760's answers inside the controller's PreTick (`[ai] <id> v <tell> <id>`), in order
    pub veh: Vec<(bool, u32)>,
    /// lane S9: CollidePlayers' call this frame (`[ai] C`/`D`, the `A 1` alerts inside it)
    pub collide: Option<crate::players::Call>,
    /// lane S9: the alert raises this AI made this frame (`[ai] A 1|2` with the before group), in order
    pub raises: Vec<crate::alert::Raise>,
    /// lane S12: CSealCtrlAi::CreepTick's first entry this frame (`k`): walk, goal point valid, goal
    /// direction valid -- its inputs
    pub ai_creep_first: Option<(bool, bool, bool)>,
    /// lane S27: the first CreepTick after func_005FAE70's entry (the dispatch's own creep): a state's Tick may
    /// creep first and clear the goal (walker 7's follow of an AI master, s21-meetC frame 85: `k 0 0 1` in the
    /// state, ClearGoal, then the dispatch's `k 0 0 0` -- neither goal valid, the throttles stopped)
    pub ai_creep_disp: Option<(bool, bool, bool)>,
    /// lane S12: CAiSFollow::Tick on its return (`[ai] <id> F`), the last this frame
    pub follow: Option<crate::follow::FollowLine>,
    /// lane S12: func_005FAE70's entry (`[ai] <id> f`): follow on top, m_7c, m_7d, goal point valid
    pub follow_disp: Option<(bool, bool, bool, bool)>,
    /// lane S12: each speed factor set (`[ai] <id> s`): t, m_speed before, after
    pub speeds: Vec<(f32, f32, f32)>,
    /// lane S27: how many of them came before the `a` line (PreTick's end: the move reads the last of these)
    pub speeds_pre_a: usize,
    /// lane S13: func_005FD150's calls (`[ai] <id> M`), MasterSees' gate (`fg`, after `f`), the alert
    /// record's tick (`L`), the way past another (`Y`), the state stack's changes (`P`: the op, the kind,
    /// the stack after)
    pub sights: Vec<crate::tick::SightLine>,
    pub gate: Option<crate::tick::Gate>,
    pub ticks: Vec<crate::tick::TickLine>,
    pub ways: Vec<crate::tick::WayLine>,
    /// lane S17: the suspended state (18) pushed onto the controller's stack (`P + 18 .. r 1 .. sub 0`) -- its
    /// OnSignal(0) stops the throttles (CAiSSuspended: StopThrottles(false)); true where the push came after
    /// the frame's `a` line (SetAiEnabled(false) from the mission's script, inside another entity's tick)
    /// lane S17: the mode StateTick left (`[ai] <id> t`: the move's)
    pub t_mode: Option<u8>,
    /// lane S25: the `t` line's look mode
    pub t_look: Option<i32>,
    pub susp_push: Vec<bool>,
    pub stack_ops: Vec<(char, i32, Vec<i32>)>,
    /// lane S36: a plan state (AI_STATE_PLAN, 24) popped before the move (CAiSPlan's end: its path copied in)
    pub plan_end: bool,
    /// lane S15: every CanPushAiState (`[ai] <id> Q`), in order
    pub qs: Vec<crate::stack::QLine>,
}

#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub n: usize,
    pub dt: f32,
    pub seals: std::collections::BTreeMap<u32, SealFrame>,
    /// the frame's rand draws: (caller, value)
    pub rand: Vec<(u32, i32)>,
    /// lane S36: the frame's down probes (`[di] B` lines with no tip: the ground's, SEAL by SEAL) -- their tail's x
    /// and z bits and their hit count
    pub downs: Vec<(u32, u32, usize)>,
    /// lane S38: those probes' sets as the record asked them (`downs`' order): the tail, the region mask (ai2: and
    /// the record's hits)
    pub down_sets: Vec<Option<crate::collide::Set>>,
}

/// The `[ai]` and `[rand]` lines of a record.
#[derive(Clone, Debug, Default)]
pub struct AiRecord {
    pub seeds: Vec<u32>,
    /// draws before the first mission frame
    pub rand_before: Vec<(u32, i32)>,
    pub frames: Vec<Frame>,
    /// `[ai] o` lines (CAiMaps::SetOccupied): records before lane S7's have none
    pub occ_lines: usize,
}

pub fn parse(log: &str) -> AiRecord {
    let mut r = AiRecord::default();
    let mut occ: std::collections::BTreeMap<u32, bool> = Default::default();
    let mut open_c: Option<(crate::players::Me, Vec<crate::players::Target>, Vec<(u32, u32)>)> = None;
    for line in log.lines() {
        // lane S9: CollidePlayers' calls
        if let Some(rest) = line.strip_prefix("[ai] C ") {
            open_c = crate::players::parse_c(rest).map(|(m, t)| (m, t, Vec::new()));
            continue;
        }
        if let Some(rest) = line.strip_prefix("[ai] A 1 ")
            && let Some(o) = open_c.as_mut()
        {
            let t: Vec<&str> = rest.split_whitespace().collect();
            if let (Some(a), Some(b)) = (t.first().and_then(|x| x.parse().ok()), t.get(1).and_then(|x| x.parse().ok())) {
                o.2.push((a, b));
            }
        }
        if let Some(rest) = line.strip_prefix("[ai] D ") {
            if let (Some((me, targets, alerts)), Some((id, mut out)), Some(f)) =
                (open_c.take(), crate::players::parse_d(rest), r.frames.last_mut())
                && id == me.id
            {
                out.alerts = alerts;
                let n = f.n;
                f.seals.entry(id).or_default().collide = Some(crate::players::Call {
                    frame: n,
                    me,
                    targets,
                    out,
                });
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("[ai] A ") {
            if let Some(f) = r.frames.last_mut()
                && let Some(x) = crate::alert::parse_raise(f.n, rest)
            {
                f.seals.entry(x.ai).or_default().raises.push(x);
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("[ai] o ") {
            // <id> <from> <to> <the from cell's bit after>
            let t: Vec<&str> = rest.split_whitespace().collect();
            let hx = |k: usize| t.get(k).and_then(|x| u32::from_str_radix(x, 16).ok());
            if let (Some(from), Some(to)) = (hx(1), hx(2)) {
                if let Some(b) = t.get(3).and_then(|x| x.parse::<i32>().ok())
                    && b >= 0
                {
                    occ.insert(from, b != 0);
                }
                occ.insert(to, true);
                r.occ_lines += 1;
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("[di] B ") {
            // lane S36: <type> <buf> <node> tail x y z tip 0 0 0 mask m n <hits>: a down probe (no tip)
            let t: Vec<&str> = rest.split_whitespace().collect();
            let at = |k: &str| t.iter().position(|x| *x == k);
            if let (Some(ti), Some(pi), Some(ni), Some(f)) = (at("tail"), at("tip"), at("n"), r.frames.last_mut())
                && pi == ti + 4
                && t[pi + 1..pi + 4].iter().all(|x| *x == "0x0p+0")
                && let (Some(x), Some(z), Some(n)) =
                    (t.get(ti + 1).and_then(|x| hexf(x)), t.get(ti + 3).and_then(|x| hexf(x)), t.get(ni + 1).and_then(|x| x.parse().ok()))
            {
                f.downs.push((x.to_bits(), z.to_bits(), n));
                // (ai2: the set's hits the record's, for the bodies')
                f.down_sets.push(crate::collide::parse_di(line, false).map(|d| crate::collide::Set { hits: d.hits, ..d.set }));
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("[sim] F ") {
            let t: Vec<&str> = rest.split_whitespace().collect();
            r.frames.push(Frame {
                n: t.first().and_then(|x| x.parse().ok()).unwrap_or(r.frames.len()),
                dt: t.get(2).and_then(|x| hexf(x)).unwrap_or(f32::NAN),
                ..Frame::default()
            });
        } else if let Some(rest) = line.strip_prefix("[rand] ") {
            let t: Vec<&str> = rest.split_whitespace().collect();
            if t.first() == Some(&"seed") {
                if let Some(s) = t.get(1).and_then(|x| x.parse().ok()) {
                    r.seeds.push(s);
                }
            } else if let (Some(c), Some(v)) = (
                t.first().and_then(|x| u32::from_str_radix(x, 16).ok()),
                t.get(1).and_then(|x| x.parse().ok()),
            ) {
                match r.frames.last_mut() {
                    Some(f) => f.rand.push((c, v)),
                    None => r.rand_before.push((c, v)),
                }
            }
        } else if let Some(rest) = line.strip_prefix("[ai] ") {
            let t: Vec<&str> = rest.split_whitespace().collect();
            let (Some(id), Some(kind)) = (t.first().and_then(|x| x.parse::<u32>().ok()), t.get(1)) else {
                continue;
            };
            let Some(f) = r.frames.last_mut() else { continue };
            let sf = f.seals.entry(id).or_default();
            match *kind {
                "p" => {
                    sf.p = group(&t[2..]);
                    sf.occ = occ.iter().filter(|e| *e.1).map(|e| *e.0).collect();
                }
                "g" => sf.g = group(&t[2..]),
                "t" => {
                    sf.t_mode = t.get(3).and_then(|x| x.parse().ok());
                    // lane S25: the look mode StateTick left (SetHideLook's LookAllowed)
                    sf.t_look = t.iter().position(|x| *x == "look").and_then(|i| t.get(i + 1)).and_then(|x| x.parse().ok());
                }
                "k" => {
                    sf.ai_creeps += 1;
                    if t.len() >= 5 {
                        let b = |k: usize| t.get(k) == Some(&"1");
                        if sf.ai_creep_first.is_none() {
                            sf.ai_creep_first = Some((b(2), b(3), b(4)));
                        }
                        if sf.follow_disp.is_some() && sf.ai_creep_disp.is_none() {
                            sf.ai_creep_disp = Some((b(2), b(3), b(4)));
                        }
                    }
                }
                "F" => sf.follow = crate::follow::parse_f(&t[2..]),
                "M" => {
                    if let Some(m) = crate::tick::parse_m(&t[2..]) {
                        sf.sights.push(m);
                    }
                }
                "fg" => sf.gate = crate::tick::parse_fg(&t[2..]),
                "Q" => {
                    if let Some(q) = crate::stack::parse_q(&t[2..]) {
                        sf.qs.push(q);
                    }
                }
                "L" => {
                    if let Some(l) = crate::tick::parse_l(&t[2..]) {
                        sf.ticks.push(l);
                    }
                }
                "Y" => {
                    if let Some(y) = crate::tick::parse_y(&t[2..]) {
                        sf.ways.push(y);
                    }
                }
                "P" => {
                    // P <op> <kind> <arg> r <answer> n <size> s <kinds>
                    if let (Some(op), Some(k), Some(si)) = (
                        t.get(2).and_then(|x| x.chars().next()),
                        t.get(3).and_then(|x| x.parse::<i32>().ok()),
                        t.iter().position(|x| *x == "s"),
                    ) {
                        let st = t[si + 1..].iter().filter_map(|x| x.parse().ok()).collect();
                        sf.stack_ops.push((op, k, st));
                        let at = |key: &str| t.iter().position(|x| *x == key).and_then(|i| t.get(i + 1)).copied();
                        if op == '+' && k == 18 && at("r") == Some("1") && at("sub") == Some("0") {
                            sf.susp_push.push(sf.pos_a.is_some());
                        }
                        if op == '-' && k == 24 && sf.pos_a.is_none() {
                            sf.plan_end = true;
                        }
                    }
                }
                "f" => {
                    let b = |k: usize| t.get(k) == Some(&"1");
                    if t.len() >= 6 {
                        sf.follow_disp = Some((b(2), b(3), b(4), b(5)));
                    }
                }
                "s" => {
                    if let (Some(a), Some(b), Some(c)) = (
                        t.get(2).and_then(|x| hexf(x)),
                        t.get(3).and_then(|x| hexf(x)),
                        t.get(4).and_then(|x| hexf(x)),
                    ) {
                        sf.speeds.push((a, b, c));
                        if sf.pos_a.is_none() {
                            sf.speeds_pre_a = sf.speeds.len();
                        }
                    }
                }
                "v" => {
                    if let (Some(tl), Some(v)) = (t.get(2), t.get(3).and_then(|x| u32::from_str_radix(x, 16).ok())) {
                        sf.veh.push((*tl == "1", v));
                    }
                }
                "K" => {
                    sf.creeps += 1;
                    if sf.creep_base.is_none() {
                        let b = |k: usize| t.get(k) == Some(&"1");
                        sf.creep_base = (|| Some((b(2), b(3), b(4), [hexf(t.get(5)?)?, hexf(t.get(6)?)?, hexf(t.get(7)?)?])))();
                    }
                }
                "a" => {
                    if let Some(i) = t.iter().position(|x| *x == "pos") {
                        sf.pos_a = (|| Some([hexf(t.get(i + 1)?)?, hexf(t.get(i + 2)?)?, hexf(t.get(i + 3)?)?]))();
                    }
                    if let Some(i) = t.iter().position(|x| *x == "st") {
                        sf.st_a = t.get(i + 1).and_then(|x| x.parse().ok());
                    }
                }
                _ => {}
            }
        }
    }
    r
}

/// An AI SEAL's phase lines as a [`Record`]: its `[ai] <id> a..e` lines read as the player's
/// `[sim] a..e`, under the record's own frame lines -- the body's replay (`crate::mreplay`) runs on
/// it as on the player's. No pad, layout or `[di]` lines (the grid's queries are not told apart by
/// SEAL in the record).
pub fn seal_record(log: &str, id: u32) -> Record {
    let pre = format!("[ai] {id} ");
    let mut s = String::with_capacity(log.len() / 8);
    for line in log.lines() {
        if line.starts_with("[sim] F ") {
            s.push_str(line);
            s.push('\n');
        } else if let Some(rest) = line.strip_prefix(&pre)
            && matches!(rest.as_bytes().first(), Some(b'a'..=b'e'))
            && rest.as_bytes().get(1) == Some(&b' ')
        {
            s.push_str("[sim] ");
            s.push_str(rest);
            s.push('\n');
        }
    }
    crate::record::parse(&s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rtc_seed() {
        // PLAT_CLOCK 1068508800: 2003-11-11 00:00:00 UTC -> 03 + 11 + 11 = 37 in BCD
        let bcd = Lcg::bcd_of_unix(1_068_508_800);
        assert_eq!(bcd, [0, 0, 0, 0x11, 0x11, 0x03]);
        let (seed, g) = Lcg::from_rtc(bcd);
        assert_eq!(seed, 37);
        assert_eq!(g, Lcg(1_138_248_332));
    }

    #[test]
    fn turn() {
        // straight ahead: no turn; behind: the whole rate by the cross product's sign
        assert_eq!(turn_throttle([0.0, 1.0], [0.0, 0.0, 1.0], 2.0).0, 0.0);
        assert_eq!(turn_throttle([0.0, 1.0], [1.0, 0.0, -0.1], 2.0).0, 2.0);
        assert_eq!(turn_throttle([0.0, 1.0], [-1.0, 0.0, -0.1], 2.0).0, -2.0);
    }
}

/// One AI SEAL's controller held to the record (see [`replay`]).
#[derive(Clone, Debug, Default)]
pub struct SealReport {
    /// frames with both the entry and the return lines
    pub frames: usize,
    /// func_0056C550 from the brain's goals (the `g` line's `thg`) and the entry's throttles,
    /// against the return's `m_throttle`
    pub ramp_same: usize,
    pub ramp_first_diff: Option<(usize, String)>,
    /// frames the ramp's refusals held (the creep's stamp, bit 0 of m_stamp.m_8)
    pub ramp_refused: usize,
    /// frames by mode (`m_3f4` on return)
    pub modes: std::collections::BTreeMap<u8, usize>,
    /// CreepTick's goals (mode 6 with the follow creeping, modes 2 and 4) against the `g` line's
    /// `thg` and goal bits
    pub creep_same: usize,
    pub creep_frames: usize,
    pub creep_first_diff: Option<(usize, String)>,
    /// PathFollowTick's leg walk (mode 3, the leg the same on entry and return): the goals, the
    /// leg's dot and done, the side step's time and the fudge push, against the `g` line
    pub leg_frames: usize,
    pub leg_same: usize,
    pub leg_first_diff: Option<(usize, String)>,
    pub leg_refused: std::collections::BTreeMap<&'static str, usize>,
    /// mode-3 frames whose leg changed (RouteLegBack, a new route): not compared
    pub leg_changed: usize,
}

fn bits3(v: &[f32; 3]) -> [u32; 3] {
    v.map(f32::to_bits)
}

fn bits4(v: &[f32]) -> Vec<u32> {
    v.iter().map(|x| x.to_bits()).collect()
}

/// The controller's frame for each AI SEAL in `ids` (every one when empty), held to the record:
/// the ramp on every frame, the creep where the brain creeps.
pub fn replay(rec: &AiRecord, c: &Consts, ids: &[u32]) -> std::collections::BTreeMap<u32, SealReport> {
    let mut out: std::collections::BTreeMap<u32, SealReport> = Default::default();
    // records with the creeps' hooks (`K`) say where the base creep ran; older ones are guessed by mode
    let has_k = rec.frames.iter().any(|f| f.seals.values().any(|s| s.creeps > 0));
    for f in &rec.frames {
        for (&id, sf) in &f.seals {
            if !ids.is_empty() && !ids.contains(&id) {
                continue;
            }
            let (Some(p), Some(g)) = (&sf.p, &sf.g) else { continue };
            let r = out.entry(id).or_default();
            r.frames += 1;
            *r.modes.entry(g.mode).or_default() += 1;
            // the ramp
            if g.stamp & 1 != 0 {
                r.ramp_refused += 1;
            } else {
                let i = ApproachIn {
                    mode: g.mode,
                    state: g.state,
                    look_mode: g.look_mode,
                    thr: p.thr,
                    goal: [g.thg[0], g.thg[1], g.thg[2]],
                    thr3: g.thr[3],
                };
                let t = approach(c, &i, f.dt);
                if bits4(&t) == bits4(&g.thr) {
                    r.ramp_same += 1;
                } else if r.ramp_first_diff.is_none() {
                    r.ramp_first_diff = Some((
                        f.n,
                        format!(
                            "mode {} from {:?} to goals {:?}: ours {:?}, the port's {:?}",
                            g.mode, p.thr, g.thg, t, g.thr
                        ),
                    ));
                }
            }
            // PathFollowTick's leg walk
            if matches!(p.mode, 3 | 6) && p.mode == g.mode && p.path_len > 0 && sf.creeps == 0 {
                let same_leg = p.leg_from == g.leg_from && p.leg_to == g.leg_to && p.path_len == g.path_len;
                if !same_leg {
                    r.leg_changed += 1;
                } else if let (Some(pos), Some(ll)) = (sf.pos_a, p.leg_len) {
                    let cur = p.path_tail[0];
                    let i = LegIn {
                        pos,
                        face: p.face,
                        leg_from: p.leg_from,
                        leg_to: p.leg_to,
                        leg_len: ll,
                        leg_done: p.leg_done,
                        leg_dot: p.leg_dot,
                        strafe_time: p.strafe_time,
                        speed: p.speed,
                        thr: [p.thr[0], p.thr[1]],
                        last: p.path_len == 1,
                        cur_width: cur.1,
                        cur_flags: cur.2,
                        mode: p.mode,
                        path_tolerance: p.path_tolerance,
                        goal_type: p.goal_type,
                        pos_valid: p.pos_valid,
                        dir_valid: p.dir_valid,
                        goal_dir: p.goal_dir,
                        ss: p.ss,
                        bits: p.bits,
                        look_mode: p.look_mode,
                        stance: p.stance,
                        alert: p.aware[0],
                        stamp: p.stamp,
                        body_state: sf.st_a.unwrap_or(0),
                        dot_limit: p.dot_limit,
                        strafe_switch: p.strafe_switch,
                        pass_back: None,
                        strafe: p.strafe,
                        strafe_pick: Some(g.strafe),
                    };
                    match path_follow_leg(c, &i, f.dt) {
                        Err(why) => *r.leg_refused.entry(why).or_default() += 1,
                        Ok(o) => {
                            r.leg_frames += 1;
                            let fv = o.push.map_or(p.fudge_vel_m[0], |x| p.fudge_vel_m[0] + x);
                            let ok = bits4(&o.thg) == bits4(&g.thg[..3])
                                && o.leg_dot.to_bits() == g.leg_dot.to_bits()
                                && o.leg_done.to_bits() == g.leg_done.to_bits()
                                && o.strafe_time.to_bits() == g.strafe_time.to_bits()
                                && fv.to_bits() == g.fudge_vel_m[0].to_bits();
                            if ok {
                                r.leg_same += 1;
                            } else if r.leg_first_diff.is_none() {
                                r.leg_first_diff = Some((
                                    f.n,
                                    format!(
                                        "ours {o:?} fv.x {fv}; the port's thg {:?} dot {} done {} strafe {} fv {:?}",
                                        g.thg, g.leg_dot, g.leg_done, g.strafe_time, g.fudge_vel_m
                                    ),
                                ));
                            }
                        }
                    }
                }
            }
            // the creep: the follow's (mode 6) and the plain creeps' (2, 4) -- with the goal point
            // walked only where the AI map's line walk would not drop it (not modelled: refused when
            // the return lost the point short of its tolerance)
            if let (Some(k), 1) = (&sf.creep_base, sf.creeps) {
                let i = creep_in_of(p, g, k, [p.thr[0], p.thr[1]]);
                let o = creep(c, &i, f.dt);
                r.creep_frames += 1;
                let want = [g.thg[0], g.thg[1], g.thg[2]];
                let same = match o.goal {
                    Some(t) => bits4(&t) == bits4(&want),
                    // no goal: nothing set, the goals the last frame's
                    None => true,
                };
                if same {
                    r.creep_same += 1;
                } else if r.creep_first_diff.is_none() {
                    r.creep_first_diff = Some((
                        f.n,
                        format!(
                            "{i:?} -> {o:?}; the port's thg {:?} pos_valid {} dir_valid {}",
                            g.thg, g.pos_valid, g.dir_valid
                        ),
                    ));
                }
            } else if sf.creep_base.is_none() && matches!(g.mode, 2 | 4 | 6) && p.mode == g.mode && !has_k {
                let i = CreepIn {
                    pos_valid: p.pos_valid,
                    dir_valid: p.dir_valid,
                    goal_pos: p.goal_pos,
                    goal_dir: p.goal_dir,
                    tolerance: p.tolerance,
                    speed: p.speed,
                    pos: [0.0; 3],
                    face: p.face,
                    thr: [p.thr[0], p.thr[1]],
                    walk: false,
                    mode: p.mode,
                    alert: p.aware[0],
                    look_mode: p.look_mode,
                    navy_seal: p.bits & 2 != 0,
                };
                if p.pos_valid {
                    // the goal point needs the SEAL's place and the line walk: not taken yet
                    continue;
                }
                let o = creep(c, &i, f.dt);
                r.creep_frames += 1;
                let want = if p.pos_valid || p.dir_valid {
                    Some([g.thg[0], g.thg[1], g.thg[2]])
                } else {
                    None
                };
                let same = o.goal.map(|t| bits4(&t)) == want.map(|t| bits4(&t)) && o.dir_valid == g.dir_valid;
                if same || (o.goal.is_none() && g.thg[..3].iter().all(|x| *x == 0.0)) {
                    r.creep_same += 1;
                } else if r.creep_first_diff.is_none() {
                    r.creep_first_diff = Some((f.n, format!("{i:?} -> {o:?}; the port's thg {:?} dir_valid {}", g.thg, g.dir_valid)));
                }
            }
        }
    }
    out
}

/// The base creep's input on a frame the record shows it ran (`K`): the goal as the line walk left it,
/// the throttles as the brain left them (`thr`: StopThrottles(false) first in PathFollowTick's planning).
///
/// The goal's values are the `g` line's (lane S13): the frame's state tick may set a goal before the creep
/// (the follow's hide steps: a goal point where the `p` line had a direction, s12-meetC teammate 5 at frame
/// 2340; PURSUE's direction, teammate 3 at 1147), and what the creep does to it after only clears its bits
/// and kind (ClearGoal / SetGoalPos(.., 0, ..) keep the point, the direction and the tolerance); the bits
/// are the creep's own, its `k` line's.
pub fn creep_in_of(p: &Group, g: &Group, k: &(bool, bool, bool, [f32; 3]), thr: [f32; 2]) -> CreepIn {
    let q = g;
    CreepIn {
        pos_valid: k.1,
        dir_valid: k.2,
        goal_pos: q.goal_pos,
        goal_dir: q.goal_dir,
        tolerance: q.tolerance,
        speed: p.speed,
        pos: k.3,
        face: p.face,
        thr: if p.mode == 3 { [0.0, 0.0] } else { thr },
        walk: k.0,
        mode: p.mode,
        alert: p.aware[0],
        look_mode: p.look_mode,
        navy_seal: p.bits & 2 != 0,
    }
}

/// The leg's inputs as a `p` line has them (the body's place from the `a` line).
pub fn leg_in_of(p: &Group, sf: &SealFrame, thr: [f32; 2]) -> LegIn {
    LegIn {
        pos: sf.pos_a.unwrap_or_default(),
        face: p.face,
        leg_from: p.leg_from,
        leg_to: p.leg_to,
        leg_len: p.leg_len.unwrap_or(0.0),
        leg_done: p.leg_done,
        leg_dot: p.leg_dot,
        strafe_time: p.strafe_time,
        speed: p.speed,
        thr,
        last: p.path_len == 1,
        cur_width: p.path_tail.first().map_or(0, |x| x.1),
        cur_flags: p.path_tail.first().map_or(0, |x| x.2),
        mode: p.mode,
        path_tolerance: p.path_tolerance,
        goal_type: p.goal_type,
        pos_valid: p.pos_valid,
        dir_valid: p.dir_valid,
        goal_dir: p.goal_dir,
        ss: p.ss,
        bits: p.bits,
        look_mode: p.look_mode,
        stance: p.stance,
        alert: p.aware[0],
        stamp: p.stamp,
        body_state: sf.st_a.unwrap_or(0),
        dot_limit: p.dot_limit,
        strafe_switch: p.strafe_switch,
        pass_back: None,
        strafe: p.strafe,
        strafe_pick: sf.g.as_ref().map(|g| g.strafe),
    }
}

/// One AI SEAL driven: its controller's throttles run free into the body's tick (see [`drive`]).
#[derive(Clone, Debug, Default)]
pub struct DriveReport {
    pub frames: usize,
    /// lane S12: frames the follow's dispatch (func_005FAE70, `[ai] f`) decided: the throttles stopped
    /// (a creep with no goal: CSealCtrlAi::CreepTick's StopThrottles, or the hold's own), and why a
    /// dispatch was refused
    pub follow_disp: usize,
    pub follow_stops: usize,
    pub follow_refused: std::collections::BTreeMap<&'static str, usize>,
    /// lane S21: the hold's stops where SetHideLook was refused and the record ran no creep after it (its false, fed)
    pub follow_hide_stops: usize,
    /// lane S12: mode-6 frames the alert tick took (no dispatch, mode 4's creep: the record's), whose
    /// creep stopped the throttles
    pub alert_creep_stops: usize,
    /// lane S13: frames whose mode went to 6 or 2 (CSealCtrlAi::SetAiMode's ZeroThrottles: the goals and the
    /// throttles 0 before the frame's ramp) -- in the frame (the p line's mode not the g line's) or between
    /// frames (the last g line's not this p line's)
    pub mode_zeroed: usize,
    /// lane S13: mode-4 creeps that reached their goal (CreepTick's SetAiMode(1): the goals 0)
    pub creep_rest: usize,
    /// lane S13: PathFollowTick on a planning path (StopThrottles(false) before its creep)
    pub planning_stops: usize,
    /// lane S17: CSealCtrlAi::CreepTick entered with neither goal valid outside mode 6 (its `k` line with
    /// no `K`): StopThrottles(false) -- the goals and the throttles 0 -- and nothing else moves them
    pub creep_none_stops: usize,
    /// lane S17: PathFollowTick's stops that ended the path into mode 1 in the frame (p mode 3, g 1), and the
    /// frames with that change where ours did not end it (the record's)
    pub pft_ends: usize,
    /// lane S17: PathFollowTick's empty-path stops after the state tick's route (the `t` line's mode 3)
    pub empty_path_stops: usize,
    /// lane S17: frames whose state tick's goal and look mode were ours (the `t` lines' record)
    pub words_ours: usize,
    /// lane S17: frames whose throttles started from 0 for the suspended state's push (CAiSSuspended's signal 0)
    pub susp_stops: usize,
    pub pft_end_refused: usize,
    /// lane S17: frames whose PreTick returned before the brain (no alert tick: dead, asleep, snoozing or
    /// suspended -- func_0056C550 not reached), the throttles held where they were
    pub held_no_tick: usize,
    /// lane S13: the alert tick's answer (ours, from the L line) against the record's in mode 6
    pub alert_agree: usize,
    pub alert_first_diff: Option<(usize, String)>,
    pub alert_refused: std::collections::BTreeMap<&'static str, usize>,
    /// the controller's throttles run free (this side's goals where written -- the leg walk, the
    /// creep -- else the record's `thg`, each frame's ramp from this side's last) against the `a` line's
    pub thr_same: usize,
    pub thr_first_diff: Option<(usize, String)>,
    /// lane S9: frames whose throttles were stopped outright under the record's goals (StopThrottles
    /// from a brain not written for the frame): the record's zeros taken (counted in `thr_same`)
    /// lane S17: the frames of those
    pub thr_stop_frames: Vec<usize>,
    pub thr_stop_taken: usize,
    /// lane S19: the frames the anim hold stopped the throttles
    pub held: usize,
    /// goals this side made, and those taken from the record (the brain not written for that frame)
    pub goals_ours: usize,
    pub goals_record: usize,
    /// PreTick's cuts from this side's throttles against the `a` line's `sthr`; Tick's turn cut
    pub cut_same: usize,
    pub cut_first_diff: Option<(usize, String)>,
    /// frames the controller's PreTick did not ask for the body's tick (the cuts not written)
    pub cut_idle: usize,
    pub tick_same: usize,
    /// velR from this side's turn: (0, rate * m_23c, 0) plus the controller's fudge -- frames whose
    /// record velR has a fudge counted apart, the record's taken
    pub velr_same: usize,
    pub velr_fudged: usize,
    /// the quaternion run free against the `e` line's
    pub quat_same: usize,
    pub quat_first_diff: Option<(usize, String)>,
    /// the step: m_next_velw = (this side's next quaternion).Apply(the record's velM), f44 = * dT; the
    /// position run free from the first frame's (x, z: pos += f44 where the body ticked and moved)
    /// against the `e` line's; `step_same` the frames whose own step (the record's a + this f44)
    /// lands on the record's e -- the rest a collision's or a ground step's
    pub step_same: usize,
    pub pos_same: usize,
    pub pos_first_diff: Option<(usize, String)>,
    pub body_idle: usize,
    /// frames whose quaternion was set outside the body's tick (taken from the record), and those
    /// whose set this side's TeleportTo (ToQuat of the node's matrix, normalized) gives bit for bit
    pub quat_set: usize,
    pub quat_set_ours: usize,
    /// frames whose place was set between the frames (taken from the record), the first
    pub pos_set: usize,
    pub pos_set_first: Option<(usize, String)>,
    /// frames whose record m_next_velw is not Apply(velM) (a fudge velW), and whose record step
    /// is not its own f44 (the step's collision, slide or ground push)
    pub velw_fudged: usize,
    /// lane S25: frames in the air after Tick (the turn cut) and those whose step took m_1350 (fed)
    pub air_frames: usize,
    pub air_pushes: usize,
    /// lane S25: m_1350's take-offs (the record's) and Tick's run-down of it against the `b` line's
    pub air_takeoffs: usize,
    /// lane S25: mode-6 frames whose PathFollowTick the follow's dispatch did not call
    pub follow_no_pft: usize,
    /// lane S25: OnDeath's throttles zeroed between the frames
    pub deaths: usize,
    /// lane S25: frames whose stamp (p and g) was ours
    pub stamps_ours: usize,
    /// lane S25: SetHideLook's answers ours, those agreeing with the record's sign (a creep after it), the first not
    pub hide_ours: usize,
    pub hide_same: usize,
    /// lane S27: SetHideLook's answers ours that were true (the hide creep)
    pub hide_true: usize,
    pub hide_first_diff: Option<(usize, String)>,
    /// lane S25: MasterSees' mark carried: its first value fed, the frames it agrees with the F line, the marks set
    pub mark_fed: usize,
    pub mark_same: usize,
    pub mark_first_diff: Option<(usize, String)>,
    pub marks: usize,
    /// lane S25: CreepTick's SetAiMode(1) in a mode 4 StateTick entered (not the mode at PreTick's entry)
    pub creep_rest_entered: usize,
    pub air_1350_same: usize,
    pub air_1350_first_diff: Option<(usize, String)>,
    /// lane S27: m_1350's take-off ours (func_0057E540, the dive into the air: `m_1350 = m_velW`, its y 0) at
    /// the frame the 0x3DEF08 anim comes on (the `a` line's ib bit, not the `b` line's before): ours from the
    /// last frame's velW as this side stepped it; the take-offs agreeing with the record's `a` line, the first not;
    /// the take-offs left fed (no velW of ours: the last frame idle or not driven)
    pub air_takeoffs_ours: usize,
    /// lane S27: frames the foot pin's step (func_0054EA80) was taken from the record (its gate open on the `b`
    /// line, its step not Apply(velM) * dT)
    pub pins_fed: usize,
    /// lane S32: the pin's frames whose step was ours ([`Brain::pins`]), those equal to the `c` line's bit for
    /// bit, the first not; the pin's frames ours had no step for (fed)
    pub pins_ours: usize,
    pub pins_same: usize,
    pub pins_first_diff: Option<(usize, String)>,
    pub pins_missing: usize,
    /// lane S27: base creeps whose alertness moved between the `p` and `g` lines (the `g` line's taken)
    pub creep_alert_moved: usize,
    /// lane S27: the follow back on top without a push (its mark kept)
    pub mark_resumed: usize,
    /// lane S27: follow dispatches whose own CreepTick read other goals than the frame's first, and mode-6 frames
    /// whose last speed factor came after the move
    pub creep_disp_own: usize,
    pub speed_after_move: usize,
    pub air_takeoff_same: usize,
    pub air_takeoff_first_diff: Option<(usize, String)>,
    pub step_moved: usize,
    pub refused: Option<(usize, &'static str)>,
    /// lane S7, PathFollowTick whole ([`path_follow_tick`], with a [`Brain`]): frames it answered,
    /// the legs it set (RouteLegBack) agreeing with the record's g line and not, the stops; its
    /// refusals by reason
    pub pft: usize,
    pub pft_legs_same: usize,
    pub pft_legs_differ: usize,
    pub pft_leg_first_diff: Option<(usize, String)>,
    pub pft_stops: usize,
    pub pft_refused: std::collections::BTreeMap<&'static str, usize>,
    /// lane S29: PathFollowTicks that ran RouteLegBack (its m_leg_dot zeroed for the next leg)
    pub pft_popped: usize,
    /// lane S36: PathFollowTicks on a plan copied in the frame (the path at the move not the `p` line's)
    pub pft_plan_copies: usize,
    /// lane S36: PathFollowTicks after the alert tick's FollowRouteBack (its follow step 3: the point popped)
    pub follow_route_backs: usize,
    /// lane aibody26: of them, the path's last point popped (func_0056C080's first arm)
    pub follow_route_backs_empty: usize,
    /// lane S36: the down probe from our place missing (the place back on the last ground), those with no last
    /// ground known, and frames with no down probe at our place in the record (none traced, or ours elsewhere)
    pub ground_misses: usize,
    /// lane S36: repel pushes from a cell on a map past the first
    pub repelled_other_map: usize,
    pub ground_miss_unplaced: usize,
    pub ground_unprobed: usize,
    /// the AI map's repel (GetCellRepelParams from m_mapLocValid) on the step: frames it pushed
    pub repelled: usize,
    /// lane S9: CollidePlayers on this side's motion and place (the targets, their places and the
    /// rest of the SEAL's fields the record's `C` line): calls, those whose motion this side gave
    /// as the record's `D` (bit for bit), the calls that cut the motion, the first difference;
    /// frames whose motion went in as the record's `C` f44 (this side's ComputeNextPosition agrees)
    pub coll_calls: usize,
    pub coll_same: usize,
    pub coll_moved: usize,
    pub coll_in_same: usize,
    pub coll_first_diff: Option<(usize, String)>,
    pub coll_refused: usize,
    /// lane S21: the slide's fudge velW (mode 5, [`slide_tick`]: CSealCtrl::SlideTick's push to the goal
    /// point) on the step -- SlideTick's calls, those with a point, the starts by setter (CTMove::Begin's
    /// 0.4 s, CAiSAction's 0.25 s), the calls whose timer was not known (refused: the step unpushed)
    pub slides: usize,
    pub slide_pushes: usize,
    pub slide_starts: [usize; 2],
    pub slide_refused: usize,
    /// lane S38: HandleSliding (OVL2 0x54EDF0) on the step, [`Brain::ground`]: frames the last ground stopped
    /// the SEAL (func_0054F330: the slide's step ours, its height through `sim::collide`), the slide's speed
    /// `m_1340` carried ours -- frames it agreed with the next `a` line's, frames it was taken from it (fed) and
    /// the first difference -- and the frames the slide could not be made (no ground polygon found, the
    /// world's refusal)
    pub ground_slides: usize,
    pub m1340_same: usize,
    pub m1340_fed: usize,
    pub m1340_first_diff: Option<(usize, String)>,
    pub ground_slide_refused: Option<(usize, &'static str)>,
    /// lane S38: the ground's down probes (func_005B0420) answered by `sim::collide` (with [`Brain::ground`]): those
    /// asked, their hit counts as the record's, the first difference, and those left to the record (fed: its set
    /// not parsed)
    pub probes_ours: usize,
    pub probes_same: usize,
    pub probe_first_diff: Option<(usize, String)>,
    pub probes_fed: usize,
    /// ai2: the probes' character flag (m_altitude_characters, CollidePlayers') ours and as the set's, the first
    /// difference, those with no collide of ours (the set's flag taken); the character hits taken from the record
    /// (the bodies not posed here)
    pub probe_chars_same: usize,
    pub probe_chars_first_diff: Option<(usize, String)>,
    pub probe_chars_fed: usize,
    pub probe_char_hits_fed: usize,
}

/// Lane S38: the world's collision and the mission's materials and dynamics, for the AI's step's ground
/// (HandleSliding's ground hits: `crate::step`'s slide over `crate::collide`). The collision is mutable
/// state (its walk), behind a cell so a [`Brain`] stays a set of shared references.
pub struct Ground<'w> {
    pub col: std::cell::RefCell<crate::collide::Collide<'w>>,
    pub mats: &'w crate::material::Materials,
    pub dy: crate::step::Dyn,
    /// ai2: the PERSON material's index (OVL1 0x3FD328's name resolved: the material AddDIPolys gives a
    /// character's box DIs) -- a down probe's hit of it is a body's
    pub person: u32,
}

/// What the brain reads beyond the record: the AI map, the climb's anim types (OVL1
/// data_003DEF40/50/60).
pub struct Brain<'a, 'g> {
    pub maps: &'a crate::aimap::AiMaps,
    pub ladder_anims: [i32; 3],
    /// data_0064FD18 / 0064FD20 (OVL2): the AI map's repel range and its push's cap
    /// (ComputeNextPosition's tail under m_do_aimap_collide); None leaves the step unpushed
    pub repel: Option<[f32; 2]>,
    /// lane S9: CollidePlayers (`crate::players`) on the step with OVL2 data 0x64FCC0 (two AIs'
    /// share of their radii), on the frames the record has its call; None leaves the step uncut
    pub meet: Option<f32>,
    /// lane S9: the alert's constants (the line walk's raises, on the record's state before each)
    pub alert: Option<crate::alert::Consts>,
    /// lane S13: the alert record's tick (func_00556370) and the raises' constants; None takes its answer
    /// from the record
    pub tick: Option<(crate::tick::TickConsts, crate::alert::Consts)>,
    /// lane S17: the negative controls' switches (all off: the brain as written)
    pub neg: Neg,
    /// lane S17: the goal and look mode StateTick leaves, ours (`crate::goal::state_tick_words` over the
    /// record's calls, by frame and SEAL); None takes them from the `g` line
    pub words: Option<&'a std::collections::HashMap<(usize, u32), (crate::goal::Goal, i32)>>,
    /// lane S19: the frames func_0056C550's anim hold stops the throttles (`crate::hold`: the sound word and the
    /// clock ours), by (frame, SEAL); None leaves the hold out (the throttles ramp)
    pub holds: Option<&'a std::collections::BTreeSet<(usize, u32)>>,
    /// lane S25: the alert record ours where the `p` and `g` lines read it ([`crate::alert::carry`]: m_level,
    /// m_amount, m_c), for the SEAL driven -- the move's `stamp` and AlertHeld's amount and count
    pub stamps: Option<&'a std::collections::BTreeMap<(usize, char), (u8, f32, i32)>>,
    /// lane S32: the foot pin's steps ours (`crate::aipose::foot_pins` on this side's pose of the SEAL driven: a
    /// record made with `PLAT_POSE_TRACE=2`), by frame; None (a record without the pose trace) takes the `c`
    /// line's step on the pin's frames, as lane S27 did
    pub pins: Option<&'a std::collections::BTreeMap<usize, [f32; 3]>>,
    /// lane S38: the world's ground for HandleSliding ([`Ground`]); None leaves the step unslid
    pub ground: Option<&'a Ground<'g>>,
}

/// Lane S17: a written piece of the brain turned back into what it replaced, each a negative control
/// that must part from the record where the piece matters.
#[derive(Clone, Copy, Debug, Default)]
pub struct Neg {
    /// lane S29: RouteLegBack's zeroed m_leg_dot and m_strafe not written
    pub last_leg_refused: bool,
    /// PathFollowTick's planning stop withheld from a Navy SEAL (lane S12's test: `p.bits & 2 == 0`)
    pub planning_not_navy: bool,
    /// CSealCtrlAi::CreepTick's stop with no goal (mode 2, 3, 4) not written: the creep or the record's goals
    pub creep_none_kept: bool,
    /// PreTick's early returns (no `L` line) ramped as any frame
    pub early_return_ramped: bool,
    /// PathFollowTick only where the mode stays (lane S7's frames): the path's end into mode 1 not ours
    pub pft_same_mode_only: bool,
    /// the suspended state's push (its signal 0's StopThrottles) not written
    pub susp_kept: bool,
    /// PathFollowTick's empty-path arm after the state tick's route not written
    pub empty_path_kept: bool,
    /// lane S21: SlideTick's push (mode 5's fudge velW) left off the step
    pub slide_off: bool,
    /// lane S21: SlideTick's push with its timer not counted down (the scale dT / 0.4 throughout)
    pub slide_timer_fixed: bool,
    /// lane S25: PathFollowTick in mode 6 whatever the follow's dispatch (the master not seeing included)
    pub follow_pft_any: bool,
    /// lane S25: the air's turn cut and Tick's m_1350 push left out
    pub air_kept: bool,
    /// lane S25: CreepTick's SetAiMode(1) tested on the mode at PreTick's entry, not StateTick's
    pub creep_entry_mode: bool,
    /// lane S25: OnDeath's zeroed throttles not written (the dead SEAL's held as they were)
    pub death_kept: bool,
    /// lane S25: SetHideLook's answer not ours (lane S21's: the record's missing creep)
    pub hide_fed: bool,
    /// lane S25: SetHideLook's look test taken as passing (LookAllowed(AIL_NORMAL) always true)
    pub hide_look_any: bool,
    /// lane S25: MasterSees' mark never set (the range flag left as it started)
    pub mark_unset: bool,
    /// lane S27: the take-off's m_1350 from the move's own velocity (velM, the model frame) instead of velW
    pub takeoff_velm: bool,
    /// lane S27: the dispatch's creep read from the frame's first CreepTick (a state's) instead of its own
    pub creep_first_in: bool,
    /// lane S27: the follow's speed factor the frame's last set, before the move or after it
    pub speed_last_any: bool,
    /// lane S27: the foot pin's step not taken (Apply(velM) * dT on a pinned turn in place)
    pub pin_off: bool,
    /// lane S27: the base creep's alertness the `p` line's (before the sensors' raise)
    pub creep_alert_p: bool,
    /// lane S27: SetHideLook's look test failing always (LookAllowed(AIL_NORMAL) false)
    pub hide_look_never: bool,
    /// lane S27: MasterSees' mark cleared whenever the follow comes back on top (lane S25's rule)
    pub mark_entry_on_top: bool,
    /// lane S36: a plan copied into the path inside the frame (StateTick's CAiSPlan end: func_00562790's
    /// CopyPlan) not read -- the move walks the path at PreTick's entry
    pub plan_copy_ignored: bool,
    /// lane S36: the down probe's miss not answered (the SEAL left where the step put it)
    pub ground_miss_kept: bool,
    /// lane S36: the repel asked of the first map whatever the cell's map
    pub repel_first_map: bool,
    /// lane S36: the alert tick's follow step (FollowRouteBack) not done before the move
    pub follow_step_ignored: bool,
    /// lane aibody26: FollowRouteBack's empty arm leaving m_leg_dot and m_strafe as they were
    pub route_back_empty_kept: bool,
    /// lane S38: HandleSliding left out (the step not slid down a ground too steep)
    pub ground_slide_off: bool,
    /// lane S38: the down probe asked from the place before the step (the frame's start) in place of ours after it
    pub probe_unstepped: bool,
    /// ai2: the down probe's characters left out whatever m_altitude_characters
    pub probe_chars_ignored: bool,
}

impl Brain<'_, '_> {
    pub fn repel(zsealetc: &overlay::Overlay) -> Option<[f32; 2]> {
        let w = |va: u32| zsealetc.at(va, 4).map(|b| f32::from_le_bytes(b.try_into().unwrap()));
        Some([w(0x0064_FD18)?, w(0x0064_FD20)?])
    }
    pub fn ladder_anims(ftscore: &overlay::Overlay) -> Option<[i32; 3]> {
        let w = |va: u32| ftscore.at(va, 4).map(|b| i32::from_le_bytes(b.try_into().unwrap()));
        Some([w(0x003D_EF40)?, w(0x003D_EF50)?, w(0x003D_EF60)?])
    }
}

/// An AI SEAL's frames driven by its controller: the throttles from [`approach`] over this side's
/// goals ([`path_follow_leg`], [`creep`]; the record's where neither is written for the frame),
/// then the body as the player's (`crate::body`: PreTick's cuts, Tick's turn cut, velR, the next
/// quaternion run free, the step through the VU0 program onto a position run free). Taken from the
/// record, as the player's path takes them: the anims (the blend machine, lane S4) and with them
/// velM, the cut group, the body's state; the collision (the record does not tell the grid's
/// queries apart by SEAL).
pub fn drive(rec: &AiRecord, srec: &Record, id: u32, c: &Consts, turn_rate: f32, vu0: &mut crate::body::Vu0, goals: bool) -> DriveReport {
    drive_with(rec, srec, id, c, turn_rate, vu0, goals, None)
}

/// [`drive`] with the brain's PathFollowTick ([`path_follow_tick`]) on the frames it is written for
/// (mode 3 or 6 with points, no creep this frame, a record with `[ai] o` lines), the leg walk alone
/// elsewhere as before.
#[allow(clippy::too_many_arguments)]
pub fn drive_with(
    rec: &AiRecord,
    srec: &Record,
    id: u32,
    c: &Consts,
    turn_rate: f32,
    vu0: &mut crate::body::Vu0,
    goals: bool,
    brain: Option<&Brain>,
) -> DriveReport {
    use crate::body::{self, Quat};
    let mut r = DriveReport::default();
    let mut thr: Option<[f32; 4]> = None;
    let mut quat: Option<Quat> = None;
    let mut pos: Option<[f32; 3]> = None;
    let mut last_e_quat: Option<[f32; 4]> = None;
    let mut last_e_pos: Option<[f32; 3]> = None;
    // lane S36: the last ground the down probe hit (m_last_altitude.m_pos's x and z: a straight-down hit's are
    // its tail's)
    let mut last_ground: Option<[f32; 2]> = None;
    let mut last_g_mode: Option<u8> = None;
    // lane S21: the slide's goal timer (m_goal_timer while in mode 5): set by its two setters, run down by SlideTick
    let mut slide_timer: Option<f32> = None;
    // lane S25: the body's push m_1350 carried frame to frame (Tick's run-down)
    let mut m1350: Option<[f32; 3]> = None;
    // lane S38: the slide's speed m_1340 (HandleSliding's), ours from the first frame's `a` line
    let mut m1340: Option<f32> = None;
    // lane S27: the velW this side stepped the last frame with (m_next_velw: Apply(velM) and the slide's push), and
    // whether the last frame's `b` line had the 0x3DEF08 anim (the dive) on
    let mut last_velw: Option<[f32; 3]> = None;
    let mut last_ef08 = false;
    let mut last_aware: Option<[f32; 2]> = None;
    // lane S25: the follow's m_6c bit 2 (MasterSees' mark) carried, and whether the last frame had the follow
    let mut mark: Option<bool> = None;
    let mut last_follow = false;
    // lane S27: a follow pushed (its signal 0: m_6c = 8) since the last F line
    let mut follow_pushed = false;
    let mut last_g_slide = false;
    let mut susp_after = false;
    let by_n: std::collections::HashMap<usize, &Frame> = rec.frames.iter().map(|f| (f.n, f)).collect();
    // records with the alert tick's `L` lines (lane S13 on) say where PreTick reached its brain
    let has_l = rec.frames.iter().any(|f| f.seals.values().any(|s| !s.ticks.is_empty()));
    for f in &srec.frames {
        // ai2: CollidePlayers' m_altitude_characters ours this frame (None: no collide of ours)
        let mut alt_ours: Option<bool> = None;
        let (Some(a), Some(b), Some(e)) = (&f.phases[0], &f.phases[1], &f.phases[4]) else {
            continue;
        };
        let Some(sf) = by_n.get(&f.n).and_then(|af| af.seals.get(&id)) else {
            continue;
        };
        let (Some(p), Some(g)) = (&sf.p, &sf.g) else { continue };
        // lane S25: the stamp ours (the word's low byte; its padding bytes the record's: no writer)
        let ours_stamp = |grp: &Group, k: char| -> Option<Group> {
            let (lv, amount, c) = *brain?.stamps?.get(&(f.n, k))?;
            let mut x = grp.clone();
            x.stamp = (grp.stamp & !0xff) | lv as u32;
            if x.alert_rec.is_some() {
                x.alert_rec = Some((amount, c));
            }
            Some(x)
        };
        let (p_own, g_own) = (ours_stamp(p, 'p'), ours_stamp(g, 'g'));
        if p_own.is_some() && g_own.is_some() {
            r.stamps_ours += 1;
        }
        let p = p_own.as_ref().unwrap_or(p);
        let g = g_own.as_ref().unwrap_or(g);
        // the move's inputs as the frame's state tick left them (lane S13): StateTick runs before the mode's
        // move and may set the goal, the look and the stack's word (teammate 4's PURSUE: a goal of kind 4
        // with a direction, s12-meetC frame 1128) -- the g line's, which the move does not write; the mode
        // unchanged
        // lane S17: ours where the record has StateTick's `t` lines (the calls' arguments fed)
        let ours_w = brain.and_then(|b| b.words).and_then(|w| w.get(&(f.n, id)));
        if ours_w.is_some() {
            r.words_ours += 1;
        }
        let gw = |gt: i32, pv: bool, dv: bool, gp: [f32; 3], gd: [f32; 3], tol: f32, lm: i32| match ours_w {
            Some((w, m)) => (w.kind, w.pos_valid, w.dir_valid, w.pos, w.dir, w.tolerance, *m),
            None => (gt, pv, dv, gp, gd, tol, lm),
        };
        let (wgt, wpv, wdv, wgp, wgd, wtol, wlm) =
            gw(g.goal_type, g.pos_valid, g.dir_valid, g.goal_pos, g.goal_dir, g.tolerance, g.look_mode);
        let pg = if p.mode == g.mode {
            Group {
                goal_type: wgt,
                pos_valid: wpv,
                dir_valid: wdv,
                goal_pos: wgp,
                goal_dir: wgd,
                tolerance: wtol,
                look_mode: wlm,
                ss: g.ss,
                // the alert record's level word as the move reads it: after the alert tick (PreTick's,
                // before the move: walker 23's level 2 dropped at s12-meetC frame 2512) and the line
                // walk's raise inside the move
                stamp: g.stamp,
                // lane S21: the speed factor the follow set before the move (CAiSFollow::Tick's `s` lines, mode 6:
                // teammate 3's 0.25 at s21-meetC frame 1747), the last -- other states' sets may come after the move
                // (walker 23 at s17-meetC 2014, SEAL 6 at s19-meetC 1204, mode 3): not taken
                // lane S27: the last set before the move (PreTick's: before the `a` line) -- a state pushed after it sets
                // its own (walker 7's suspension at s21-meetC frame 842: 1.0 after the follow's 0.142)
                speed: if p.mode == 6 && sf.follow.is_some() {
                    if sf.speeds_pre_a < sf.speeds.len() && sf.speeds[..sf.speeds_pre_a].last() != sf.speeds.last() {
                        r.speed_after_move += 1;
                    }
                    let n = if brain.is_some_and(|b| b.neg.speed_last_any) { sf.speeds.len() } else { sf.speeds_pre_a };
                    sf.speeds[..n].last().map_or(p.speed, |s| s.2)
                } else {
                    p.speed
                },
                ..p.clone()
            }
        } else {
            p.clone()
        };
        let (Some(cut), Some(top_a), Some(gate), Some(rthr)) = (&a.cut, &a.top, &a.gate, a.thr) else {
            r.refused.get_or_insert((f.n, "an a line without the cut/top/gate/thr groups"));
            continue;
        };
        r.frames += 1;
        // the controller: this side's goals where written, the ramp from this side's last throttles
        let prev = thr.unwrap_or(p.thr);
        let entry_thr = prev;
        let mut goal = [g.thg[0], g.thg[1], g.thg[2]];
        let mut ours = false;
        let mut prev = prev;
        // SetAiMode into mode 6 (the follow) or 2 zeroes the throttles (ZeroThrottles: the goals and the values)
        // before the frame's ramp, func_0056C550 -- the state stack's switch inside StateTick (teammate 5's AI
        // kind 3 -> the follow, s12-meet frame 578) or between the frames
        let entered = |from: u8, to: u8| from != to && matches!(to, 2 | 6);
        if (entered(p.mode, g.mode) || last_g_mode.is_some_and(|m| entered(m, p.mode))) {
            prev = [0.0; 4];
            r.mode_zeroed += 1;
        }
        last_g_mode = Some(g.mode);
        // lane S17: the suspended state pushed (its OnSignal(0)'s StopThrottles(false)): before PreTick's end
        // the frame's ramp starts from 0 (and PreTick returns early); after it (`susp_after`) the next frame's
        if (sf.susp_push.iter().any(|a| !a) || susp_after) && !brain.is_some_and(|b| b.neg.susp_kept) {
            prev = [0.0; 4];
            r.susp_stops += 1;
        }
        susp_after = sf.susp_push.iter().any(|a| *a);
        // PathFollowTick on a path still planning (mode 3, no points yet: the planner's): StopThrottles(false)
        // -- the throttles 0 -- then CreepTick(dT, true) (its k line). Walker 23, s12-meetC frame 2650.
        // Lane S17: the k line's walk flag alone tells PathFollowTick's creep from PreTick's own mode-3
        // CreepTick(dT, walk) -- a Navy SEAL in PURSUE/TARGET not seeing the player creeps with walk false
        // (PreTick's follow test drops both), one that sees it follows the path like any AI: teammate 4's
        // PURSUE step 1 routes (mode 1 -> 3, the plan not back yet) at s15-meetC frame 1172, where the old
        // `not a Navy SEAL` test kept last frame's turn throttle
        if g.mode == 3 && g.path_len == 0 && sf.ai_creep_first.is_some_and(|k| k.0) && !(brain.is_some_and(|b| b.neg.planning_not_navy) && p.bits & 2 != 0) {
            prev = [0.0; 4];
            r.planning_stops += 1;
        }
        // lane S17: the state tick routed into mode 3 on a path with no points and none planning (the `t` line's
        // mode 3, the `g` line's 1 with no path, no creep): PathFollowTick's empty arm -- func_0056C080,
        // StopThrottles(false), SetAiMode(1). Walker 23's PURSUE step 1 at s17-meetC frames 1289 and 1494
        if sf.t_mode == Some(3)
            && g.mode == 1
            && g.path_len == 0
            && sf.ai_creeps == 0
            && sf.creeps == 0
            && !brain.is_some_and(|b| b.neg.empty_path_kept)
        {
            prev = [0.0; 4];
            r.empty_path_stops += 1;
        }
        // lane S12: the follow's dispatch (mode 6: func_005FAE70 after CAiSFollow::Tick) -- MasterSees is true
        // unless the master is the player (func_005FD150's sight test): the master an AI when the record
        // traces it as one this frame
        // lane S25: MasterSees' mark (the follow's m_6c bit 2: SetFlag(4, !sees) by the hold's MasterSees(mark), read
        // back as func_005FD150's range flag `!(m_6c & 4)`) carried frame to frame -- its first value the F line's,
        // the follow's entry (signal 0: m_6c = 8) clearing it -- and held to each F line's word
        // lane S27: the entry is the follow's push (`P + 9`), not a frame after one without it on top -- a state
        // pushed over the follow and popped resumes it with its m_6c kept (teammate 3, s27-t1 frame 3815: the
        // mark set before state 19 came and kept after it went)
        if sf.stack_ops.iter().any(|o| o.0 == '+' && o.1 == 9) {
            follow_pushed = true;
        }
        if let Some(fl) = sf.follow.as_ref() {
            let rec_mark = fl.m6c & 4 != 0;
            let entered = if brain.is_some_and(|b| b.neg.mark_entry_on_top) { !last_follow } else { follow_pushed };
            match mark {
                None => {
                    r.mark_fed += 1;
                    mark = Some(rec_mark);
                }
                Some(_) if entered => mark = Some(false),
                _ => {}
            }
            if !last_follow && !follow_pushed && r.mark_fed > 0 {
                r.mark_resumed += 1;
            }
            follow_pushed = false;
            if mark == Some(rec_mark) {
                r.mark_same += 1;
            } else {
                r.mark_first_diff.get_or_insert((f.n, format!("ours {mark:?}, the F line's m_6c {:x}", fl.m6c)));
            }
        }
        last_follow = sf.follow.is_some();
        let mark_now = mark;
        let follow_move = sf.follow_disp.map(|(has, creep, hold, gpv)| {
            let af = by_n.get(&f.n);
            let sees = match sf.gate {
                // lane S13: MasterSees' gate (`fg`) and func_005FD150 from its M line's inputs (ours) -- lane S25: its
                // range flag ours (the mark)
                Some(gt) if !gt.asks() => Some(true),
                Some(_) => sf.sights.iter().find(|m| m.caller == 1).map(|m| {
                    let mut m = m.clone();
                    if let Some(k) = mark_now {
                        m.b = !k;
                    }
                    crate::tick::sight(&crate::tick::SightConsts::default(), &m)
                }),
                None => sf
                    .follow
                    .as_ref()
                    .and_then(|fl| af.and_then(|af| af.seals.get(&fl.master)).and_then(|m| m.p.as_ref()).map(|_| true)),
            };
            // lane S25: SetHideLook's answer ours (asked only in the hold with the master not seeing): the follow's
            // flag word (its m_6c: the F line's, the follow's own) and the look mode StateTick left (ours where
            // the words are, else the t line's), the escort bit and whether the master is an AI (the gate's)
            let hide = if brain.is_some_and(|b| b.neg.hide_fed) {
                None
            } else {
                match (sf.follow.as_ref(), ours_w.map(|w| w.1).or(sf.t_look), sf.gate) {
                    (Some(fl), Some(look), Some(gt)) => {
                        let master_ai = af.and_then(|af| af.seals.get(&fl.master)).and_then(|m| m.p.as_ref()).is_some();
                        let look = if brain.is_some_and(|b| b.neg.hide_look_any) { crate::follow::AIL_NORMAL } else { look };
                        // lane S27's negative control: the look test failing whatever the mode (the true arms lost)
                        let look = if brain.is_some_and(|b| b.neg.hide_look_never) { crate::follow::AIL_NORMAL + 1 } else { look };
                        crate::follow::hide_look(fl.m6c, look, gt.team, master_ai).ok()
                    }
                    _ => None,
                }
            };
            (crate::follow::dispatch(has, creep, hold, gpv, sees, hide), sees, hold && !creep && sf.gate.is_some_and(|g| g.asks()))
        });
        // the hold's MasterSees(mark = true) asked func_005FD150: the mark set to its answer's negation
        if let Some((_, Some(sees), true)) = follow_move
            && !brain.is_some_and(|b| b.neg.mark_unset)
        {
            mark = Some(!sees);
            r.marks += 1;
        }
        let follow_move = follow_move.map(|x| x.0);
        // lane S25: in mode 6 PathFollowTick is the follow's hold with the master seeing (func_005FAE70) -- not
        // run where the dispatch stops the throttles or creeps (teammates 4 and 5 at s21-meetC frame 2164: the
        // master not seeing, SetHideLook false, the path left unpopped)
        let follow_no_pft = p.mode == 6
            && !brain.is_some_and(|b| b.neg.follow_pft_any)
            && follow_move.is_some_and(|m| !matches!(m, Ok(crate::follow::Move::PathFollow)));
        if follow_no_pft {
            r.follow_no_pft += 1;
        }
        let pft_frame = goals
            && rec.occ_lines > 0
            && !follow_no_pft
            && matches!(p.mode, 3 | 6)
            // lane S17: or the move's own end of the path (PathFollowTick's SetAiMode(1): teammate 4 at
            // s15-meetC frame 1256) -- held to the answer below
            && (p.mode == g.mode || (p.mode == 3 && g.mode == 1 && !brain.is_some_and(|b| b.neg.pft_same_mode_only)))
            && p.path_len > 0
            && sf.creeps == 0
            && sf.ai_creeps == 0
            && sf.pos_a.is_some()
            && p.leg_len.is_some();
        let moved_to_1 = p.mode != g.mode;
        let mut pft_done = false;
        if let (true, Some(br)) = (pft_frame, brain) {
            let occ: std::collections::HashSet<usize> = sf
                .occ
                .iter()
                .map(|&w| crate::aimap::Loc::from_word(w))
                .filter(|l| l.map == 0)
                .filter_map(|l| br.maps.first.cell_index(l))
                .collect();
            let isocc = |i: usize| occ.contains(&i);
            let vq = std::cell::RefCell::new(
                sf.veh
                    .iter()
                    .filter(|v| !v.0)
                    .map(|v| v.1)
                    .collect::<std::collections::VecDeque<u32>>(),
            );
            // lane S36: a plan copied into the path in the frame, before the move (CAiSPlan's end in StateTick:
            // func_00562790's CopyPlan, then SetAiMode(3) -- a no-op on mode 3): the path the move walks is the
            // plan's (the planner's points: the record's, as every path here), its last point the SEAL's own cell,
            // popped at once by RouteLegBack (func_0056C080: the leg from that cell's centre to the next point, its
            // words cleared). Walker 23 at s34-refuseC frame 2925 (the rush's re-plan: 5 points to 8, the leg from
            // its cell). Told by the plan state's pop before the move (a `P - 24`) and the paths: the `g` line's not
            // the `p` line's nor it less points popped
            let popped_from = |k: usize| {
                p.path_len >= k
                    && g.path_len == p.path_len - k
                    && (g.path_len == 0 || p.path_tail.get(k).is_none_or(|x| g.path_tail.first() == Some(x)))
            };
            let plan_copy = sf.plan_end
                && g.path_len > 0
                && !(0..=2).any(popped_from)
                && !br.neg.plan_copy_ignored;
            // the plan's points are the planner's (the record's, as every path here): the `g` line shows them after
            // the move, so its back point -- the SEAL's own cell, popped at once, or not -- is told by the leg: re-set
            // (the `g` line's leg not the `p` line's) when RouteLegBack popped it, kept (SetAiMode(3) a no-op, the
            // old leg walked toward the new path's point) when not -- walker 7 at s29-meetC frame 1900 (the reload's
            // plan: 1 point to 13, the leg kept)
            let leg_reset = g.leg_from.map(f32::to_bits) != p.leg_from.map(f32::to_bits) || g.leg_to.map(f32::to_bits) != p.leg_to.map(f32::to_bits);
            // lane S36: the alert tick's follow step (func_00556370, PreTick's before the move: level 1, a SEAL met and
            // still near the follower's point, FollowMode 3) -- FollowRouteBack: the path's point popped and the leg
            // set from it to the next (func_0056C080), ours from the L line's inputs; the move then walks that leg.
            // Teammate 4 at s36-refuseC frame 3105 (prone behind teammate 5: the point popped, the turn toward the
            // next)
            let route_back = !br.neg.follow_step_ignored
                && br.tick.as_ref().is_some_and(|(tk, ak)| {
                    let Some(l) = sf.ticks.first() else { return false };
                    let mut l = l.clone();
                    l.thr = [entry_thr[0], entry_thr[1]];
                    let way = sf.ways.first().map(|y| crate::tick::way_past(y).r);
                    let qs = &sf.qs;
                    let before = l.stack.clone();
                    let can = move |kind: i32| crate::stack::push_answer(kind, &before, qs);
                    let can_ref: Option<&dyn Fn(i32) -> Result<bool, &'static str>> = if qs.is_empty() { None } else { Some(&can) };
                    crate::tick::alert_tick_with(tk, &l, f.dt, way, ak, can_ref).is_ok_and(|o| o.follow_step == Some(3))
                });
            let mut pg_leg = pg.clone();
            let (path_len, tail) = if route_back && !plan_copy && p.path_len >= 1 {
                r.follow_route_backs += 1;
                // (PopPoint: the back taken; the leg from its centre to the new back, its words cleared)
                let to = crate::aimap::Loc::from_word(p.path_tail[0].0);
                let rest: Vec<(u32, u8, u8)> = p.path_tail.iter().skip(1).copied().collect();
                if let (Some(fc), Some(back)) = (br.maps.cell_center(to), rest.first()) {
                    let bc = br.maps.cell_center(crate::aimap::Loc::from_word(back.0)).unwrap_or(fc);
                    pg_leg.leg_from = [fc[0], 0.0, fc[2]];
                    pg_leg.leg_to = [bc[0], 0.0, bc[2]];
                    let d = [bc[0] - fc[0], bc[2] - fc[2]];
                    pg_leg.leg_len = Some((d[0] * d[0] + d[1] * d[1]).sqrt());
                    pg_leg.leg_done = 0.0;
                    pg_leg.leg_dot = 0.0;
                    pg_leg.strafe = 0.0;
                    pg_leg.strafe_time = 0.0;
                } else if rest.is_empty() && !br.neg.route_back_empty_kept {
                    // (lane aibody26) the path's last point popped: func_0056C080's first arm -- m_strafe and m_60c
                    // (the union's m_leg_dot) zeroed, m_leg_cell the popped cell, ClearLook(AIL_DEPLOY); the leg kept
                    r.follow_route_backs_empty += 1;
                    pg_leg.leg_dot = 0.0;
                    pg_leg.strafe = 0.0;
                }
                (p.path_len - 1, rest)
            } else if plan_copy && leg_reset {
                r.pft_plan_copies += 1;
                let mut t = vec![(p.here, 0u8, 0u8)];
                t.extend(g.path_tail.iter().copied());
                (g.path_len + 1, t)
            } else if plan_copy {
                r.pft_plan_copies += 1;
                (g.path_len, g.path_tail.clone())
            } else {
                (p.path_len, p.path_tail.clone())
            };
            let ti = TickIn {
                leg: leg_in_of(&pg_leg, sf, [prev[0], prev[1]]),
                path_len,
                tail,
                here: crate::aimap::Loc::from_word(p.here),
                map_loc: p.col.map(|c| crate::aimap::Loc::from_word(c.2)),
                restrained: p.restrained,
                alert_rec: p.alert_rec,
                ai_state: p.state,
                body_state: sf.st_a.unwrap_or(0),
                top_state: top_a.state,
                top_anim: top_a.anim_type,
                ladder_anims: br.ladder_anims,
                maps: br.maps,
                occupied: &isocc,
                vehicles: if p.col.is_some() { Some(&vq) } else { None },
                ai_present: true,
                alert: br.alert.as_ref().map(|k| (&sf.raises[..], k)),
                dt: f.dt,
                neg_last_refused: br.neg.last_leg_refused,
                live: None,
            };
            let pft_res = path_follow_tick(c, &ti, f.dt);
            if matches!(&pft_res, Ok(TickOut::Leg { popped, .. } | TickOut::Stop { popped, .. }) if *popped > 0) {
                r.pft_popped += 1;
            }
            match pft_res {
                Ok(TickOut::Leg { .. }) | Ok(TickOut::Stop { mode1: false, .. }) if moved_to_1 => {
                    // the path not ended here: the mode went to 1 elsewhere (the state tick): not ours
                    r.pft_end_refused += 1;
                }
                Ok(TickOut::Leg { out, leg, .. }) => {
                    r.pft += 1;
                    goal = out.thg;
                    ours = true;
                    pft_done = true;
                    if let Some((lf, lt, ll)) = leg {
                        let same = bits4(&[lf[0], lf[2], lt[0], lt[2]]) == bits4(&[g.leg_from[0], g.leg_from[2], g.leg_to[0], g.leg_to[2]])
                            && g.leg_len.is_some_and(|x| x.to_bits() == ll.to_bits());
                        if same {
                            r.pft_legs_same += 1;
                        } else {
                            r.pft_legs_differ += 1;
                            r.pft_leg_first_diff.get_or_insert((
                                f.n,
                                format!(
                                    "ours {lf:?} -> {lt:?} {ll}, the port's {:?} -> {:?} {:?}",
                                    g.leg_from, g.leg_to, g.leg_len
                                ),
                            ));
                        }
                    }
                }
                Ok(TickOut::Stop { keep, .. }) => {
                    r.pft += 1;
                    r.pft_stops += 1;
                    if moved_to_1 {
                        r.pft_ends += 1;
                    }
                    goal = [0.0; 3];
                    if !keep {
                        prev = [0.0, 0.0, 0.0, 0.0];
                    }
                    ours = true;
                    pft_done = true;
                }
                Err(e) => *r.pft_refused.entry(e).or_default() += 1,
            }
        }
        if goals && !pft_done {
            let same_leg = p.leg_from == g.leg_from && p.leg_to == g.leg_to && p.path_len == g.path_len;
            // lane S17: CSealCtrlAi::CreepTick with neither goal valid (the state tick cleared it: teammate 4's
            // state 19, mode 4, s15-meetC frame 1979) stops the throttles and returns -- the base's creep not
            // run (no `K` line). Mode 6's creeps are the follow's and the alert's, below
            let creep_none = sf.creeps == 0
                && g.mode != 6
                && sf.ai_creep_first.is_some_and(|k| !k.1 && !k.2)
                && !brain.is_some_and(|b| b.neg.creep_none_kept);
            if creep_none {
                goal = [0.0; 3];
                prev = [0.0; 4];
                ours = true;
                r.creep_none_stops += 1;
            } else if matches!(p.mode, 3 | 6) && p.mode == g.mode && p.path_len > 0 && sf.creeps == 0 && same_leg {
                if let (Some(pp), Some(ll)) = (sf.pos_a, p.leg_len) {
                    let li = LegIn {
                        pos: pp,
                        face: p.face,
                        leg_from: p.leg_from,
                        leg_to: p.leg_to,
                        leg_len: ll,
                        leg_done: p.leg_done,
                        leg_dot: p.leg_dot,
                        strafe_time: p.strafe_time,
                        speed: pg.speed,
                        thr: [prev[0], prev[1]],
                        last: p.path_len == 1,
                        cur_width: p.path_tail[0].1,
                        cur_flags: p.path_tail[0].2,
                        mode: p.mode,
                        path_tolerance: p.path_tolerance,
                        goal_type: pg.goal_type,
                        pos_valid: pg.pos_valid,
                        dir_valid: pg.dir_valid,
                        goal_dir: pg.goal_dir,
                        ss: pg.ss,
                        bits: p.bits,
                        look_mode: pg.look_mode,
                        stance: p.stance,
                        alert: p.aware[0],
                        stamp: pg.stamp,
                        body_state: sf.st_a.unwrap_or(0),
                        dot_limit: p.dot_limit,
                        strafe_switch: p.strafe_switch,
                        pass_back: None,
                        strafe: p.strafe,
                        strafe_pick: Some(g.strafe),
                    };
                    if let Ok(o) = path_follow_leg(c, &li, f.dt) {
                        goal = o.thg;
                        ours = true;
                    }
                }
            } else if let (Some(k), 1) = (&sf.creep_base, sf.creeps) {
                let mut ci = creep_in_of(p, g, k, [prev[0], prev[1]]);
                // lane S27: the alertness the creep's turn rate reads is the one the sensors left before the move
                // (walker 7 made aware between its p and g lines at s21-meetC frame 1475, the band past 1: the full
                // turn rate) -- the `g` line's (nothing after the creep writes it on these frames), not the `p` line's
                if g.aware[0].to_bits() != p.aware[0].to_bits() {
                    r.creep_alert_moved += 1;
                    if !brain.is_some_and(|b| b.neg.creep_alert_p) {
                        ci.alert = g.aware[0];
                    }
                }
                let o = creep(c, &ci, f.dt);
                if let Some(t) = o.goal {
                    goal = t;
                    ours = true;
                }
                // CSealCtrlAi::CreepTick: the goal gone after the base's creep (reached), an AI in mode 4
                // goes to mode 1 -- SetAiMode's RestThrottles: the goals 0 (walker 23, s12-meetC frame 1800)
                // lane S25: the mode CreepTick reads is m_3f4 after StateTick (the `t` line's): SEAL 6's state 26
                // pushed in StateTick turned mode 3 to 4 at s21-meetC frame 1594, its creep then reached the goal
                let creep_mode = if brain.is_some_and(|b| b.neg.creep_entry_mode) { p.mode } else { sf.t_mode.unwrap_or(p.mode) };
                if !o.pos_valid && !o.dir_valid && creep_mode == 4 {
                    if p.mode != 4 {
                        r.creep_rest_entered += 1;
                    }
                    goal = [0.0; 3];
                    ours = true;
                    r.creep_rest += 1;
                }
            } else if sf.creeps == 0
                && matches!(g.mode, 2 | 4 | 6)
                && p.mode == g.mode
                && !p.pos_valid
                // mode 2 creeps only toward a goal of kind 1 (PreTick's mode-2 arm), the kind the state
                // tick left (walker 23's SCRIPT turned it to 4 at s12-meetC frame 1464: no creep)
                && (g.mode != 2 || (pg.goal_type == 1 && (pg.dir_valid || pg.pos_valid)))
            {
                let ci = CreepIn {
                    pos_valid: false,
                    dir_valid: p.dir_valid,
                    goal_pos: p.goal_pos,
                    goal_dir: p.goal_dir,
                    tolerance: p.tolerance,
                    speed: pg.speed,
                    pos: [0.0; 3],
                    face: p.face,
                    thr: [prev[0], prev[1]],
                    walk: false,
                    mode: p.mode,
                    alert: p.aware[0],
                    look_mode: p.look_mode,
                    navy_seal: p.bits & 2 != 0,
                };
                if let Some(t) = creep(c, &ci, f.dt).goal {
                    goal = t;
                    ours = true;
                }
            }
        }
        // lane S13: the alert record's tick (func_00556370, PreTick's before StateTick) from its L line's
        // inputs with this side's throttles as the tick found them; its answer against the record's sign
        // of it in mode 6 (no dispatch, a creep)
        // (the record's sign: mode 6 at both ends, no dispatch, a creep -- a state pushed before the tick
        // may take the mode elsewhere, s13-meetC teammate 4 at frame 1125: PURSUE, mode 1, its own creep)
        let alert_rec = p.mode == 6 && g.mode == 6 && sf.follow_disp.is_none() && sf.ai_creep_first.is_some();
        let alert_ours = brain.and_then(|b| b.tick.as_ref()).and_then(|(tk, ak)| {
            let l = sf.ticks.first()?;
            let mut l = l.clone();
            l.thr = [entry_thr[0], entry_thr[1]];
            let way = sf.ways.first().map(|y| crate::tick::way_past(y).r);
            // lane S15: the pushes' answers ours where the record has CanPushAiState's lines
            let qs = &sf.qs;
            let before = l.stack.clone();
            let can = move |kind: i32| crate::stack::push_answer(kind, &before, qs);
            let can_ref: Option<&dyn Fn(i32) -> Result<bool, &'static str>> = if qs.is_empty() { None } else { Some(&can) };
            Some(crate::tick::alert_tick_with(tk, &l, f.dt, way, ak, can_ref).map(|o| o.r))
        });
        let alert_on = match alert_ours {
            Some(Ok(a)) => {
                if p.mode == 6 && g.mode == 6 {
                    if a == alert_rec {
                        r.alert_agree += 1;
                    } else {
                        r.alert_first_diff.get_or_insert((f.n, format!("ours {a}, the record's {alert_rec}")));
                    }
                }
                a
            }
            Some(Err(e)) => {
                *r.alert_refused.entry(e).or_default() += 1;
                alert_rec
            }
            None => alert_rec,
        };
        // lane S12: the follow's dispatch (mode 6: func_005FAE70 after CAiSFollow::Tick) -- a creep with
        // neither goal valid, or the hold with the master not seeing, stops the throttles outright
        if let (true, Some(fm)) = (goals, follow_move) {
            match fm {
                Ok(m) => {
                    r.follow_disp += 1;
                    // lane S25: SetHideLook ours -- the record's sign of its answer: a CreepTick after it (`k`)
                    if matches!(m, crate::follow::Move::HideCreep | crate::follow::Move::Stop) && sf.follow_disp.is_some_and(|x| x.0 && !x.1 && x.2) {
                        r.hide_ours += 1;
                        if m == crate::follow::Move::HideCreep {
                            r.hide_true += 1;
                        }
                        if (m == crate::follow::Move::HideCreep) == (sf.ai_creeps > 0) {
                            r.hide_same += 1;
                        } else {
                            r.hide_first_diff.get_or_insert((f.n, format!("ours {m:?}, the record's creeps {}", sf.ai_creeps)));
                        }
                    }
                    let creeping = matches!(m, crate::follow::Move::Creep { .. } | crate::follow::Move::HideCreep);
                    // the goal as CSealCtrlAi::CreepTick found it (its `k` line: the creep may clear it after)
                    if sf.ai_creep_disp.is_some() && sf.ai_creep_disp != sf.ai_creep_first {
                        r.creep_disp_own += 1;
                    }
                    let creep_in = if brain.is_some_and(|b| b.neg.creep_first_in) { sf.ai_creep_first } else { sf.ai_creep_disp.or(sf.ai_creep_first) };
                    let (gp, gd) = creep_in.map_or((p.pos_valid, p.dir_valid), |k| (k.1, k.2));
                    if m == crate::follow::Move::Stop || (creeping && crate::follow::creep_stops(gp, gd)) {
                        r.follow_stops += 1;
                        goal = [0.0; 3];
                        prev = [0.0; 4];
                        ours = true;
                    }
                }
                Err(e) => {
                    *r.follow_refused.entry(e).or_default() += 1;
                    // lane S21: SetHideLook's answer the record's (not written): no CreepTick after it (no `k` line)
                    // is its false -- StopThrottles(false) (teammate 4 at s21-meetC frame 2134)
                    if e == "SetHideLook" && sf.ai_creeps == 0 {
                        r.follow_hide_stops += 1;
                        goal = [0.0; 3];
                        prev = [0.0; 4];
                        ours = true;
                    }
                }
            }
        } else if let (true, true, 6, Some((walk, gp, gd))) = (goals, alert_on, p.mode, sf.ai_creep_first) {
            // mode 6 and the alert tick (func_00556370) answered true: PreTick ran mode 4's CreepTick(dT,
            // false) instead of the dispatch -- lane S13: the answer ours where the record has its L line,
            // else the record's (the `k` line with no `f`); with neither goal valid CSealCtrlAi::CreepTick
            // stops the throttles
            if !walk && sf.creeps == 0 && crate::follow::creep_stops(gp, gd) {
                r.alert_creep_stops += 1;
                goal = [0.0; 3];
                prev = [0.0; 4];
                ours = true;
            }
        }
        if ours {
            r.goals_ours += 1;
        } else {
            r.goals_record += 1;
        }
        // lane S17: PreTick returned before its brain (the record traces the alert tick, func_00556370, on
        // every awake living AI's frame: none here) -- a dead SEAL (func_005659E0 only: walker 23 killed at
        // s15-meetC frame 2015, whose goal kind 1 came back the next frame), asleep, snoozing or suspended:
        // func_0056C550 not run, the throttles as they were
        let early = has_l && sf.ticks.is_empty() && !brain.is_some_and(|b| b.neg.early_return_ramped);
        if early {
            r.held_no_tick += 1;
        }
        // lane S25: CSealCtrlAi::OnDeath between the frames (the kill is the weapons' -- its sign the record's: its
        // SetAiAware(0, 3), the only one, drops the awareness and its goal to 0 at once) zeroed the throttles,
        // goals and values: SEAL 6 killed at s21-meetC frame 1636, walker 23 at 3358
        let died = last_aware.is_some_and(|w: [f32; 2]| w != [0.0; 2]) && p.aware == [0.0; 2];
        last_aware = Some(p.aware);
        let prev = if died && !brain.is_some_and(|b| b.neg.death_kept) {
            r.deaths += 1;
            [0.0; 4]
        } else {
            prev
        };
        // lane S21: mode 5's SlideTick (the dispatch after StateTick: the `t` line's mode). Its goal timer comes
        // from the setter that put the AI in mode 5: CTMove::Begin (the zanim's ai::MOVE, run outside PreTick --
        // the mode 5 on this frame's entry, not on the last frame's return) sets 0.4 s, CAiSAction::Tick's first
        // step (inside StateTick: the mode 5 after StateTick, not on entry) 0.25 s
        let disp_mode = sf.t_mode.unwrap_or(p.mode);
        if p.mode == 5 && !last_g_slide {
            slide_timer = Some(SLIDE_TIMEOUT_MOVE);
            r.slide_starts[0] += 1;
        } else if p.mode != 5 && disp_mode == 5 {
            slide_timer = Some(SLIDE_TIMEOUT_ACTION);
            r.slide_starts[1] += 1;
        }
        last_g_slide = g.mode == 5;
        let mut slide_push: Option<[f32; 3]> = None;
        let inf = c.timer_infinite;
        let fixed = brain.is_some_and(|b| b.neg.slide_timer_fixed);
        // (the alert's answer turns the dispatch to mode 4: CreepTick in the slide's place)
        if disp_mode == 5 && !early && !alert_on {
            r.slides += 1;
            // no goal (a creep's expired timer cleared it): SlideTick returns false at once, nothing pushed
            if p.pos_valid || p.dir_valid {
                match slide_timer.as_mut() {
                    Some(t) => {
                        let mut tt = if fixed { SLIDE_TIMEOUT_MOVE } else { *t };
                        let goal = p.pos_valid.then_some(p.goal_pos);
                        let (push, done) = slide_tick(&mut tt, inf, goal, pos.unwrap_or(a.pos), f.dt);
                        if !fixed {
                            // done: ClearGoal (the timer infinite)
                            *t = if done { inf } else { tt };
                        }
                        if push.is_some() {
                            r.slide_pushes += 1;
                        }
                        if !brain.is_some_and(|b| b.neg.slide_off) {
                            slide_push = push;
                        }
                    }
                    None => r.slide_refused += 1,
                }
            }
        } else if disp_mode != 5 {
            // the timer is followed only from a mode-5 setter while the mode stays (its other writers not traced)
            slide_timer = None;
        }
        // the base CreepTick (the `K` line: the alert's mode 4 in the slide's place) runs the same goal timer down
        // first (TickGoalTimer); an expired one clears the goal (ClearGoal: the timer infinite)
        if let (Some(t), Some((_, gp, gd, _))) = (slide_timer.as_mut(), sf.creep_base)
            && (gp || gd)
            && !fixed
            && tick_goal_timer(t, inf, f.dt)
        {
            *t = inf;
        }
        // lane S19: func_005712F0's hold on the AI's anim (an anim it made still on top): all four throttles 0,
        // the ramp not run
        let held = !early && brain.and_then(|b| b.holds).is_some_and(|h| h.contains(&(f.n, id)));
        if held {
            r.held += 1;
        }
        let t = if early {
            prev
        } else if held {
            [0.0; 4]
        } else if g.stamp & 1 != 0 {
            // the creep's stamp turns the throttles (not written): the record's
            g.thr
        } else {
            approach(
                c,
                &ApproachIn {
                    mode: g.mode,
                    state: g.state,
                    look_mode: g.look_mode,
                    thr: prev,
                    goal,
                    thr3: g.thr[3],
                },
                f.dt,
            )
        };
        // the record's goals with the throttles stopped outright (StopThrottles, in a brain not written
        // for the frame: CAiSFollow::Tick, the AI states): the record's zeros taken, counted
        let t = if !ours && goal == [0.0; 3] && rthr == [0.0; 4] && bits4(&t) != bits4(&rthr) {
            r.thr_stop_taken += 1;
            r.thr_stop_frames.push(f.n);
            rthr
        } else {
            t
        };
        thr = Some(t);
        if bits4(&t) == bits4(&rthr) {
            r.thr_same += 1;
        } else if r.thr_first_diff.is_none() {
            r.thr_first_diff = Some((f.n, format!("ours {t:?}, the port's {rthr:?} (mode {}, goals ours {ours})", g.mode)));
        }
        // the body: PreTick writes m_23c/m_240/m_244 only when the controller's PreTick asked for the
        // body's tick (m_doPostTick), and scales them by m_1368 only for the player
        let ticked = a.do_post_tick != Some(false);
        let mut cut = cut.clone();
        cut.m_1368 = 1.0;
        let cuts = match body::pre_tick_cuts(t, &cut, a.st, top_a.state, gate.eb8) {
            Ok(x) => x,
            Err(why) => {
                r.refused.get_or_insert((f.n, why));
                continue;
            }
        };
        if !ticked {
            r.cut_idle += 1;
        } else if bits4(&cuts) == bits4(&a.sthr) {
            r.cut_same += 1;
        } else if r.cut_first_diff.is_none() {
            r.cut_first_diff = Some((f.n, format!("{cuts:?}, the port's {:?}", a.sthr)));
        }
        let (Some(top_b), Some(cut_b), Some(mv)) = (&b.top, &b.cut, &b.mv) else {
            continue;
        };
        // lane S25: in the air after PostCheckDIDown (the `pq` group's m_airborne after Tick) the turn is cut:
        // m_240, m_244 and m_23c zeroed (teammate 4's jump at s21-meetC frame 2250)
        // PostCheckDIDown's m_airborne (not traced between it and the `b` line): the fall step's (func_0059B440)
        // under the jump's anim 0x3DEF08 -- set before it and left set while m_1360 runs (its own run-down
        // first) or bit 9 holds, else set to !touch (touch: on the ground as Tick began, `a`'s) -- any later
        // landing in the step clears it after the cut (teammate 4 at s21-meetC frame 2266); elsewhere the `b`
        // line's (only the fall step clears it)
        let air = {
            let a_air = a.pq.as_ref().is_some_and(|q| q.airborne);
            match (b.ib.is_some_and(|w| w & crate::record::ib::EF08 != 0), a.fl.as_ref(), b.fl.as_ref()) {
                (true, Some(fa), Some(fb)) => {
                    let dt2 = b.mv.as_ref().map_or(f.dt, |v| v.m_2e0);
                    let m1360 = if fa.m_1360 > 0.0 { fa.m_1360 - dt2 } else { fa.m_1360 };
                    a_air || m1360 > 0.0 || fb.bit9
                }
                _ => b.pq.as_ref().is_some_and(|q| q.airborne),
            }
        } && !brain.is_some_and(|b| b.neg.air_kept);
        let t23c = if air {
            r.air_frames += 1;
            0.0
        } else {
            body::tick_turn_cut(cuts[0], top_b.anim_type, b.st, top_b.state, cut_b.blend_46)
        };
        if t23c.to_bits() == b.sthr[0].to_bits() {
            r.tick_same += 1;
        }
        if std::env::var("AI_DEBUG_TURN").is_ok_and(|v| v == format!("{id}")) {
            eprintln!(
                "seal {id} f{}: thr {t:?} cuts {cuts:?} a.sthr {:?} b.sthr {:?} t23c {t23c} air {air} a.st {} b.st {} velR {:?}",
                f.n, a.sthr, b.sthr, a.st, b.st, mv.vel_r
            );
        }
        let mut vel_r = [0.0f32, turn_rate * t23c, 0.0];
        // the record's own velR beside its own m_23c: where they part, the AI's fudge velR (m_798,
        // CSealCtrlAi::Tick) or a blend's turn rides on it -- the record's taken there, ours elsewhere
        let plain = [0.0f32, turn_rate * b.sthr[0], 0.0];
        if bits4(&plain) != bits4(&mv.vel_r) {
            r.velr_fudged += 1;
            vel_r = mv.vel_r;
        } else if bits4(&vel_r) == bits4(&mv.vel_r) {
            r.velr_same += 1;
        }
        // PrePostTick sets m_quat from m_next_quat only past its gate (m_f40): an idle body holds it
        let idle = b.do_post_tick == Some(false) || b.quad.as_ref().is_some_and(|x| x.skip_move) || !b.pp.as_ref().is_some_and(|x| x.f40);
        // a quaternion set outside the body's tick (the record's a line not the last frame's e: the
        // mission's start sets each SEAL's from its matrix) is taken
        let mut q0 = quat.unwrap_or(Quat(a.quat));
        if let Some(last_e) = last_e_quat
            && bits4(&last_e) != bits4(&a.quat)
        {
            r.quat_set += 1;
            // CEntity::TeleportTo(matrix) (the mission's start: OnMissionStart): the quaternion again
            // from the node's matrix -- ToMatrix of the last one -- and normalized
            let t = Quat::from_matrix(&crate::mrun::to_matrix(last_e)).normalize();
            if t.bits()[..] == bits4(&a.quat)[..] {
                r.quat_set_ours += 1;
            } else if std::env::var("AI_DEBUG_SET").is_ok() {
                eprintln!(
                    "seal {id} f{}: set {:?}, TeleportTo's {:?}, the last {:?}",
                    f.n, a.quat, t.0, last_e
                );
            }
            q0 = Quat(a.quat);
        }
        last_e_quat = Some(e.quat);
        let q = if idle { q0 } else { body::next_quat(&q0, vel_r, f.dt) };
        if q.bits()[..] == bits4(&e.quat)[..] {
            r.quat_same += 1;
        } else if r.quat_first_diff.is_none() {
            r.quat_first_diff = Some((f.n, format!("{:?}, the port's {:?}", q.0, e.quat)));
        }
        quat = Some(q);
        // a place set between the frames (the last e line's not this a line's): counted and taken,
        // with its first frame
        let mut here = pos.unwrap_or(a.pos);
        if let Some(le) = last_e_pos
            && (le[0].to_bits() != a.pos[0].to_bits() || le[2].to_bits() != a.pos[2].to_bits())
        {
            r.pos_set += 1;
            r.pos_set_first
                .get_or_insert((f.n, format!("e ({}, {}) -> a ({}, {})", le[0], le[2], a.pos[0], a.pos[2])));
            here = a.pos;
        }
        last_e_pos = Some(e.pos);
        if idle {
            r.body_idle += 1;
            m1350 = None;
            last_velw = None;
            last_ef08 = b.ib.unwrap_or(0) & crate::record::ib::EF08 != 0;
            pos = Some([here[0], e.pos[1], here[2]]);
        } else {
            let Some(nv) = vu0.apply(&q, b.vel_m) else {
                r.refused.get_or_insert((f.n, "the VU0 program did not run"));
                continue;
            };
            // the fudge velW (CSealCtrlAi::Tick's m_780) rides on m_next_velw: counted
            if bits4(&nv) != bits4(&mv.next_velw) {
                r.velw_fudged += 1;
            }
            if (a.pos[0] + mv.f44[0]).to_bits() != e.pos[0].to_bits() || (a.pos[2] + mv.f44[2]).to_bits() != e.pos[2].to_bits() {
                r.step_moved += 1;
            }
            // lane S21: the slide's fudge velW added to m_next_velw before the step (ComputeNextPosition)
            // (lane S38: m_fudge_velW is added whether or not a slide set it -- a zero push turns the apply's -0.0 into
            // +0.0, as the port's step: walker 6 at s34-refuseC frame 2719, CollidePlayers' input y)
            let v = slide_push.unwrap_or([0.0; 3]);
            let nv = [nv[0] + v[0], nv[1] + v[1], nv[2] + v[2]];
            let mut f44 = nv.map(|x| x * f.dt);
            let nv_prev = last_velw.replace(nv);
            // lane S27: func_0054EA80, the foot pinned through a turn in place (ComputeNextPosition's: the
            // footsteps animated, a looping top blend, m_is_turning, standing, no weapon, the draw's linear
            // weight 0 -- the `b` line's ws group): the step made what keeps the planted foot's spot, off the
            // posed skeleton (lane S32: this side's pose's step, `Brain::pins`, where the record carries the pose
            // trace; else the record's step, the `c` line's, taken and counted). Walker 7's turns in place,
            // s21-meetC from frame 1328
            let pin_gate = b.ws.as_ref().is_some_and(|w| {
                w.animate_footsteps && w.is_turning && w.weapon_id == 0 && w.wep_linear_weight == 0.0
            }) && b.st == 0
                && b.top.as_ref().is_some_and(|t| t.flags & 0x40 != 0);
            if pin_gate && !brain.is_some_and(|b| b.neg.pin_off) {
                let cm = f.phases[2].as_ref().and_then(|c| c.mv.as_ref());
                // lane S32: the pin's step ours where the SEAL was posed (aipose::foot_pins), the record's else
                match brain.and_then(|b| b.pins) {
                    Some(pins) => match pins.get(&f.n) {
                        Some(s) => {
                            r.pins_ours += 1;
                            if let Some(cm) = cm {
                                if bits3(&cm.f44) == bits3(s) {
                                    r.pins_same += 1;
                                } else if r.pins_first_diff.is_none() {
                                    r.pins_first_diff = Some((f.n, format!("ours {s:?}, the c line's {:?}", cm.f44)));
                                }
                            }
                            f44 = *s;
                        }
                        None => {
                            r.pins_missing += 1;
                            if let Some(cm) = cm {
                                if bits3(&cm.f44) != bits3(&f44) {
                                    r.pins_fed += 1;
                                    f44 = cm.f44;
                                }
                            }
                        }
                    },
                    None => {
                        if let Some(cm) = cm {
                            if bits3(&cm.f44) != bits3(&f44) {
                                r.pins_fed += 1;
                                f44 = cm.f44;
                            }
                        }
                    }
                }
            }
            // lane S25: Tick's push m_1350 in the air, held (anim 8 or 9, func_00588030), on 0x3DEF08 or
            // func_00587F10: m_f44's x and z gain m_1350 * dT (the jump's velocity, kept from its take-off:
            // the `fl` group's, fed)
            let ibw = b.ib.unwrap_or(0);
            use crate::record::ib;
            let held = ibw & (ib::B8 | ib::B9 | ib::F588030) != 0;
            if let Some(fa) = a.fl.as_ref() {
                // the push as Tick starts: ours carried; its take-off (the jump's m_1350 = m_velW, before
                // Tick: not written) the record's, counted
                // lane S27: the dive's take-off ours -- func_0057E540 (UpdateStance's, the grenade state's) pushes the
                // 0x3DEF08 anim unless it plays already, and keeps the velocity level: m_1350 = m_velW, y 0, the
                // velW the last frame stepped with (its velM zeroed after: the a line's)
                let a_ef08 = a.ib.unwrap_or(0) & ib::EF08 != 0;
                let takeoff = a_ef08 && !last_ef08 && !matches!(m1350, Some(m) if m != [0.0; 3]);
                let m = match m1350 {
                    Some(m) if m != [0.0; 3] => m,
                    _ if takeoff && nv_prev.is_some() => {
                        let v = if brain.is_some_and(|b| b.neg.takeoff_velm) { a.vel_m } else { nv_prev.unwrap() };
                        let ours = [v[0], 0.0, v[2]];
                        r.air_takeoffs_ours += 1;
                        if bits3(&ours) == bits3(&fa.m_1350) {
                            r.air_takeoff_same += 1;
                        } else {
                            r.air_takeoff_first_diff.get_or_insert((f.n, format!("ours {ours:?}, the a line's {:?}", fa.m_1350)));
                        }
                        ours
                    }
                    _ => {
                        if fa.m_1350 != [0.0; 3] {
                            r.air_takeoffs += 1;
                        }
                        fa.m_1350
                    }
                };
                let mut m = m;
                // (ComputeNextPosition's m_airborne: after the fall step's landing, the `b` line's)
                let air = b.pq.as_ref().is_some_and(|q| q.airborne);
                if (air || held || ibw & (ib::EF08 | ib::F587F10) != 0) && !brain.is_some_and(|b| b.neg.air_kept) {
                    f44[0] += m[0] * f.dt;
                    f44[2] += m[2] * f.dt;
                    if m != [0.0; 3] {
                        r.air_pushes += 1;
                    }
                    if !air && !held {
                        // run down flat by 150 a second (m_2e0: the frame's dT as PreTick kept it)
                        let l = (m[0] * m[0] + m[2] * m[2]).sqrt();
                        let mut d = [m[0], 0.0, m[2]];
                        if l != 0.0 {
                            let inv = 1.0 / l;
                            d[0] *= inv;
                            d[2] *= inv;
                        }
                        let k = 150.0 * b.mv.as_ref().map_or(f.dt, |v| v.m_2e0);
                        let d = [d[0] * k, 0.0, d[2] * k];
                        let run = |v: f32, d: f32| if (v > 0.0 && !(d <= v)) || (v < 0.0 && d < v) { 0.0 } else { v - d };
                        m[0] = run(m[0], d[0]);
                        m[2] = run(m[2], d[2]);
                    }
                }
                if let Some(fb) = b.fl.as_ref() {
                    if bits3(&m) == bits3(&fb.m_1350) {
                        r.air_1350_same += 1;
                    } else {
                        r.air_1350_first_diff.get_or_insert((f.n, format!("ours {m:?}, the port's {:?}", fb.m_1350)));
                    }
                }
                m1350 = Some(m);
            }
            last_ef08 = ibw & ib::EF08 != 0;
            // lane S38: HandleSliding (OVL2 0x54EDF0, ComputeNextPosition's unless climbing over) -- on the ground
            // (not airborne: the `b` line's pq) whose last altitude stops the SEAL (func_0054F330: too steep, and
            // prone or its edge dropping 4 or more; or a stopping kind), the slide: begun from the velocity across
            // the slope (m_1340 0), grown by gravity, the step's x and z down the slope and its y to the ground
            // found below (`crate::step`'s slide, the hits `sim::collide`'s); off such ground the speed cleared (a
            // landing off it changes no step). Teammate 4 prone at s36-refuseC frame 3861 (a steep polygon,
            // normal y 0.455: the port's step y -0.81). The slide's speed carried ours, checked against the `a` line
            if let Some(gd) = brain.and_then(|b| b.ground) {
                let rec = a.pp.as_ref().map(|p| p.m_1340);
                let cur = match (m1340, rec) {
                    (Some(o), Some(v)) if o.to_bits() != v.to_bits() => {
                        r.m1340_fed += 1;
                        r.m1340_first_diff.get_or_insert((f.n, format!("ours {o}, the a line's {v}")));
                        v
                    }
                    (Some(o), Some(_)) => {
                        r.m1340_same += 1;
                        o
                    }
                    (None, v) => v.unwrap_or(0.0),
                    (Some(o), None) => o,
                };
                let mut next = cur;
                let b_air = b.pq.as_ref().is_some_and(|q| q.airborne);
                if ibw & ib::CLIMB_OVER == 0 && !b_air && !brain.is_some_and(|b| b.neg.ground_slide_off) {
                    next = 0.0;
                    if let Some(bq) = b.pq.as_ref()
                        && (bq.alt_flags != 0 || b.alt_norm != [0.0; 3])
                    {
                        let mut col = gd.col.borrow_mut();
                        // the altitude's polygon found again (the vertical through its point, its hit there)
                        let mut q = crate::collide::Set {
                            word0: 2,
                            tail: b.alt_pos,
                            tip: b.alt_pos,
                            buf: 256,
                            mask: u32::MAX,
                            ignore: None,
                            hits: vec![],
                        };
                        col.altitude(vu0, &mut q, std::ptr::null());
                        let found = q.hits.iter().find(|h| bits3(&h.pos) == bits3(&b.alt_pos) && h.flags == bq.alt_flags);
                        match crate::step::ground_stops(bq.alt_flags, &b.alt_norm, found, b.st, &gd.dy) {
                            Ok(true) => {
                                let ci = crate::step::CnpIn {
                                    pos: [here[0], b.pos[1], here[2]],
                                    f44,
                                    dt: f.dt,
                                    st: b.st,
                                    ib: ibw,
                                    airborne: false,
                                    m_1340: cur,
                                    m_1350: [0.0; 3],
                                    m_2e0: f.dt,
                                    alt_flags: bq.alt_flags,
                                    alt_pos: b.alt_pos,
                                    alt_norm: b.alt_norm,
                                    hit_1100: None,
                                    hit_1120: false,
                                    hit_1120_at: None,
                                    animset_44d410: false,
                                    vel_w: b.vel_w,
                                    m_1344: bq.m_1344,
                                    wall_ray: None,
                                    wall_tail: [0.0; 3],
                                    top_flags: 0,
                                    ws: None,
                                    firepos: [0.0; 3],
                                    online: None,
                                };
                                match crate::step::slide_with(&ci, f44, &gd.dy, gd.mats, &mut col, vu0) {
                                    Ok((s, m)) => {
                                        r.ground_slides += 1;
                                        f44 = s;
                                        next = m;
                                    }
                                    Err(why) => {
                                        r.ground_slide_refused.get_or_insert((f.n, why));
                                    }
                                }
                            }
                            Ok(false) => {}
                            Err(why) => {
                                r.ground_slide_refused.get_or_insert((f.n, why));
                            }
                        }
                    }
                } else if ibw & ib::CLIMB_OVER == 0 && b_air && ibw & ib::EAD8 != 0 {
                    // airborne under the slide's anim: popped, the speed cleared
                    next = 0.0;
                }
                m1340 = Some(next);
            }
            if (a.pos[0] + f44[0]).to_bits() == e.pos[0].to_bits() && (a.pos[2] + f44[2]).to_bits() == e.pos[2].to_bits() {
                r.step_same += 1;
            }
            let mut f44 = f44;
            // ai2: CollidePlayers' m_altitude_characters ours (a prone or dead SEAL met upright): the down probe's
            // SetAltitudeCharacters (func_005B0840) reads it
            // CollidePlayers ("body_collide_tick", lane S9): this side's motion and place into the
            // record's call -- the targets' places and distances, the SEAL's other fields the record's
            if let (Some(meet), Some(call)) = (brain.and_then(|b| b.meet), sf.collide.as_ref()) {
                r.coll_calls += 1;
                let mut me = call.me.clone();
                if bits3(&me.f44) == bits3(&f44) {
                    r.coll_in_same += 1;
                }
                me.f44 = f44;
                me.pos = [here[0], me.pos[1], here[2]];
                match crate::players::collide_players(&me, &call.targets, meet) {
                    Ok(o) => {
                        if o.moved {
                            r.coll_moved += 1;
                        }
                        if bits3(&o.f44) == bits3(&call.out.f44) {
                            r.coll_same += 1;
                        } else if r.coll_first_diff.is_none() {
                            r.coll_first_diff = Some((
                                f.n,
                                format!(
                                    "ours {:?} (in {:?}), the port's {:?} (in {:?})",
                                    o.f44, f44, call.out.f44, call.me.f44
                                ),
                            ));
                        }
                        f44 = o.f44;
                        alt_ours = Some(o.alt_chars);
                    }
                    Err(_) => r.coll_refused += 1,
                }
            }
            // lane S38: func_005483D0's tail (PrePostTick): a step not falling and under 0.01 up ends the slide
            if let Some(m) = m1340.as_mut()
                && !(f44[1] < 0.0)
                && f44[1] < 0.01
            {
                *m = 0.0;
            }
            let mut np = [here[0] + f44[0], e.pos[1], here[2] + f44[2]];
            // ComputeNextPosition's tail with m_do_aimap_collide (lane S7): the AI map's repel from
            // the SEAL's cell, an AI pushed only while its stamp's bit 0 is clear (func_00558030's
            // alert raised then: the record's), the push capped
            // (records before lane S7's lack the bits and m_mapLoc: taken on, from m_mapLocValid)
            let collide = g.col.is_none_or(|c| c.0 && !c.1);
            if let Some((br, [range, cap])) = brain.and_then(|b| b.repel.map(|r| (b, r)))
                && collide
                && g.stamp & 1 == 0
                // lane S36: CAiMaps::GetCellRepelParams asks the cell's own map (walker 7 at s34-refuseC frame 5199, on
                // map 5: the first map's cell at its x, y asked, no push)
                && let repel_loc = crate::aimap::Loc::from_word(g.col.map_or(p.here, |c| c.2))
                && let Some(repel_map) = if br.neg.repel_first_map { Some(&br.maps.first) } else { br.maps.map(repel_loc.map) }
                && let Some((mut d, l, _)) = repel_map.cell_repel(repel_loc, [np[0], here[1] + f44[1], np[2]], range, br.maps.action_offset)
            {
                if repel_loc.map != 0 {
                    r.repelled_other_map += 1;
                }
                if !(l <= cap) {
                    let k = cap / l;
                    d = [d[0] * k, d[1] * k, d[2] * k];
                }
                np[0] += d[0];
                np[2] += d[2];
                r.repelled += 1;
            }
            pos = Some(np);
        }
        // lane S36: PostTick's ground answer (func_005B0420) on the place: the SEAL's down probe from it (the
        // frame's `[di] B` line with no tip whose tail is our place) -- its hits the world's (the record's, fed:
        // the probe's region mask from the last ground polygon can leave every node out) -- missing, the lost
        // ground's alert (func_005582C0, with data_003DF1C8 on) and the SEAL put back on its last ground
        // (m_last_altitude.m_pos); hitting, that ground kept. Walker 6 at s34-refuseC frame 4263 (stepped off
        // the road's region: back to its place before the step)
        if let Some(np) = pos.as_mut() {
            let probe = by_n.get(&f.n).and_then(|af| {
                let k = af.downs.iter().position(|d| d.0 == np[0].to_bits() && d.1 == np[2].to_bits())?;
                Some((af.downs[k], af.down_sets.get(k).and_then(|x| x.as_ref())))
            });
            // lane S38: the probe's hits ours (`sim::collide`'s batch on the record's set: its tail -- our place, its
            // height the record's -- and its region mask), held to the record's count; the world without the SEALs
            let probe = match (probe, brain.and_then(|b| b.ground)) {
                (Some((d, Some(set))), Some(gd)) => {
                    let mut s = set.clone();
                    s.hits.clear();
                    s.tail = [np[0], s.tail[1], np[2]];
                    if brain.is_some_and(|b| b.neg.probe_unstepped) {
                        s.tail = [here[0], s.tail[1], here[2]];
                    }
                    gd.col.borrow_mut().batch(vu0, std::slice::from_mut(&mut s), &[std::ptr::null()]);
                    r.probes_ours += 1;
                    // ai2: the probe asks the characters when the SEAL's m_altitude_characters is set (func_005B0840's
                    // SetAltitudeCharacters: CollidePlayers met a prone or dead SEAL upright -- the flag ours where the
                    // collide ran, the set's bit 17 checked against it); the bodies are not posed here, so their hits
                    // are the record's: its hits of the PERSON material (a box DI's: `Ground::person`). The world's
                    // part is held whole: ours, place by place, the record's other hits. With the characters off, no
                    // body hit is taken
                    let chars = alt_ours.unwrap_or(set.alt_chars());
                    match alt_ours {
                        Some(a) if a == set.alt_chars() => r.probe_chars_same += 1,
                        Some(_) => {
                            r.probe_chars_first_diff.get_or_insert((f.n, format!("ours {:?}, the set's {}", alt_ours, set.alt_chars())));
                        }
                        None => r.probe_chars_fed += 1,
                    }
                    let mut n = s.hits.len();
                    let rec_world: Vec<&crate::collide::Hit> = set.hits.iter().filter(|h| h.material() != gd.person).collect();
                    let world_same = rec_world.len() == s.hits.len()
                        && s.hits.iter().zip(&rec_world).all(|(o, h)| bits3(&o.pos) == bits3(&h.pos) && o.node == h.node);
                    if chars && !brain.is_some_and(|b| b.neg.probe_chars_ignored) {
                        let body = set.hits.len() - rec_world.len();
                        r.probe_char_hits_fed += body;
                        n += body;
                    }
                    if n == d.2 && world_same {
                        r.probes_same += 1;
                    } else {
                        r.probe_first_diff.get_or_insert((
                            f.n,
                            format!("ours {} hits ({} the world's), the record's {} ({} the world's, as ours: {world_same})", n, s.hits.len(), d.2, rec_world.len()),
                        ));
                    }
                    Some((d.0, d.1, n))
                }
                (Some((d, _)), _) => {
                    if brain.is_some_and(|b| b.ground.is_some()) {
                        r.probes_fed += 1;
                    }
                    Some(d)
                }
                (None, _) => None,
            };
            match probe.as_ref() {
                Some(&(_, _, 0)) if !brain.is_some_and(|b| b.neg.ground_miss_kept) => {
                    r.ground_misses += 1;
                    // (and the slide's speed cleared: func_005B0420's m_1340 = 0)
                    if m1340.is_some() {
                        m1340 = Some(0.0);
                    }
                    match last_ground {
                        Some(g) => {
                            np[0] = g[0];
                            np[2] = g[1];
                        }
                        None => r.ground_miss_unplaced += 1,
                    }
                }
                Some(_) => last_ground = Some([np[0], np[2]]),
                None => r.ground_unprobed += 1,
            }
        }
        let pz = pos.unwrap();
        if pz[0].to_bits() == e.pos[0].to_bits() && pz[2].to_bits() == e.pos[2].to_bits() {
            r.pos_same += 1;
        } else if r.pos_first_diff.is_none() {
            r.pos_first_diff = Some((f.n, format!("({}, {}), the port's ({}, {})", pz[0], pz[2], e.pos[0], e.pos[2])));
        }
    }
    r
}
