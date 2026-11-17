//! The blend machine against the port's record (lane S4): the player's body choosing its own anims
//! frame by frame from the pad's throttles and the stance button, held to the record's `k<phase>`
//! lines and its `m_velM`.
//!
//! Per frame: the stance button (`crate::stance`) into `m_desiredState`; PreTick's UpdateStance and
//! the peek's step (compared with `ka`); PreTick's throttle cuts over this side's stack
//! (`body::pre_tick_cuts`, the blend tests and CanTurn this side's) against the `a` line's; Tick's
//! anim step (`Body::tick_anim`), Tick_0's velocity (`Body::tick0`) and the interpolations' run-down
//! (compared with `kb` and the `b` line's velM); the frame's end against `ke`.
//!
//! Free (`resync` false): the machine runs on its own state from the first frame to the end, the
//! first divergence or refusal ending the run. Resynced: after a divergence or a refusal the record's
//! `ke` is taken and the run goes on -- the report says how many frames ran in each stretch.
//!
//! Inputs from the record: the controller's throttles (`thr`: lanes S1/S2 hold this side's to them on
//! every frame), the stance button's pressure, `m_1368`/`m_f7c`, the ground (`m_airborne` after
//! PostCheckDIDown, the altitude's normal for the slope), the water, the item and weapon, the bound
//! set, the overlay and jump bits, the frame's dT.

use crate::blend::{Blend, flag};
use crate::machine::{Body, Ctx, Env};
use crate::record::{Frame, Phase, Record};
use std::collections::BTreeMap;

type R<T> = Result<T, &'static str>;

#[derive(Debug, Default)]
pub struct Report {
    pub frames: usize,
    /// Lane S8: the record brackets PickVariant (its draws are taken from it, not the stacks);
    /// weighted picks made here from the port's draws, equal to the port's, the port's draws not
    /// made here; the first difference.
    pub variant_lines: bool,
    pub draws: usize,
    pub draws_same: usize,
    pub draws_left: usize,
    pub first_draw_diff: Option<(usize, String)>,
    /// Frames the body's PreTick ran (UpdateStance) and Tick's anim step ran.
    pub pre: usize,
    pub ticked: usize,
    pub a_same: usize,
    pub b_same: usize,
    pub e_same: usize,
    pub vel_same: usize,
    pub cuts_same: usize,
    pub stance_changes: usize,
    pub first_a_diff: Option<(usize, String)>,
    pub first_b_diff: Option<(usize, String)>,
    pub first_vel_diff: Option<(usize, String)>,
    pub first_cut_diff: Option<(usize, String)>,
    /// Lane S14: the kit against the record's `W` lines (after PreTick and PrePostTick) and the
    /// machine against `kd` (after PrePostTick: the kit's Tick pushes the reload there), with the
    /// kit modelled; the first differences.
    pub kit_n: usize,
    pub kit_same: usize,
    pub first_kit_diff: Option<(usize, String)>,
    pub d_n: usize,
    pub d_same: usize,
    pub first_d_diff: Option<(usize, String)>,
    /// Lane S16: the weapon-up's weight this side's against the `b` line's `ws` (before Tick).
    pub wep_n: usize,
    pub wep_same: usize,
    pub first_wep_diff: Option<(usize, String)>,
    /// Lane S16: ticked frames ending with this side's blend overlay set, and the overlays begun
    /// (by type).
    pub ov_frames: usize,
    pub ov_begun: BTreeMap<i32, u32>,
    pub refused: BTreeMap<&'static str, usize>,
    pub first_refused: Option<(usize, &'static str)>,
    /// Resynced runs: (first frame, frames run) of each stretch the machine ran on its own.
    pub stretches: Vec<(usize, usize)>,
    pub resyncs: usize,
    /// OKToStand's and func_0054D620's rays cast this side (their hits against the port's: differing),
    /// and InStateCrouch's root height taken from whether the port cast OKToStand's ray.
    pub rays: usize,
    pub ray_diff: usize,
    pub root_from_ray: usize,
    /// This side's `m_velM` after Tick, by frame (the step's input: `step::run_chain_vel`).
    pub vel: BTreeMap<usize, [f32; 3]>,
    /// Lane S6, the pose run alongside ([`run_posed`]): frames posed, and each stage's lines equal
    /// (q after func_00577EA0, r after Tick_0, b after the smoothing, d after PrePostTick), the
    /// first differences, the pose's refusals; InStateCrouch's root tests answered from this side's
    /// parts and how many agree with the record's ray.
    pub posed: usize,
    pub pose_n: [usize; 4],
    pub pose_same: [usize; 4],
    pub first_pose_diff: [Option<(usize, String)>; 4],
    pub pose_refused: BTreeMap<&'static str, usize>,
    pub root_tests: usize,
    pub root_tests_agree: usize,
    /// The foot pin (func_0054EA80) on this side's parts: frames its gate was open, frames its step
    /// equals the record's m_f44 after Tick, the first difference; the steps by frame (the step's).
    pub pins: usize,
    pub pins_same: usize,
    pub first_pin_diff: Option<(usize, String)>,
    pub pin_f44: BTreeMap<usize, [f32; 3]>,
    /// Lane S8, [`run_posed_free`]: Tick's `m_velR` (after the anim step: `body::tick_turn_cut` on the
    /// machine's `m_23c`, times turn_maxrate) and the quaternion ComputeNextPosition leaves
    /// (`body::next_quat` chained from the record's first), each against the record's; the first
    /// differences.
    /// Lane S8: frames PostCheckDIDown ran here (the fall's state the record's at Tick's start),
    /// and those whose fall after Tick -- m_airborne, m_133c, m_alt, m_135c, m_1360, bits 9 and 10,
    /// m_jumped -- equals the record's; the first difference.
    pub fall_n: usize,
    pub fall_same: usize,
    /// Frames with bit 9 whose m_alt Tick_0's root follow (func_0059B870) moved: m_alt not compared.
    pub fall_alt_root: usize,
    pub first_fall_diff: Option<(usize, String)>,
    pub velr_n: usize,
    pub velr_same: usize,
    pub quat_n: usize,
    pub quat_same: usize,
    pub first_velr_diff: Option<(usize, String)>,
    pub first_quat_diff: Option<(usize, String)>,
    /// The parts after each frame's Tick (ComputeNextPosition's foot pin and PostPreTick's probes
    /// read them).
    pub parts: BTreeMap<usize, crate::pose::Parts>,
}

/// The pose's state across frames (lane S6): the parts and the blender.
pub struct PoseState {
    pub parts: crate::pose::Parts,
    pub bl: crate::pose::Blender,
    /// The foot pin's latches (func_0054EA80).
    pub pin: crate::pose::FootPin,
    /// `data_003F3430` (OVL1): the foot's spot along its part; the pin refused without it.
    pub along: Option<f32>,
    /// The record's part names (for a fresh start).
    pub names: Vec<(i32, i32, String)>,
    /// Lane S8 ([`run_posed_free`]): dynamics.rdr's `turn_maxrate` -- Tick's turn (`m_velR`, the
    /// pose's lean) and ComputeNextPosition's quaternion (the tilt's) run here from the machine's
    /// `m_23c`, not taken from the record; and the quaternion so far.
    pub turn_rate: Option<f32>,
    pub quat: Option<crate::body::Quat>,
}

/// An [`Env`] whose root is this side's pose: `root_pos` poses the top blend (func_00577EA0) on the
/// parts, `root_below` reads the parts' root (the last frame's smoothed pose) -- and asks the inner
/// environment too, to count agreement.
struct PoseEnv<'a, 'p> {
    inner: Box<dyn Env + 'a>,
    ps: &'p mut PoseState,
    motion: &'a gamez::motion::Motion,
    interpolate: bool,
    posed: bool,
    err: Option<&'static str>,
    root_tests: usize,
    root_agree: usize,
}

impl PoseEnv<'_, '_> {
    fn pose(&mut self, b: &Body, top: &Blend) -> R<()> {
        let cx = crate::pose::Ctx {
            motion: self.motion,
            interpolate: self.interpolate,
            item: b.item as u8,
            // (lane S16: IsChangingWeapons(true) as Tick_0 leaves the top blend)
            changing: b.changing_now.ok_or("IsChangingWeapons for the pose (refused in Tick_0)")?,
        };
        if b.item != 1 && b.item != 2 {
            return Err("the pose with an item other than the rifle or the pistol: not written");
        }
        if b.overlay && b.ov.is_none() {
            return Err("the body's overlay in the pose without its anim (a record without the ov group)");
        }
        crate::pose::pose(&mut self.ps.bl, &cx, &mut self.ps.parts, top, b.ov.as_ref(), b.animset & 8 != 0)
    }
    fn root(&self) -> R<[f32; 3]> {
        let i = crate::pose::named(&self.ps.parts, "skel_root").ok_or("no root")?;
        Ok(self.ps.parts.parts[i].as_ref().ok_or("no root")?.pos)
    }
}

impl Env for PoseEnv<'_, '_> {
    fn ok_to_stand(&mut self, b: &Body, state: i32) -> R<bool> {
        self.inner.ok_to_stand(b, state)
    }
    fn probe_54d620(&mut self, b: &Body, back: f32, a: f32, h: f32) -> R<bool> {
        self.inner.probe_54d620(b, back, a, h)
    }
    fn head_room(&mut self, b: &Body) -> R<bool> {
        self.inner.head_room(b)
    }
    fn into_body(&mut self, b: &Body, v: [f32; 3]) -> R<[f32; 3]> {
        self.inner.into_body(b, v)
    }
    fn slope(&mut self, b: &Body, z: &mut f32, x: &mut f32) -> R<()> {
        self.inner.slope(b, z, x)
    }
    fn root_pos(&mut self, b: &Body, top: &Blend) -> R<[f32; 3]> {
        if !self.posed {
            self.posed = true;
            if let Err(e) = self.pose(b, top) {
                self.err = Some(e);
            }
        }
        if let Some(e) = self.err {
            return Err(e);
        }
        self.root()
    }
    fn save_overlay_parts(&mut self) -> R<()> {
        self.ps.parts.save_overlay_parts();
        Ok(())
    }
    fn root_below(&mut self, b: &Body, y: f32) -> R<bool> {
        let mine = self.root()?[1] < y;
        self.root_tests += 1;
        if self.inner.root_below(b, y) == Ok(mine) {
            self.root_agree += 1;
        }
        Ok(mine)
    }
    fn stats(&self) -> [usize; 3] {
        self.inner.stats()
    }
}

/// The record as the world the machine asks: the slope from the altitude's normal and the body's
/// quaternion before the tick (the node's matrix: `CQuat::ToMatrix`), the root from the top
/// blend's one anim (the pose of a single anim at its frame: `GetPosRaw`); OKToStand and
/// func_0054D620 refused (PartInSpace off the posed skeleton and their rays: not written yet).
pub struct RecEnv<'a> {
    pub motion: &'a gamez::motion::Motion,
    /// theCharacterDynamics' `m_minWaterFactor`, `m_waterFactorSlope`.
    pub water: [f32; 2],
    pub quat: [f32; 4],
    pub norm: [f32; 3],
}

