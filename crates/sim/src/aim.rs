//! The player's aim (lane S18), written from the decomp's `zseal/seal_weapon.cpp` (SetAimPointW,
//! UpdateAimDir with its inlines CurAimPos / CurFirePos / AimAttainable, CalcAimGoal,
//! UpdateAimParams' GetNodePos), `zseal/seal_env.cpp` (CalcGoalDir, AimWeapon) and
//! `zbody/bone_math.cpp` (ClipToBox, Intercept), `zmath` (CPnt3D::Normalize, CQuat::MakeYXRot): the
//! aim's point and goal, `m_aim_dir`, `m_curr_aimpos` / `m_curr_firepos` -- held to the port's
//! `[sim] A<p|u|w|q>` lines (socom-port lane S18: SetAimPointW, UpdateAimDir, AimWeapon,
//! UpdateAimParams with the aim's state before and after each).
//!
//! What it reads: the reticle's point and normal the camera's CheckDIShoot hands SetAimPointW (lane
//! S20: `crate::shoot`, its ray through the world), the body's place, quaternion and state, its posed
//! parts (`crate::pose::Parts`: PartInSpace of the gear part in hand) and the weapon model's
//! `aimpoint` / `firepoint` nodes' translations (lane S20: [`Points`], off the kit's weapon models);
//! prone, the camera's z axis and the ground's normal (AimAttainable).

use crate::body::{Quat, Vu0};
use crate::pose::Parts;

type R<T> = Result<T, &'static str>;

thread_local! {
    static CONTROL: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// A negative control for the tests: 1 UpdateAimDir keeps the aim point's own x and z (the game
/// takes the body's); 2 (lane S20) the prone aim always attainable; 3 (lane S22) the prone aim's
/// ground the altitude's normal, not `m_1344`; 0 none.
pub fn set_control(k: u8) {
    CONTROL.with(|c| c.set(k));
}
pub(crate) fn control() -> u8 {
    CONTROL.with(|c| c.get())
}
type P = [f32; 3];

/// theCharacterDynamics' aim limits (dynamics.rdr's `max_aim_pitch` ... `prone_max_aim_yaw`, in
/// degrees there, radians here; and their cosines -- the prone pair's are sines, as the game's).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    pub max_pitch: f32,
    pub min_pitch: f32,
    pub max_yaw: f32,
    pub prone_max_pitch: f32,
    pub prone_min_pitch: f32,
    pub prone_max_yaw: f32,
    pub cos_max_pitch: f32,
    pub cos_min_pitch: f32,
    pub cos_max_yaw: f32,
    pub cos_prone_max_pitch: f32,
    pub cos_prone_min_pitch: f32,
    pub cos_prone_max_yaw: f32,
    /// (lane ai28) the head's look limits (theCharacterDynamics +0x74..0x7C: `max_look_pitch`, `min_look_pitch`,
    /// `max_look_yaw`) and their cosines (+0xAC..0xB4) -- CLook::SetLookDir's
    pub look_up: f32,
    pub look_down: f32,
    pub look_yaw: f32,
    pub cos_look_up: f32,
    pub cos_look_down: f32,
    pub cos_look_yaw: f32,
}

const DEG2RAD: f32 = 0.017453292;

impl Limits {
    /// CCharacterDynamics' reader (seal_dyn.cpp) over the constructor's defaults.
    pub fn read(rdr: &gamez::rdr::Value) -> Limits {
        let get = |t: &[u8], d: f32| {
            let mut v = [0f32];
            if gamez::rdr::find_real(rdr, t, &mut v) { DEG2RAD * v[0] } else { d }
        };
        let max_pitch = get(b"max_aim_pitch", 1.4835298);
        let min_pitch = get(b"min_aim_pitch", -1.4835298);
        let max_yaw = get(b"max_aim_yaw", 1.4835298);
        let prone_max_pitch = get(b"prone_max_aim_pitch", 0.34906584);
        let prone_min_pitch = get(b"prone_min_aim_pitch", -0.34906584);
        let prone_max_yaw = get(b"prone_max_aim_yaw", 0.78539819);
        let look_up = get(b"max_look_pitch", 1.5533431);
        let look_down = get(b"min_look_pitch", -1.5533431);
        let look_yaw = get(b"max_look_yaw", 1.5533431);
        Limits {
            max_pitch,
            min_pitch,
            max_yaw,
            prone_max_pitch,
            prone_min_pitch,
            prone_max_yaw,
            cos_max_pitch: max_pitch.cos(),
            cos_min_pitch: min_pitch.cos(),
            cos_max_yaw: max_yaw.cos(),
            cos_prone_max_pitch: prone_max_pitch.sin(),
            cos_prone_min_pitch: prone_min_pitch.sin(),
            cos_prone_max_yaw: prone_max_yaw.cos(),
            look_up,
            look_down,
            look_yaw,
            cos_look_up: look_up.cos(),
            cos_look_down: look_down.cos(),
            cos_look_yaw: look_yaw.cos(),
        }
    }
}

