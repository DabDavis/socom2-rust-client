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
    /// Lane S26: the peek asked (`crate::peek`) held to the stance group's `m_desiredStance` after
    /// PreTick, equal, the first difference; func_00596D60's segments held to their `[di]` lines
    /// (tail, tip, the hits), equal, those found clear; peeks begun (func_0057D810's pushes).
    pub peek_n: usize,
    pub peek_same: usize,
    pub first_peek_diff: Option<(usize, String)>,
    pub peek_rays: usize,
    pub peek_rays_same: usize,
    pub peek_room: usize,
    pub peeks: u32,
    /// Lane S22: the weapon selector's ticks held to a `Ws` line (the model or the port open), equal,
    /// the first difference (its state, or the controller's menu state after it).
    pub sel_n: usize,
    pub sel_same: usize,
    pub first_sel_diff: Option<(usize, String)>,
    /// Lane S23: the throw's state held to the `Wt` lines (after PreTick and PrePostTick), equal, the
    /// first difference; func_005499E0's segments held to their `[di]` lines (the segment and its
    /// hits), equal; the grenades let go held to the `Wf` lines (the launch's place and velocity),
    /// equal, the first difference; throws begun and aborted here.
    pub throw_n: usize,
    pub throw_same: usize,
    pub first_throw_diff: Option<(usize, String)>,
    pub throw_rays: usize,
    pub throw_rays_same: usize,
    /// Lane S24: the segments that met something (the throw not clear: aborted).
    pub throw_blocked: usize,
    pub launch_n: usize,
    pub launch_same: usize,
    pub first_launch_diff: Option<(usize, String)>,
    pub throws: u32,
    pub aborts: u32,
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
    /// Lane S18: the aim's calls computed here (`set_aim_limits`): each call's aim against the
    /// record's after it, by kind (SetAimPointW, UpdateAimDir, AimWeapon, UpdateAimParams).
    pub aim_n: [usize; 4],
    pub aim_same: [usize; 4],
    pub first_aim_diff: Option<(usize, String)>,
    /// Lane S20: UpdateAimParams' nodes from the weapon models (`set_weapon_points`): each call's
    /// aim and fire nodes' translations against the record's `Aq` line.
    pub kick_n: usize,
    pub kick_same: usize,
    pub first_kick_diff: Option<(usize, String)>,
    /// Lane S20: CheckDIShoot's frames computed here (`set_shoot`), those whose calls, aim, blocked
    /// bit and reticle hit all equal the record's; the camera rays checked against their `[di]`
    /// line and equal; the frames the probe ran and those left blocked.
    pub shoot_n: usize,
    pub shoot_same: usize,
    pub shoot_rays: usize,
    pub shoot_rays_same: usize,
    pub shoot_probes: usize,
    pub shoot_blocked: usize,
    /// The blocked-reticle probes (func_005B6240) against the record's `Ab` lines: equal, and of
    /// those the ones that hit something.
    pub probe_n: usize,
    pub probe_same: usize,
    pub probe_hits: usize,
    pub first_shoot_diff: Option<(usize, String)>,
    pub points_n: usize,
    pub points_same: usize,
    pub first_points_diff: Option<(usize, String)>,
    /// The parts after each frame's Tick (ComputeNextPosition's foot pin and PostPreTick's probes
    /// read them).
    pub parts: BTreeMap<usize, crate::pose::Parts>,
}

/// The pose's state across frames (lane S6): the parts and the blender.
#[derive(Clone)]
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
    /// Lane S18: how far into the machine's part log (`Stack::log`) the parts have been taken.
    pub cursor: usize,
    /// Lane S18: the aim as the record's last `A` line left it (PitchAnim's inputs; fed).
    pub aim: Option<crate::aim::Aim>,
    /// Lane S20: the fire class whose weapon model's node `m_curr_aimpt` and `m_curr_firept` are
    /// (`None` inside: null); unset until the first state's are taken (the run's first frame).
    pub pts: Option<[Option<u8>; 2]>,
    /// Lane S20: the camera's shot check's state (the kit's `m_retblocked`; the first the record's).
    pub shoot: Option<crate::shoot::Shoot>,
    /// Lane S20: the camera's z axis and the ground's normal as the last CheckDIShoot saw them
    /// (WeaponsTick's prone UpdateAimDir reads them before the camera moves again).
    pub cam: Option<([f32; 3], [f32; 3])>,
}

impl PoseState {
    /// The machine's part events since the last sync done on the parts, in order (lane S18).
    pub fn sync(&mut self, log: &crate::blend::PartLog) -> R<()> {
        let drop_slots = POSE_CONTROL.with(|c| c.get()) == 1;
        while self.cursor < log.0.len() {
            let e = log.0[self.cursor];
            self.cursor += 1;
            if drop_slots && matches!(e, crate::blend::PartEv::Slot(..) | crate::blend::PartEv::NoWeapon) {
                continue;
            }
            if let crate::blend::PartEv::FindPoints(fc) = e {
                // (lane S20) FindFirepoints: the nodes the class's, the aim's bits by them
                if let Some(pt) = WEAPON_POINTS.with(|c| c.get())
                    && POINTS_CONTROL.with(|c| c.get()) != 1
                {
                    let n = [pt.lookup(fc, 0), pt.lookup(fc, 1)];
                    self.pts = Some(n);
                    if let Some(a) = self.aim.as_mut() {
                        a.aimpt = n[0].is_some();
                        a.firept = n[1].is_some();
                    }
                }
                continue;
            }
            self.parts.apply(e)?;
        }
        Ok(())
    }
}

/// An [`Env`] whose root is this side's pose: `root_pos` poses the top blend (func_00577EA0) on the
/// parts, `root_below` reads the parts' root (the last frame's smoothed pose) -- and asks the inner
/// environment too, to count agreement.
pub(crate) struct PoseEnv<'a, 'p> {
    pub(crate) inner: Box<dyn Env + 'a>,
    pub(crate) ps: &'p mut PoseState,
    pub(crate) motion: &'a gamez::motion::Motion,
    pub(crate) interpolate: bool,
    pub(crate) posed: bool,
    pub(crate) err: Option<&'static str>,
    pub(crate) root_tests: usize,
    pub(crate) root_agree: usize,
}