impl Env for RecEnv<'_> {
    fn ok_to_stand(&mut self, _b: &Body, _state: i32) -> R<bool> {
        Err("OKToStand (PartInSpace of the hips and a camera-flagged ray): not written")
    }
    fn probe_54d620(&mut self, _b: &Body, _back: f32, _a: f32, _h: f32) -> R<bool> {
        Err("func_0054D620's probes: not written")
    }
    fn slope(&mut self, b: &Body, z: &mut f32, x: &mut f32) -> R<()> {
        slope(b, self.quat, self.norm, self.water, z, x)
    }
    fn root_pos(&mut self, _b: &Body, top: &Blend) -> R<[f32; 3]> {
        root_pos(self.motion, top)
    }
    fn root_below(&mut self, _b: &Body, _y: f32) -> R<bool> {
        Err("the posed root's height (the last frame's pose, smoothed): not written")
    }
}

/// [`RecEnv`] with the frame's grid queries: OKToStand's ray is the record's `[di]` I line of its
/// shape (a camera-flagged ray straight up from the SEAL's place to 19 -- 12 for a crouch -- over
/// it), its hits this side's (`crate::collide` on the game's VU0 programs) and their nearest
/// polygon's camera type the answer; the root's height under 9 (InStateCrouch's run) is whether the
/// game cast that ray at all -- the record's, counted in `root_from_ray`.
pub struct DiEnv<'a, 'w> {
    pub rec: RecEnv<'a>,
    pub pos: [f32; 3],
    pub lines: Vec<crate::collide::DiLine>,
    pub col: &'a mut crate::collide::Collide<'w>,
    pub vu0: &'a mut crate::body::Vu0,
    pub root_from_ray: usize,
    pub rays: usize,
    pub ray_diff: usize,
}

impl DiEnv<'_, '_> {
    fn ray(&self, h: f32) -> Option<usize> {
        let tip = h + self.pos[1];
        self.lines.iter().position(|l| {
            l.kind == b'I'
                && l.cam == Some(true)
                && l.set.tail[0].to_bits() == self.pos[0].to_bits()
                && l.set.tail[2].to_bits() == self.pos[2].to_bits()
                && l.set.tip[0].to_bits() == self.pos[0].to_bits()
                && l.set.tip[2].to_bits() == self.pos[2].to_bits()
                && l.set.tip[1].to_bits() == tip.to_bits()
        })
    }
}

