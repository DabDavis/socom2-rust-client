//! The player SEAL's body past the controller (lane S2), written from the decomp:
//!
//! - [`pre_tick_cuts`]: `CZSealBody::PreTick`'s throttles (seal.cpp, OVL2 0x5521E0's tail): the
//!   controller's turn, forward and side copied into `m_23c`/`m_240`/`m_244`, a player's scaled by
//!   `m_1368`, then cut where the body cannot move.
//! - [`Quat`]: `CQuat`'s `Exp`, `Mul`, `Normalize` (zmath_main.cpp: the port's VU0 macro-mode C, plain
//!   single precision) and `Apply` -- the game's own VU0 micro program at 0x50, run on the `vu`
//!   crate's interpreter (the port runs it on `vu_core.inc`'s: round toward zero, FTZ).
//! - [`next_quat`]: `ComputeNextPosition`'s turn -- `m_velR` halved over dT, its exponential times
//!   the body's quaternion, normalised.
//! - [`blend_velocity`]: `CZBodyAnimBlend::GetVelocity` over the top blend's anims
//!   (`CZSIObject::GetVelRaw` on the script's root object), the body's `m_velM` in Tick_0's default
//!   arm.
//!
//! What each takes from the record and does not model is said at each function.

use crate::record::{Anim, Cut};

/// `SEAL_STATE` values the cuts test (zseal.h: stand 0, crouch 1, prone 2, peek 3, hang 4, climb
/// ladder 5, in air 6, idle 7, dead 8, carrying 9, carried 10).
pub const STATE_PRONE: i32 = 2;
pub const STATE_HANG: i32 = 4;
pub const STATE_CLIMB_LADDER: i32 = 5;
pub const STATE_IN_AIR: i32 = 6;
pub const STATE_DEAD: i32 = 8;
pub const STATE_CARRYING: i32 = 9;
pub const STATE_CARRIED: i32 = 10;
/// The ladder index no ladder holds (`data_003F3438`, 65535.0 converted).
pub const NO_LADDER: u32 = 0xFFFF;

/// `PreTick`'s throttle cuts: `[m_23c, m_240, m_244]` (turn, forward, side) from the controller's
/// `m_throttle` (`[fwd, side, turn, pitch]`), for a living player SEAL with a controller whose
/// PreTick asked for the body's tick. `st` is `m_state`, `top_state` the top blend's state, `eb8`
/// the body's `m_eb8`. Refused (`Err`): a carry (the homing test reads both bodies' blends) or the
/// ladder slide's test (`OnLadderSlide`: the climb's state, not recorded) when a ladder is held.
pub fn pre_tick_cuts(thr: [f32; 4], cut: &Cut, st: i32, top_state: i32, eb8: bool) -> Result<[f32; 3], &'static str> {
    if cut.carry {
        return Err("a carried body: PreTick's homing cut reads both bodies' blends");
    }
    if cut.ladder != NO_LADDER {
        return Err("a ladder held: OnLadderSlide reads the climb's state");
    }
    let dead = top_state == STATE_DEAD;
    let (mut turn, mut fwd, mut side) = (thr[2], thr[0], thr[1]);
    // IsPlayer(): ScaleBy each by m_1368
    turn *= cut.m_1368;
    fwd *= cut.m_1368;
    side *= cut.m_1368;
    if !(cut.m_f7c <= 4.0) {
        // (and the weapon state set, its timer run out, the sequence cleared, the jump dropped)
        return Err("m_f7c over 4: the weapon state's reset is not modelled");
    }
    if dead || eb8 || cut.stunned || st == STATE_IN_AIR || cut.buddy_carry_pickup || cut.buddy_carried_pickup {
        turn = 0.0;
        fwd = 0.0;
        side = 0.0;
    }
    if cut.blend_eae0 {
        turn = 0.0;
        fwd = 0.0;
        side = 0.0;
    } else {
        let ladder = st == STATE_CLIMB_LADDER || top_state == STATE_CLIMB_LADDER || cut.blend_46;
        if ladder {
            turn = 0.0;
            side = 0.0;
        }
        // else func_0059D750: off the ladder (the index is already none)
    }
    if st == STATE_CARRIED || st == STATE_CARRYING {
        side = 0.0;
    }
    if !cut.can_turn {
        turn = 0.0;
    }
    Ok([turn, fwd, side])
}