/// The aim's state on the body (MW 0x1440-0x14BF and the bits at 0x105F, 0x1090's).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Aim {
    pub point_valid: bool,
    pub have_norm: bool,
    /// The goal's flag (0x105F bit 3).
    pub goal_valid: bool,
    pub dir: P,
    pub goal: P,
    /// m_1458 (the aim point), m_1464 (the reticle's), m_1470 (the normal), and their copies
    /// PrePostTick keeps.
    pub point: P,
    pub reticle: P,
    pub norm: P,
    pub prev_point: P,
    pub prev_reticle: P,
    pub prev_norm: P,
    pub prev_have_norm: bool,
    pub aimpt: bool,
    pub aimpos: P,
    pub firept: bool,
    pub firepos: P,
    /// (lane n37) the firepoint node as UpdateAimParams last found it: its own translation (`m_curr_firept->m_matrix[3]`,
    /// the fire anim's point argument) and its gear part's turn in the body (PartInSpace's rotation) -- with the body's,
    /// the node's world turn (the node's own turn taken as none)
    pub fire_local: P,
    pub fire_rot: [f32; 4],
    /// (lane n37) GetFirepointNode(0)'s place: the gear part's own origin as an offset from the body, turned into the
    /// world's axes (as `firepos`: the anims put the flash at this node turned onto `fire_local`)
    pub fire_node: P,
}

/// What UpdateAimDir reads off the body besides the aim.
#[derive(Clone, Copy, Debug)]
pub struct Body {
    pub pos_w: P,
    /// m_quat (x, y, z, w).
    pub quat: [f32; 4],
    pub state: i32,
    /// PeekBaseState() (state 3's base).
    pub base_state: i32,
    pub vel_m: P,
    /// Lane S20, for the prone aim (AimAttainable): the camera's z axis (`m_matrix` row 2, the
    /// camera node's +0x20) and the ground's normal under the SEAL (`m_1344`). `None`: not known
    /// (a prone UpdateAimDir refused).
    pub cam_z: Option<P>,
    pub ground: Option<P>,
}

/// CPnt3D::Normalize: unchanged when zero.
fn normalize(v: P) -> P {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len != 0.0 {
        let inv = 1.0f32 / len;
        [v[0] * inv, v[1] * inv, v[2] * inv]
    } else {
        v
    }
}

/// SafeAcos (bone_math.cpp's, seal_env.cpp's).
fn safe_acos(c: f32) -> f32 {
    if c >= 1.0 {
        0.0
    } else if c <= -1.0 {
        3.1415927
    } else {
        c.acos()
    }
}

/// Intercept(bound, a1, b1, a2, b2).
fn intercept(bound: f32, a1: f32, b1: f32, a2: f32, b2: f32) -> f32 {
    if a1 == b1 {
        bound
    } else {
        let t = (bound - a1) / (b1 - a1);
        a2 + t * (b2 - a2)
    }
}

