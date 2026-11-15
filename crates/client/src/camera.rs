//! A camera's `m_matrix` (rows) as op 15 takes it: row 0 right, row 1 up, row 2 BACK from the
//! view (CCamera::Update negates rows 1 and 2 into the world-to-view), row 3 the eye.

/// Looking from `eye` at `at`, the world's y up.
pub fn look(eye: [f32; 3], at: [f32; 3]) -> [f32; 16] {
    let f = [at[0] - eye[0], at[1] - eye[1], at[2] - eye[2]];
    from_forward(eye, f)
}

/// From `eye` along `f` (any length), the world's y up.
pub fn from_forward(eye: [f32; 3], f: [f32; 3]) -> [f32; 16] {
    let norm = |v: [f32; 3]| {
        let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        [v[0] / n, v[1] / n, v[2] / n]
    };
    let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let z = norm([-f[0], -f[1], -f[2]]);
    let x = norm(cross([0.0, 1.0, 0.0], z));
    let y = cross(z, x);
    [
        x[0], x[1], x[2], 0.0, y[0], y[1], y[2], 0.0, z[0], z[1], z[2], 0.0, eye[0], eye[1], eye[2], 1.0,
    ]
}

/// A free-fly camera: the eye, yaw (degrees about y, 0 looking along +z) and pitch (degrees up).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fly {
    pub eye: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
}

impl Fly {
    pub fn forward(&self) -> [f32; 3] {
        let (y, p) = (self.yaw.to_radians(), self.pitch.to_radians());
        [p.cos() * y.sin(), p.sin(), p.cos() * y.cos()]
    }
    pub fn matrix(&self) -> [f32; 16] {
        from_forward(self.eye, self.forward())
    }
    /// Looking from `eye` at `at`.
    pub fn looking(eye: [f32; 3], at: [f32; 3]) -> Fly {
        let f = [at[0] - eye[0], at[1] - eye[1], at[2] - eye[2]];
        let h = (f[0] * f[0] + f[2] * f[2]).sqrt();
        Fly {
            eye,
            yaw: f[0].atan2(f[2]).to_degrees(),
            pitch: f[1].atan2(h).to_degrees(),
        }
    }
}