impl Env for DiEnv<'_, '_> {
    /// The body's quaternion as Tick finds it (the record's after PreTick), its vector negated,
    /// applied on VU0.
    fn into_body(&mut self, _b: &Body, v: [f32; 3]) -> R<[f32; 3]> {
        let q = self.rec.quat;
        let inv = crate::body::Quat([-q[0], -q[1], -q[2], q[3]]);
        self.vu0.apply(&inv, v).ok_or("the VU0 program at 0x50")
    }
    /// func_0057F150's ray: the record's camera-flagged `I` line straight up 20 (its tail 1 over
    /// the head on the SEAL's axis -- PartInSpace of the head: the record's), its hits this side's;
    /// clear unless the nearest polygon's camera type is other than 1.
    fn head_room(&mut self, _b: &Body) -> R<bool> {
        let i = self
            .lines
            .iter()
            .position(|l| {
                l.kind == b'I'
                    && l.cam == Some(true)
                    && l.set.tail[0].to_bits() == l.set.tip[0].to_bits()
                    && l.set.tail[2].to_bits() == l.set.tip[2].to_bits()
                    && (l.set.tail[1] + 20.0).to_bits() == l.set.tip[1].to_bits()
            })
            .ok_or("func_0057F150's ray not in the record's grid queries")?;
        let l = self.lines.remove(i);
        let mut s = l.set.clone();
        self.col.camera_flag = true;
        self.col.intersect(self.vu0, &mut s, std::ptr::null());
        self.col.camera_flag = false;
        self.rays += 1;
        if s.hits.len() != l.hits.len() {
            self.ray_diff += 1;
        }
        Ok(match s.nearest() {
            Some(hit) => (hit.flags >> 18) & 3 == 1,
            None => true,
        })
    }
    fn ok_to_stand(&mut self, _b: &Body, state: i32) -> R<bool> {
        let h = if state == 1 { 12.0 } else { 19.0 };
        let i = self.ray(h).ok_or("OKToStand's ray not in the record's grid queries")?;
        let l = self.lines.remove(i);
        let mut s = l.set.clone();
        self.col.camera_flag = true;
        self.col.intersect(self.vu0, &mut s, std::ptr::null());
        self.col.camera_flag = false;
        self.rays += 1;
        if s.hits.len() != l.hits.len() {
            self.ray_diff += 1;
        }
        Ok(match s.nearest() {
            Some(hit) => (hit.flags >> 18) & 3 == 1,
            None => true,
        })
    }
    fn probe_54d620(&mut self, _b: &Body, _back: f32, _a: f32, h: f32) -> R<bool> {
        // the batch of two type-2 sets from the SEAL's place risen by h (the record's tips: the
        // facing tilted onto the ground by CQuat::Align, not written here)
        let tail = [self.pos[0], self.pos[1] + h, self.pos[2]];
        let same = |a: &[f32; 3], b: &[f32; 3]| a.map(f32::to_bits) == b.map(f32::to_bits);
        let i = (0..self.lines.len().saturating_sub(1))
            .find(|&i| {
                let (l0, l1) = (&self.lines[i], &self.lines[i + 1]);
                l0.kind == b'B'
                    && l1.kind == b'B'
                    && l0.set.ty() == 2
                    && l1.set.ty() == 2
                    && same(&l0.set.tail, &tail)
                    && same(&l1.set.tail, &tail)
            })
            .ok_or("func_0054D620's rays not in the record's grid queries")?;
        let lines: Vec<_> = self.lines.drain(i..i + 2).collect();
        let mut sets: Vec<crate::collide::Set> = lines.iter().map(|l| l.set.clone()).collect();
        self.col.batch(self.vu0, &mut sets, &[std::ptr::null(), std::ptr::null()]);
        self.rays += 2;
        for (s, l) in sets.iter().zip(&lines) {
            if s.hits.len() != l.hits.len() {
                self.ray_diff += 1;
            }
        }
        let m = self.col.materials.ok_or("the materials")?;
        let any = sets.iter().any(|s| {
            s.hits.iter().any(|h| {
                let mat = m.ex(m.of_poly(h.material()));
                !(mat.volumetric || mat.liquid || (mat.penetration == 1.0 && !mat.pickup))
            })
        });
        Ok(any)
    }
    fn slope(&mut self, b: &Body, z: &mut f32, x: &mut f32) -> R<()> {
        self.rec.slope(b, z, x)
    }
    fn root_pos(&mut self, b: &Body, top: &Blend) -> R<[f32; 3]> {
        self.rec.root_pos(b, top)
    }
    fn stats(&self) -> [usize; 3] {
        [self.rays, self.ray_diff, self.root_from_ray]
    }
    fn root_below(&mut self, _b: &Body, y: f32) -> R<bool> {
        if y != 9.0 {
            return Err("a root height test other than InStateCrouch's");
        }
        self.root_from_ray += 1;
        Ok(self.ray(19.0).is_some())
    }
}

/// The pose's root (`m_root->m_pos` after func_00577EA0) for a blend of one anim: the script's
/// skel_root between its frame and the next (AnimBlend leaves a single anim as it is).
pub fn root_pos(m: &gamez::motion::Motion, top: &Blend) -> R<[f32; 3]> {
    if top.anims.len() != 1 {
        return Err("the root of a blend of several anims (CSealAnim::AnimBlend): not written");
    }
    let a = &top.anims[0];
    if !a.overlays.is_empty() {
        return Err("the root under an anim's overlays: not written");
    }
    let c = a.script.ok_or("no script")?.get(m).ok_or("a script the archives lack")?;
    let root = c.root.and_then(|r| c.objects.get(r)).ok_or("no skel_root")?;
    root.pos_raw(a.frame as i32, a.frame as i32 + 1, a.ffrac)
        .ok_or("the root's track ends")
}

/// `func_005B56C0`: each throttle turned down by the ground's slope along its axis (the body's x for
/// the side throttle, its -z for the move throttle: rows of `CQuat::ToMatrix`), squared; the water's
/// slowing first (dynamics.rdr's `min_water_factor`, `water_factor_slope`).
pub fn slope(b: &Body, q: [f32; 4], norm: [f32; 3], water: [f32; 2], z: &mut f32, x: &mut f32) -> R<()> {
    if b.airborne {
        return Ok(());
    }
    let mut f = 1.0f32;
    if b.waterdepth > 0.0 {
        f -= b.waterdepth * water[1];
        if f < water[0] {
            f = water[0];
        }
    }
    if f < 0.0 || f > 1.0 {
        f = 1.0;
    }
    let m = to_matrix(q);
    let share = |v: [f32; 3]| {
        let d = norm[0] * v[0] + norm[1] * v[1] + norm[2] * v[2];
        if d <= -1.0 {
            0.0
        } else if d < 0.0 {
            (1.0 - d * d).sqrt()
        } else {
            1.0
        }
    };
    let neg = |v: [f32; 3]| v.map(|c| -c);
    // (the slack is data_003F3428: the caller's)
    let slack = SLACK.with(|s| *s.borrow());
    if !crate::blend::close_enough(*z, 0.0, slack) {
        let mut s = 1.0f32;
        if *z > 0.0 {
            s = share(m[0]);
        } else if *z < 0.0 {
            s = share(neg(m[0]));
        }
        s *= s;
        if s > 1.0 {
            s = 1.0;
        }
        *z *= s;
    }
    if !crate::blend::close_enough(*x, 0.0, slack) {
        let mut s = 1.0f32;
        if *x > 0.0 {
            s = share(neg(m[2]));
        } else if *x < 0.0 {
            s = share(m[2]);
        }
        s *= s;
        if s > 1.0 {
            s = 1.0;
        }
        *x *= s;
    }
    *z *= f;
    *x *= f;
    Ok(())
}

