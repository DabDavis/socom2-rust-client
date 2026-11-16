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

/// `CanTurn()`: the first anim's last overlay's script turns.
fn can_turn(m: &gamez::motion::Motion, top: &Blend) -> R<bool> {
    let a = top.anims.first().ok_or("an empty blend")?;
    if !a.overlays.is_empty() {
        return Err("CanTurn over an anim's overlays: not written");
    }
    Ok(a.script.and_then(|s| s.get(m)).ok_or("no script")?.turn)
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

fn frame(
    world: &mut World,
    s: &mut Body,
    btn: &mut crate::stance::Button,
    cx: &Ctx,
    f: &Frame,
    a: &Phase,
    b: &Phase,
    r: &mut Report,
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
    s.item = ka.item;
    s.weapon_id = ka.weapon_id;
    s.alive = ka.alive;
    s.animset = ka.animset;
    s.overlay = ka.overlay;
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
    let pre = a.do_post_tick == Some(true);
    if pre {
        r.pre += 1;
        let mut env = env_for(cx, a, f, 0, world);
        let out = s.update_stance(cx, &mut *env);
        let st = env.stats();
        drop(env);
        r.rays += st[0];
        r.ray_diff += st[1];
        r.root_from_ray += st[2];
        out?;
        s.desired_stance = sa.desired_stance;
        s.peek_step()?;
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
    match s.diff(ka) {
        None => r.a_same += 1,
        Some(d) => {
            note(&mut r.first_a_diff, f.n, || d.clone());
            diff.get_or_insert(format!("after PreTick: {d}"));
        }
    }
    let tick = pre && b.switch == Some(true) && b.do_post_tick == Some(true);
    if tick {
        r.ticked += 1;
        *cx.picks.borrow_mut() = picks(kb);
        s.action_jump = kb.action_jump;
        s.airborne = kb.airborne;
        let mut env = env_for(cx, a, f, 1, world);
        s.tick_anim(cx, &mut *env)?;
        // Tick_0: the eased throttles kept, then the step
        s.prevx = s.m_244;
        s.prevz = s.m_240;
        s.tick0(cx, &mut *env)?;
        let st = env.stats();
        drop(env);
        r.rays += st[0];
        r.ray_diff += st[1];
        r.root_from_ray += st[2];
        s.interp_rundown();
        s.cnp_vel(cx)?;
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
    if let Some(ke) = &f.machine[4] {
        if s.diff(ke).is_none() {
            r.e_same += 1;
        }
    }
    Ok(diff)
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
pub fn run(rec: &Record, cx: &Ctx, resync: bool, mut world: World) -> Report {
    SLACK.with(|s| *s.borrow_mut() = cx.slack);
    let mut r = Report::default();
    let mut state: Option<(Body, crate::stance::Button)> = None;
    let mut stretch: Option<(usize, usize)> = None;
    let mut prev: Option<&Frame> = None;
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
        }
        prev = Some(f);
        let Some((s, btn)) = &mut state else { continue };
        r.frames += 1;
        let out = frame(&mut world, s, btn, cx, f, a, b, &mut r);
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
    let _ = flag::LOOPED;
    r
}