/// ClipToBox(a, b, out, y0, y1, x0, x1): b's x and y kept inside the box, else the segment from a
/// clipped to its edge (the out's z untouched: the caller's).
fn clip_to_box(a: [f32; 2], b: [f32; 2], y0: f32, y1: f32, x0: f32, x1: f32) -> [f32; 2] {
    let (bx, by) = (b[0], b[1]);
    let in_y0 = by <= y0;
    let in_y1 = !(by < y1);
    let in_x0 = bx <= x0;
    let in_x1 = !(bx < x1);
    if in_y0 && in_y1 && in_x0 && in_x1 {
        return b;
    }
    let x_at_y0 = if !in_y0 { intercept(y0, a[1], by, a[0], bx) } else { bx };
    let x_at_y1 = if !in_y1 { intercept(y1, a[1], by, a[0], bx) } else { bx };
    let y_at_x0 = if !in_x0 { intercept(x0, a[0], bx, a[1], by) } else { by };
    let y_at_x1 = if !in_x1 { intercept(x1, a[0], bx, a[1], by) } else { by };
    if !in_y0 {
        if !in_x0 {
            if !(x_at_y0 <= x0) && !(y_at_x0 <= y0) {
                return [x0, y0];
            }
            if !(x_at_y0 <= x0) {
                return [x0, y_at_x0];
            }
            return [x_at_y0, y0];
        }
        if !in_x1 {
            if x_at_y0 < x1 && !(y_at_x1 <= y0) {
                return [x1, y0];
            }
            if x_at_y0 < x1 {
                return [x1, y_at_x1];
            }
            return [x_at_y0, y0];
        }
        return [x_at_y0, y0];
    }
    if !in_y1 {
        if !in_x0 {
            if !(x_at_y1 <= x0) && y_at_x0 < y1 {
                return [x0, y1];
            }
            if !(x_at_y1 <= x0) {
                return [x0, y_at_x0];
            }
            return [x_at_y1, y1];
        }
        if !in_x1 {
            if x_at_y1 < x1 && y_at_x0 < y1 {
                return [x1, y1];
            }
            if x_at_y1 < x1 {
                return [x1, y_at_x1];
            }
            return [x_at_y1, y1];
        }
        return [x_at_y1, y1];
    }
    if !in_x0 {
        return [x0, y_at_x0];
    }
    if !in_x1 {
        return [x1, y_at_x1];
    }
    b
}

/// CQuat::MakeYXRot(a, b) (x, y, z, w).
fn make_yx_rot(a: f32, b: f32) -> [f32; 4] {
    let h = 0.5f32 * a;
    let (sa, ca) = (h.sin(), h.cos());
    let h = 0.5f32 * b;
    let (sb, cb) = (h.sin(), h.cos());
    [ca * sb, sa * cb, -sa * sb, ca * cb]
}

/// `CZSealBody::CalcGoalDir(cur, dir, goal, up, down, left, right)` (OVL2 0x5AE040): the direction
/// itself within the limits (true), else the clipped angles' YX rotation of -z (false).
pub fn calc_goal_dir(vu0: &mut Vu0, cur: P, dir: P, up: f32, down: f32, left: f32, right: f32) -> R<(bool, P)> {
    let len = (dir[0] * dir[0] + dir[2] * dir[2]).sqrt();
    let c = if len != 0.0 { -dir[2] / len } else { 1.0 };
    let mut ax = safe_acos(c);
    if dir[0] < 0.0 {
        ax = -ax;
    }
    let mut ay = safe_acos(len);
    if dir[1] < 0.0 {
        ay = -ay;
    }
    // Dot(*dir, unit_z)
    let dot = dir[0] * 0.0 + dir[1] * 0.0 + dir[2] * 1.0;
    if dot > 0.8 {
        if cur[0] > 0.0 && ax < 0.0 {
            ax += 6.2831855;
        } else if cur[0] < 0.0 && ax > 0.0 {
            ax -= 6.2831855;
        }
    }
    let mut ok = true;
    if ay > up || ay < down {
        ok = false;
    }
    if ax > right || ax < left {
        ok = false;
    }
    if ok {
        return Ok((true, dir));
    }
    let cl = clip_to_box([0.0, 0.0], [ax, ay], up, down, right, left);
    let q = make_yx_rot(-cl[0], cl[1]);
    let g = vu0.apply(&Quat(q), [0.0, 0.0, -1.0]).ok_or("CQuat::Apply")?;
    Ok((false, g))
}

impl Aim {
    /// `CalcAimGoal(&m_aim_dir, dir, &m_aim_goal)` (OVL2 0x5DF600): the stance's limits (state 3
    /// by its base), the direction the goal inside them, else CalcGoalDir's; the goal's flag.
    pub fn calc_aim_goal(&mut self, vu0: &mut Vu0, lim: &Limits, b: &Body, dir: P) -> R<bool> {
        let state = if b.state == 3 { b.base_state } else { b.state };
        let (max_p, min_p, max_y, up, down, side) = match state {
            0 | 1 | 6 => (lim.cos_max_pitch, lim.cos_min_pitch, lim.cos_max_yaw, lim.max_pitch, lim.min_pitch, lim.max_yaw),
            2 => (
                lim.cos_prone_max_pitch,
                lim.cos_prone_min_pitch,
                lim.cos_prone_max_yaw,
                lim.prone_max_pitch,
                lim.prone_min_pitch,
                lim.prone_max_yaw,
            ),
            _ => {
                self.goal_valid = false;
                return Ok(false);
            }
        };
        let mut ok = true;
        let len = (dir[0] * dir[0] + dir[2] * dir[2]).sqrt();
        let yaw = if len != 0.0 { -dir[2] / len } else { 1.0 };
        if dir[1] >= 0.0 {
            if len < max_p {
                ok = false;
            }
        } else if len < min_p {
            ok = false;
        }
        if yaw < max_y {
            ok = false;
        }
        if ok {
            self.goal = dir;
            self.goal_valid = true;
            return Ok(true);
        }
        let (r, g) = calc_goal_dir(vu0, self.dir, dir, up, down, -side, side)?;
        self.goal = g;
        self.goal_valid = r;
        Ok(r)
    }

