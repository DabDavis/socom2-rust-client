//! The VU0 macro-mode helpers the render path calls, as socom2-native-port compiles them
//! (`platform/vu0.c`'s libvu0, `zmath_matrix.cpp`'s and `fov.cpp`'s `#if Z_PORT` C,
//! `zport_ee.h`'s lane helpers): f32 lane by lane in the asm's operation order, no
//! contraction -- what the port's SSE arithmetic gives, so plain Rust f32 in the same order.

/// A 4x4 matrix by rows (`m[4 * row + col]`).
pub type M44 = [f32; 16];

pub const IDENTITY: M44 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// `apply`: ACC = m0*v.x + m1*v.y + m2*v.z + m3*v.w, the rows' lanes in that order.
pub fn apply(m: &M44, v: &[f32; 4]) -> [f32; 4] {
    let (x, y, z, w) = (v[0], v[1], v[2], v[3]);
    std::array::from_fn(|i| {
        let mut acc = m[i] * x;
        acc += m[4 + i] * y;
        acc += m[8 + i] * z;
        acc + m[12 + i] * w
    })
}

/// `sceVu0MulMatrix(out, a, b)`: each row of `b` through `a`.
pub fn mul(a: &M44, b: &M44) -> M44 {
    let mut out = [0f32; 16];
    for i in 0..4 {
        let r = apply(a, &[b[4 * i], b[4 * i + 1], b[4 * i + 2], b[4 * i + 3]]);
        out[4 * i..4 * i + 4].copy_from_slice(&r);
    }
    out
}

/// `CMatrix::Transform(const CPnt4D *, CPnt4D *, n)`: each vector through the rows.
pub fn transform4(m: &M44, v: &[f32; 4]) -> [f32; 4] {
    apply(m, v)
}

/// `CMatrix::Transform(const CPnt3D *, CPnt3D *, n)`: w 1 (`r3 * 1.0` still multiplied).
pub fn transform3(m: &M44, v: &[f32; 3]) -> [f32; 3] {
    std::array::from_fn(|k| {
        let mut acc = m[k] * v[0];
        acc += m[4 + k] * v[1];
        acc += m[8 + k] * v[2];
        acc + m[12 + k] * 1.0
    })
}

/// `vuDouble`'s lane: a denormal a signed zero, an all-ones exponent the largest finite.
pub fn lane(f: f32) -> f32 {
    let u = f.to_bits();
    if u & 0x7F80_0000 == 0 {
        f32::from_bits(u & 0x8000_0000)
    } else if u & 0x7F80_0000 == 0x7F80_0000 {
        f32::from_bits((u & 0x8000_0000) | 0x7F7F_FFFF)
    } else {
        f
    }
}

/// `z_vu0_div`: by zero the largest finite value signed by the signs' XOR.
pub fn div(fs: f32, ft: f32) -> f32 {
    let (a, b) = (lane(fs), lane(ft));
    if b == 0.0 {
        return f32::from_bits(if (a.to_bits() ^ b.to_bits()) & 0x8000_0000 != 0 {
            0xFF7F_FFFF
        } else {
            0x7F7F_FFFF
        });
    }
    lane(a / b)
}

/// `Vu0MatrixInverseWithUniformScale` (zmath_matrix.cpp's port C, op by op).
pub fn inverse_uniform_scale(s: &M44) -> M44 {
    let r0 = [s[0], s[1], s[2], s[3]];
    let r1 = [s[4], s[5], s[6], s[7]];
    let r2 = [s[8], s[9], s[10], s[11]];
    let t = [s[12], s[13], s[14], s[15]];
    let mut sq = [r0[0] * r0[0], r0[1] * r0[1], r0[2] * r0[2]];
    sq[0] += sq[1];
    sq[0] += sq[2];
    let q = div(1.0, sq[0]);
    let r0y = 0.0 + r0[1];
    let r0z = 0.0 + r0[2];
    let r1z = 0.0 + r1[2];
    let mut c0 = [0f32; 4];
    let mut c1 = [0f32; 4];
    let mut c2 = [0f32; 4];
    let mut c3 = [0f32; 4];
    for k in 0..3 {
        c0[k] = r0[k] * q;
        c1[k] = r1[k] * q;
        c2[k] = r2[k] * q;
    }
    c0[1] = 0.0 + c1[0];
    c0[2] = 0.0 + c2[0];
    c1[2] = 0.0 + c2[1];
    c1[0] = r0y * q;
    c2[0] = r0z * q;
    c2[1] = r1z * q;
    for k in 0..3 {
        let mut acc = c0[k] * t[0];
        acc += c1[k] * t[1];
        c3[k] = acc + c2[k] * t[2];
        c3[k] = 0.0 - c3[k];
    }
    c3[3] = 1.0 + 0.0;
    let mut d = [0f32; 16];
    d[0..4].copy_from_slice(&c0);
    d[4..8].copy_from_slice(&c1);
    d[8..12].copy_from_slice(&c2);
    d[12..16].copy_from_slice(&c3);
    d
}

