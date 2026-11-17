//! grid_clutter.cpp's `CClutterAnimManager`: the props in the rotation form pushed about by the
//! effectors near them -- every SEAL is one (PostCreateSeal's RegisterEffector: its node's place,
//! half its box's width, its `m_velW`) -- each pushed prop given a `CClutterAnim` that leans it
//! (TickForce) and lets it settle (AnimTick, the scheduler's l_Tick). The prop's rotation (its
//! matrix's row 1) is rewritten in place, for good: [`Manager::quat`] holds the props' live rows.
//!
//! The effectors' places and velocities are the simulation's (tick state: the viewer takes them
//! from the record's `[ms] Ce`), as are l_Tick's dT and zVid.frameTime (`[ms] Ct`, `[ms] Ce`).
//! `CClutterAnim::m_node` is never set (ClutterTick hands back the prop's own node), and the
//! foliage sound a new animation plays is not modelled (no picture).

use std::collections::HashMap;

/// A `CClutterEffector`: its place (`*m_pos`), radius, velocity (`*m_vel`; `None` for a null
/// pointer: l_Tick then gives it its move since the last tick, `m_18`), and `m_c` (the last place).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Effector {
    pub pos: [f32; 3],
    pub radius: f32,
    pub vel: Option<[f32; 3]>,
    pub c: [f32; 3],
    pub v18: [f32; 3],
}

/// A `CClutterAnim`: the prop (an index into the grid's clutter), its lean, held push (m_14),
/// wobble clock (m_18), swing timer (m_1c) and rest angle (m_20).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Anim {
    pub clutter: usize,
    pub lean: [f32; 3],
    pub m14: f32,
    pub m18: f32,
    pub m1c: f32,
    pub m20: f32,
}

/// The world's `CClutterAnimManager` (m_CellAnimate, the animation and effector lists) and the
/// props' rotations as the animations left them.
#[derive(Clone, Debug, Default)]
pub struct Manager {
    pub cell_animate: bool,
    pub anims: Vec<Anim>,
    pub effectors: Vec<Effector>,
    /// Each animated prop's matrix row 1 (the rotation form's second quaternion: x, y, z, w) as
    /// its animation last wrote it; a prop not here has its file's.
    pub quat: HashMap<usize, [f32; 4]>,
    /// `zVid.frameTime` (TickForce and the relaxing slerp's step).
    pub frame_time: f32,
    /// The props given an animation (ClutterTick's foliage sound) this frame: counted.
    pub started: usize,
}

/// `sceVu0InnerProduct`'s xyz sum, as the port computes it.
fn dot3(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    let (x, y, z) = (a[0] * b[0], a[1] * b[1], a[2] * b[2]);
    (x + y) + z
}

/// `CQuat::MakeYXZRot(ry, rx, rz)`.
pub fn make_yxz_rot(ry: f32, rx: f32, rz: f32) -> [f32; 4] {
    let h = 0.5 * ry;
    let (sy, cy) = (h.sin(), h.cos());
    let h = 0.5 * rx;
    let (sx, cx) = (h.sin(), h.cos());
    let cysx = cy * sx;
    let cycx = cy * cx;
    let sycx = sy * cx;
    let sysx = sy * sx;
    let h = 0.5 * rz;
    let (sz, cz) = (h.sin(), h.cos());
    let w = cycx * cz + sysx * sz;
    let x = cysx * cz + sycx * sz;
    let y = sycx * cz - cysx * sz;
    let z = -sysx * cz + cycx * sz;
    [x, y, z, w]
}

fn scale4(v: &[f32; 4], s: f32) -> [f32; 4] {
    v.map(|x| x * s)
}

fn add4(a: &[f32; 4], b: &[f32; 4]) -> [f32; 4] {
    std::array::from_fn(|i| a[i] + b[i])
}

/// `CQuat::Normalize()`.
fn normalize(q: &[f32; 4]) -> [f32; 4] {
    let ww = q[3];
    scale4(q, 1.0 / (ww * ww + dot3(q, q)).sqrt())
}

