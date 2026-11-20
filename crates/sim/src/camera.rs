//! The game's third-person camera (lane pworld): `CAppCamera::Tick` in tether mode, written from the
//! decomp's `Apps/FTS/camera.cpp` -- the peek eased (`peekCur`), APTeatherCam (GetThirdPersonCamPos with
//! its ClipChord when the look pitches down past vec.y 0.625, GetTetherCamPoints, the aim put the
//! tether's length out along the view, ClipCameraChord's chord and its four feelers against the world,
//! the short tether eased), LookAt, UpdateCameraRegions (the camera's ground under its last place), the
//! `camera_effects` node's matrix on top (`sceVu0MulMatrix(tmp, camMatrix, effects)`).
//!
//! The API lane pplayer calls: a [`Camera`] state and [`Camera::tick`] with the followed SEAL's state
//! ([`Followed`]) and the world ([`CamWorld`]: `CollideWorld` wraps `crate::collide`) -> the camera's
//! matrix (rows the axes, row 3 the eye: `zdb::CCamera::SetMatrix`'s cTw).
//!
//! Not written (refused with an error, never guessed): the death camera (`m_cam_death_state`, the
//! TopBlend's or the SEAL's state 8 on the player), the online paths (`theNetwork.m_9`), modes other than
//! the tether (first person, mode 1, the look-at and mode 6) and their transitions, the shake
//! (`m_wiggle_echo`). `m_entity == m_bc` (the camera on the SEAL it follows) is assumed: the tether's
//! hit test then never asks FindChild.
//!
//! The polygon's kind GetNearestIntersectCamPoint skips near the aim (`((CDIKind *)is->m_poly)->Kind()
//! == 1`, camera.h's stand-in: two bits of the piece's byte at 0xA): on the PS2 MW puts tag_DI_HEAD at
//! the CDI's start, so the bits are the flag word's m_cameratype (bits 18-19); on the host the CDI's
//! vtable pointer comes first and the byte is the region word's third (bits 18-19 of `_0`) -- the port's
//! reading. [`KindRule`] picks one.

type P = [f32; 3];
pub type M44 = [f32; 16];

use crate::body::{Quat, Vu0};

/// A hit as the camera reads it (`IntersectStruct`): the point, the polygon's region word (`_0`) and
/// flag word (tag_DI_HEAD's 8), whether the node is a SEAL's (`CZSealBody::GetSeal`).
#[derive(Clone, Debug, PartialEq)]
pub struct CamHit {
    pub pos: P,
    pub region: u32,
    pub flags: u32,
    pub seal: bool,
}

/// What the camera asks of the world. The followed SEAL's node (and the one it carries) is switched off
/// round every question (camera.cpp's SetActive(false) bracket): the implementor leaves them out.
pub trait CamWorld {
    /// `CWorld::GetIntersects(from, to, noChars)` with `SetCameraCollideFlagRequired(camera_flag)`: every
    /// hit, in the set's order (buffer 256, type 2).
    fn intersects(&mut self, from: P, to: P, chars: bool, camera_flag: bool) -> Vec<CamHit>;
    /// `CWorld::GetIntersectBatch` of the four feelers (type 2, buffer 16, the mask, characters
    /// `chars`) from one tail: each set's hits in order.
    fn feelers(&mut self, tail: P, tips: [P; 4], mask: u32, chars: bool, camera_flag: bool) -> [Vec<CamHit>; 4];
    /// `CWorld::GetAltitude(p, 0, true)`'s set (no characters): every hit under the point's column.
    fn altitude(&mut self, p: P) -> Vec<CamHit>;
}

/// Which bits GetNearestIntersectCamPoint's kind reads (see the module's header).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KindRule {
    /// The host's (the port's records): the region word's bits 18-19.
    Port,
    /// MW's layout (the PS2's): the flag word's m_cameratype.
    Ps2,
}