/// `sceVu0InversMatrix`: the rigid inverse, w kept.
pub fn invers(m1: &M44) -> M44 {
    let (tx, ty, tz, tw) = (m1[12], m1[13], m1[14], m1[15]);
    let mut t = [0f32; 16];
    for i in 0..3 {
        for j in 0..3 {
            t[4 * i + j] = m1[4 * j + i];
        }
        t[4 * i + 3] = 0.0;
    }
    for k in 0..3 {
        let mut acc = t[k] * tx;
        acc += t[4 + k] * ty;
        acc += t[8 + k] * tz;
        t[12 + k] = 0.0 - acc;
    }
    t[15] = tw;
    t
}

/// `sceVu0UnitMatrix`.
pub fn unit() -> M44 {
    IDENTITY
}

/// `sceVu0ViewScreenMatrix`.
#[allow(clippy::too_many_arguments)]
pub fn view_screen(scrz: f32, ax: f32, ay: f32, cx: f32, cy: f32, zmin: f32, zmax: f32, nearz: f32, farz: f32) -> M44 {
    let cz = (-zmax * nearz + zmin * farz) / (-nearz + farz);
    let az = farz * nearz * (-zmin + zmax) / (-nearz + farz);
    let mut m = unit();
    m[0] = scrz;
    m[5] = scrz;
    m[10] = 0.0;
    m[15] = 0.0;
    m[14] = 1.0;
    m[11] = 1.0;
    let mut mt = unit();
    mt[0] = ax;
    mt[5] = ay;
    mt[10] = az;
    mt[12] = cx;
    mt[13] = cy;
    mt[14] = cz;
    mul(&mt, &m)
}

/// `sceVu0Normalize`: q = 1 / (0 + sqrt(x^2 + y^2 + z^2)), w 0.
pub fn normalize(v: &[f32; 4]) -> [f32; 4] {
    let mut x = v[0] * v[0];
    let y = v[1] * v[1];
    let z = v[2] * v[2];
    x += y;
    x += z;
    let q = 1.0 / (0.0 + x.sqrt());
    [v[0] * q, v[1] * q, v[2] * q, 0.0]
}

/// `sceVu0NormalLightMatrix`: each direction negated and normalised, transposed.
pub fn normal_light(l0: &[f32; 4], l1: &[f32; 4], l2: &[f32; 4]) -> M44 {
    let mut m = [0f32; 16];
    for (i, l) in [l0, l1, l2].iter().enumerate() {
        let t = [-l[0], -l[1], -l[2], -l[3]];
        m[4 * i..4 * i + 4].copy_from_slice(&normalize(&t));
    }
    m[12] = 0.0;
    m[13] = 0.0;
    m[14] = 0.0;
    m[15] = 1.0;
    std::array::from_fn(|k| m[4 * (k % 4) + k / 4])
}

/// The VU0 clip register (vi18) and `vclip`: the six bits compared as integers on the
/// bit patterns (a denormal |w| as the largest denormal), the older results shifted up,
/// 24 bits kept.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Clip(pub u32);

impl Clip {
    pub fn bits(fs: &[f32; 4], w: f32) -> u32 {
        let wi = w.to_bits() as i32;
        let value = if wi & 0x7F80_0000 != 0 { wi & 0x7FFF_FFFF } else { 0x007F_FFFF };
        let mut c = 0;
        for (k, f) in fs[..3].iter().enumerate() {
            let i = f.to_bits() as i32;
            if i > value {
                c |= 1 << (2 * k);
            }
            if ((i as u32) ^ 0x8000_0000) as i32 > value {
                c |= 2 << (2 * k);
            }
        }
        c
    }
    pub fn clip(&mut self, fs: &[f32; 4], w: f32) -> u32 {
        self.0 = ((self.0 << 6) | Clip::bits(fs, w)) & 0xFF_FFFF;
        self.0
    }
}

/// `z_vu0_zs`: the sticky zero/sign bits one lane's result sets.
pub fn zs(r: f32) -> u32 {
    let u = r.to_bits();
    let mut s = 0;
    if u & 0x8000_0000 != 0 {
        s |= 0x80;
    }
    if u & 0x7F80_0000 == 0 {
        s |= 0x40;
    }
    s
}

/// `sceVu0ClipBBox(lc, v)` (fov.cpp's port C): the eight corners through the matrix,
/// each `vclip`ped into the register; the AND of the register's whole value (63 to
/// start) and the OR of it, shifted by 8.
pub fn clip_bbox(clip: &mut Clip, lc: &M44, v: &[[f32; 4]; 8]) -> u32 {
    let (mut all, mut any) = (63u32, 0u32);
    for p in v {
        let o = apply(lc, p);
        let c = clip.clip(&o, o[3]);
        all &= c;
        any |= c;
    }
    all | (any << 8)
}

/// `_OutsideGuardBand(min, max, ms, vm, n)` (fov.cpp's port C).
pub fn outside_guard_band(lo: &[f32; 4], hi: &[f32; 4], ms: &M44, vm: &[[f32; 4]]) -> u32 {
    for p in vm {
        let o = apply(ms, p);
        let a = [lo[0] * o[3], lo[1] * o[3]];
        let b = [hi[0] * o[3], hi[1] * o[3]];
        let mut st = 0;
        st |= zs(o[0] - a[0]);
        st |= zs(o[1] - a[1]);
        st |= zs(o[3] - lo[3]);
        st |= zs(b[0] - o[0]);
        st |= zs(b[1] - o[1]);
        st |= zs(hi[3] - o[3]);
        if st & 0xC0 != 0 {
            return st & 0xC0;
        }
    }
    0
}