    /// `UpdateAimDir(keep)` (OVL2 0x5DEEC0): with a valid aim point, the reticle's point seen from
    /// the aim point's height above the body's own place, turned into the body's frame (m_quat's
    /// conjugate) and normalised, the goal along it. `keep` is unread (SOCOM 1's).
    pub fn update_aim_dir(&mut self, vu0: &mut Vu0, lim: &Limits, b: &Body) -> R<bool> {
        if !self.point_valid {
            return Ok(false);
        }
        // CurAimPos, else CurFirePos (the point's lookups by name past m_curr_aimpt not written)
        let mut aimpos = if self.aimpt {
            let p = self.aimpos;
            [p[0] + b.pos_w[0], p[1] + b.pos_w[1], p[2] + b.pos_w[2]]
        } else {
            return Err("UpdateAimDir without m_curr_aimpt (GetFirepointPos by name): not written");
        };
        if CONTROL.with(|c| c.get()) != 1 {
            aimpos[0] = b.pos_w[0];
            aimpos[2] = b.pos_w[2];
        }
        let pt = self.reticle;
        let q = Quat([-b.quat[0], -b.quat[1], -b.quat[2], b.quat[3]]);
        let d = [pt[0] - aimpos[0], pt[1] - aimpos[1], pt[2] - aimpos[2]];
        let mut dir = normalize(vu0.apply(&q, d).ok_or("CQuat::Apply")?);
        if b.state == 2 || (b.state == 3 && b.base_state == 2) {
            // (lane S20) AimAttainable: still, the camera's reversed z against the ground's normal
            // within the prone pitch's sines -- else the aim's point, normal and reticle put back
            let v = b.vel_m;
            if v[0] * v[0] + v[1] * v[1] + v[2] * v[2] < 0.001 {
                let (Some(c), Some(g)) = (b.cam_z, b.ground) else {
                    return Err("UpdateAimDir prone without the camera's direction or the ground's normal");
                };
                let p = [-c[0], -c[1], -c[2]];
                let d = p[0] * g[0] + p[1] * g[1] + p[2] * g[2];
                if CONTROL.with(|c| c.get()) != 2 && (d < lim.cos_prone_min_pitch || !(d <= lim.cos_prone_max_pitch)) {
                    self.point = self.prev_point;
                    self.norm = self.prev_norm;
                    self.reticle = self.prev_reticle;
                    self.have_norm = self.prev_have_norm;
                }
            }
            let pt = self.reticle;
            let d = [pt[0] - aimpos[0], pt[1] - aimpos[1], pt[2] - aimpos[2]];
            dir = normalize(vu0.apply(&q, d).ok_or("CQuat::Apply")?);
        }
        self.calc_aim_goal(vu0, lim, b, dir)
    }

    /// `SetAimPointW(aimpt, aimnorm, keep)` (OVL2 0x5DF4E0): the point kept (the reticle's too
    /// unless `keep`), the normal when there is one, then UpdateAimDir; with no point the aim
    /// invalid and the goal along -z.
    pub fn set_aim_point_w(&mut self, vu0: &mut Vu0, lim: &Limits, b: &Body, pt: Option<P>, norm: Option<P>, keep: bool) -> R<bool> {
        let Some(pt) = pt else {
            self.have_norm = false;
            self.point_valid = false;
            self.calc_aim_goal(vu0, lim, b, [0.0, 0.0, -1.0])?;
            return Ok(false);
        };
        self.point = pt;
        self.point_valid = true;
        if !keep {
            self.reticle = pt;
        }
        match norm {
            Some(n) => {
                self.norm = n;
                self.have_norm = true;
            }
            None => self.have_norm = false,
        }
        self.update_aim_dir(vu0, lim, b)
    }