impl PoseEnv<'_, '_> {
    pub(crate) fn pose(&mut self, b: &Body, top: &Blend) -> R<()> {
        // (lane S18: the machine's part events up to now first -- the saves, the weapons' slots)
        self.ps.sync(&b.stack.log)?;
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
    fn clear_1120(&mut self) {
        self.inner.clear_1120()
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
        // (lane S18: logged -- `PartEv::SaveOverlay` -- and done at the next sync)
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
        slope(b, self.quat, self.norm, self.water, SLACK.with(|s| *s.borrow()), z, x)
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
pub fn slope(b: &Body, q: [f32; 4], norm: [f32; 3], water: [f32; 2], slack: f32, z: &mut f32, x: &mut f32) -> R<()> {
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
    static SELECTOR: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
}

thread_local! {
    static KIT_WEAPONS: std::cell::RefCell<Vec<crate::kit::KitWeapon>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Lane S14: the weapon list the kit's items are looked up in (ZWEAPON's entries as
/// `crate::kit::KitWeapon`s, each `known`).
pub fn set_kit_weapons(w: Vec<crate::kit::KitWeapon>) {
    KIT_WEAPONS.with(|k| *k.borrow_mut() = w);
}

thread_local! {
    static GEAR: std::cell::Cell<[Option<([f32; 3], [f32; 4])>; 3]> = const { std::cell::Cell::new([None; 3]) };
}

/// Lane S18: the rifle's and the pistol's gear poses (`crate::pose::gear_of`) a posed run's parts
/// take for SetPartAsGear.
pub fn set_gear(g: [Option<([f32; 3], [f32; 4])>; 3]) {
    GEAR.with(|c| c.set(g));
}

thread_local! {
    static AIM_LIMITS: std::cell::Cell<Option<crate::aim::Limits>> = const { std::cell::Cell::new(None) };
}

/// Lane S18: the aim computed in a posed run (`crate::aim`, dynamics.rdr's limits): SetAimPointW
/// from the camera's reticle (the record's `Ap` inputs), WeaponsTick's UpdateAimDir and AimWeapon off
/// this side's parts, PrePostTick's UpdateAimParams -- PitchAnim and the kit's shot read it. Unset,
/// the aim is the record's.
pub fn set_aim_limits(l: Option<crate::aim::Limits>) {
    AIM_LIMITS.with(|c| c.set(l));
}

thread_local! {
    static SHOOT: std::cell::Cell<Option<*const crate::material::Materials>> = const { std::cell::Cell::new(None) };
}

/// Lane S20: the camera's CheckDIShoot computed in a posed run with the aim (`crate::shoot`, over
/// the mission's materials -- ShootThrough reads them): on frames whose record has its `Ac` line.
/// The pointer must outlive the runs made with it (`None` clears it).
pub fn set_shoot(m: Option<&crate::material::Materials>) {
    SHOOT.with(|c| c.set(m.map(|m| m as *const _)));
}

thread_local! {
    static KICK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Lane S20: the recoil's kick kept here in a posed run with the kit -- the shot's func_0057D510
/// (`crate::kit::KitWeapon::recoil_pct`), Tick_0's decay -- not the q line's `m_recoilParam`, which
/// is compared.
pub fn set_recoil_kick(on: bool) {
    KICK.with(|c| c.set(on));
}

thread_local! {
    static WEAPON_POINTS: std::cell::Cell<Option<crate::aim::Points>> = const { std::cell::Cell::new(None) };
    static POINTS_CONTROL: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// Lane S20: the weapon models' aim and fire points (`crate::aim::Points`): UpdateAimParams takes
/// its nodes' translations from them -- looked up by the kit's fire class where the game looks them
/// up (its own first call with none, FindFirepoints after an item change) -- not from the record's
/// `Aq` lines, which are compared. Unset, the record's.
pub fn set_weapon_points(p: Option<crate::aim::Points>) {
    WEAPON_POINTS.with(|c| c.set(p));
}

/// Lane S20's negative control for the points: 1 the change's FindFirepoints left out (the node
/// looked up once, kept across the swaps); 0 none.
pub fn set_points_control(k: u8) {
    POINTS_CONTROL.with(|c| c.set(k));
}

thread_local! {
    static POSE_CONTROL: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// Lane S18's negative controls for the posed run: 1 the weapons' slot events dropped (the pistol
/// never filed in its slot or the weapon's), 2 PrePostTick's kit Tick's saves dropped (the reload's
/// push leaves the parts' saved poses as func_005762E0 left them), 3 the weapon up's pitch left out
/// (CanPitch false), 4 Recoil's decay left out (the kick at its undecayed value); 0 none.
pub fn set_pose_control(k: u8) {
    POSE_CONTROL.with(|c| c.set(k));
}

thread_local! {
    static PEEK: std::cell::Cell<Option<u8>> = const { std::cell::Cell::new(None) };
}

/// Lane S26: the peek asked computed (`crate::peek::controller`: the d-pad's hold, func_00596D60's
/// segment through the world) -- `Some(the layout's function 0 button)`; `None` the record's
/// `m_desiredStance` fed after UpdateStance, as before.
pub fn set_peek(action: Option<u8>) {
    PEEK.with(|c| c.set(action));
}

thread_local! {
    static THROW: std::cell::Cell<Option<crate::kit::ThrowK>> = const { std::cell::Cell::new(None) };
}

/// Lane S23: the grenade's pull and throw modelled with the kit (`crate::kit::ThrowK`: the
/// controller's pull, the kit's throw, TickExplosives; the launch from the posed hand in a posed run).
pub fn set_throw(k: Option<crate::kit::ThrowK>) {
    THROW.with(|c| c.set(k));
}

/// Lane S22: the weapon selector modelled (`crate::wsel`) with the kit, `Some(s_fRowY)`.
pub fn set_selector(row_y: Option<f32>) {
    SELECTOR.with(|c| c.set(row_y));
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
pub(crate) fn can_turn(m: &gamez::motion::Motion, top: &Blend) -> R<bool> {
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
    let mut tilted = false;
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
        // the controller's PreTick: the hot swaps (lane S10) -- inside `m_menustate != 1` (lane S23:
        // with the weapon selector open its L1 / L2 assign the slots, the controller swaps nothing;
        // the menu state this side's when the selector is modelled)
        let ms = if s.kit.wsel.on { s.kit.wsel.menu_state } else { g.menustate };
        if ms != 1 || crate::wsel::control() == 6 {
            s.hot_swap(cx, &pad.state, g.zoom > 1.01 || g.scope || g.binocs)?;
        }
        // (lane S26) the peek asked: the d-pad's hold, func_00596D60's segment from the node as
        // PreTick has it (the a line's place and m_quat) at the root part's height (this side's
        // posed root, else the record's last d pose), held to the frame's camera-flagged [di] line
        if let Some(action) = PEEK.with(|c| c.get()) {
            let root_y = match ps.as_deref() {
                Some(ps) => crate::pose::named(&ps.parts, "skel_root")
                    .and_then(|i| ps.parts.parts[i].as_ref())
                    .map(|p| p.pos[1]),
                None => s.root_y_fed,
            };
            let m = crate::throw::node_matrix(&a.quat, a.pos);
            let mut wd = world.as_mut().map(|w| (&mut *w.0, &mut *w.1));
            let mut rays = (0usize, 0usize, 0usize);
            let mut room = |b: &Body, dir: i8, reach: f32| -> R<bool> {
                // func_005B4340(seal, 1)
                if !b.act_ok(cx, 1)? {
                    return Ok(false);
                }
                let y = root_y.ok_or("func_00596D60's root part height (no pose)")?;
                let (from, to) = crate::peek::room_segment(&m, y, dir, reach);
                let (col, vu0) = wd.as_mut().ok_or("func_00596D60's segment without the world")?;
                let mut set = crate::collide::Set {
                    word0: 0x50000,
                    tail: from,
                    tip: to,
                    buf: 256,
                    mask: 0xFFFF_FFFF,
                    ignore: None,
                    hits: vec![],
                };
                col.camera_flag = true;
                col.intersect(vu0, &mut set, std::ptr::null());
                col.camera_flag = false;
                let bits3 = |p: [f32; 3]| p.map(f32::to_bits);
                rays.0 += 1;
                if let Some(d) =
                    f.di.iter()
                        .filter(|(n, _)| *n == 0)
                        .filter_map(|(_, l)| crate::collide::parse_di(l, false))
                        .find(|d| d.kind == b'I' && d.cam == Some(true) && bits3(d.set.tail) == bits3(from))
                    && bits3(d.set.tip) == bits3(to)
                    && d.hits.len() == set.hits.len()
                    && d.hits
                        .iter()
                        .zip(&set.hits)
                        .all(|(x, y)| bits3(x.pos) == bits3(y.pos) && x.node == y.node)
                {
                    rays.1 += 1;
                }
                let clear = match set.nearest() {
                    Some(hit) => (hit.flags >> 18) & 3 == 1,
                    None => true,
                };
                if clear {
                    rays.2 += 1;
                }
                Ok(clear)
            };
            let pin = crate::peek::PadIn {
                state: &pad.state,
                action,
                menustate: g.menustate,
                pressure: 1.0,
            };
            crate::peek::controller(s, cx, &pin, &mut room)?;
            r.peek_rays += rays.0;
            r.peek_rays_same += rays.1;
            r.peek_room += rays.2;
        }
        // the reload asked (lane S14: the kit's fire delay set to the item's ReloadDelay)
        s.kit.binocs = g.binocs;
        s.kit.zoom = g.zoom;
        s.kit.zoomed_gate = g.zoom > 1.01 || g.scope || g.binocs;
        s.reload_ask(cx, &pad.state)?;
        let wa = f.kit[0].as_ref();
        let may = wa.and_then(|k| k.trigger.as_ref()).is_some_and(|t| t.may_fire);
        // (lane S23) the fire button's pressure (func_002C6350: the pad's, fed from the Wt line)
        if s.kit.throw_k.is_some() {
            s.kit.raw = f.throw[0].as_ref().map_or(0.0, |t| t.raw);
        }
        if s.kit.throw_k.is_some() && s.in_throw(cx)? {
            // (lane S23) the throw's branch in place of the trigger and the weapon state
            s.throw_ctrl(cx, f.dt, may)?;
        } else {
            // the trigger (lane S14: SetTrigger by the Fire button held)
            s.trigger_tick(&pad.state);
            // the weapon state by the trigger (lane S16: SetWeaponState; m_targetSum, the kit's scope and
            // m_258's bit 0 the record's after PreTick)
            if let Some(w) = wa.and_then(|k| k.wep.as_ref()) {
                let gate = (g.menustate > 1 && g.menustate < 6) || !g.input_enabled;
                s.weapon_ctrl(f.dt, Some(w.target_sum), w.zoomed && !g.binocs, may, gate)?;
            }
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
            let _ = saved0;
            env.ps.sync(&s.stack.log)?;
        } else {
            let mut env = inner;
            out = s.update_stance(cx, &mut *env);
            st = env.stats();
        }
        r.rays += st[0];
        r.ray_diff += st[1];
        r.root_from_ray += st[2];
        out?;
        let peek_on = PEEK.with(|c| c.get()).is_some();
        if !peek_on {
            s.desired_stance = sa.desired_stance;
        }
        s.peek_step(cx)?;
        r.peeks = s.peeks_begun;
        if peek_on {
            r.peek_n += 1;
            if s.desired_stance == sa.desired_stance {
                r.peek_same += 1;
            } else {
                note(&mut r.first_peek_diff, f.n, || {
                    format!("m_desiredStance {}, the port's {}", s.desired_stance, sa.desired_stance)
                });
                diff.get_or_insert_with(|| format!("m_desiredStance {}, the port's {}", s.desired_stance, sa.desired_stance));
            }
        }
        // WeaponsTick (lane S16: the weapon-up), its last call the kit's PreTick (lane S10)
        // (lane S18: its UpdateAimDir and AimWeapon on this side's aim and parts)
        if let (Some(ps), Some(vu0)) = (ps.as_deref_mut(), world.as_mut().map(|w| &mut *w.1)) {
            aim_calls(ps, f, 0, vu0, s, r)?;
        }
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
    if s.kit.throw_k.is_some()
        && let Some(t) = &f.throw[0]
    {
        r.throw_n += 1;
        match crate::kit::throw_diff(&s.kit, t) {
            None => r.throw_same += 1,
            Some(d) => {
                note(&mut r.first_throw_diff, f.n, || format!("after PreTick: {d}"));
                diff.get_or_insert(format!("the throw after PreTick: {d}"));
            }
        }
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
                m_fac: fl.m_fac,
                used_vel_y: fl.used_vel_y,
                fix_skel_y: pp.fix_skel_y,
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
            let _ = saved0;
            env.ps.sync(&s.stack.log)?;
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
            ps.sync(&s.stack.log)?;
            let q = f.pose('q').ok_or("a ticked frame without its pose lines")?;
            // (lane S20) the kick ours: m_recoilParam as this side's shots left it (the first
            // state's the record's), against the q line's (before Tick_0's decay)
            let kick = if KICK.with(|c| c.get()) {
                let k = *s.kit.recoil.get_or_insert(q.recoil);
                r.kick_n += 1;
                if k.to_bits() == q.recoil.to_bits() {
                    r.kick_same += 1;
                } else {
                    note(&mut r.first_kick_diff, f.n, || format!("m_recoilParam {k:e}, the port's {:e}", q.recoil));
                }
                k
            } else {
                q.recoil
            };
            let top = s.stack.top().ok_or("an empty stack")?;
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
                recoil: kick,
                can_head_look: None,
                pitch: None,
                // (lane S18) Recoil: the kick the record's (m_recoilParam before Tick_0's decay)
                recoil_in: Some(crate::pose::RecoilIn {
                    on: q.recoil_on,
                    dt: if POSE_CONTROL.with(|c| c.get()) == 4 { 0.0 } else { s.m_2e0 },
                    state: s.stack.state,
                    desired: s.desired_state,
                    item: s.item,
                    eb8: a.gate.as_ref().is_some_and(|g| g.eb8),
                }),
                look: None,
                ai_pitch: None,
            };
            let mut after = after;
            // (lane S18) the weapon up's pitch: CanPitch, and PitchAnim's aim the record's as the
            // last A line before Tick left it
            if AIM_LIMITS.with(|c| c.get()).is_none()
                && let Some(l) = f.aim.iter().rev().find(|l| l.phase <= 1)
            {
                ps.aim = Some(l.after.aim);
            }
            if let (Some(aim), Some(fd)) = (ps.aim, FALL_DYN.with(|d| d.get())) {
                after.pitch = Some((
                    can_pitch(cx, s)? && POSE_CONTROL.with(|c| c.get()) != 3,
                    crate::pose::Pitch {
                        goal: aim.goal,
                        quat: a.quat,
                        pos_w: a.pos,
                        aim,
                        max_slope_cos: fd.max_slope_cos,
                        m203: false,
                        remote: false,
                    },
                ));
            }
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
            let vu = world.as_mut().map(|w| &mut *w.1);
            let (_, pout) = crate::pose::after_pose_pitched(&mut ps.parts, &after, vu)?;
            if KICK.with(|c| c.get())
                && let Some(k) = pout.recoil
            {
                s.kit.recoil = Some(k);
            }
            if let (Some(t), Some(aim)) = (pout.reticle, ps.aim.as_mut()) {
                // (PitchAnim put the reticle's point back)
                aim.reticle = t;
            }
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
                ps.sync(&s.stack.log)?;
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
                tilted = true;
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
    // (lane S18) PrePostTick's UpdateAimParams off this side's posed parts, before the kit's Tick
    if tick
        && let (Some(ps), Some(vu0)) = (ps.as_deref_mut(), world.as_mut().map(|w| &mut *w.1))
    {
        aim_calls(ps, f, 3, vu0, s, r)?;
    }
    let my_aim = ps.as_deref().and_then(|p| p.aim).filter(|_| AIM_LIMITS.with(|c| c.get()).is_some());
    if tick && s.kit.on {
        // PrePostTick's kit Tick (lane S14): the fire delay run down, the reload
        // what the shot reads that this side does not hold: the record's after PrePostTick
        let d = f.phases[3].as_ref();
        let tr = f.kit[3].as_ref().and_then(|k| k.trigger.as_ref());
        // (lane S23) the node's matrix as PrePostTick has it and the aim's goal (this side's, else
        // the record's am group). Lane S26: the d line's m_quat, not the c line's -- PrePostTick's
        // steps before the kit's Tick (func_00550A80, func_005483D0) can leave the quat a bit off
        // the c line's (the peek's toss, s24-weapon-7 3170: the launch's velocity a few ulps off
        // from the c line's matrix, bit for bit from the d line's; the earlier launches' c and d
        // quats are equal)
        let node = if crate::peek::control() == 6 {
            f.phases[2].as_ref()
        } else {
            f.phases[3].as_ref().or(f.phases[2].as_ref())
        }
        .map(|c| crate::throw::node_matrix(&c.quat, c.pos));
        let aim_goal = match my_aim {
            Some(a) => Some(a.goal),
            None => f.kit[0].as_ref().and_then(|k| k.aim.as_ref()).map(|a| a.goal),
        };
        let inp = crate::kit::FireInputs {
            node,
            aim_goal,
            wep_w: match s.wep_weight() {
                Some(w) => w,
                None => d.and_then(|d| d.ws.as_ref()).map_or(s.wep_w, |w| w.wep_weight),
            },
            // (lane S18: this side's aim when computed -- func_005DEE90 its direction against
            // its goal)
            firept: match my_aim {
                Some(a) => a.firept,
                None => d.and_then(|d| d.ws.as_ref()).is_some_and(|w| w.firept),
            },
            aim_valid: match my_aim {
                Some(a) => a.point_valid,
                None => tr.is_some_and(|t| t.aim_valid),
            },
            aim_dot: match my_aim {
                Some(a) => Some(a.dir[0] * a.goal[0] + a.dir[1] * a.goal[1] + a.dir[2] * a.goal[2]),
                None => tr.and_then(|t| t.aim_dot),
            },
            may_fire: tr.is_some_and(|t| t.may_fire),
            infinite: tr.and_then(|t| t.infinite).unwrap_or(false),
            eb8: a.gate.as_ref().is_some_and(|g| g.eb8),
            ai: false,
            player: true,
        };
        let logged = s.stack.log.0.len();
        // (lane S23) func_005499E0's segment through the world (the characters left out: CWorld's
        // GetIntersect with `true`), held to the frame's [di] line before the d line
        let mut rays = (0usize, 0usize, 0usize);
        let mut wd = world.as_mut().map(|w| (&mut *w.0, &mut *w.1));
        let mut clear = |_: &Body, from: [f32; 3], to: [f32; 3]| -> R<bool> {
            let (col, vu0) = wd.as_mut().ok_or("func_005499E0's segment without the world")?;
            let mut set = crate::collide::Set { word0: 0x40000, tail: from, tip: to, buf: 256, mask: 0xFFFF_FFFF, ignore: None, hits: vec![] };
            col.intersect(vu0, &mut set, std::ptr::null());
            let bits3 = |p: [f32; 3]| p.map(f32::to_bits);
            if let Some(d) = f
                .di
                .iter()
                .filter(|(n, _)| *n == 3)
                .filter_map(|(_, l)| crate::collide::parse_di(l, false))
                .find(|d| d.kind == b'I' && bits3(d.set.tail) == bits3(from))
            {
                rays.0 += 1;
                if bits3(d.set.tip) == bits3(to)
                    && d.set.word0 == set.word0
                    && d.hits.len() == set.hits.len()
                    && d.hits.iter().zip(&set.hits).all(|(a, b)| bits3(a.pos) == bits3(b.pos) && a.node == b.node)
                {
                    rays.1 += 1;
                } else if d.hits.iter().any(|h| !col.knows(&h.node)) {
                    return Err("the throw's segment met a node the mission made (a SEAL, an entity): not in the world");
                }
            } else {
                rays.0 += 1;
            }
            if !set.hits.is_empty() {
                rays.2 += 1;
            }
            Ok(set.hits.is_empty())
        };
        s.kit_tick(cx, f.dt, &inp, &mut clear)?;
        r.throw_rays += rays.0;
        r.throw_rays_same += rays.1;
        r.throw_blocked += rays.2;
        // (lane S23) a grenade let go: CDynGrenade from the hand's point (PartInSpace of the right
        // hand at (2, 0, 0)) through the node's matrix, at the reach by the state, the power and the
        // aim's goal -- held to the frame's Wf line
        if let Some(l) = s.kit.launch.take() {
            r.launch_n += 1;
            let theirs = f.fires.iter().find(|w| w.phase == 3 && w.id >= 0 && gamez::chars::fire_class(w.id as u8) == 3);
            let ours = match (ps.as_deref(), world.as_mut(), node, aim_goal) {
                (Some(ps), Some(w), Some(m), Some(aim)) => {
                    let hand = crate::pose::named(&ps.parts, if l.left { "lhand" } else { "rhand" }).ok_or("the hand's part")?;
                    let (p, _) = ps.parts.part_in_space(&mut *w.1, hand, Some([2.0, 0.0, 0.0]))?;
                    let k = s.kit.throw_k.ok_or("the throw's constants")?;
                    let dist = if l.state == 0 { k.params.dist_stand } else { k.params.dist_crouch };
                    let power = if crate::kit::control() == 9 { 1.0 } else { l.power };
                    Some(crate::throw::initalize(&m, aim, dist, power, p))
                }
                _ => None,
            };
            match (ours, theirs) {
                (Some(o), Some(t)) => {
                    let b = |p: [f32; 3]| p.map(f32::to_bits);
                    if b(o.pos) == b(t.pos) && b(o.vel) == b(t.vel) && t.index == l.index && t.v.is_some_and(|v| v == [0.0; 3]) {
                        r.launch_same += 1;
                    } else {
                        note(&mut r.first_launch_diff, f.n, || format!("the launch {:?} {:?}, the port's {:?} {:?}", o.pos, o.vel, t.pos, t.vel));
                        diff.get_or_insert_with(|| format!("the grenade's launch {:?} {:?}, the port's {:?} {:?}", o.pos, o.vel, t.pos, t.vel));
                    }
                }
                (None, Some(_)) => {}
                (_, None) => {
                    note(&mut r.first_launch_diff, f.n, || "a launch the port's record has no Wf line for".to_string());
                    diff.get_or_insert_with(|| "a grenade let go where the port fired none".to_string());
                }
            }
        } else if f.fires.iter().any(|w| w.phase == 3 && w.id >= 0 && gamez::chars::fire_class(w.id as u8) == 3 && s.kit.throw_k.is_some()) {
            note(&mut r.first_launch_diff, f.n, || "the port let a grenade go, this side none".to_string());
            diff.get_or_insert_with(|| "the port let a grenade go, this side none".to_string());
        }
        r.throws = s.kit.throws;
        r.aborts = s.kit.aborts;
        if s.kit.throw_k.is_some()
            && let Some(t) = &f.throw[3]
        {
            r.throw_n += 1;
            match crate::kit::throw_diff(&s.kit, t) {
                None => r.throw_same += 1,
                Some(d) => {
                    note(&mut r.first_throw_diff, f.n, || format!("after PrePostTick: {d}"));
                    diff.get_or_insert(format!("the throw after PrePostTick: {d}"));
                }
            }
        }
        if POSE_CONTROL.with(|c| c.get()) == 2 {
            let mut k = 0;
            s.stack.log.0.retain(|e| {
                k += 1;
                k <= logged || *e != crate::blend::PartEv::Save
            });
        }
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
    // (lane S18) PrePostTick's pose after its kit Tick -- a reload's push saves the parts -- and the
    // frame's part events all taken: the log starts again
    if let Some(ps) = ps.as_deref_mut() {
        ps.sync(&s.stack.log)?;
        if tilted {
            pose_note(r, 3, f.n, f.pose('d'), &ps.parts);
        }
        ps.cursor = 0;
        if AIM_LIMITS.with(|c| c.get()).is_none() {
            if let Some(l) = f.aim.last() {
                ps.aim = Some(l.after.aim);
            }
        } else if SHOOT.with(|c| c.get()).is_some() && f.shoot.iter().any(|l| matches!(l, crate::record::ShootLine::Enter { .. })) {
            // (lane S20) the camera's CheckDIShoot ours: which SetAimPointW calls and their arguments
            let w = world.as_mut().ok_or("CheckDIShoot without the world")?;
            shoot_calls(ps, f, &mut *w.0, &mut *w.1, s, r)?;
        } else if let Some(vu0) = world.as_mut().map(|w| &mut *w.1) {
            // the camera's CheckDIShoot: SetAimPointW after every entity's tick
            aim_calls(ps, f, 5, vu0, s, r)?;
        }
    }
    s.stack.log.0.clear();
    // (lane S22) CHUD::Tick's weapon selector at the frame's end (after the world's render): the
    // scheduler running and the controller's menu state none or the selector's
    if s.kit.wsel.on
        && a.do_post_tick == Some(true)
        && let Some(p) = &f.pad
        && matches!(p.menustate, Some(0 | 1))
    {
        let eb8 = a.gate.as_ref().is_some_and(|g| g.eb8);
        let was = s.kit.wsel.open;
        s.sel_tick(cx, &p.state, f.dt, eb8)?;
        if let Some(m) = s.kit.wsel.menu {
            s.kit.wsel.menu_state = m;
        }
        s.kit.wsel.menu = None;
        if was != 0 || s.kit.wsel.open != 0 || f.sel.is_some() {
            r.sel_n += 1;
            let d = match &f.sel {
                None => Some(format!("the selector in state {} -> {}, the port's HudTick printed none", was, s.kit.wsel.open)),
                Some(l) if l.before != was => Some(format!("the selector's state before {was}, the port's {}", l.before)),
                Some(l) => crate::wsel::sel_diff(&s.kit.wsel, l),
            };
            match d {
                None => r.sel_same += 1,
                Some(d) => {
                    note(&mut r.first_sel_diff, f.n, || d.clone());
                    diff.get_or_insert(d);
                }
            }
        }
        if p.menustate != Some(s.kit.wsel.menu_state) {
            let d = format!("the menu state {} after the selector, the port's {:?}", s.kit.wsel.menu_state, p.menustate);
            note(&mut r.first_sel_diff, f.n, || d.clone());
            diff.get_or_insert(d);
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

/// The record's aim calls at a phase done on this side's aim (lane S18): which calls the game made
/// is the record's (the camera's reticle point and normal with them, the body's place and the
/// weapon's aim and fire nodes' offsets); what they leave is computed and compared whole.
fn aim_calls(ps: &mut PoseState, f: &Frame, phase: usize, vu0: &mut crate::body::Vu0, s: &Body, r: &mut Report) -> R<()> {
    let Some(lim) = AIM_LIMITS.with(|c| c.get()) else { return Ok(()) };
    let Some(mut aim) = ps.aim else {
        return Err("the aim computed without its first state");
    };
    let lines: Vec<&crate::record::AimLine> = f.aim.iter().filter(|l| l.phase == phase).collect();
    for (i, l) in lines.iter().enumerate() {
        // (an UpdateAimDir printed just before its SetAimPointW is that call's own)
        if l.kind == 'u' && lines.get(i + 1).is_some_and(|n| n.kind == 'p') {
            continue;
        }
        let mut b = l.before.body();
        // (lane S20) the prone aim's camera and ground: the last CheckDIShoot's
        if let Some((c, g)) = ps.cam {
            b.cam_z = Some(c);
            b.ground = Some(g);
        }
        let k = match l.kind {
            'p' => {
                aim.set_aim_point_w(vu0, &lim, &b, l.pt, l.norm, l.keep)?;
                0
            }
            'u' => {
                aim.update_aim_dir(vu0, &lim, &b)?;
                1
            }
            'w' => {
                aim.aim_weapon(vu0, &ps.parts, s.item as u8)?;
                2
            }
            _ => {
                aim.keep_prev();
                let fc = s.cur_fire_class().ok_or("UpdateAimParams without the kit's item")?;
                let (an, fnode) = match WEAPON_POINTS.with(|c| c.get()) {
                    None => (l.aim_node, l.fire_node),
                    Some(pt) => {
                        // (lane S20) the first state's nodes: the current class's where set
                        let mut n = ps.pts.unwrap_or([aim.aimpt.then_some(fc), aim.firept.then_some(fc)]);
                        // UpdateAimParams' own lookups of a null node
                        for (k, x) in n.iter_mut().enumerate() {
                            if x.is_none() {
                                *x = pt.lookup(fc, k);
                            }
                        }
                        ps.pts = Some(n);
                        let ours = (pt.node(n[0], 0), pt.node(n[1], 1));
                        r.points_n += 1;
                        let bits = |p: Option<[f32; 3]>| p.map(|v| v.map(f32::to_bits));
                        if bits(ours.0) == bits(l.aim_node) && bits(ours.1) == bits(l.fire_node) {
                            r.points_same += 1;
                        } else {
                            note(&mut r.first_points_diff, f.n, || {
                                format!("nodes {ours:?} (classes {n:?}), the port's {:?} {:?}", l.aim_node, l.fire_node)
                            });
                        }
                        ours
                    }
                };
                aim.update_aim_params(vu0, &ps.parts, fc, b.quat, an, fnode)?;
                3
            }
        };
        r.aim_n[k] += 1;
        let bits = |a: &crate::aim::Aim| {
            let mut v = vec![a.point_valid as u32, a.have_norm as u32, a.goal_valid as u32, a.prev_have_norm as u32, a.aimpt as u32, a.firept as u32];
            for p in [a.dir, a.goal, a.point, a.reticle, a.norm, a.prev_point, a.prev_reticle, a.prev_norm, a.aimpos, a.firepos] {
                v.extend(p.map(f32::to_bits));
            }
            v
        };
        if bits(&aim) == bits(&l.after.aim) {
            r.aim_same[k] += 1;
        } else {
            note(&mut r.first_aim_diff, f.n, || format!("{}: {aim:?}, the port's {:?}", l.kind, l.after.aim));
        }
    }
    ps.aim = Some(aim);
    Ok(())
}

/// The camera's CheckDIShoot on this side's aim (lane S20, `crate::shoot`): the record's `Ac` line
/// gives the camera's eye, matrix and far plane, the network flag, the option and the reticle type;
/// the ray's hits, the SetAimPointW calls, the probe and `m_retblocked` are computed and compared --
/// the calls against the record's phase-5 `Ap` lines (the arguments and the aim after each), the
/// blocked bit and the reticle's hit against the `AC` line, the ray's hits against its `[di]` line.
fn shoot_calls(ps: &mut PoseState, f: &Frame, col: &mut crate::collide::Collide, vu0: &mut crate::body::Vu0, s: &mut Body, r: &mut Report) -> R<()> {
    use crate::record::ShootLine;
    let Some(lim) = AIM_LIMITS.with(|c| c.get()) else { return Ok(()) };
    let Some(mats) = SHOOT.with(|c| c.get()) else { return Ok(()) };
    let mats: &crate::material::Materials = unsafe { &*mats };
    let Some(mut aim) = ps.aim else {
        return Err("the aim computed without its first state");
    };
    let Some(ShootLine::Enter { from, mat, mid, net, blocked, auto_aim, reticule, .. }) =
        f.shoot.iter().find(|l| matches!(l, ShootLine::Enter { .. })).cloned()
    else {
        return Ok(());
    };
    let e = f.phases[4].as_ref().ok_or("CheckDIShoot without the frame's e line (the body's place)")?;
    let body = crate::aim::Body {
        pos_w: e.pos,
        quat: e.quat,
        state: e.st,
        base_state: s.peek_base_state(),
        vel_m: e.vel_m,
        // (the prone aim: the camera's z as it calls, the ground under the SEAL as its tick left it
        // -- lane S22: `m_1344`, the e line's pq group, which AimAttainable reads)
        cam_z: Some([mat[8], mat[9], mat[10]]),
        ground: ground_of(e),
    };
    let st = ps.shoot.get_or_insert(crate::shoot::Shoot { blocked, autoaimed: false });
    let cur = s.kit.cur();
    let wep = s.kit.wep.as_mut().ok_or("CheckDIShoot without the weapon-up (m_wep_seq)")?;
    let linear = crate::kit::seq_linear_weight(&mut wep.seq);
    let input = crate::shoot::ShootIn {
        from,
        mat,
        mid_plane: mid,
        net,
        auto_aim,
        reticule,
        item: cur.map(|w| w.id),
        max_range: cur.map_or(0.0, |w| w.max_range),
        weapon_state: wep.state,
        eb8: f.phases[0].as_ref().and_then(|p| p.gate.as_ref()).is_some_and(|g| g.eb8),
    };
    let mut assist = |_: Option<[f32; 3]>| -> R<Option<[f32; 3]>> {
        match f.shoot.iter().find_map(|l| if let ShootLine::Assist { ret, out, .. } = l { Some((*ret, *out)) } else { None }) {
            Some((-1, _)) => Ok(None),
            Some((_, out)) => Ok(Some(out)),
            None => Err("the aim's assist asked without the record's Aa line"),
        }
    };
    let out = st.check_di_shoot(col, vu0, mats, &mut aim, &lim, &body, &input, linear, &mut assist)?;
    // the ray's hits against the record's camera ray (the [di] I line from the eye, the camera's flag)
    let bits3 = |p: [f32; 3]| p.map(f32::to_bits);
    if let Some(d) = f
        .di
        .iter()
        .filter(|(n, _)| *n == 5)
        .filter_map(|(_, l)| crate::collide::parse_di(l, false))
        .find(|d| d.kind == b'I' && d.cam == Some(true) && bits3(d.set.tail) == bits3(from))
    {
        r.shoot_rays += 1;
        let same = bits3(d.set.tip) == bits3(out.to)
            && d.hits.len() == out.hits.len()
            && d.hits.iter().zip(&out.hits).all(|(a, b)| bits3(a.pos) == bits3(b.pos) && bits3(a.norm) == bits3(b.norm) && a.node == b.node);
        if same {
            r.shoot_rays_same += 1;
        } else if d.hits.iter().any(|h| !col.knows(&h.node)) {
            return Err("the reticle's ray met a node the mission made (a SEAL, an entity): not in the world");
        } else {
            note(&mut r.first_shoot_diff, f.n, || format!("the ray to {:?} hits {:?}, the port's to {:?} {:?}", out.to, out.hits.iter().map(|h| (h.pos, String::from_utf8_lossy(&h.node).into_owned())).collect::<Vec<_>>(), d.set.tip, d.hits.iter().map(|h| (h.pos, String::from_utf8_lossy(&h.node).into_owned())).collect::<Vec<_>>()));
        }
    }
    // the calls against the record's SetAimPointW lines of the phase (each nested UpdateAimDir
    // printed before its own)
    let theirs: Vec<&crate::record::AimLine> = f.aim.iter().filter(|l| l.phase == 5 && l.kind == 'p').collect();
    r.shoot_n += 1;
    let opt = |p: Option<[f32; 3]>| p.map(bits3);
    let calls_same = theirs.len() == out.calls.len()
        && theirs.iter().zip(&out.calls).all(|(l, c)| opt(l.pt) == opt(c.pt) && opt(l.norm) == opt(c.norm) && l.keep == c.keep);
    let mut same = calls_same;
    // each call's aim after it (counted with the aim's SetAimPointW)
    let ab = |a: &crate::aim::Aim| {
        let mut v = vec![a.point_valid as u32, a.have_norm as u32, a.goal_valid as u32, a.prev_have_norm as u32, a.aimpt as u32, a.firept as u32];
        for p in [a.dir, a.goal, a.point, a.reticle, a.norm, a.prev_point, a.prev_reticle, a.prev_norm, a.aimpos, a.firepos] {
            v.extend(p.map(f32::to_bits));
        }
        v
    };
    r.aim_n[0] += out.calls.len();
    for (k, a) in out.aims.iter().enumerate() {
        if calls_same && ab(a) == ab(&theirs[k].after.aim) {
            r.aim_same[0] += 1;
        } else {
            same = false;
            note(&mut r.first_aim_diff, f.n, || format!("p (CheckDIShoot's): {a:?}, the port's {:?}", theirs.get(k).map(|l| l.after.aim)));
        }
    }
    if let Some(ShootLine::Exit { blocked, last, .. }) = f.shoot.iter().find(|l| matches!(l, ShootLine::Exit { .. })) {
        same &= *blocked == st.blocked;
        let ours = out.last.as_ref().map(|h| (bits3(h.pos), bits3(h.norm), h.node.clone()));
        let port = last.as_ref().map(|h| (bits3(h.pos), bits3(h.norm), h.node.as_bytes().to_vec()));
        same &= ours == port;
        if *blocked {
            r.shoot_blocked += 1;
        }
    }
    if same {
        r.shoot_same += 1;
    } else {
        note(&mut r.first_shoot_diff, f.n, || {
            format!(
                "calls {:?} blocked {}, the port's {:?} (Exit {:?})",
                out.calls,
                st.blocked,
                theirs.iter().map(|l| (l.pt, l.norm, l.keep)).collect::<Vec<_>>(),
                f.shoot.iter().find(|l| matches!(l, ShootLine::Exit { .. }))
            )
        });
    }
    r.shoot_probes += out.probe.is_some() as usize;
    // the probe against the record's Ab line (its ends and its hit): none where it has none
    let theirs_probe = f.shoot.iter().find_map(|l| if let ShootLine::Probe { from, to, hit } = l { Some((from, to, hit)) } else { None });
    let ours_probe = out.probe.as_ref();
    let probe_same = match (ours_probe, theirs_probe) {
        (None, None) => true,
        (Some((a, b, h)), Some((pa, pb, ph))) => {
            bits3(*a) == bits3(*pa)
                && bits3(*b) == bits3(*pb)
                && h.as_ref().map(|h| (bits3(h.pos), bits3(h.norm), h.node.clone()))
                    == ph.as_ref().map(|h| (bits3(h.pos), bits3(h.norm), h.node.as_bytes().to_vec()))
        }
        _ => false,
    };
    if theirs_probe.is_some() || ours_probe.is_some() {
        r.probe_n += 1;
        if probe_same {
            r.probe_same += 1;
            r.probe_hits += theirs_probe.is_some_and(|p| p.2.is_some()) as usize;
        } else {
            note(&mut r.first_shoot_diff, f.n, || format!("the probe {ours_probe:?}, the port's {theirs_probe:?}"));
        }
    }
    ps.aim = Some(aim);
    ps.cam = ground_of(e).map(|g| ([mat[8], mat[9], mat[10]], g));
    Ok(())
}

/// The ground's normal AimAttainable reads (`m_1344`, lane S22: the phase line's pq group; lane
/// S20 took the altitude's normal) -- `None` without the group. `aim::set_control(3)`: the
/// altitude's normal (the negative control).
pub(crate) fn ground_of(e: &Phase) -> Option<[f32; 3]> {
    if crate::aim::control() == 3 {
        return Some(e.alt_norm);
    }
    e.pq.as_ref().map(|q| q.m_1344)
}

/// `CZSealBody::CanPitch()` (seal_body.cpp; lane S18): not in states 4, 5, 8, 9, 10 (nor the top
/// blend in 4, 5, 8); else the top blend's first anim's overlay chain's last script's
/// `NoPitchtwist` absent.
pub(crate) fn can_pitch(cx: &Ctx, s: &Body) -> R<bool> {
    let top = s.stack.top().ok_or("an empty stack")?;
    let (st, ts) = (s.stack.state, top.state as i32);
    if st == 8 || ts == 8 || st == 9 || st == 10 || st == 5 || ts == 5 || st == 4 || ts == 4 {
        return Ok(false);
    }
    let a = top.anims.first().ok_or("a blend without anims")?;
    let last = match a.overlays.last() {
        Some((sc, _)) => sc.ok_or("an overlay without its script")?,
        None => a.script.ok_or("an anim without its script")?,
    };
    Ok(cx.common(last)?.pitchtwist)
}

/// `CZSealBody::CanHeadLook()` (seal_body.cpp, OVL2 0x587B40; lane pworld4): true without a blend; not in
/// states 8, 9, 10 (nor the top blend in 8); else the top blend's first anim's overlay chain's last script's
/// `NoHeadlooks` absent.
pub fn can_head_look(cx: &Ctx, s: &Body) -> R<bool> {
    let Some(top) = s.stack.top() else { return Ok(true) };
    let st = s.stack.state;
    if st == 8 || top.state == 8 || st == 9 || st == 10 {
        return Ok(false);
    }
    let a = top.anims.first().ok_or("a blend without anims")?;
    let last = match a.overlays.last() {
        Some((sc, _)) => sc.ok_or("an overlay without its script")?,
        None => a.script.ok_or("an anim without its script")?,
    };
    Ok(cx.common(last)?.headlooks)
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
    // (lane S26) the root part's height the record's last d pose leaves (func_00596D60's, unposed)
    let root_id = rec.parts.iter().find(|p| p.2 == "skel_root").map(|p| p.0);
    let mut root_fed: Option<f32> = None;
    for f in &rec.frames {
        let fed_now = root_fed;
        if let Some(d) = f.pose('d')
            && let Some(p) = d.parts.iter().find(|p| Some(p.id) == root_id)
        {
            root_fed = Some(p.pos[1]);
        }
        let root_fed = fed_now;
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
                // (lane S23) the throw as the record's last frame left it
                if let Some(k) = THROW.with(|c| c.get()) {
                    st.0.kit.throw_k = Some(k);
                    if let Some(t) = prev.and_then(|p| p.throw[3].as_ref()) {
                        st.0.kit.throwing = t.throwing;
                        st.0.kit.just_threw = t.just_threw;
                        st.0.kit.power = t.power;
                        st.0.kit.fire_time = t.fire_time;
                        st.0.kit.last_selected = t.last_selected;
                    }
                }
                // (lane S22) the weapon selector, shut, on the layout's Select and Inventory buttons
                if let (Some(row_y), Some(sb)) =
                    (SELECTOR.with(|c| c.get()), rec.layout.as_deref().and_then(crate::wsel::buttons_of))
                {
                    st.0.kit.wsel = crate::wsel::WeaponSel { on: true, row_y, buttons: sb, ..Default::default() };
                }
            }
            if posed && let Some(st) = &mut state {
                // the parts as the record's last frame left them
                let d = prev.and_then(|p| p.pose('d'));
                ps = d.and_then(|d| {
                    let mut parts = crate::pose::Parts::from_record(&rec.parts, d)?;
                    parts.gear = GEAR.with(|c| c.get());
                    Some(PoseState {
                        parts,
                        bl: Default::default(),
                        pin: Default::default(),
                        along,
                        names: rec.parts.clone(),
                        turn_rate,
                        quat: prev.and_then(|p| p.phases[4].as_ref()).map(|e| crate::body::Quat(e.quat)),
                        cursor: 0,
                        aim: prev.and_then(|p| p.aim.last()).map(|l| l.after.aim),
                        pts: None,
                        shoot: None,
                        cam: None,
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
        s.root_y_fed = root_fed;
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