/// A `CQuat`: `vec` (x, y, z) then `w`, as the record prints it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat(pub [f32; 4]);

impl Quat {
    pub const IDENTITY: Quat = Quat([0.0, 0.0, 0.0, 1.0]);

    /// `CQuat::Exp(axis)`: about the axis by its length (zmath_main.cpp: the length's square summed
    /// left to right, sinf/cosf of the length, the axis scaled by s / len).
    pub fn exp(axis: [f32; 3]) -> Quat {
        let len2 = axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2];
        if len2 == 0.0 {
            return Quat::IDENTITY;
        }
        let len = len2.sqrt();
        let s = len.sin();
        let w = len.cos();
        let k = s / len;
        Quat([axis[0] * k, axis[1] * k, axis[2] * k, w])
    }

    /// `CQuat::Mul(b, out)`: `self * b` as libvu0 computes it -- the cross product, `self` scaled by
    /// b.w and added, `b` scaled by self.w and added (w along with it), then w less (that last
    /// scale's w plus the dot of the vectors).
    pub fn mul(&self, b: &Quat) -> Quat {
        let (t, b) = (&self.0, &b.0);
        // sceVu0OuterProduct(out, this, b): w zero
        let mut o = [
            t[1] * b[2] - b[1] * t[2],
            t[2] * b[0] - b[2] * t[0],
            t[0] * b[1] - b[0] * t[1],
            0.0f32,
        ];
        let bw = b[3];
        for i in 0..4 {
            o[i] += t[i] * bw;
        }
        let tw = t[3];
        let tmp: [f32; 4] = std::array::from_fn(|i| b[i] * tw);
        for i in 0..4 {
            o[i] += tmp[i];
        }
        let inner = {
            let x = t[0] * b[0];
            let y = t[1] * b[1];
            let z = t[2] * b[2];
            (x + y) + z
        };
        o[3] -= tmp[3] + inner;
        Quat(o)
    }

    /// `CQuat::Normalize(out)`: every word scaled by 1 / sqrtf(w*w + the vector's inner product).
    pub fn normalize(&self) -> Quat {
        let q = &self.0;
        let inner = {
            let x = q[0] * q[0];
            let y = q[1] * q[1];
            let z = q[2] * q[2];
            (x + y) + z
        };
        let s = 1.0 / (q[3] * q[3] + inner).sqrt();
        Quat(std::array::from_fn(|i| q[i] * s))
    }

    /// `CMatrix::ToQuat` (zmath_matrix.cpp) over a 3x3 rotation (rows as `CQuat::ToMatrix` writes
    /// them): the trace's branch, else the largest diagonal's.
    pub fn from_matrix(m: &[[f32; 3]; 3]) -> Quat {
        let tr = m[0][0] + m[1][1] + m[2][2];
        let mut q = [0.0f32; 4];
        if tr > 0.0 {
            let s = (tr + 1.0).sqrt();
            q[3] = 0.5 * s;
            let s = 0.5 / s;
            q[0] = s * (m[1][2] - m[2][1]);
            q[1] = s * (m[2][0] - m[0][2]);
            q[2] = s * (m[0][1] - m[1][0]);
        } else {
            const NEXT: [usize; 3] = [1, 2, 0];
            let mut i = 0;
            if m[1][1] > m[0][0] {
                i = 1;
            }
            if m[2][2] > m[i][i] {
                i = 2;
            }
            let j = NEXT[i];
            let k = NEXT[j];
            let s = (m[i][i] + 1.0 - m[j][j] - m[k][k]).sqrt();
            q[i] = 0.5 * s;
            let s = 0.5 / s;
            q[j] = s * (m[j][i] + m[i][j]);
            q[k] = s * (m[k][i] + m[i][k]);
            q[3] = s * (m[j][k] - m[k][j]);
        }
        Quat(q)
    }

    pub fn bits(&self) -> [u32; 4] {
        self.0.map(f32::to_bits)
    }
}

/// `ComputeNextPosition`'s turn: `half = m_velR * (0.5 dT)`, `q = exp(half)`, the next quaternion
/// `normalize(q * m_quat)`.
pub fn next_quat(quat: &Quat, vel_r: [f32; 3], dt: f32) -> Quat {
    turn_260(vel_r, dt).mul(quat).normalize()
}