    /// (lane ai21) func_005DEE90 (seal_weapon.cpp, OVL2 0x5DEE90): `m_aim_dir . m_aim_goal` -- FireWhenReady's aim test
    /// through func_0060F9B0 (a turret's 1 is the caller's).
    pub fn dot(&self) -> f32 {
        let (d, g) = (self.dir, self.goal);
        d[0] * g[0] + d[1] * g[1] + d[2] * g[2]
    }

    /// (lane ai21) func_0060FA90 (seal_ai.cpp's extern, OVL2 0x60FA90) on the body: `SetAimPointW(point, NULL, false)`
    /// and its answer -- the controller's own copy (m_7b0 1 with the point, 2 and the unit -z without) is the caller's.
    pub fn ai_aim_at(&mut self, vu0: &mut Vu0, lim: &Limits, b: &Body, point: Option<P>) -> R<bool> {
        self.set_aim_point_w(vu0, lim, b, point, None, false)
    }

    /// `AimWeapon()` (OVL2 0x5A8790): the rifle's or the pistol's part in space, its x axis the
    /// aim's direction; any other item straight ahead.
    pub fn aim_weapon(&mut self, vu0: &mut Vu0, parts: &Parts, item: u8) -> R<()> {
        // (lane aibody20) `m_item_gear[m_item].m_part`: the slot's part by its id (AddWeapon's rifle 28, pistol 29 --
        // `kit_first_frame`'s), not by its node's name: an unarmed SEAL's parts have no node (the Informant's pistol,
        // item 2 after its binoculars' FirstFrame) and PartInSpace reads the part's own pose all the same. A slot
        // with no part at all returns before writing the CQuat (refused).
        let id = match item {
            1 => crate::pose::N - 4,
            2 => crate::pose::N - 3,
            4 => return Err("AimWeapon with the launcher (its gear part): not written"),
            _ => {
                self.dir = [0.0, 0.0, -1.0];
                return Ok(());
            }
        };
        if parts.part(id).is_none() {
            return Err("AimWeapon: no gear part (PartInSpace leaves the CQuat unwritten)");
        }
        let (_, q) = parts.part_in_space(vu0, id, None)?;
        self.dir = vu0.apply(&Quat(q), [1.0, 0.0, 0.0]).ok_or("CQuat::Apply")?;
        Ok(())
    }

    /// PrePostTick's copies before UpdateAimParams.
    pub fn keep_prev(&mut self) {
        self.prev_point = self.point;
        self.prev_norm = self.norm;
        self.prev_reticle = self.reticle;
        self.prev_have_norm = self.have_norm;
    }