/// The followed SEAL as the camera reads it after every entity tick (appCamera_tick runs at 12.0).
#[derive(Clone, Debug, PartialEq)]
pub struct Followed {
    /// The SEAL's node matrix (`m_entity->GetMatrix()`: rows the axes, row 3 the place).
    pub node: M44,
    /// `m_posW`.
    pub pos_w: P,
    /// `PartInSpace(m_root, 0)`: the skeleton root's place in the SEAL's space.
    pub root: P,
    /// The controller's `m_aimPitch` (TickAimPitch's RotateHead: `m_fwdlook` its X rotation).
    pub aim_pitch: f32,
    /// `m_state` (2 prone, 8 dead) and the top blend's state.
    pub state: i32,
    pub top_state: i32,
    /// `m_desiredPeek` (-1 left, 0 up, 1 right, 2 none).
    pub desired_peek: i32,
    pub is_player: bool,
    pub alive: bool,
    pub inwater: bool,
    /// The player's func_0054F6E0(true, true, true) (mounted) or CanClimbLadder.
    pub mounted_or_ladder: bool,
}

/// The camera's state across frames.
#[derive(Clone, Debug, PartialEq)]
pub struct Camera {
    /// `zdb::CCamera`'s matrix (the last SetMatrix).
    pub matrix: M44,
    /// `m_wPos` (LookAt's eye).
    pub w_pos: P,
    /// camera.cpp's `peekCur`.
    pub peek_cur: f32,
    /// `save_short_tether_length` (10000 at ResetDeathCam), `short_tether_rate`, `m_short_tether_timer`.
    pub save_short: f32,
    pub short_rate: f32,
    pub short_timer: f32,
    /// `camera_tether_intersects_something`.
    pub tether_hits: bool,
    /// The ease (`m_45`, `m_46`, `m_easeT`, `m_easeAim`, `m_easePos`).
    pub ease_on: bool,
    pub ease_46: bool,
    pub ease_t: f32,
    pub ease_aim: P,
    pub ease_pos: P,
    /// `m_CameraCanSeeRegions` (GetCameraCanSeeRegion ors in 1) and the ground's material, inside bit and
    /// flag 27 (UpdateCameraRegions).
    pub see_regions: u32,
    pub above_material: Option<u32>,
    pub inside: bool,
    pub above_flag27: bool,
    /// theCharacterDynamics' `cam_peek_decay_rate`.
    pub peek_decay: f32,
    pub kind_rule: KindRule,
    /// What APTeatherCam's uninitialised `CamOffset.z` holds when GetThirdPersonCamPos's ClipChord copies the
    /// offset into its chord BEFORE writing the z (`chord[0] = *CamOffset`): the caller's stack. On the
    /// port's host it was 1.875 on every one of s35-cam-2's 445 ClipChord frames (measured from the `I`
    /// lines' tails; not the last tick's z); the decomp's Z_PORT fix clears the local (0, the default).
    pub offset_z_garbage: f32,
}