thread_local! {
    static SLACK: std::cell::RefCell<f32> = const { std::cell::RefCell::new(0.03) };
    static FALL_DYN: std::cell::Cell<Option<FallDyn>> = const { std::cell::Cell::new(None) };
}

/// Lane S8: theCharacterDynamics' values the jump and the fall read (dynamics.rdr).
#[derive(Clone, Copy, Debug)]
pub struct FallDyn {
    pub max_slope_cos: f32,
    pub jump_factor: f32,
    pub gravity: f32,
    pub ground_touch: f32,
    /// `m_landSpeed`: `g * sqrtf(2 * fall_dist / g)` of FALLING_DAMAGE_LIGHT/HEAVY/DEATH in world
    /// units (`CWorld::m_scale`).
    pub land_speed: [f32; 3],
    pub land_hard_fall_rate: f32,
}

thread_local! {
    static KIT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    static KIT_WEAPONS: std::cell::RefCell<Vec<crate::kit::KitWeapon>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Lane S14: the weapon list the kit's items are looked up in (ZWEAPON's entries as
/// `crate::kit::KitWeapon`s, each `known`).
pub fn set_kit_weapons(w: Vec<crate::kit::KitWeapon>) {
    KIT_WEAPONS.with(|k| *k.borrow_mut() = w);
}

/// Lane S10: the player's kit modelled (`crate::kit::Kit::rifle_pistol`, its buttons from the
/// record's layout) from the run's first taken frame on.
pub fn set_kit(on: bool) {
    KIT.with(|c| c.set(on));
}

/// Lane S8: the dynamics for the jump and the fall -- set, every ticked frame of a record with the
/// `fl` group runs PostCheckDIDown here (the fall's state the record's at Tick's start); unset, a
/// jump asked or an airborne SEAL is refused.
pub fn set_fall_dynamics(d: FallDyn) {
    FALL_DYN.with(|c| c.set(Some(d)));
}

/// The dynamics [`set_fall_dynamics`] set.
pub fn fall_dynamics() -> Option<FallDyn> {
    FALL_DYN.with(|c| c.get())
}

/// `CQuat::ToMatrix`'s three rows (x, y, z, w as the record prints the quaternion).
pub fn to_matrix(q: [f32; 4]) -> [[f32; 3]; 3] {
    let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
    let v2 = [x + x, y + y, z + z];
    let xx = x * v2[0];
    let yy = y * v2[1];
    let xy = x * v2[1];
    let zz = z * v2[2];
    let wx = w * v2[0];
    let yz = y * v2[2];
    let xz = z * v2[0];
    let wy = w * v2[1];
    let wz = w * v2[2];
    [
        [1.0 - yy - zz, xy + wz, xz - wy],
        [xy - wz, 1.0 - zz - xx, yz + wx],
        [xz + wy, yz - wx, 1.0 - xx - yy],
    ]
}

/// `CanTurn()`: the first anim's last overlay's script turns (the anim's own without overlays).
fn can_turn(m: &gamez::motion::Motion, top: &Blend) -> R<bool> {
    let a = top.anims.first().ok_or("an empty blend")?;
    let s = match a.overlays.last() {
        Some((s, _)) => s.ok_or("an overlay without its script")?,
        None => a.script.ok_or("no script")?,
    };
    Ok(s.get(m).ok_or("no script")?.turn)
}

fn note(slot: &mut Option<(usize, String)>, n: usize, s: impl FnOnce() -> String) {
    if slot.is_none() {
        *slot = Some((n, s()));
    }
}

/// One frame of the machine: `Err` refusals, `Ok(Some(why))` a divergence.
/// The collision for OKToStand's rays (with a record parsed with its `[di]` lines).
pub type World<'a, 'w> = Option<(&'a mut crate::collide::Collide<'w>, &'a mut crate::body::Vu0)>;

fn env_for<'a, 'w>(cx: &'a Ctx, a: &Phase, f: &Frame, seen: usize, world: &'a mut World<'_, 'w>) -> Box<dyn Env + 'a> {
    let rec = RecEnv {
        motion: cx.motion,
        water: cx.water,
        quat: a.quat,
        norm: a.alt_norm,
    };
    match world {
        Some((col, vu0)) => Box::new(DiEnv {
            rec,
            pos: a.pos,
            lines: f
                .di
                .iter()
                .filter(|(k, _)| *k == seen)
                .filter_map(|(_, l)| crate::collide::parse_di(l, false))
                .collect(),
            col: &mut **col,
            vu0: &mut **vu0,
            root_from_ray: 0,
            rays: 0,
            ray_diff: 0,
        }),
        None => Box::new(rec),
    }
}

/// Lane S8: the phase's weighted PickVariant draws from the record (when it brackets them), the last
/// phase's tallied first: picks made and equal, the port's draws this side did not make.
fn set_draws(cx: &Ctx, f: &Frame, phase: usize, r: &mut Report) {
    tally_draws(cx, f.n, r);
    if r.variant_lines {
        let mut d = crate::machine::Draws::of(&f.variants, phase);
        d.frame = f.n;
        *cx.draws.borrow_mut() = Some(d);
    }
}

/// The last phase's draws into the report.
pub fn tally_draws(cx: &Ctx, _n: usize, r: &mut Report) {
    if let Some(d) = cx.draws.borrow_mut().take() {
        let n = d.frame;
        r.draws += d.made;
        r.draws_same += d.same;
        r.draws_left += d.queue.len();
        if let Some(e) = d.first_diff {
            note(&mut r.first_draw_diff, n, || e);
        } else if !d.queue.is_empty() {
            note(&mut r.first_draw_diff, n, || {
                format!("{} draws of the port's not made", d.queue.len())
            });
        }
    }
}

fn frame(
    world: &mut World,
    s: &mut Body,
    btn: &mut crate::stance::Button,
    cx: &Ctx,
    f: &Frame,
    a: &Phase,
    b: &Phase,
    r: &mut Report,
    mut ps: Option<&mut PoseState>,
) -> R<Option<String>> {
    let (Some(ka), Some(kb)) = (&f.machine[0], &f.machine[1]) else {
        return Err("a frame without its k lines");
    };
    let dump = std::env::var("MACHINE_DUMP").ok().and_then(|v| v.parse::<usize>().ok()) == Some(f.n);
    if dump {
        eprintln!(
            "frame {} start: {s:#?}\nrecord ka: {ka:#?}\nrecord kb: {kb:#?}\nsthr a {:?} b {:?}",
            f.n, a.sthr, b.sthr
        );
    }
    let (Some(sa), Some(pad), Some(g), Some(thr), Some(cut)) = (&a.stance, &f.pad, &a.gate, a.thr, &a.cut) else {
        return Err("an a line without the stance, gate, thr or cut groups");
    };
    // the tick's inputs from the record
    s.m_2e0 = a.mv.as_ref().map_or(f.dt, |m| m.m_2e0);
    s.inwater = ka.inwater;
    s.waterdepth = ka.waterdepth;
    if !s.kit.on {
        // (lane S10: with the kit modelled the item is the body's own)
        s.item = ka.item;
    }
    s.weapon_id = ka.weapon_id;
    s.wep_w = a.ws.as_ref().map_or(0.0, |w| w.wep_weight);
    if let Some(w) = s.wep_weight() {
        // lane S16: the weapon-up's weight this side's (WeaponsTick in PreTick changes it: taken
        // again before Tick)
        s.wep_w = w;
    }
    s.alive = ka.alive;
    s.animset = ka.animset;
    if !ka.ov_traced {
        // (a record without lane S16's `ov` group: the overlay bit the record's)
        s.overlay = ka.overlay;
    }
    s.stunned = cut.stunned;
    // (m_curr_firepos as PreTick leaves it: the aim's, set at the last frame's end)
    s.firepos = a.pq.as_ref().map_or([0.0; 3], |q| q.firepos);
    let mut diff = None;
    // the stance button (the controller's PreTick)
    let sb = crate::stance::Body {
        desired: s.desired_state,
        top_state: s.stack.top().map_or(0, |t| t.state as i32),
        inwater: s.inwater,
        waterdepth: s.waterdepth,
        vel_m: s.vel_m,
    };
    let d = crate::stance::tick(btn, &sb, g.menustate != 0, pad.state.get(6).copied().unwrap_or(0), sa.held)?;
    if d != s.desired_state {
        r.stance_changes += 1;
    }
    s.desired_state = d;
    let picks = |k: &Body| -> Vec<(i16, crate::blend::ScriptRef)> {
        k.stack
            .blends
            .iter()
            .flat_map(|b| b.anims.iter())
            .filter_map(|a| Some((a.id, a.script?)))
            .collect()
    };
    *cx.picks.borrow_mut() = picks(ka);
    set_draws(cx, f, 0, r);
    let pre = a.do_post_tick == Some(true);
    if pre {
        r.pre += 1;
        // the controller's PreTick: the hot swaps (lane S10)
        s.hot_swap(cx, &pad.state, g.zoom > 1.01 || g.scope || g.binocs)?;
        // the reload asked (lane S14: the kit's fire delay set to the item's ReloadDelay)
        s.kit.binocs = g.binocs;
        s.kit.zoom = g.zoom;
        s.reload_ask(cx, &pad.state)?;
        // the trigger (lane S14: SetTrigger by the Fire button held)
        s.trigger_tick(&pad.state);
        // the weapon state by the trigger (lane S16: SetWeaponState; m_targetSum, the kit's scope and
        // m_258's bit 0 the record's after PreTick)
        let wa = f.kit[0].as_ref();
        let may = wa.and_then(|k| k.trigger.as_ref()).is_some_and(|t| t.may_fire);
        if let Some(w) = wa.and_then(|k| k.wep.as_ref()) {
            let gate = (g.menustate > 1 && g.menustate < 6) || !g.input_enabled;
            s.weapon_ctrl(f.dt, w.target_sum, w.zoomed && !g.binocs, may, gate)?;
        }
        let saved0 = s.stack.saved;
        let inner = env_for(cx, a, f, 0, world);
        let out;
        let st;
        if let Some(ps) = ps.as_deref_mut() {
            let mut env = PoseEnv {
                inner,
                ps,
                motion: cx.motion,
                interpolate: true,
                posed: true,
                err: None,
                root_tests: 0,
                root_agree: 0,
            };
            out = s.update_stance(cx, &mut env);
            st = env.stats();
            r.root_tests += env.root_tests;
            r.root_tests_agree += env.root_agree;
            if s.stack.saved != saved0 {
                env.ps.parts.save();
            }
        } else {
            let mut env = inner;
            out = s.update_stance(cx, &mut *env);
            st = env.stats();
        }
        r.rays += st[0];
        r.ray_diff += st[1];
        r.root_from_ray += st[2];
        out?;
        s.desired_stance = sa.desired_stance;
        s.peek_step()?;
        // WeaponsTick (lane S16: the weapon-up), its last call the kit's PreTick (lane S10)
        if s.weapons_tick(f.dt, may)? {
            s.kit_pre_tick(cx)?;
        }
        if s.kit.wep.is_some() && !(cut.m_f7c <= 4.0) {
            return Err("PreTick's m_f7c past 4 (the weapon put away, its sequence cleared): not written");
        }
        // PreTick's cuts over this side's stack
        let top = s.stack.top().ok_or("an empty stack")?;
        let mut c = cut.clone();
        c.can_turn = can_turn(cx.motion, top)?;
        c.blend_eae0 = s.is_current(cx, cx.types.get("EAE0").copied().unwrap_or(-2));
        c.blend_46 = s.is_current(cx, 46);
        c.blend_ef08 = s.is_current(cx, cx.types.get("EF08").copied().unwrap_or(-2));
        c.buddy_carry_pickup = s.is_current(cx, cx.types.get("BuddyCarryPickup").copied().unwrap_or(-2));
        c.buddy_carried_pickup = s.is_current(cx, cx.types.get("BuddyCarriedPickup").copied().unwrap_or(-2));
        let cuts = crate::body::pre_tick_cuts(thr, &c, s.stack.state, top.state as i32, g.eb8)?;
        if cuts.map(f32::to_bits) == a.sthr.map(f32::to_bits) {
            r.cuts_same += 1;
        } else {
            note(&mut r.first_cut_diff, f.n, || format!("cuts {cuts:?}, the port's {:?}", a.sthr));
            diff.get_or_insert_with(|| format!("PreTick's cuts {cuts:?}, the port's {:?}", a.sthr));
        }
        [s.m_23c, s.m_240, s.m_244] = cuts;
    }
    if s.kit.on
        && let Some(w) = &f.kit[0]
    {
        r.kit_n += 1;
        match crate::kit::kit_diff(&s.kit, w) {
            None => r.kit_same += 1,
            Some(d) => {
                note(&mut r.first_kit_diff, f.n, || format!("after PreTick: {d}"));
                diff.get_or_insert(format!("the kit after PreTick: {d}"));
            }
        }
    }
    match s.diff(ka) {
        None => r.a_same += 1,
        Some(d) => {
            note(&mut r.first_a_diff, f.n, || d.clone());
            diff.get_or_insert(format!("after PreTick: {d}"));
        }
    }
    let tick = pre && b.switch == Some(true) && b.do_post_tick == Some(true);
    if let Some(w) = s.wep_weight() {
        s.wep_w = w;
        if let Some(ws) = &b.ws {
            r.wep_n += 1;
            if w.to_bits() == ws.wep_weight.to_bits() {
                r.wep_same += 1;
            } else {
                note(&mut r.first_wep_diff, f.n, || format!("m_wep_seq.Weight() {w:e}, the port's {:e}", ws.wep_weight));
                diff.get_or_insert_with(|| format!("m_wep_seq.Weight() {w:e}, the port's {:e}", ws.wep_weight));
            }
        }
    }
    if tick {
        r.ticked += 1;
        *cx.picks.borrow_mut() = picks(kb);
        set_draws(cx, f, 1, r);
        // (the jump asked: the controller's PreTick sets it, Tick takes it -- the record's after
        // PreTick; and, with the dynamics set and the record's fl group, the fall's state Tick
        // starts from, the record's: PostCheckDIDown runs here)
        s.action_jump = ka.action_jump;
        let fall = FALL_DYN.with(|d| d.get());
        if let (Some(d), Some(fl), Some(pq), Some(pp)) = (fall, &a.fl, &a.pq, &a.pp) {
            let foot = match (a.alt_poly, world.as_ref().and_then(|w| w.0.materials)) {
                (true, Some(m)) => Some(m.ex(m.of_poly((pq.alt_flags >> 10) & 0xFF)).foot_step_offset),
                _ => None,
            };
            s.fall = crate::machine::Fall {
                m_133c: fl.m_133c,
                m_135c: fl.m_135c,
                m_1360: fl.m_1360,
                m_1364: fl.m_1364,
                m_1350: fl.m_1350,
                bit9: fl.bit9,
                bit10: fl.bit10,
                bit14: s.fall.bit14,
                m_1344_y: pq.m_1344[1],
                held_1090: pp.held[3],
                vel_w: a.vel_w,
                max_slope_cos: d.max_slope_cos,
                jump_factor: d.jump_factor,
                gravity: d.gravity,
                carry: cut.carry,
                m_alt: fl.alt,
                jumped: fl.jumped,
                m_1340: pp.m_1340,
                alt_hit: Some((a.alt_pos[1], foot)),
                ground_touch: d.ground_touch,
                land_speed: d.land_speed,
                land_hard_fall_rate: d.land_hard_fall_rate,
                speed: 0.0,
            };
            s.airborne = ka.airborne;
        } else {
            if s.action_jump {
                return Err("a jump asked without the fall's lines (fl: lane S8) or the dynamics (mrun::set_fall_dynamics)");
            }
            s.airborne = kb.airborne;
        }
        let saved0 = s.stack.saved;
        let turns0 = s.turn_setups;
        let inner = env_for(cx, a, f, 1, world);
        let st;
        if let Some(ps) = ps.as_deref_mut() {
            let interpolate = f.pose('q').is_none_or(|q| q.interpolate);
            let mut env = PoseEnv {
                inner,
                ps,
                motion: cx.motion,
                interpolate,
                posed: true,
                err: None,
                root_tests: 0,
                root_agree: 0,
            };
            s.tick_anim(cx, &mut env)?;
            if s.stack.saved != saved0 {
                env.ps.parts.save();
            }
            s.prevx = s.m_244;
            s.prevz = s.m_240;
            env.posed = false;
            s.tick0(cx, &mut env)?;
            if !env.posed {
                env.posed = true;
                let top = s.stack.top().ok_or("an empty stack")?.clone();
                env.pose(s, &top)?;
            }
            if let Some(e) = env.err {
                return Err(e);
            }
            st = env.stats();
            r.root_tests += env.root_tests;
            r.root_tests_agree += env.root_agree;
        } else {
            let mut env = inner;
            s.tick_anim(cx, &mut *env)?;
            // Tick_0: the eased throttles kept, then the step
            s.prevx = s.m_244;
            s.prevz = s.m_240;
            s.tick0(cx, &mut *env)?;
            st = env.stats();
        }
        r.rays += st[0];
        r.ray_diff += st[1];
        r.root_from_ray += st[2];
        if let Some(ps) = ps.as_deref_mut() {
            r.posed += 1;
            pose_note(r, 0, f.n, f.pose('q'), &ps.parts);
            let top = s.stack.top().ok_or("an empty stack")?;
            let q = f.pose('q').ok_or("a ticked frame without its pose lines")?;
            let after = crate::pose::After {
                eae0: s.is_current(cx, cx.t("EAE0")),
                animate_me: q.animate_me,
                top_state: top.state as i32,
                wep_weight: b.ws.as_ref().map_or(0.0, |w| w.wep_weight),
                state: s.stack.state,
                blend_26: s.is_current(cx, 26),
                look_dir: q.look_dir,
                look_done: q.looks[0].done,
                lean: q.lean,
                airborne: s.airborne,
                vel_r_y: b.mv.as_ref().map_or(0.0, |m| m.vel_r[1]),
                vel_m_z: s.vel_m[2],
                recoil_on: q.recoil_on,
                recoil: q.recoil,
                can_head_look: None,
            };
            let mut after = after;
            if let Some(rate) = ps.turn_rate {
                // Tick's turn: m_velR = (0, turn_maxrate * the turn cut of m_23c, 0)
                if s.is_current(cx, cx.t("EAE0")) {
                    return Err("the blend 0x3DEAE0 holds velR (Tick leaves it)");
                }
                let t23c = crate::body::tick_turn_cut(s.m_23c, top.anim_type as i32, s.stack.state, top.state as i32, s.is_current(cx, 46));
                let vel_r = [0.0f32, rate * t23c, 0.0];
                r.velr_n += 1;
                let want = b.mv.as_ref().map_or([0.0; 3], |m| m.vel_r);
                if vel_r.map(f32::to_bits) == want.map(f32::to_bits) {
                    r.velr_same += 1;
                } else {
                    note(&mut r.first_velr_diff, f.n, || format!("velR {vel_r:?}, the port's {want:?}"));
                }
                after.vel_r_y = vel_r[1];
                let q0 = ps.quat.ok_or("no quaternion to start from")?;
                ps.quat = Some(crate::body::next_quat(&q0, vel_r, f.dt));
            }
            crate::pose::after_pose(&mut ps.parts, &after)?;
            pose_note(r, 1, f.n, f.pose('r'), &ps.parts);
        }
        let before = (s.stack.interp1, s.m_10d0);
        s.interp_rundown();
        if let Some(ps) = ps.as_deref_mut() {
            crate::pose::smooth(&mut ps.parts, before, (s.stack.interp1, s.m_10d0), s.stack.interp2)?;
            pose_note(r, 2, f.n, f.pose('b'), &ps.parts);
            r.parts.insert(f.n, ps.parts.clone());
            // ComputeNextPosition's foot pin (TurnSetup in the anim step cleared its latches)
            if s.turn_setups != turns0 {
                ps.pin.turn_setup();
            }
            if let (Some(ws), Some(mv), Some(along), Some(vu0)) = (&b.ws, &b.mv, ps.along, world.as_mut().map(|w| &mut *w.1))
                && ws.animate_footsteps
            {
                let top = s.stack.top().ok_or("an empty stack")?;
                let mut node = gamez::chars::IDENTITY;
                gamez::chars::quat_to_matrix(&a.quat, &mut node);
                node[12..15].copy_from_slice(&a.pos);
                let pin = crate::pose::PinIn {
                    gate: top.flags & 0x40 != 0 && s.is_turning && s.stack.state == 0 && s.weapon_id == 0 && ws.wep_linear_weight == 0.0,
                    tfrac: top.tfrac,
                    node,
                    next_quat: mv.next_quat,
                    pos_w: a.pos,
                    along,
                };
                if let Some(f44) = crate::pose::foot_pin(&ps.parts, vu0, &mut ps.pin, &pin)? {
                    r.pins += 1;
                    r.pin_f44.insert(f.n, f44);
                    if f44.map(f32::to_bits) == mv.f44.map(f32::to_bits) {
                        r.pins_same += 1;
                    } else if r.first_pin_diff.is_none() {
                        r.first_pin_diff = Some((f.n, format!("f44 {f44:?}, the port's {:?}", mv.f44)));
                    }
                }
            }
            // PrePostTick (the step's quaternion and ground the record's: crate::step's)
            if let (Some(dd), Some(vu0)) = (&f.phases[3], world.as_mut().map(|w| &mut *w.1)) {
                let up = ps.parts.root_up().ok_or("the root's node")?;
                if !(s.stack.interp1 > 0.0) {
                    ps.parts.save();
                }
                ps.parts.orient();
                let top = s.stack.top().ok_or("an empty stack")?;
                let c = cx.common(top.anims[0].script.ok_or("no script")?)?;
                let t = crate::pose::Tilt {
                    airborne: s.airborne,
                    top_state: top.state as i32,
                    tfrac: top.tfrac,
                    marks: c.tune.normalize,
                    ef08: s.is_current(cx, cx.t("EF08")),
                    blend_19_25: s.is_current(cx, 19) || s.is_current(cx, 25),
                    prone: dd.st == 2,
                    norm: dd.alt_norm,
                    quat: match ps.quat {
                        Some(q) if ps.turn_rate.is_some() => {
                            r.quat_n += 1;
                            if q.0.map(f32::to_bits) == dd.quat.map(f32::to_bits) {
                                r.quat_same += 1;
                            } else {
                                note(&mut r.first_quat_diff, f.n, || format!("quat {:?}, the port's {:?}", q.0, dd.quat));
                            }
                            q.0
                        }
                        _ => dd.quat,
                    },
                };
                crate::pose::tilt(&mut ps.parts, vu0, &t, up)?;
                pose_note(r, 3, f.n, f.pose('d'), &ps.parts);
            }
        }
        if s.fall.gravity != 0.0
            && let (Some(fl), Some(pq)) = (&b.fl, &b.pq)
        {
            r.fall_n += 1;
            let fno = f.n;
            let f = &s.fall;
            let mine = (
                s.airborne,
                f.m_133c.to_bits(),
                f.m_alt.to_bits(),
                f.m_135c.to_bits(),
                f.m_1360.to_bits(),
                f.bit9,
                f.bit10,
                f.jumped,
            );
            let theirs = (
                pq.airborne,
                fl.m_133c.to_bits(),
                fl.alt.to_bits(),
                fl.m_135c.to_bits(),
                fl.m_1360.to_bits(),
                fl.bit9,
                fl.bit10,
                fl.jumped,
            );
            let mut mine = mine;
            if f.bit9 && fl.bit9 && mine.2 != theirs.2 {
                // bit 9: Tick_0's func_0059B870 moves m_alt with the root part (the pose's root
                // against a point of 0x57A330's) -- not written here: m_alt not compared
                r.fall_alt_root += 1;
                mine.2 = theirs.2;
            }
            if mine == theirs {
                r.fall_same += 1;
            } else {
                note(&mut r.first_fall_diff, fno, || {
                    format!(
                        "airborne/133c/alt/135c/1360/bit9/bit10/jumped {:?}, the port's {:?}",
                        (s.airborne, f.m_133c, f.m_alt, f.m_135c, f.m_1360, f.bit9, f.bit10, f.jumped),
                        (pq.airborne, fl.m_133c, fl.alt, fl.m_135c, fl.m_1360, fl.bit9, fl.bit10, fl.jumped)
                    )
                });
            }
        }
        s.cnp_vel(cx)?;
        if let Some(o) = &s.ov {
            r.ov_frames += 1;
            let _ = o;
        }
        if dump {
            eprintln!("frame {} after tick: {s:#?}", f.n);
        }
        r.vel.insert(f.n, s.vel_m);
        if s.vel_m.map(f32::to_bits) == b.vel_m.map(f32::to_bits) {
            r.vel_same += 1;
        } else {
            note(&mut r.first_vel_diff, f.n, || {
                format!("velM {:?}, the port's {:?}", s.vel_m, b.vel_m)
            });
            diff.get_or_insert_with(|| format!("velM {:?}, the port's {:?}", s.vel_m, b.vel_m));
        }
        match s.diff(kb) {
            None => r.b_same += 1,
            Some(d) => {
                note(&mut r.first_b_diff, f.n, || d.clone());
                diff.get_or_insert(format!("after Tick: {d}"));
            }
        }
    }
    if tick && s.kit.on {
        // PrePostTick's kit Tick (lane S14): the fire delay run down, the reload
        // what the shot reads that this side does not hold: the record's after PrePostTick
        let d = f.phases[3].as_ref();
        let tr = f.kit[3].as_ref().and_then(|k| k.trigger.as_ref());
        let inp = crate::kit::FireInputs {
            wep_w: match s.wep_weight() {
                Some(w) => w,
                None => d.and_then(|d| d.ws.as_ref()).map_or(s.wep_w, |w| w.wep_weight),
            },
            firept: d.and_then(|d| d.ws.as_ref()).is_some_and(|w| w.firept),
            aim_valid: tr.is_some_and(|t| t.aim_valid),
            aim_dot: tr.and_then(|t| t.aim_dot),
            may_fire: tr.is_some_and(|t| t.may_fire),
            infinite: tr.and_then(|t| t.infinite).unwrap_or(false),
            eb8: a.gate.as_ref().is_some_and(|g| g.eb8),
        };
        s.kit_tick(cx, f.dt, &inp)?;
        if let Some(w) = &f.kit[3] {
            r.kit_n += 1;
            match crate::kit::kit_diff(&s.kit, w) {
                None => r.kit_same += 1,
                Some(d) => {
                    note(&mut r.first_kit_diff, f.n, || format!("after PrePostTick: {d}"));
                    diff.get_or_insert(format!("the kit after PrePostTick: {d}"));
                }
            }
        }
        if let Some(kd) = &f.machine[3] {
            r.d_n += 1;
            match s.diff(kd) {
                None => r.d_same += 1,
                Some(d) => {
                    note(&mut r.first_d_diff, f.n, || d.clone());
                    diff.get_or_insert(format!("after PrePostTick: {d}"));
                }
            }
        }
    }
    r.ov_begun = s.ov_begun.clone();
    if let Some(ke) = &f.machine[4] {
        if s.diff(ke).is_none() {
            r.e_same += 1;
        }
    }
    Ok(diff)
}

fn pose_note(r: &mut Report, k: usize, n: usize, line: Option<&crate::record::PoseLine>, parts: &crate::pose::Parts) {
    let Some(line) = line else { return };
    r.pose_n[k] += 1;
    match parts.diff(line) {
        None => r.pose_same[k] += 1,
        Some(d) => {
            r.first_pose_diff[k].get_or_insert((n, d));
        }
    }
}

/// The record's state at a frame's end, as the machine's (ke, the e line's velM, the stance's
/// statics).
fn take(f: &Frame, motion: &gamez::motion::Motion) -> Option<(Body, crate::stance::Button)> {
    let mut s = f.machine[4].clone()?;
    let e = f.phases[4].as_ref()?;
    s.vel_m = e.vel_m;
    let st = e.stance.as_ref()?;
    s.desired_stance = st.desired_stance;
    s.root_prev = s.stack.top().and_then(|t| root_pos(motion, t).ok());
    Some((s, crate::stance::Button::of(st)))
}

/// The machine over a record (see the module's doc).
pub fn run(rec: &Record, cx: &Ctx, resync: bool, world: World) -> Report {
    run_with(rec, cx, resync, world, false, None)
}

/// [`run`] with the pose run alongside from the record's first parts (lane S6, `crate::pose`): the
/// machine's root (the turn in place's travel, InStateCrouch's height test) this side's posed parts.
/// `cx.motion` must have had the body added (`Motion::add_body_named`); `along` is `data_003F3430`
/// (OVL1: the foot pin's spot along the foot, the pin not run without it).
pub fn run_posed(rec: &Record, cx: &Ctx, world: World, along: Option<f32>) -> Report {
    run_with(rec, cx, false, world, true, along)
}

/// [`run_posed`] with Tick's turn and the quaternion run here (lane S8): `m_velR` from the machine's
/// `m_23c` and `turn_rate` (dynamics.rdr's `turn_maxrate`, `body::turn_max_rate`), the quaternion
/// chained from the record's last before the machine's first frame -- the pose's lean and the
/// tilt's quaternion this side's.
pub fn run_posed_free(rec: &Record, cx: &Ctx, world: World, along: Option<f32>, turn_rate: f32) -> Report {
    run_with_turn(rec, cx, false, world, true, along, Some(turn_rate))
}

fn run_with(rec: &Record, cx: &Ctx, resync: bool, world: World, posed: bool, along: Option<f32>) -> Report {
    run_with_turn(rec, cx, resync, world, posed, along, None)
}

fn run_with_turn(
    rec: &Record,
    cx: &Ctx,
    resync: bool,
    mut world: World,
    posed: bool,
    along: Option<f32>,
    turn_rate: Option<f32>,
) -> Report {
    SLACK.with(|s| *s.borrow_mut() = cx.slack);
    let mut r = Report {
        variant_lines: rec.variant_lines,
        ..Default::default()
    };
    let mut state: Option<(Body, crate::stance::Button)> = None;
    let mut stretch: Option<(usize, usize)> = None;
    let mut prev: Option<&Frame> = None;
    let mut ps: Option<PoseState> = None;
    for f in &rec.frames {
        let (Some(a), Some(b)) = (&f.phases[0], &f.phases[1]) else {
            prev = None;
            continue;
        };
        if f.machine[0].is_none() {
            continue;
        }
        if f.pad.is_none() || a.stance.is_none() {
            // the record's last frame, cut off by the run's end
            break;
        }
        if state.is_none() {
            state = prev.and_then(|p| take(p, cx.motion));
            if state.is_some() {
                stretch = Some((f.n, 0));
            }
            if KIT.with(|c| c.get())
                && let Some(st) = &mut state
                && let Some(b) = rec.layout.as_deref().and_then(crate::kit::Kit::buttons_of)
            {
                // lane S14: the kit as the record's last frame left it (its `W` line after
                // PrePostTick), its weapons from the list set_kit_weapons gave; else lane S10's
                st.0.kit = match prev.and_then(|p| p.kit[3].as_ref()) {
                    Some(w) => KIT_WEAPONS.with(|k| {
                        let k = k.borrow();
                        crate::kit::Kit::from_line(w, &|id| k.iter().find(|x| x.id == id).copied(), b)
                    }),
                    None => crate::kit::Kit::rifle_pistol(st.0.item - 1, b),
                };
            }
            if posed && let Some(st) = &mut state {
                // the parts as the record's last frame left them
                let d = prev.and_then(|p| p.pose('d'));
                ps = d.and_then(|d| {
                    Some(PoseState {
                        parts: crate::pose::Parts::from_record(&rec.parts, d)?,
                        bl: Default::default(),
                        pin: Default::default(),
                        along,
                        names: rec.parts.clone(),
                        turn_rate,
                        quat: prev.and_then(|p| p.phases[4].as_ref()).map(|e| crate::body::Quat(e.quat)),
                    })
                });
                if let Some(ps) = &ps {
                    let i = crate::pose::named(&ps.parts, "skel_root");
                    st.0.root_prev = i.and_then(|i| ps.parts.parts[i].as_ref()).map(|p| p.pos);
                }
            }
        }
        prev = Some(f);
        let Some((s, btn)) = &mut state else { continue };
        r.frames += 1;
        let out = frame(&mut world, s, btn, cx, f, a, b, &mut r, ps.as_mut());
        let ended = match out {
            Ok(None) => false,
            Ok(Some(_)) => true,
            Err(why) => {
                *r.refused.entry(why).or_default() += 1;
                r.first_refused.get_or_insert((f.n, why));
                true
            }
        };
        if let Some(st) = &mut stretch
            && !ended
        {
            st.1 += 1;
        }
        if ended {
            if let Some(st) = stretch.take() {
                r.stretches.push(st);
            }
            if !resync {
                break;
            }
            r.resyncs += 1;
            state = take(f, cx.motion);
            stretch = state.as_ref().map(|_| (f.n + 1, 0));
        }
    }
    if let Some(st) = stretch {
        r.stretches.push(st);
    }
    tally_draws(cx, rec.frames.last().map_or(0, |f| f.n), &mut r);
    let _ = flag::LOOPED;
    r
}