/// `m_260`: ComputeNextPosition's turn alone, `exp(m_velR * 0.5 dT)` (PostPreTick's roll reads it).
pub fn turn_260(vel_r: [f32; 3], dt: f32) -> Quat {
    let k = 0.5 * dt;
    let half = [vel_r[0] * k, vel_r[1] * k, vel_r[2] * k];
    Quat::exp(half)
}

/// The game's VU0 microcode (zMath_Init's `vu0_CodeSegment`, FTSCore 0x3D7540: a DMA tag, then VIF
/// MPGs), run as `vu::native::vu0`'s Rust, held to the `vu` crate's interpreter -- `CQuat::Apply`'s program at 0x50.
pub struct Vu0 {
    vu: vu::Vu1,
}

/// `vu0_CodeSegment` (r0001's FTSCore: the port's symbol).
pub const VU0_CODE: u32 = 0x3D7540;

impl Vu0 {
    /// The chain's MPGs loaded into micro memory as VIF0 would.
    pub fn new(ftscore: &overlay::Overlay) -> Option<Vu0> {
        let tag = u32::from_le_bytes(ftscore.at(VU0_CODE, 4)?.try_into().ok()?);
        let qwc = (tag & 0xFFFF) as u32;
        let end = VU0_CODE + 16 + qwc * 16;
        let mut vu = vu::Vu1::new();
        let mut p = VU0_CODE + 8;
        let mut loaded = 0;
        while p < end {
            let c = u32::from_le_bytes(ftscore.at(p, 4)?.try_into().ok()?);
            match (c >> 24) & 0x7F {
                0 => p += 4,
                0x4A => {
                    let num = match (c >> 16) & 0xFF {
                        0 => 256,
                        n => n,
                    };
                    let addr = c & 0xFFFF;
                    let b = ftscore.at(p + 4, num as usize * 8)?;
                    let words: Vec<u32> = b.chunks(4).map(|w| u32::from_le_bytes(w.try_into().unwrap())).collect();
                    vu.load_micro(addr * 8, &words);
                    loaded += num;
                    p += 4 + num * 8;
                }
                _ => break,
            }
        }
        // (lane vujit4) nothing here writes micro memory after this but through load_micro
        vu.set_micro_trusted(true);
        // (lane vu1native) the routines run as native Rust (vu::native::vu0, held to the interpreter: the
        // image gate refuses any other microcode; VU_NATIVE_CHECK=1 runs both, VU_NATIVE=0 the interpreter)
        vu.set_native(true);
        (loaded > 0).then_some(Vu0 { vu })
    }

    /// The interpreter itself (the collision's programs run on the same VU0 state).
    pub fn vu(&mut self) -> &mut vu::Vu1 {
        &mut self.vu
    }

    /// `CQuat::Apply(in, out, 1)`: q into vf1, the point (w 0) into vf2, the program at 0x50, vf3.
    pub fn apply(&mut self, q: &Quat, p: [f32; 3]) -> Option<[f32; 3]> {
        let st = &mut self.vu.state;
        st.vf[1] = q.bits();
        st.vf[2] = [p[0].to_bits(), p[1].to_bits(), p[2].to_bits(), 0];
        self.vu.run(0x50 / 8).ok()?;
        let r = self.vu.state.vf[3];
        Some([f32::from_bits(r[0]), f32::from_bits(r[1]), f32::from_bits(r[2])])
    }
}

/// dynamics.rdr's `turn_maxrate` (`CharacterDynamics::Load`; the constructor's 2.0 without the tag).
pub fn turn_max_rate(files: &mut gamez::files::Files) -> Option<f32> {
    let r = gamez::chars::read_rdr(files, b"dynamics.rdr")?;
    let mut v = [2.0f32];
    gamez::rdr::find_real(&r, b"turn_maxrate", &mut v);
    Some(v[0])
}

/// `CZSealBody::Tick`'s turn cuts after the anim step, on `m_23c`: the top blend one of the
/// held anim types (33, 35, 36, 8, 9, 10, 11, 42, 43), a hang, or a ladder (by state or blend 46).
/// `PostCheckDIDown`'s airborne cut is not modelled: a frame it zeroes shows as a difference.
pub fn tick_turn_cut(m_23c: f32, top_type: i32, st: i32, top_state: i32, blend_46: bool) -> f32 {
    if matches!(top_type, 33 | 35 | 36 | 8 | 9 | 10 | 11 | 42 | 43)
        || st == STATE_HANG
        || st == STATE_CLIMB_LADDER
        || top_state == STATE_CLIMB_LADDER
        || blend_46
    {
        0.0
    } else {
        m_23c
    }
}