/// One tick's working, for the record tests: the chords asked (ClipChord's, then ClipCameraChord's
/// tail and tip) and the point the camera looked at.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trace {
    pub clip_chord: Option<(P, P)>,
    pub chord: Option<(P, P)>,
    pub feelers: Option<(P, [P; 4], u32)>,
    pub region_probe: Option<P>,
    pub aim: P,
    pub eye: P,
}

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: P, s: f32) -> P {
    [a[0] * s, a[1] * s, a[2] * s]
}
/// `CPnt3D::Normalize`: the length back, unchanged when zero.
fn normalize(a: &mut P) -> f32 {
    let len = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    if len != 0.0 {
        let inv = 1.0f32 / len;
        a[0] *= inv;
        a[1] *= inv;
        a[2] *= inv;
    }
    len
}
fn dot(a: P, b: P) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
/// `CMatrix::Transform(p)` (`_TransformPointXYZ`).
pub fn transform(m: &M44, v: P) -> P {
    crate::throw::transform(m, v)
}
/// `TransformVectors(m, p)`.
fn rotate(m: &M44, v: P) -> P {
    crate::throw::rotate(m, v)
}
/// The port's libvu0 `apply`: `out[i] = m[0][i] x + m[1][i] y + m[2][i] z + m[3][i] w`, accumulated in order.
fn apply4(m: &M44, v: [f32; 4]) -> [f32; 4] {
    std::array::from_fn(|i| {
        let mut acc = m[i] * v[0];
        acc += m[4 + i] * v[1];
        acc += m[8 + i] * v[2];
        acc + m[12 + i] * v[3]
    })
}
/// `sceVu0MulMatrix(m0, m1, m2)` (the port's): each of m2's rows through m1.
pub fn mul_matrix(m1: &M44, m2: &M44) -> M44 {
    let mut o = [0f32; 16];
    for i in 0..4 {
        let r = apply4(m1, [m2[4 * i], m2[4 * i + 1], m2[4 * i + 2], m2[4 * i + 3]]);
        o[4 * i..4 * i + 4].copy_from_slice(&r);
    }
    o
}
const UNIT: M44 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
/// `sceVu0RotMatrixY(m0, m1, ry)` (the port's `rot`: m1's rows through the rotation).
fn rot_y(m1: &M44, ry: f32) -> M44 {
    let (c, s) = (ry.cos(), ry.sin());
    let r: M44 = [c, 0.0, -s, 0.0, 0.0, 1.0, 0.0, 0.0, s, 0.0, c, 0.0, 0.0, 0.0, 0.0, 1.0];
    mul_matrix(&r, m1)
}
/// `sceVu0OuterProduct` (the port's).
fn outer(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[1] * b[2] - b[1] * a[2], a[2] * b[0] - b[2] * a[0], a[0] * b[1] - b[0] * a[1], 0.0]
}
fn wrap_pi(mut a: f32) -> f32 {
    while a < -3.1415927 {
        a += 6.2831855;
    }
    while a > 3.1415927 {
        a -= 6.2831855;
    }
    a
}

const CAM_ROT_Z_DOWN: f32 = -8.0;
const CAM_ROT_Z_MOUNTED: f32 = -5.0;
const CAM_ROT_Z_UP: f32 = -3.0;

impl Camera {
    /// The camera after CAppCamera's constructor and ResetDeathCam (`save_short_tether_length` 10000,
    /// the rate 0.03, no ease, every region), its matrix the unit.
    pub fn new(peek_decay: f32, kind_rule: KindRule) -> Camera {
        Camera {
            matrix: UNIT,
            w_pos: [0.0; 3],
            peek_cur: 0.0,
            save_short: 10000.0,
            short_rate: 0.03,
            short_timer: 0.0,
            tether_hits: false,
            ease_on: false,
            ease_46: false,
            ease_t: 0.0,
            ease_aim: [0.0; 3],
            ease_pos: [0.0; 3],
            see_regions: 0xFFFF_FFFF,
            above_material: None,
            inside: false,
            above_flag27: false,
            peek_decay,
            kind_rule,
            offset_z_garbage: 0.0,
        }
    }

    /// dynamics.rdr's `cam_peek_decay_rate`.
    pub fn peek_decay_rate(files: &mut gamez::files::Files) -> Option<f32> {
        let r = gamez::chars::read_rdr(files, b"dynamics.rdr")?;
        let mut v = [0f32];
        gamez::rdr::find_real(&r, b"cam_peek_decay_rate", &mut v).then_some(v[0])
    }

    fn kind(&self, h: &CamHit) -> u32 {
        match self.kind_rule {
            KindRule::Port => (h.region >> 18) & 3,
            KindRule::Ps2 => (h.flags >> 18) & 3,
        }
    }