    /// `UpdateAimParams()`'s positions (OVL2 0x5DF450: GetNodePos(node, pos, false) of the aim and
    /// fire points): the node's translation as an offset from the item's gear part, PartInSpace,
    /// turned into the world's axes by the body's node (its rotation: `quat`); `aim` / `fire` the
    /// nodes' translations (None: no node, the position unchanged; a node found marks
    /// `m_curr_aimpt` / `m_curr_firept` set).
    /// `fc` is the kit's current item's fire class (`m_kit.GetCurItemFireClass()`, not `m_item`:
    /// the swap's first frames differ) -- 0 takes whichever weapon the right hand holds.
    pub fn update_aim_params(&mut self, vu0: &mut Vu0, parts: &Parts, fc: u8, quat: [f32; 4], aim: Option<P>, fire: Option<P>) -> R<()> {
        let in_hand = |n: &str| {
            let rh = crate::pose::named(parts, "rhand");
            crate::pose::named(parts, n)
                .and_then(|i| parts.parts[i].as_ref())
                .is_some_and(|p| rh.is_some_and(|h| p.parent == h as i32))
        };
        // GetNodePos(null) answers false: with neither node (an unarmed SEAL's gear part has none -- GetFirepointNode
        // answers the part's null node) both positions stay as they were, whatever the fire class
        if aim.is_none() && fire.is_none() {
            self.aimpt = false;
            self.firept = false;
            return Ok(());
        }
        let fc = match fc {
            0 if in_hand("rifle") => 1,
            0 if in_hand("pistol") => 2,
            f => f,
        };
        let name = match fc {
            1 => "rifle",
            2 => "pistol",
            // (lane S22) a grenade's (fire class 3): its gear part has no node (InitItemModel hangs
            // none for "grenade", the record's PN line names no such part) -- GetNodePos answers
            // false and both points stay as they were; the cached nodes are kept
            3 if crate::pose::named(parts, "grenade").is_none() => {
                self.aimpt = aim.is_some();
                self.firept = fire.is_some();
                return Ok(());
            }
            _ => return Err("UpdateAimParams with a fire class other than the rifle's, the pistol's or a node-less grenade's: not written"),
        };
        let id = crate::pose::named(parts, name).ok_or("the gear part's name")?;
        // (lane n36) the part's node let go (DropItem: the weapon's node handed to its pickup) -- GetNodePos answers false
        // and both positions stay as they were (the dead player's aim frozen where the weapon left the hand)
        if parts.parts[id].as_ref().is_none_or(|p| p.node_t.is_none()) {
            self.aimpt = aim.is_some();
            self.firept = fire.is_some();
            return Ok(());
        }
        let mut m = gamez::chars::IDENTITY;
        gamez::chars::quat_to_matrix(&quat, &mut m);
        let mut rot = self.fire_rot;
        let mut place = |vu0: &mut Vu0, off: P| -> R<P> {
            let (p, q) = parts.part_in_space(vu0, id, Some(off))?;
            rot = q;
            // TransformVectors: the rows' 3x3 part
            Ok(std::array::from_fn(|c| {
                let a = p[0] * m[c];
                let b = p[1] * m[4 + c];
                let d = p[2] * m[8 + c];
                a + b + d
            }))
        };
        // (the nodes looked up by name the first time: GetFirepointNode -- the pointers kept)
        self.aimpt = aim.is_some();
        self.firept = fire.is_some();
        if let Some(o) = aim {
            self.aimpos = place(vu0, o)?;
        }
        if let Some(o) = fire {
            self.firepos = place(vu0, o)?;
            self.fire_node = place(vu0, [0.0; 3])?;
            self.fire_local = o;
            self.fire_rot = rot;
        }
        Ok(())
    }
}

/// The weapon models' aim and fire points (lane S20): for each fire class, the node of the gear
/// part the kit hangs its item on (`m_item_gear[fc].m_part->m_node`: ReParentToRifle /
/// ReParentToPistol hang the first primary's, pistol's and launcher's `CZKit::InitItemModel`
/// instance there) and its direct children `aimpoint` and `firepoint` (`CNode::FindChild(name,
/// false)`): their translations (`m_matrix` row 3). `None` where the class has no part or model,
/// or the model no such child -- GetFirepointNode's null.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Points {
    pub by_fc: [[Option<P>; 2]; 5],
}

impl Points {
    /// From the kit's items' ids (`items`, -1 empty), each id's model name (`model`: zweapon.rdr's
    /// `ModelName`) and the world's models: the first item of fire class 1, 2 and 4 (GetPrimaryIndex,
    /// GetSecondaryIndex, GetClass145Index). The instance at the origin is the model's node and
    /// children as they are (CreateInstance copies them).
    pub fn read(assets: &gamez::world::Assets, items: &[i32], model: &dyn Fn(u8) -> Option<Vec<u8>>) -> Points {
        let mut p = Points::default();
        for fc in [1u8, 2, 4] {
            let Some(id) = items.iter().find(|&&i| i >= 0 && gamez::chars::fire_class(i as u8) == fc) else { continue };
            let Some(name) = model(*id as u8) else { continue };
            let Some((l, m)) = assets.find_model(&name) else { continue };
            let node = &assets.libs[l].models[m].node;
            for (k, n) in [b"aimpoint".as_slice(), b"firepoint"].iter().enumerate() {
                p.by_fc[fc as usize][k] = node.children.iter().find(|c| c.name == *n).map(|c| {
                    let m = c.matrix();
                    [m[12], m[13], m[14]]
                });
            }
        }
        p
    }

    /// `GetFirepointNode(name)` with the kit's current fire class: the class whose node it is
    /// (`which` 0 the aim point, 1 the fire point), or none.
    pub fn lookup(&self, fc: u8, which: usize) -> Option<u8> {
        self.by_fc.get(fc as usize).and_then(|c| c[which]).map(|_| fc)
    }

    /// The translation of a looked-up node.
    pub fn node(&self, at: Option<u8>, which: usize) -> Option<P> {
        at.and_then(|fc| self.by_fc[fc as usize][which])
    }
}