/// `CQuat::Slerp(b, t, out)`.
pub fn slerp(a: &[f32; 4], b: &[f32; 4], t: f32) -> [f32; 4] {
    if t <= 0.0 {
        return *a;
    }
    if t >= 1.0 {
        return *b;
    }
    let bw = b[3];
    let mut cosom = bw * a[3] + dot3(a, b);
    let to = if cosom < 0.0 {
        cosom = -cosom;
        [-b[0], -b[1], -b[2], -bw]
    } else {
        *b
    };
    if cosom > 0.95 {
        let from = scale4(a, 1.0 - t);
        let to = scale4(&to, t);
        normalize(&add4(&from, &to))
    } else {
        let omega = cosom.acos();
        let sinom = 1.0 / omega.sin();
        let from = scale4(a, sinom * ((1.0 - t) * omega).sin());
        let to = scale4(&to, sinom * (t * omega).sin());
        add4(&from, &to)
    }
}

/// `CQuat::SlerpFaster(b, t, out)`: the lerp when the two are within cos 0.87 and it comes out
/// unit length to 0.004, else Slerp.
pub fn slerp_faster(a: &[f32; 4], b: &[f32; 4], t: f32) -> [f32; 4] {
    if t <= 0.0 {
        return *a;
    }
    if t >= 1.0 {
        return *b;
    }
    let cosom = b[3] * a[3] + dot3(a, b);
    if cosom.abs() < 0.87 {
        return slerp(a, b, t);
    }
    let s = 1.0 - t;
    let out = if cosom < 0.0 {
        [a[0] * s - b[0] * t, a[1] * s - b[1] * t, a[2] * s - b[2] * t, a[3] * s - b[3] * t]
    } else {
        [a[0] * s + b[0] * t, a[1] * s + b[1] * t, a[2] * s + b[2] * t, a[3] * s + b[3] * t]
    };
    let ww = out[3];
    let len2 = ww * ww + dot3(&out, &out);
    // _close_enough: |a - b| <= eps
    if !((len2 - 1.0).abs() <= 0.004) {
        return slerp(a, b, t);
    }
    out
}

/// NormalizeXZ: x and z made unit length unless both are zero.
fn normalize_xz(p: &mut [f32; 3]) {
    let len = (p[0] * p[0] + p[2] * p[2]).sqrt();
    if len != 0.0 {
        let inv = 1.0 / len;
        p[0] *= inv;
        p[2] *= inv;
    }
}

/// The lean's rotation: MakeYXZRot(0, lean.z * ang, -lean.x * ang), ang the rest angle alone with
/// no push held.
fn lean_quat(a: &Anim) -> [f32; 4] {
    let ang = if a.m14 == 0.0 { a.m20 } else { a.m14 + a.m14 * a.m20 };
    make_yxz_rot(0.0, a.lean[2] * ang, -a.lean[0] * ang)
}

impl Manager {
    /// The prop's live row 1.
    pub fn row1(&self, id: usize, p: &gamez::grid::Clutter) -> [f32; 4] {
        self.quat.get(&id).copied().unwrap_or([p.f(16), p.f(20), p.f(24), p.f(28)])
    }

    /// `l_Tick(dT)`: each animation's AnimTick, the done ones deleted (the destructor puts the
    /// prop's rotation back to MakeYXZRot(0, 0, 0)); an effector without a velocity of its own
    /// given its move since the last tick.
    pub fn tick(&mut self, dt: f32, grid: &gamez::grid::Grid) {
        let mut keep = Vec::with_capacity(self.anims.len());
        for mut a in std::mem::take(&mut self.anims) {
            a.m18 -= dt;
            a.m1c += dt;
            if a.m1c > 0.5 {
                a.m1c = 0.0;
                a.m20 = -a.m20;
            }
            let mut done = false;
            if a.m14 < 0.0001 {
                a.m20 *= 0.05;
                if a.m18 <= 0.0 {
                    let r = self.row1(a.clutter, &grid.clutter[a.clutter]);
                    if r[0].abs() < 0.005 && r[2].abs() < 0.005 && r[1].abs() < 0.005 {
                        done = true;
                    }
                }
            }
            if done {
                self.quat.insert(a.clutter, make_yxz_rot(0.0, 0.0, 0.0));
            } else {
                keep.push(a);
            }
        }
        self.anims = keep;
        for f in &mut self.effectors {
            if f.vel.is_none() {
                let inv = 1.0 / dt;
                f.v18 = std::array::from_fn(|k| (f.pos[k] - f.c[k]) * inv);
                f.c = f.pos;
            }
        }
    }