    /// GetNearestIntersectCamPoint: the hit nearest the set's tail, skipping a kind-1 piece within
    /// 2.75 of p0; any hit marks the tether.
    fn nearest_cam(&mut self, hits: &[CamHit], p0: P, tail: P) -> Option<CamHit> {
        if hits.is_empty() {
            return None;
        }
        self.tether_hits = true;
        let mut dist = 1.0e9f32;
        let mut best = None;
        for h in hits {
            let mut i = sub(h.pos, p0);
            let len = normalize(&mut i);
            if self.kind(h) == 1 && len <= 2.75 {
                continue;
            }
            let nd = sub(h.pos, tail);
            let d = dot(nd, nd);
            if d <= dist {
                best = Some(h.clone());
                dist = d;
            }
        }
        best
    }

    /// `m_fwdlook.Apply(p)`: the X rotation by the aim pitch (RotateHead: the identity for 0).
    fn fwdlook(vu0: &mut Vu0, f: &Followed, p: P) -> Result<P, &'static str> {
        let q = if f.aim_pitch != 0.0 {
            let half = 0.5 * f.aim_pitch;
            Quat([half.sin(), 0.0, 0.0, half.cos()])
        } else {
            Quat([0.0, 0.0, 0.0, 1.0])
        };
        vu0.apply(&q, p).ok_or("CQuat::Apply")
    }

    /// GetThirdPersonCamPos: the point, the offset and the tether's length.
    fn third_person(&mut self, vu0: &mut Vu0, f: &Followed, w: &mut dyn CamWorld, tr: &mut Trace) -> Result<(P, P, f32), &'static str> {
        let mut cp = f.root;
        let h = cp[1];
        let lift = if h == 0.0 {
            10.0
        } else {
            let mut t = 1.0f32;
            if h < 5.6 {
                t = 0.29147339 * (h - 2.1691549);
                if t < 0.0 {
                    t = 0.0;
                } else if t > 1.0 {
                    t = 1.0;
                }
            }
            5.5 + 4.5 * t
        };
        cp[1] += lift;
        if self.peek_cur < 0.0 {
            cp[0] += 2.5 * self.peek_cur;
        } else {
            cp[0] += 2.8 * self.peek_cur;
        }
        cp[2] += 28.0;
        let mut off = [cp[0], cp[1], self.offset_z_garbage];
        cp[1] = 0.0;
        let mut tether = (cp[0] * cp[0] + cp[1] * cp[1] + cp[2] * cp[2]).sqrt();
        cp = Self::fwdlook(vu0, f, cp)?;
        let mut vec = cp;
        normalize(&mut vec);
        if vec[1] < 0.0 {
            off[2] = vec[1] * CAM_ROT_Z_UP;
        } else if f.mounted_or_ladder {
            off[2] = vec[1] * CAM_ROT_Z_MOUNTED;
        } else {
            let mut z = vec[1] * CAM_ROT_Z_DOWN;
            if z < CAM_ROT_Z_MOUNTED {
                let mut c1 = off;
                c1[2] += CAM_ROT_Z_DOWN;
                let a = transform(&f.node, off);
                let b = transform(&f.node, c1);
                tr.clip_chord = Some((a, b));
                // ClipChord: the camera flag cleared, characters met (no death camera)
                let hits = w.intersects(a, b, true, false);
                if let Some(hit) = self.nearest_cam(&hits, a, a) {
                    let d = sub(b, hit.pos);
                    z += (d[0] * d[0] + d[2] * d[2]).sqrt();
                }
            }
            off[2] = z;
        }
        let wt = vec[1].abs();
        tether = tether + wt * (14.0 - tether);
        let cp = add(scale(vec, tether), off);
        Ok((cp, off, tether))
    }

    /// ClipCameraChord(dT, p0, p1, pout): the out point.
    fn clip_camera_chord(&mut self, dt: f32, p0: P, p1: P, w: &mut dyn CamWorld, tr: &mut Trace) -> P {
        let mut v = sub(p0, p1);
        let mut len = normalize(&mut v);
        len += 0.75;
        v = scale(v, len);
        let mut p1 = sub(p0, v);
        let camera_flag = self.peek_cur == 0.0;
        self.tether_hits = false;
        tr.chord = Some((p0, p1));
        let hits = w.intersects(p0, p1, true, camera_flag);
        let di = self.nearest_cam(&hits, p0, p0);
        if self.short_timer > 0.0 {
            self.short_timer -= dt;
        }
        if len > self.save_short {
            if self.short_timer <= 0.0 || self.save_short < 3.3000002 || self.tether_hits {
                self.save_short += self.short_rate * (len - self.save_short);
            }
        } else {
            self.save_short = len;
        }
        let mut pout;
        if let Some(di) = di {
            let mut i = sub(di.pos, p0);
            let mut d = normalize(&mut i);
            d -= 0.75;
            if d < 0.75 {
                d = 0.75;
            }
            if d < self.save_short {
                self.save_short = d;
            } else {
                d = self.save_short;
            }
            pout = add(scale(i, d), p0);
            self.short_timer = 1.5;
        } else {
            normalize(&mut v);
            v = scale(v, self.save_short);
            p1 = sub(p0, v);
            pout = p1;
        }
        // the feelers
        let mut right = [-v[2], 0.0, v[0]];
        let mut rlen = (right[0] * right[0] + right[2] * right[2]).sqrt();
        if rlen != 0.0 {
            rlen = 1.0 / rlen;
            right[0] *= rlen;
            right[2] *= rlen;
        }
        right = scale(right, 0.75);
        let pr = add(pout, right);
        let pl = sub(pout, right);
        let up4 = outer([right[0], right[1], right[2], 1.0], [v[0], v[1], v[2], 1.0]);
        let up4 = pkt::vu0::normalize(&up4);
        let upv = scale([up4[0], up4[1], up4[2]], 0.75);
        let down = sub(pout, upv);
        let up = add(pout, upv);
        let mask = self.see_regions | 1;
        tr.feelers = Some((pout, [pr, pl, up, down], mask));
        let sets = w.feelers(pout, [pr, pl, up, down], mask, true, camera_flag);
        // GetNearestIntersect: nearest each set's tail (the out point the feelers left from)
        let tail = pout;
        let near = |hs: &Vec<CamHit>| -> Option<P> {
            let mut best: Option<(P, f32)> = None;
            for h in hs {
                let d = sub(h.pos, tail);
                let d2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
                if best.is_none_or(|(_, bd)| d2 <= bd) {
                    best = Some((h.pos, d2));
                }
            }
            best.map(|b| b.0)
        };
        let (d0, d1) = (near(&sets[0]), near(&sets[1]));
        match (d0, d1) {
            (Some(a), Some(b)) => {
                pout = add(a, scale(sub(b, a), 0.5));
                self.short_timer = 1.5;
            }
            (Some(a), None) => {
                pout[0] += a[0] - pr[0];
                pout[2] += a[2] - pr[2];
                self.short_timer = 1.5;
            }
            (None, Some(b)) => {
                pout[0] += b[0] - pl[0];
                pout[2] += b[2] - pl[2];
                self.short_timer = 1.5;
            }
            _ => {}
        }
        let (d2, d3) = (near(&sets[2]), near(&sets[3]));
        match (d2, d3) {
            (Some(a), Some(b)) => {
                pout = add(a, scale(sub(b, a), 0.5));
                self.short_timer = 1.5;
            }
            (Some(a), None) => {
                pout = add(pout, sub(a, up));
                self.short_timer = 1.5;
            }
            (None, Some(b)) => {
                pout = add(pout, sub(b, down));
                self.short_timer = 1.5;
            }
            _ => {}
        }
        let mut v = sub(pout, p0);
        if normalize(&mut v) < 0.75 {
            pout = add(p0, scale(v, 0.75));
        }
        pout
    }

    /// LookAt(from, to, cTw): level, up from the cross product, looking down -z; the eye noted.
    pub fn look_at(&mut self, from: P, to: P) -> M44 {
        let mut view = sub(to, from);
        normalize(&mut view);
        let mut v2 = view;
        v2[1] = 0.0;
        normalize(&mut v2);
        let nz = -v2[2];
        let x = v2[0];
        let right = [nz, 0.0, v2[0], 1.0];
        let up = outer(right, [view[0], view[1], view[2], 1.0]);
        let mut m = UNIT;
        m[0] = nz;
        m[1] = 0.0;
        m[2] = x;
        m[4] = up[0];
        m[5] = up[1];
        m[6] = up[2];
        m[8] = -view[0];
        m[9] = -view[1];
        m[10] = -view[2];
        m[12] = from[0];
        m[13] = from[1];
        m[14] = from[2];
        self.w_pos = from;
        m
    }

    /// UpdateCameraRegions: the ground under the camera's place (its matrix's origin), unless a SEAL's;
    /// its region (every region with the player online-dead: not modelled, offline), material, inside
    /// bit and flag 27. Returns the probe's point.
    pub fn update_regions(&mut self, w: &mut dyn CamWorld) -> P {
        let p = [self.matrix[12], self.matrix[13], self.matrix[14]];
        let hits = w.altitude(p);
        // GetHighestAltitude(p, 0): the highest hit no higher than p
        let mut best: Option<&CamHit> = None;
        for h in &hits {
            if h.pos[1] <= p[1] + 0.0 {
                match best {
                    Some(b) if !(h.pos[1] > b.pos[1]) => {}
                    _ => best = Some(h),
                }
            }
        }
        if let Some(h) = best
            && !h.seal
        {
            // SetCameraCanSeeRegions: a zero region (a prop's polygon) changes nothing
            if h.region != 0 {
                self.see_regions = h.region;
            }
            self.above_material = Some((h.flags >> 10) & 0xFF);
            self.inside = h.flags >> 23 & 1 != 0;
            self.above_flag27 = h.flags >> 27 & 1 != 0;
        }
        p
    }

    /// `CAppCamera::Tick` in tether mode while the dynamics hold the camera: the peek eased (`t0_dt`:
    /// `*T0_COUNT * zSys.timerScale`, the hardware timer's seconds the game reads), APTeatherCam, the
    /// effects node's local matrix on top, SetMatrix. Returns the matrix (and sets it).
    pub fn tick(&mut self, vu0: &mut Vu0, f: &Followed, w: &mut dyn CamWorld, effects: Option<&M44>, dt: f32, t0_dt: f32, tr: &mut Trace) -> Result<M44, &'static str> {
        if (f.top_state == 8 || f.state == 8) && f.is_player {
            return Err("the death camera (the player's state 8): not written");
        }
        let goal = if f.state == 8 || f.state == 2 {
            0.0
        } else if f.desired_peek == -1 {
            -1.0
        } else if f.desired_peek == 1 {
            1.0
        } else {
            0.0
        };
        self.peek_cur = goal + (self.peek_cur - goal) * (-self.peek_decay * t0_dt).exp();
        // APTeatherCam
        let (mut pos, off, tether) = self.third_person(vu0, f, w, tr)?;
        // GetTetherCamPoints (no death camera): the SEAL's state 8 turns the view
        let mut turn = 0.0f32;
        if f.state == 8 {
            turn = -2.5132742 * dt;
        }
        turn = wrap_pi(turn);
        let rot = rot_y(&UNIT, turn);
        pos = rotate(&rot, pos);
        pos = transform(&f.node, pos);
        let mut look = Self::fwdlook(vu0, f, [0.0, 0.0, -1000.0])?;
        look = rotate(&rot, look);
        look = add(look, off);
        look = transform(&f.node, look);
        let mut aim = look;
        let mut dir = sub(aim, pos);
        normalize(&mut dir);
        aim = add(pos, scale(dir, tether));
        if f.is_player && !f.alive && !f.inwater {
            aim[1] -= 5.0;
            aim[2] += 5.0;
        }
        if self.ease_on {
            if self.ease_46 {
                self.ease_t += dt;
                if !(self.ease_t < 1.0) {
                    self.ease_on = false;
                }
            } else {
                self.ease_t = 6.0 * dt;
            }
            if self.ease_t > 1.0 {
                self.ease_t = 1.0;
            }
            let t = self.ease_t;
            aim = add(self.ease_aim, scale(sub(aim, self.ease_aim), t));
            self.ease_aim = aim;
            pos = add(self.ease_pos, scale(sub(pos, self.ease_pos), t));
            self.ease_pos = pos;
        } else {
            self.ease_aim = aim;
            self.ease_pos = pos;
        }
        let pos = self.clip_camera_chord(dt, aim, pos, w, tr);
        let mut m = self.look_at(pos, aim);
        tr.region_probe = Some(self.update_regions(w));
        tr.aim = aim;
        tr.eye = pos;
        if let Some(e) = effects {
            m = mul_matrix(&m, e);
        }
        self.matrix = m;
        Ok(m)
    }
}

