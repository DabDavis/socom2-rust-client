//! Lane combat4: the player's aim thrown off by its accuracy -- `CZKit::SetCurAccuracy` (OVL2 0x5BD100, seal_kit.cpp:
//! the reticle's offsets and size made the body's accuracy factors) and `CSealCtrl::PerturbAimVector` (OVL2 0x592260,
//! seal_control.cpp: the direction moved sideways and up by the factors, each by a signed-square random draw), and
//! CZKit::Fire's frame for it (the aim's direction turned into the body's frame, perturbed, turned back). Held by
//! `sim/tests/accuracy_record.rs` to the port's `[cb] A` / `[cb] P` lines (record cb-shoot-4).

type R<T> = Result<T, &'static str>;

type P = [f32; 3];

/// The body's `CAccuracy` (zseal.h, 0x5d4): `m_factorX`, `m_factorY`, `m_factor`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Accuracy {
    pub x: f32,
    pub y: f32,
    pub factor: f32,
}

/// What SetCurAccuracy reads: the camera's `m_scrZ` and `m_screenAspect[1]`, the body's zoom class (`m_zoomstate`,
/// kit.h's `m_200`), `GetZ` of the aim point (`m_1458`) and of the fire position (`m_curr_firepos + m_posW`), the kit's
/// reticle offsets and size, the sniper's drift, whether a turret is worked (`m_eb8`), and zVid's screen size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AccIn {
    pub scr_z: f32,
    pub aspect: f32,
    pub zoom_class: i8,
    pub za: f32,
    pub zb: f32,
    pub ret: [f32; 2],
    pub size: f32,
    pub sniper: [f32; 2],
    pub eb8: bool,
    pub screen: (u32, u32),
}

/// SetCurAccuracy's answer: the factors and the kit's reticle offsets after it (a scope's or binoculars' zoom class
/// writes them; `m_screenoffset_x/y` move by the drift then -- `screen_offset`, added to the kit's).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AccOut {
    pub acc: Accuracy,
    pub ret: [f32; 2],
    pub screen_offset: [f32; 2],
}

/// `CZKit::SetCurAccuracy`. A worked turret (`m_eb8`: its Virtual60 point) is refused.
pub fn set_cur_accuracy(i: &AccIn) -> R<AccOut> {
    if i.eb8 {
        return Err("SetCurAccuracy on a worked turret (m_eb8's Virtual60 point): not written");
    }
    let (w, h) = i.screen;
    let fovx = w as f32 / i.scr_z;
    let fovy = fovx * h as f32 / w as f32;
    let mut x = i.ret[0];
    let mut y = -1.0f32 * i.ret[1];
    let mut size = i.size;
    let mut ret = i.ret;
    let mut so = [0.0f32; 2];
    if i.zoom_class >= 4 {
        size = 0.0;
        so = [i.sniper[0], -i.sniper[1]];
        ret = [-i.sniper[0], -i.sniper[1]];
        x = ret[0];
        y = ret[1];
    }
    let z = i.za;
    let d = z - i.zb;
    let scl = if d == 0.0 { 1.0f32 } else { z / (i.aspect * d) };
    let hw = 0.5f32 * w as f32;
    let ax = if hw == 0.0 { 0.0 } else { x * scl * ((0.5f32 * fovx).tan() / hw) };
    let hh = 0.5f32 * h as f32;
    let ay = if hh == 0.0 { 0.0 } else { y * scl * ((0.5f32 * fovy).tan() / hh) };
    let f = if hh == 0.0 { 0.0 } else { 0.707f32 * (size * ((0.5f32 * fovy).tan() / hh)) };
    Ok(AccOut { acc: Accuracy { x: ax, y: ay, factor: f }, ret, screen_offset: so })
}

/// SignedSquareRand (seal_control.cpp's inline): `9.313226e-10 * (rand() - 0x3fffffff)`, squared keeping its sign.
pub fn signed_square(r: i32) -> f32 {
    let v = 9.313226e-10f32 * (r.wrapping_sub(0x3fff_ffff)) as f32;
    if v < 0.0 { -(v * v) } else { v * v }
}

/// The port's sceVu0OuterProduct (platform/vu0.c, MW's VU0 opmula/opmsub pair as floats).
fn cross(a: P, b: P) -> P {
    [a[1] * b[2] - b[1] * a[2], a[2] * b[0] - b[2] * a[0], a[0] * b[1] - b[0] * a[1]]
}

/// `CSealCtrl::PerturbAimVector(v)`: side = v x up, vert = side x v (neither normalised), then
/// `v + side * (fx + f r1) + vert * (fy + f r2)`, the two draws in that order. Not renormalised.
pub fn perturb(acc: &Accuracy, v: P, draw: &mut dyn FnMut() -> i32) -> P {
    let side = cross(v, [0.0, 1.0, 0.0]);
    let vert = cross(side, v);
    let r = signed_square(draw());
    let s = acc.x + acc.factor * r;
    let side = [side[0] * s, side[1] * s, side[2] * s];
    let r = signed_square(draw());
    let s = acc.y + acc.factor * r;
    let vert = [vert[0] * s, vert[1] * s, vert[2] * s];
    let t = [v[0] + side[0], v[1] + side[1], v[2] + side[2]];
    [t[0] + vert[0], t[1] + vert[1], t[2] + vert[2]]
}

/// `CPnt3D::Normalize()` (zmath_pnt3d.cpp): in place, a zero vector left.
pub fn normalize(a: P) -> P {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    if l != 0.0 {
        let inv = 1.0f32 / l;
        [a[0] * inv, a[1] * inv, a[2] * inv]
    } else {
        a
    }
}

/// CZKit's fire direction for the player (HandleFireWeapon, the aim point valid and zoomed or in state 2; no turret):
/// `(m_1458 - fp)` normalised, turned into the body's frame by the conjugate of `m_quat`, perturbed, turned back by
/// `m_quat` (`CQuat::Apply` on VU0) -- one per projectile, each its two draws.
pub fn fire_dir(vu0: &mut crate::body::Vu0, quat: &crate::body::Quat, point: P, fp: P, acc: &Accuracy, draw: &mut dyn FnMut() -> i32) -> R<P> {
    let v = normalize([point[0] - fp[0], point[1] - fp[1], point[2] - fp[2]]);
    let q = quat.0;
    let c = crate::body::Quat([-q[0], -q[1], -q[2], q[3]]);
    let local = vu0.apply(&c, v).ok_or("CQuat::Apply's VU0 run")?;
    let p = perturb(acc, local, draw);
    vu0.apply(quat, p).ok_or("CQuat::Apply's VU0 run")
}