    /// `TestCellMid(mid, pos)`: m_CellAnimate, whether an effector is near the cell (in x and z,
    /// within a half-cell and its radius of the middle), for a viewer within four half-cells.
    pub fn test_cell_mid(&mut self, mid: &[f32; 3], pos: &[f32; 3], cell_dim: f32) {
        self.cell_animate = false;
        if self.effectors.is_empty() {
            return;
        }
        let half = 0.5 * cell_dim;
        let range = 4.0 * half;
        if !((pos[0] - mid[0]).abs() <= range && (pos[2] - mid[2]).abs() <= range) {
            return;
        }
        for f in &self.effectors {
            if (mid[0] - f.pos[0]).abs() <= half + f.radius && (mid[2] - f.pos[2]).abs() <= half + f.radius {
                self.cell_animate = true;
                return;
            }
        }
    }

    /// `ClutterTick(clutter)`: with the cell flagged, the first effector within its radius of the
    /// prop (x, z, y) pushes it (TickForce with its velocity at the prop's offset); else a running
    /// animation's push decays and its lean relaxes at twice the frame time. The prop's row 1
    /// rewritten; the node drawn is always the prop's own (m_node is never set).
    pub fn clutter_tick(&mut self, id: usize, p: &gamez::grid::Clutter) {
        let ft = self.frame_time;
        let pos = p.translate();
        let mut hit = None;
        if self.cell_animate {
            for f in &self.effectors {
                let r = f.radius;
                if (pos[0] - f.pos[0]).abs() <= r && (pos[2] - f.pos[2]).abs() <= r && (pos[1] - f.pos[1]).abs() <= r {
                    let d = [pos[0] - f.pos[0], pos[1] - f.pos[1], pos[2] - f.pos[2]];
                    hit = Some((d, r, f.vel.unwrap_or(f.v18)));
                    break;
                }
            }
        }
        let k = match self.anims.iter().position(|a| a.clutter == id) {
            Some(k) => Some(k),
            None if hit.is_some() => {
                self.started += 1;
                self.anims.push(Anim {
                    clutter: id,
                    lean: [0.0; 3],
                    m14: 0.0,
                    m18: 5.01,
                    m1c: 0.0,
                    m20: 0.0,
                });
                Some(self.anims.len() - 1)
            }
            None => None,
        };
        let Some(k) = k else { return };
        let row1 = self.row1(id, p);
        let stiff = if p.quat() { p.f(0x30) } else { 0.0 };
        let a = &mut self.anims[k];
        let t;
        if let Some((mut d, radius, vel)) = hit {
            let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            a.m18 = 5.01;
            a.m20 = 0.0;
            // TickForce(&v, &d, len, radius)
            let mut force = vel;
            let flen = (force[0] * force[0] + force[2] * force[2]).sqrt();
            if flen > 0.01 {
                let push = (1.0 - len / radius) * stiff;
                if push >= a.m14 {
                    let s = (d[0] * d[0] + d[2] * d[2]).sqrt() / flen;
                    force = force.map(|x| x * s * 2.0);
                    for i in 0..3 {
                        d[i] += force[i];
                    }
                    let left = 1.0 - a.m14 / stiff;
                    normalize_xz(&mut d);
                    for x in &mut d {
                        *x *= left;
                    }
                    for i in 0..3 {
                        a.lean[i] += d[i];
                    }
                    normalize_xz(&mut a.lean);
                    a.m14 = push;
                } else {
                    if a.m14 > 0.0 {
                        a.m14 -= 0.5 * ft;
                    }
                    if a.m14 < 0.0 {
                        a.m14 = 0.0;
                    }
                }
            }
            let tt = 5.0 * ft;
            t = if tt > 1.0 { 1.0 } else { tt };
        } else {
            if a.m14 > 0.0 {
                a.m14 -= 0.5 * ft;
            }
            if a.m14 < 0.0 {
                a.m14 = 0.0;
            }
            t = 2.0 * ft;
        }
        let q = lean_quat(a);
        let r = slerp_faster(&row1, &q, t);
        self.quat.insert(id, r);
    }
}