/// The world's collision as the camera asks it: `crate::collide` over a loaded world, its characters
/// (`Collide::set_chars`) without the followed SEAL's node (the caller leaves it out).
pub struct CollideWorld<'a, 'w> {
    pub col: &'a mut crate::collide::Collide<'w>,
    pub vu0: &'a mut Vu0,
}

impl CollideWorld<'_, '_> {
    fn hit(&self, h: &crate::collide::Hit) -> CamHit {
        let region = if h.node_ptr.is_null() {
            0
        } else {
            // SAFETY: a hit's node is one of the world's or the characters' nodes `col` holds
            let n = unsafe { &*h.node_ptr };
            n.dis.get(h.index).map_or(0, |d| u32::from_le_bytes(d.head[0..4].try_into().unwrap()))
        };
        let seal = self.col.chars.iter().any(|c| {
            let mut found = false;
            c.node.walk(&mut |x| found |= std::ptr::eq(x, h.node_ptr));
            found
        });
        CamHit { pos: h.pos, region, flags: h.flags, seal }
    }
}

impl CamWorld for CollideWorld<'_, '_> {
    fn intersects(&mut self, from: P, to: P, chars: bool, camera_flag: bool) -> Vec<CamHit> {
        let mut s = crate::collide::Set {
            word0: if chars { 0x50000 } else { 0x40000 },
            tail: from,
            tip: to,
            buf: 256,
            mask: 0xFFFF_FFFF,
            ignore: None,
            hits: vec![],
        };
        self.col.camera_flag = camera_flag;
        self.col.intersect(self.vu0, &mut s, std::ptr::null());
        self.col.camera_flag = false;
        s.hits.iter().map(|h| self.hit(h)).collect()
    }
    fn feelers(&mut self, tail: P, tips: [P; 4], mask: u32, chars: bool, camera_flag: bool) -> [Vec<CamHit>; 4] {
        let mut sets: Vec<crate::collide::Set> = tips
            .iter()
            .map(|t| crate::collide::Set {
                word0: if chars { 0x50002 } else { 0x40002 },
                tail,
                tip: *t,
                buf: 16,
                mask,
                ignore: None,
                hits: vec![],
            })
            .collect();
        self.col.camera_flag = camera_flag;
        self.col.batch(self.vu0, &mut sets, &[std::ptr::null(); 4]);
        self.col.camera_flag = false;
        std::array::from_fn(|k| sets[k].hits.iter().map(|h| self.hit(h)).collect())
    }
    fn altitude(&mut self, p: P) -> Vec<CamHit> {
        let mut s = crate::collide::Set {
            word0: 0x40000,
            tail: [p[0], 0.0, p[2]],
            tip: [0.0; 3],
            buf: 256,
            mask: 0xFFFF_FFFF,
            ignore: None,
            hits: vec![],
        };
        self.col.altitude(self.vu0, &mut s, std::ptr::null());
        s.hits.iter().map(|h| self.hit(h)).collect()
    }
}
