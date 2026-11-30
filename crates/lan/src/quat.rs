//! `CQuat` (zmath_main.cpp) as the port computes it: the VU0 macros in plain single precision (an inner product
//! summed `(x + y) + z`), `sinf`/`cosf`/`acosf` the host's libm.

pub type Quat = [f32; 4];

fn inner(a: &Quat, b: &Quat) -> f32 {
    let (x, y, z) = (a[0] * b[0], a[1] * b[1], a[2] * b[2]);
    (x + y) + z
}

/// `CQuat::MakeYRot(angle)`.
pub fn y_rot(angle: f32) -> Quat {
    let half = 0.5 * angle;
    [0.0, half.sin(), 0.0, half.cos()]
}

/// `CQuat::Normalize`: every word times 1 / sqrtf(w * w + the inner product).
pub fn normalize(q: &Quat) -> Quat {
    let s = 1.0 / (q[3] * q[3] + inner(q, q)).sqrt();
    std::array::from_fn(|i| q[i] * s)
}

/// `CQuat::Slerp(b, t)`: the ends outside (0, 1); `b` onto this hemisphere; a normalised lerp above cos 0.95,
/// else the sine-weighted blend.
pub fn slerp(a: &Quat, b: &Quat, t: f32) -> Quat {
    if t <= 0.0 {
        return *a;
    }
    if t >= 1.0 {
        return *b;
    }
    let bw = b[3];
    let mut cosom = bw * a[3] + inner(a, b);
    let to = if cosom < 0.0 {
        cosom = -cosom;
        [-b[0], -b[1], -b[2], -bw]
    } else {
        *b
    };
    if cosom > 0.95 {
        let from: Quat = std::array::from_fn(|i| a[i] * (1.0 - t));
        let to: Quat = std::array::from_fn(|i| to[i] * t);
        normalize(&std::array::from_fn(|i| from[i] + to[i]))
    } else {
        let omega = cosom.acos();
        let sinom = 1.0 / omega.sin();
        let k0 = sinom * ((1.0 - t) * omega).sin();
        let k1 = sinom * (t * omega).sin();
        let from: Quat = std::array::from_fn(|i| a[i] * k0);
        let to: Quat = std::array::from_fn(|i| to[i] * k1);
        std::array::from_fn(|i| from[i] + to[i])
    }
}

/// `CQuat::SlerpFaster(b, t)`: a plain lerp (b negated across the hemisphere) when the two are within cos 0.87,
/// kept only when its square length is within 0.004 of 1 (`_close_enough`); otherwise [`slerp`].
pub fn slerp_faster(a: &Quat, b: &Quat, t: f32) -> Quat {
    if t <= 0.0 {
        return *a;
    }
    if t >= 1.0 {
        return *b;
    }
    let cosom = b[3] * a[3] + inner(a, b);
    if cosom.abs() < 0.87 {
        return slerp(a, b, t);
    }
    let s = 1.0 - t;
    let out: Quat = if cosom < 0.0 {
        std::array::from_fn(|i| a[i] * s - b[i] * t)
    } else {
        std::array::from_fn(|i| a[i] * s + b[i] * t)
    };
    let len2 = out[3] * out[3] + inner(&out, &out);
    if !close_enough(len2, 1.0, 0.004) {
        return slerp(a, b, t);
    }
    out
}

/// `_close_enough(a, b, eps)`.
fn close_enough(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}