/// The script a motion.rdr index names: the map's archive's when it registered one (zBoneLoadMap
/// runs after zBoneLoad: `SetArchive(2)` last), else the common archive's.
pub fn script(m: &gamez::motion::Motion, id: u32) -> Option<&gamez::motion::Common> {
    let i = id as usize;
    if let Some(map) = &m.map
        && let Some(Some(c)) = map.by_rdr.get(i)
    {
        return map.commons.get(*c);
    }
    m.common.by_rdr.get(i).copied().flatten().and_then(|c| m.common.commons.get(c))
}

/// `CZBodyAnimBlend::GetVelocity`: each anim's root velocity between its frame and the next
/// (`GetVelRaw`) at its playback, divided by its script weight when the blend does not loop
/// (flag 0x40) and the weight is not 1, summed by weight (`func_00309280`: v * wt + sum). The
/// anims' frames, weights and rates are the record's (the blend's choice is not written here).
/// `None`: a script not found, or one with no root (its velocity would read a null object).
pub fn blend_velocity(m: &gamez::motion::Motion, anims: &[Anim], flags: u32) -> Option<[f32; 3]> {
    let mut sum = [0.0f32; 3];
    for a in anims {
        let c = script(m, a.script)?;
        let root = &c.objects[c.root?];
        let mut v = root.vel_raw(c, a.frame, a.frame + 1)?;
        for x in &mut v {
            *x *= a.playback;
        }
        if flags & 0x40 == 0 && a.script_wt != 1.0 {
            let k = 1.0 / a.script_wt;
            for x in &mut v {
                *x *= k;
            }
        }
        for i in 0..3 {
            sum[i] = v[i] * a.wt + sum[i];
        }
    }
    Some(sum)
}

/// Tick_0's quadrant hold on GetVelocity's x and z (`m_f68` not -99, set by a wall: the velocity
/// kept only where it does not run into the quadrant, turned along the wall by `m_f68`/`m_f6c`, its
/// sides by `m_f60`/`m_f64`); y kept.
pub fn quadrant_hold(v: [f32; 3], q: &crate::record::Quad) -> [f32; 3] {
    if q.f68 == -99.0 {
        return v;
    }
    let (mut nx, mut nz) = (0.0f32, 0.0f32);
    match q.quadrant {
        0 => {
            if !(v[0] < 0.0) {
                nx = v[0] * q.f68;
                nz = v[0] * q.f6c;
                if !(q.f64 < 0.0) {
                    nz = -nz;
                }
            }
        }
        1 => {
            if v[2] <= 0.0 {
                nx = v[2] * q.f68;
                nz = v[2] * q.f6c;
                if !(q.f60 < 0.0) {
                    nx = -nx;
                }
            }
        }
        2 => {
            if v[0] < 0.0 {
                nx = v[0] * q.f68;
                nz = v[0] * q.f6c;
                if q.f64 < 0.0 {
                    nz = -nz;
                }
            }
        }
        3 => {
            if !(v[2] <= 0.0) {
                nx = v[2] * q.f68;
                nz = v[2] * q.f6c;
                if q.f60 < 0.0 {
                    nx = -nx;
                }
            }
        }
        _ => {}
    }
    [nx, v[1], nz]
}

/// `ComputeNextPosition`'s crawl (the top blend AnimType 19): the blend's `m_dpos` set to 8 over its
/// representative's loop time along z (back when the blend runs reversed, flag 32), then added to
/// `m_velM` -- the crawl's speed is this, not the root's travel alone. `LoopTime` = `m_10 *
/// TrueLoopTime` (1 looped, else (n - 1) / n).
pub fn crawl_dpos(m: &gamez::motion::Motion, rep: &Anim, flags: u32) -> Option<f32> {
    let c = script(m, rep.script)?;
    let tl = if c.looped {
        1.0
    } else if c.frames > 1 {
        let n = c.frames as f32;
        (n - 1.0) / n
    } else {
        1.0
    };
    let t = c.time * tl;
    Some(if flags & 32 != 0 { -8.0 / t } else { 8.0 / t })
}
