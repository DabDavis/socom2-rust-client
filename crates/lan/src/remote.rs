//! The remote SEAL (fts_net_seal.cpp, remote_control.cpp): a SEAL another console drives, moved toward where its
//! SealState object says it is.
//!
//! - **The targets** (`IncrementalUpdateRemoteSeal`, OVL1 0x2BE150): position fields 0-2 into the controller's
//!   `m_1fc`, the heading (field 3) as `MakeYRot((short)m_64 * 9.5876698e-05)` into `m_210`, the controls 10-12
//!   (`m_7a`, `m_7b`, `m_7c` / 127) into the throttles 0, 2, 1. Each is a straight copy of the object's field when it
//!   changes (or all, at the creation's -1), so [`Target::of`] reads them off the object's bytes as they stand.
//! - **`CRemoteCtrl::PreTick`** (OVL2 0x5E6400, [`pre_tick`]): the ease factor `expf(-dT * 50)` (`m_pos_smooth`,
//!   CZNetGame's constructor; taken once per net time: a static), a teleport when the target is more than
//!   sqrt(1000) away, the floor-change reset when its height is more than 5 off, then the position interpolated
//!   toward the target (wholly when both throttles are 0) and the quaternion `SlerpFaster` by twice the factor.
//!
//! What the body's own tick adds after PreTick (its animation's velocity, the altitude) is the SEAL machine's, not
//! this module's: see [`step`].

use crate::quat::{self, Quat};

pub type P = [f32; 3];

/// The remote SEAL's network targets, as `IncrementalUpdateRemoteSeal` leaves them on its controller.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    /// `m_1fc` (`m_net_pos`)
    pub pos: P,
    /// `m_210` (`m_net_quat`)
    pub quat: Quat,
    /// `m_throttle[0..3]`
    pub throttle: [f32; 3],
}

fn f32_at(d: &[u8], o: usize) -> f32 {
    f32::from_le_bytes(d[o..o + 4].try_into().unwrap())
}

impl Target {
    /// From a SealState object's bytes (`TypeSealState`, 0x90 bytes: net::recv's offsets).
    pub fn of(data: &[u8]) -> Target {
        let heading = i16::from_le_bytes([data[0x64], data[0x65]]);
        let c = |o: usize| (data[o] as i8) as f32 * (1.0 / 127.0);
        Target {
            pos: [f32_at(data, 0), f32_at(data, 4), f32_at(data, 8)],
            quat: quat::y_rot(heading as f32 * 9.5876698e-05),
            // SetControl(m_7a, 0), SetControl(m_7b, 2), SetControl(m_7c, 1)
            throttle: [c(0x7a), c(0x7c), c(0x7b)],
        }
    }
}

/// PreTick's two statics: the net time the factor was last taken at and the factor.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ease {
    pub time: u32,
    pub ease: f32,
}

impl Ease {
    /// `if (s_time != zNetGetTime()) { s_time = ...; s_ease = expf(-dT * rate); }` (rate `m_pos_smooth`, 50).
    pub fn take(&mut self, net_time: u32, dt: f32) -> f32 {
        if self.time != net_time {
            self.time = net_time;
            self.ease = (-dt * 50.0).exp();
        }
        self.ease
    }
}

/// What PreTick did with the position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Move {
    /// `TeleportTo(pos, quat)`: more than sqrt(1000) off.
    Teleport,
    /// Eased by the factor (1 when both throttles are 0); `floor`: the height more than 5 off (reset first).
    Ease { t: f32, floor: bool },
}

/// The body's state PreTick reads and writes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    pub pos: P,
    pub quat: Quat,
}

fn interp(a: &P, b: &P, t: f32) -> P {
    if t == 0.0 {
        return *a;
    }
    if t == 1.0 {
        return *b;
    }
    let s = 1.0 - t;
    let o = [a[0] * s, a[1] * s, a[2] * s];
    let k = [b[0] * t, b[1] * t, b[2] * t];
    [o[0] + k[0], o[1] + k[1], o[2] + k[2]]
}

/// `CRemoteCtrl::PreTick(dT)` on the body (`ladder`: `func_00587F50`, the top blend 8 or 9 -- the height kept the
/// target's). The node's opacity, the aim and the shots it plays (`m_224`) are not the position's.
pub fn pre_tick(b: &mut Body, tg: &Target, ease: f32, ladder: bool) -> Move {
    let pos = &tg.pos;
    let y = pos[1];
    let d = [pos[0] - b.pos[0], pos[1] - b.pos[1], pos[2] - b.pos[2]];
    let mv;
    if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] > 1000.0 {
        // TeleportTo(pos, &m_net_quat)
        b.pos = *pos;
        b.quat = tg.quat;
        mv = Move::Teleport;
    } else {
        let floor = (y - b.pos[1]).abs() > 5.0;
        if floor {
            b.pos = [pos[0], 0.25 + pos[1], pos[2]];
        }
        let mut t = ease;
        if tg.throttle[0] == 0.0 && tg.throttle[1] == 0.0 {
            t = 1.0;
        }
        let mut p = interp(&b.pos, pos, t);
        if ladder {
            p[1] = y;
        }
        b.pos = p;
        mv = Move::Ease { t, floor };
    }
    let t = (2.0 * ease).clamp(0.0, 1.0);
    b.quat = quat::slerp_faster(&b.quat, &tg.quat, t);
    mv
}

/// The body's tick after PreTick, as far as the position goes: `ComputeNextPosition`'s `m_f44 = velW * dT` added
/// (x and z; the height is the altitude's). `vel` is the body's velocity, its animation's -- given.
pub fn step(b: &mut Body, vel: &P, dt: f32) {
    for i in [0, 2] {
        b.pos[i] += vel[i] * dt;
    }
}

/// The body's turn (`CZSealBody::PreTick` copies the controller's throttle 2 into `m_23c`; `Tick`'s cuts by the
/// top blend's type, `m_velR = (0, turn_maxrate * m_23c, 0)`; `ComputeNextPosition`'s next quaternion):
/// `sim::body`'s, the player's held to the SP records. `dead`: PreTick's cut (a dead SEAL turns not).
pub fn turn(b: &mut Body, tg: &Target, rate: f32, dt: f32, top: i32, st: i32, dead: bool) {
    let m_23c = if dead { 0.0 } else { tg.throttle[2] };
    let m_23c = sim::body::tick_turn_cut(m_23c, top, st, -1, false);
    let q = sim::body::next_quat(&sim::body::Quat(b.quat), [0.0, rate * m_23c, 0.0], dt);
    b.quat = q.0;
}
