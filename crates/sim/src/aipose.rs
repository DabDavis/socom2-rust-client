//! The other SEALs' pose (lane S30): an AI SEAL's parts frame by frame, written with the player's staged pose
//! (`crate::pose`: func_00577EA0's blend of the top blend's anims, Tick_0's tail, the blend-in's smoothing,
//! PrePostTick's save, orient and tilt) and what only the AI's tick reaches -- the head's look turning
//! (`CLook::LookTick`, `CZSealBody::ApplyLookAnim` over the look anims' tables) and an AI's PitchAnim (the
//! aim's goal, or the aim point to `m_1464`) -- held to the port's `[ai] <id> P<tag>` lines (socom-port lane
//! S30: `PLAT_POSE_TRACE=2`, `crate::record::seal_pose_record`).
//!
//! Inputs from the record (the AI's machine and brain are the AI lane's): the blend stack after each phase
//! (`[ai] <id> k<phase>`: the anims, their frames and weights, the interpolation's run-down), the look's set
//! (`SetDir`: its start quaternion, axis, time -- the `lq` group), PitchAnim's inputs (the `ax` group: the aim
//! and fire points, m_1464, CanHeadLook, CanPitch), the body's place, quaternion, velR and ground (the phase
//! lines). Computed: every part on every stage, the saves (a stack change before the pose: PushBlend /
//! PopBlend's SaveParts), LookTick's direction, the look and pitch turns.
//!
//! [`run`] runs it free from the record's first pose (each stage on this side's parts from the stage
//! before, frame to frame) or staged (each stage from the record's parts before it). [`foot_pin_step`]
//! is ComputeNextPosition's foot pin (func_0054EA80) on the posed parts, for the AI's step.

use crate::pose::{self, Blender, LookTables, Parts};
use crate::record::{Frame, PoseLine, Record};
use std::collections::BTreeMap;

type R<T> = Result<T, &'static str>;

thread_local! {
    static CONTROL: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// Negative controls: 1 the look left unturned (LookTick and ApplyLookAnim not run), 2 the AI's pitch to the
/// aim point always (the aim's goal never taken), 3 a save on every stack change before the pose (blending or
/// not), 4 the look's
/// yaw's sign flipped; 0 none.
pub fn set_control(k: u8) {
    CONTROL.with(|c| c.set(k));
}

fn control() -> u8 {
    CONTROL.with(|c| c.get())
}

/// How [`run`] takes each stage's parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Each stage from the record's parts before it.
    Staged,
    /// From the record's first pose on, every stage on this side's parts.
    Free,
}

/// What [`run`] reads besides the record.
pub struct Inputs<'a> {
    pub motion: &'a gamez::motion::Motion,
    pub tables: &'a LookTables,
    /// The prone look's script: the SEALs' anim set's GetScript(82) ([`prone_script`]).
    pub prone: Option<&'a gamez::motion::Common>,
}

thread_local! {
    static PARENTS_KEPT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Lane S38: the swap's end not done (its negative control), and the gear poses SetPartAsGear takes.
    static SWAP_OFF: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    static GEAR: std::cell::Cell<[Option<([f32; 3], [f32; 4])>; 3]> = const { std::cell::Cell::new([None; 3]) };
}

/// Lane S38: the rifle's and the pistol's gear poses (`crate::pose::gear_of`) the swap's end takes for
/// SetPartAsGear; unset, that part's pose is the record's (FED: `Report::gear_fed`).
pub fn set_gear(g: [Option<([f32; 3], [f32; 4])>; 3]) {
    GEAR.with(|c| c.set(g));
}

/// Lane S38: the swap's part events on `parts` -- a SetPartAsGear without the gear's pose (`set_gear` not called)
/// takes the q line's pose of the part and clears its slot (fed: the count returned).
fn apply_swap(parts: &mut Parts, q: &PoseLine, evs: Vec<crate::blend::PartEv>) -> R<usize> {
    let mut fed = 0;
    for e in evs {
        if let crate::blend::PartEv::AsGear(item) = e
            && parts.gear[item as usize].is_none()
        {
            let name = if item == 1 { "rifle" } else { "pistol" };
            if let Some(id) = pose_id(parts, name)
                && let Some(r) = q.parts.iter().find(|r| r.id as usize == id)
                && let Some(p) = parts.parts.get_mut(id).and_then(|p| p.as_mut())
            {
                p.pos = r.pos;
                p.rot = r.rot;
                if p.node_t.is_some() {
                    p.node_t = Some(p.pos);
                    p.node_r = Some(p.rot);
                }
                let pid = p.id as usize;
                parts.slots[pid] = None;
                fed += 1;
            }
            continue;
        }
        parts.apply(e)?;
    }
    Ok(fed)
}

/// Lane S38's negative controls: `f` run with pieces of the swap not done -- `mask` 1 its start (ChangeToPistolMode at
/// the push), 2 its blend's callback (the pistol's parenting), 4 its end (func_005A60D0 at the done); lane S36's
/// parents-moved fallback (the record's frame) is not taken either while any is off.
pub fn with_swap_off<T>(mask: u8, f: impl FnOnce() -> T) -> T {
    SWAP_OFF.with(|c| c.set(mask));
    let r = f();
    SWAP_OFF.with(|c| c.set(0));
    r
}

/// Lane S36's negative control: `f` run with the swap's part work not done (the free pose's weapons left as they
/// hung).
pub fn with_parents_kept<T>(f: impl FnOnce() -> T) -> T {
    PARENTS_KEPT.with(|c| c.set(true));
    let r = f();
    PARENTS_KEPT.with(|c| c.set(false));
    r
}

/// The SEALs' anim set's anim 82 (Tick_0's prone look: `m_animset->GetScript(82)`, kind 0).
pub fn prone_script<'m>(sets: &gamez::animset::AnimSets, motion: &'m gamez::motion::Motion) -> Option<&'m gamez::motion::Common> {
    let set = sets.find(b"Seal anim set")?;
    let (arch, rdr) = sets.get_script(set, 82, 0).ok()??;
    crate::blend::ScriptRef { arch: arch as u8, rdr: rdr as u16 }.get(motion)
}

/// The run's tally: per stage (q r b d) the frames posed and agreeing, the first difference, what was
/// refused; the parts after each frame's `b` and `d` stages (this side's); the look's ticks.
#[derive(Debug, Default)]
pub struct Report {
    pub n: [usize; 4],
    pub same: [usize; 4],
    pub first: [Option<(usize, String)>; 4],
    pub refused: BTreeMap<&'static str, usize>,
    /// Frames whose look turned (LookTick ran on a look not done) and whose look ApplyLookAnim turned off
    /// straight ahead.
    pub look_turning: usize,
    pub look_off_ahead: usize,
    /// LookTick's direction, fraction and done bit against the `r` line's.
    pub look_n: usize,
    pub look_same: usize,
    /// Frames PitchAnim bent the spine (to the goal, to the aim point).
    pub pitch_goal: usize,
    pub pitch_aim: usize,
    /// Saves done for a stack change before the pose.
    pub saves: usize,
    /// Frames with a pose but no stack line after Tick (not posed: the record's stack unparsed).
    pub no_stack: usize,
    /// Parts whose node the frame's tick took away (the record's: a weapon dropped at death).
    pub nodes_dropped: usize,
    /// Lane S36: frames whose tick swapped the weapon (the swap's part work ours, its frame the record's: FED).
    pub parents_fed: usize,
    /// Lane S36: frames posed with a swap's blend on top (IsChangingWeapons: the weapon slots left alone).
    pub swapping: usize,
    /// Lane S38: the swaps ended in the frame's Tick (a swap's blend done: func_005A60D0's part work ours), and the
    /// SetPartAsGear poses taken from the record for want of the gear (`set_gear` not called).
    pub swap_ends: usize,
    pub gear_fed: usize,
    /// Lane S38: the swaps begun standing still (the swap's blend pushed: ChangeToPistolMode(false) ours).
    pub swap_starts: usize,
    /// Lane S38: the swap blends' callbacks run in Tick (the pistol's parenting ours).
    pub swap_callbacks: usize,
    pub parts_b: BTreeMap<usize, Parts>,
    pub parts_d: BTreeMap<usize, Parts>,
}

fn stack_key(k: &crate::machine::Body) -> Vec<(i16, i16)> {
    k.stack.blends.iter().map(|b| (b.anim_type as i16, b.state as i16)).collect()
}

/// The pushes and pops between two stacks: the blends past their common bottom (by anim type) popped, the new
/// ones pushed.
fn blend_ops(a: &crate::machine::Body, b: &crate::machine::Body) -> usize {
    let (x, y) = (&a.stack.blends, &b.stack.blends);
    let common = x.iter().zip(y.iter()).take_while(|(p, q)| p.anim_type == q.anim_type).count();
    (x.len() - common) + (y.len() - common)
}

impl Report {
    fn note(&mut self, k: usize, n: usize, d: Option<String>) {
        self.n[k] += 1;
        match d {
            None => self.same[k] += 1,
            Some(d) => {
                if k == 0 && std::env::var("AIPOSE_ALL").is_ok() {
                    println!("  q differs at {n}: {d}");
                }
                self.first[k].get_or_insert((n, d));
            }
        }
    }
}

/// The record's parts for a line (the slots, the parents and the gear as it files them).
fn parts_of(rec: &Record, l: &PoseLine) -> R<Parts> {
    Parts::from_record(&rec.parts, l).ok_or("the record's parts")
}

/// The q stage: the top blend of the stack after Tick (`kb`) posed onto `parts` (func_00577EA0).
fn stage_q(inp: &Inputs, bl: &mut Blender, parts: &mut Parts, f: &Frame, q: &PoseLine, changing: bool) -> R<()> {
    let kb = f.machine[1].as_ref().ok_or("no stack after Tick")?;
    let top = kb.stack.top().ok_or("an empty stack")?;
    let cx = pose::Ctx {
        motion: inp.motion,
        interpolate: q.interpolate,
        item: kb.item as u8,
        changing,
    };
    if kb.overlay && kb.ov.is_none() {
        return Err("the body's overlay without its anim");
    }
    pose::pose(bl, &cx, parts, top, kb.ov.as_ref(), kb.animset & 8 != 0)
}

/// The r stage: Tick_0's tail on the posed parts -- the root, the look, the pitch, the recoil, the lean.
/// The look's and PitchAnim's inputs the q and r lines' (`lq`, `ax`); returns LookTick's state.
fn stage_r(inp: &Inputs, vu0: &mut crate::body::Vu0, parts: &mut Parts, rec: &Record, f: &Frame, q: &PoseLine, r: &PoseLine) -> R<Option<pose::LookState>> {
    let kb = f.machine[1].as_ref().ok_or("no stack after Tick")?;
    let b = f.phases[1].as_ref().ok_or("no b line")?;
    let a = f.phases[0].as_ref().ok_or("no a line")?;
    let top = kb.stack.top().ok_or("an empty stack")?;
    let (qx, rx) = (q.ax.as_ref().ok_or("a pose line without its ax group")?, r.ax.as_ref().ok_or("no ax")?);
    let (quat0, cross) = q.look_q.ok_or("a pose line without its lq group")?;
    let l = &q.looks[0];
    let dt = a.mv.as_ref().map_or(f.dt, |m| m.m_2e0);
    let w = if qx.set_408 { 1.0 } else { qx.wep_weight };
    let look = pose::LookIn {
        state: pose::LookState {
            curr_dir: l.curr_dir,
            quat0,
            cross,
            delta_t: l.delta_t,
            frac_t: l.frac_t,
            done: l.done,
            goal_dir: l.goal_dir,
            rate: l.rate,
        },
        can_head_look: qx.can_head_look.ok_or("CanHeadLook with no top blend")? && control() != 1,
        dt,
        tables: inp.tables,
        prone: inp.prone,
    };
    let ai_pitch = pose::AiPitch {
        is_ai: rx.is_ai,
        aim_valid: rx.aim_valid && control() != 2 || control() == 2,
        ap: rx.ap.or(rx.fp),
        m_1464: rx.m_1464,
        goal: q.aim_goal,
        quat: a.quat,
    };
    let after = pose::After {
        eae0: rec.types.get("EAE0") == Some(&(top.anim_type as i32)),
        animate_me: q.animate_me,
        top_state: top.state as i32,
        wep_weight: w,
        state: b.st,
        blend_26: top.anim_type as i32 == 26,
        look_dir: q.look_dir,
        look_done: l.done,
        lean: q.lean,
        airborne: kb.airborne,
        // (Tick_0's lean reads the velocities as Tick_0 leaves them: the r line's when the record has them --
        // an AI's ComputeNextPosition changes m_velM before the b line)
        vel_r_y: rx.vel.map_or(b.mv.as_ref().map_or(0.0, |m| m.vel_r[1]), |v| v.1[1]),
        vel_m_z: rx.vel.map_or(b.vel_m[2], |v| v.0[2]),
        recoil_on: q.recoil_on,
        recoil: q.recoil,
        can_head_look: None,
        pitch: None,
        recoil_in: Some(pose::RecoilIn {
            on: q.recoil_on,
            dt,
            state: kb.stack.state,
            desired: kb.desired_state,
            item: kb.item,
            eb8: a.gate.as_ref().is_some_and(|g| g.eb8),
        }),
        look: Some(look),
        ai_pitch: Some((qx.can_pitch.ok_or("CanPitch with no top blend")?, ai_pitch)),
    };
    let flip = control() == 4;
    if flip {
        // (the control: the look's yaw mirrored -- its direction's x negated before GetFractionalRotations)
        let mut a2 = after;
        if let Some(li) = a2.look.as_mut() {
            li.state.curr_dir[0] = -li.state.curr_dir[0];
            li.state.quat0 = [li.state.quat0[0], -li.state.quat0[1], -li.state.quat0[2], li.state.quat0[3]];
            li.state.cross = [li.state.cross[0], -li.state.cross[1], -li.state.cross[2]];
        }
        let (_, out) = pose::after_pose_pitched(parts, &a2, Some(vu0))?;
        return Ok(out.look);
    }
    let (_, out) = pose::after_pose_pitched(parts, &after, Some(vu0))?;
    Ok(out.look)
}

/// The d stage: PrePostTick's save (unless blending: the b line's m_interp1), OrientParts, func_00548090's
/// tilt; then a stack change in PrePostTick's kit (the c line's stack to the d line's) with the body
/// blending saves the parts. `root_r` the root node's rotation as the last frame left it.
fn stage_d(vu0: &mut crate::body::Vu0, parts: &mut Parts, rec: &Record, inp: &Inputs, f: &Frame, pb: &PoseLine, root_r: [f32; 4]) -> R<()> {
    let dd = f.phases[3].as_ref().ok_or("no d line")?;
    let kd = f.machine[3].as_ref().ok_or("no stack after PrePostTick")?;
    let root = pose::named(parts, "skel_root").ok_or("no root")?;
    parts.parts[root].as_mut().unwrap().node_r = Some(root_r);
    let up = parts.root_up().ok_or("the root's node")?;
    if !(pb.interp1 > 0.0) {
        parts.save();
    }
    parts.orient();
    let top = kd.stack.top().ok_or("an empty stack")?;
    let c = top.anims[0].script.ok_or("no script")?.get(inp.motion).ok_or("a script the archives lack")?;
    let is = |t: i32| top.anim_type as i32 == t;
    let t = pose::Tilt {
        airborne: kd.airborne,
        top_state: top.state as i32,
        tfrac: top.tfrac,
        marks: c.tune.normalize,
        ef08: rec.types.get("EF08").is_some_and(|&e| is(e)),
        blend_19_25: is(19) || is(25),
        prone: dd.st == 2,
        norm: dd.alt_norm,
        quat: dd.quat,
    };
    pose::tilt(parts, vu0, &t, up)?;
    if let Some(kc) = &f.machine[2]
        && stack_key(kc) != stack_key(kd)
        && pb.interp1 > 0.0
    {
        parts.save();
    }
    Ok(())
}

/// The SEAL's pose over its record (a [`crate::record::seal_pose_record`] or the player's own), each stage
/// held to the record's line.
pub fn run(rec: &Record, inp: &Inputs, vu0: &mut crate::body::Vu0, mode: Mode) -> Report {
    run_with(rec, inp, vu0, mode, None)
}

/// Lane pworld2: the SEAL's FIRST frame posed free from its creation (`start`: [`created_parts`]) -- no record's
/// pose before it; the end before the first frame is the creation's (no blend-in: m_interp1 0). Only the record's
/// first posed frame is compared (its stages q r b d).
pub fn run_first(rec: &Record, inp: &Inputs, vu0: &mut crate::body::Vu0, start: &Parts) -> Report {
    let Some(k) = rec.frames.iter().position(|f| f.pose('q').is_some() && f.machine[1].is_some()) else { return Report::default() };
    let mut one = rec.clone();
    one.frames = vec![rec.frames[k].clone()];
    let created = PoseLine { parts: vec![], ..rec.frames[k].pose('q').cloned().unwrap_or_default() };
    let created = PoseLine { interp1: 0.0, interp2: 0.0, ..created };
    run_with(&one, inp, vu0, Mode::Free, Some((start.clone(), &created, None)))
}

/// Lane pworld2: the parts as ftsCreateSeal leaves them, before the first tick: each part's pose and save the anim
/// set's bind (`bound`: a [`gamez::chars::Seal`] after `orient_bind(_, false)` -- func_0058C600's, the root's x and
/// z kept), each part's node as the model made it (`made`: the same SEAL before any OrientParts: its translation and
/// rotation). `bind_nodes` (the negative control): the nodes as the bind orients them instead.
pub fn created_parts(made: &gamez::chars::Seal, bound: &gamez::chars::Seal, bind_nodes: bool) -> Parts {
    let mut parts: Vec<Option<pose::Part>> = vec![None; pose::N];
    let mut slots = [None; pose::N];
    let node_at = |s: &gamez::chars::Seal, path: &[usize]| {
        let mut n = &s.node;
        for &i in path {
            n = n.children.get(i)?;
        }
        Some(n.matrix())
    };
    for (i, (b, m)) in bound.parts.iter().zip(made.parts.iter()).enumerate() {
        let (Some(b), Some(m)) = (b, m) else { continue };
        if i >= pose::N {
            break;
        }
        let src = if bind_nodes { bound } else { made };
        // the "weapon" part's node is the constructor's `new zdb::CNode` (AddBodyPart(n, 0): no parent, in no
        // tree, the unit matrix), which -- not an item gear's -- the constructor's end leaves it
        let unit: [f32; 16] = std::array::from_fn(|k| if k % 5 == 0 { 1.0 } else { 0.0 });
        let node = match m.node.as_deref() {
            Some(p) => node_at(src, p),
            None if i == pose::N - 1 => Some(unit),
            None => None,
        };
        slots[i] = Some(i);
        parts[i] = Some(pose::Part {
            id: b.id,
            parent: b.parent,
            name: b.name.as_ref().map(|n| String::from_utf8_lossy(n).into_owned()).unwrap_or_default(),
            active: b.live,
            pos: b.pos,
            rot: b.rot,
            saved_pos: b.pos,
            saved_rot: b.rot,
            node_t: node.map(|x| [x[12], x[13], x[14]]),
            node_r: node.map(|x| crate::body::Quat::from_matrix(&[[x[0], x[1], x[2]], [x[4], x[5], x[6]], [x[8], x[9], x[10]]]).0),
        });
    }
    Parts { parts, slots, gear: [None; 3], kit_drops: Default::default() }
}

/// `EQUIP_BINOCULARS` (zweapon.h).
pub const EQUIP_BINOCULARS: u8 = 190;

/// (lane aibody20) `CZKit::SetupBinocular` (seal_kit.cpp, OVL2: `if (!HasItem(EQUIP_BINOCULARS)) SetItem(m_num_items,
/// EQUIP_BINOCULARS)`), which CSealCtrlAi::InitAiBrain calls for every AI not on the player's team (its `m_team & 2`
/// arm gives a Navy SEAL item 128's choice instead) -- after ftsCreateSeal's SetItem loop, before the first tick. No
/// model (SetItem hangs none: `m_itemptr` keeps the type's weapons') and no ammunition (SetItemAmmo is not called).
/// What it changes at the start: an unarmed SEAL's `m_item[0]` is the binoculars, so CZKit::FirstFrame's first arm
/// runs -- ChangeItemModel(_, _, 0, true) with item 0's fire class not a rifle's: ChangeToPistolMode(true) (m_item 2),
/// the rifle part as gear, func_0057D5E0(2) -- held on pw2a's Informant (its first frame's rifle part at the gear's
/// pose, its body's item 2). An armed SEAL's items 0/1 come first: its first frame is unchanged.
pub fn setup_binocular(items: &mut Vec<u8>) {
    if !items.contains(&EQUIP_BINOCULARS) {
        items.push(EQUIP_BINOCULARS);
    }
}

/// Lane pworld3: the kit's first frame on the parts (`CZKit::FirstFrame`, OVL2 0x5C1660's first PreTick:
/// `ChangeItemModel(_, _, 0, true)` -- seal_kit.cpp 2081): item 0's fire class a rifle's,
/// `ChangeToRifleMode(true)` (the rifle into the right hand and its slot, the pistol to the right thigh out of
/// its slot, both not live; SetPartAsGear on the pistol; the weapon's slot emptied) and the pistol made gear
/// again; otherwise `ChangeToPistolMode(true)` (the pistol into the hand and its slot, the rifle on the lower
/// spine in its slot; the weapon's slot emptied) and the rifle made gear. A part's model is the kit's
/// `m_itemptr[index + 1]` (`ReParentToRifle`/`ReParentToPistol`: with no primary, ReParentToRifle's index -1
/// takes the "null" model, `m_itemptr[0]`; ReParentToPistol tests -1 for the rifle): `kit` the models'
/// matrices, `None` where none was made; a part without a model keeps its parent, slot and live bit
/// (each move tests `m_node`). SetPartAsGear: the gear's pose (`gear`, `pose::gear_of`), oriented onto its
/// node when it has one, its slot emptied. The launcher's SetPartAsGear is not a filed part's (not compared).
/// The anims' remap (func_0057D5E0) is the blend stack's, not the parts'. An unarmed SEAL (`items` empty, the
/// kit made -- `kit` holds the "null" model) is legitimately empty: FirstFrame tests `m_item[0]` then `m_item[1]`
/// (null or id 254) and calls no ChangeItemModel, UpdateScopeModel and the silencer need a primary, the fire
/// modes are the kit's own state -- the parts are left as created (the Informant). Refused: no kit made
/// (`kit` empty: Cast::weapons not loaded, so `items` says nothing).
pub fn kit_first_frame(parts: &mut Parts, items: &[u8], kit: &[Option<[f32; 16]>], gear: [Option<([f32; 3], [f32; 4])>; 3]) -> R<()> {
    if kit.is_empty() {
        return Err("the kit not made (Cast::weapons not loaded)");
    }
    if items.is_empty() {
        return Ok(());
    }
    let (rifle, pistol, weapon) = (pose::N - 4, pose::N - 3, pose::N - 1);
    let named = |parts: &Parts, n: &str| pose::named(parts, n).ok_or("a part the weapons hang on");
    let (rhand, rthigh, spinelo) = (named(parts, "rhand")? as i32, named(parts, "rthigh")? as i32, named(parts, "spinelo")? as i32);
    // GetPrimaryIndex / GetSecondaryIndex: IsPrimaryType's classes are fire class 1's, IsSecondaryType's (4) class 2's
    let index = |c: u8| items.iter().position(|&i| gamez::chars::fire_class(i) == c).map(|i| i as i64).unwrap_or(-1);
    let (pi, si) = (index(1), index(2));
    let model = |i: i64| kit.get((i + 1) as usize).copied().flatten();
    let rifle_class = gamez::chars::fire_class(items[0]) == 1;
    let rm = if rifle_class { model(pi) } else if pi != -1 { model(pi) } else { None };
    let pm = if rifle_class { model(si) } else if si != -1 { model(si) } else { None };
    let (rn, pn) = (if pi != -1 { "rifle" } else { "null" }, if si != -1 { "pistol" } else { "null" });
    let set_node = |p: &mut pose::Part, m: [f32; 16]| {
        p.node_t = Some([m[12], m[13], m[14]]);
        p.node_r = Some(crate::body::Quat::from_matrix(&[[m[0], m[1], m[2]], [m[4], m[5], m[6]], [m[8], m[9], m[10]]]).0);
    };
    // a part's name is its node's: the item model's, named by its fire class (InitItemModel), "null" for m_itemptr[0]
    let hang = |parts: &mut Parts, id: usize, m: Option<[f32; 16]>, name: &str, parent: i32, slotted: bool| {
        let Some(m) = m else { return };
        if let Some(p) = parts.parts.get_mut(id).and_then(|p| p.as_mut()) {
            set_node(p, m);
            p.name = name.to_string();
            p.parent = parent;
            p.active = false;
        }
        parts.slots[id] = slotted.then_some(id);
    };
    let as_gear = |parts: &mut Parts, id: usize, g: Option<([f32; 3], [f32; 4])>| {
        if let Some(p) = parts.parts.get_mut(id).and_then(|p| p.as_mut()) {
            if let Some((o, q)) = g {
                p.pos = o;
                p.rot = q;
            }
            if p.node_t.is_some() {
                p.node_t = Some(p.pos);
                p.node_r = Some(p.rot);
            }
        }
        parts.slots[id] = None;
    };
    if rifle_class {
        hang(parts, rifle, rm, rn, rhand, true);
        hang(parts, pistol, pm, pn, rthigh, false);
        as_gear(parts, pistol, gear[2]);
        parts.slots[weapon] = None;
        as_gear(parts, pistol, gear[2]);
    } else {
        hang(parts, pistol, pm, pn, rhand, true);
        hang(parts, rifle, rm, rn, spinelo, true);
        parts.slots[weapon] = None;
        as_gear(parts, rifle, gear[1]);
    }
    Ok(())
}

fn run_with<'a>(rec: &'a Record, inp: &Inputs, vu0: &mut crate::body::Vu0, mode: Mode, start: Option<(Parts, &'a PoseLine, Option<&'a crate::machine::Body>)>) -> Report {
    let mut rep = Report::default();
    let mut bl = Blender::default();
    // this side's parts as the last frame's d stage left them (Free), and the record's last d line
    let (mut ours, mut prev_d, mut prev_kd): (Option<Parts>, Option<&PoseLine>, Option<&crate::machine::Body>) = match start {
        Some((p, l, k)) => (Some(p), Some(l), k),
        None => (None, None, None),
    };
    for f in &rec.frames {
        if f.pose('q').is_some() && f.machine[1].is_none() {
            rep.no_stack += 1;
        }
        let (Some(q), Some(_kb)) = (f.pose('q'), &f.machine[1]) else {
            if let Some(d) = f.pose('d') {
                prev_d = Some(d);
                if mode == Mode::Free && ours.is_none() {
                    ours = parts_of(rec, d).ok();
                }
            }
            if f.machine[3].is_some() {
                prev_kd = f.machine[3].as_ref();
            }
            continue;
        };
        let Some(pd) = prev_d else {
            prev_d = f.pose('d');
            prev_kd = f.machine[3].as_ref().or(prev_kd);
            continue;
        };
        let res: R<()> = (|| {
            // q
            let mut parts = match (mode, ours.take()) {
                (Mode::Free, Some(p)) => p,
                _ => parts_of(rec, pd)?,
            };
            let root_r = {
                let i = pose::named(&parts, "skel_root").ok_or("no root")?;
                parts.parts[i].as_ref().and_then(|p| p.node_r).ok_or("the root's node")?
            };
            if mode == Mode::Staged {
                // (SaveParts in the anim step, the slots and parents: the record's)
                let qp = parts_of(rec, q)?;
                for (p, r) in parts.parts.iter_mut().zip(qp.parts.iter()) {
                    if let (Some(p), Some(r)) = (p, r) {
                        p.saved_pos = r.saved_pos;
                        p.saved_rot = r.saved_rot;
                        p.active = r.active;
                        p.parent = r.parent;
                    }
                }
                parts.slots = qp.slots;
            } else {
                // a blend pushed or popped since the last frame's end (PreTick, Tick's anim step) while the
                // body blends (m_interp1 > 0 before it): PushBlend / PopBlend's SaveParts -- not blending,
                // PrePostTick's save stands
                let mut before = prev_kd;
                let mut save = false;
                for k in [0usize, 1] {
                    let Some(now) = f.machine[k].as_ref() else { continue };
                    // each push or pop saves once the body blends -- the first of a phase's from a body at rest
                    // does not, and starts the blend-in (m_interp1) for the next; a push of the type on top
                    // restarts the blend-in without changing the stack's types (m_interp1 up again)
                    if let Some(b) = before {
                        let ops = blend_ops(b, now);
                        let restart = ops == 0 && now.stack.interp1 > b.stack.interp1;
                        let need = if b.stack.interp1 > 0.0 || control() == 3 { 1 } else { 2 };
                        if ops >= need || (restart && b.stack.interp1 > 0.0) {
                            save = true;
                        }
                    }
                    before = Some(now);
                }
                // (the restart seen at the pose: the q line's m_interp1 above the last frame's end's)
                if pd.interp1 > 0.0 && q.interp1 > pd.interp1 {
                    save = true;
                }
                if save {
                    parts.save();
                    rep.saves += 1;
                }
            }
            // a part's node taken away in the frame's tick (the weapon dropped at death: its node handed to
            // the pickup) -- the record's, counted
            for r in &q.parts {
                if r.node_t.is_none()
                    && let Some(p) = parts.parts.get_mut(r.id as usize).and_then(|p| p.as_mut())
                    && p.node_t.is_some()
                {
                    p.node_t = None;
                    p.node_r = None;
                    rep.nodes_dropped += 1;
                }
            }
            // lane S36: a weapon hung elsewhere in the frame's tick -- the swap: ChangeToPistolMode (the rifle onto the
            // lower spine, kept in its slot and made inactive, the weapon's slot cleared) or ChangeToRifleMode (the
            // rifle into the hand; the pistol holstered on the thigh as gear when it goes there), their part work
            // ours (`Parts::apply`: lane S18's events, as sim::kit logs them for the player); WHEN it comes (func_005A64C0's
            // at-once arm or the swap overlay's event 5/6: the swap machine, not written for the AI) is the record's --
            // the q line's rifle (or pistol) parent moved -- FED, counted. Walker 6 at s34-refuseC frame 3329 (to its
            // pistol, standing: the rifle's parent 18 to 7)
            // lane S38: the swap's end -- the swap's blend (53-55) on top after PreTick done in Tick (popped: the
            // top after Tick another): its done arm calls func_005A60D0 -- played backwards (flag 0x20: the rifle's
            // way) ChangeToRifleMode(false) (the rifle into the hand, slotted, inactive; the weapon's slot cleared) and
            // the pistol as gear; else the rifle onto the lower spine, inactive, and SetPartAsGear on it (its gear's
            // pose, its slot cleared). Walker 6 at s34-refuseC frame 3621 (54 to 18: the rifle unslotted)
            if !PARENTS_KEPT.with(|c| c.get())
                && SWAP_OFF.with(|c| c.get()) & 4 == 0
                && let (Some(ta), Some(tb)) = (f.machine[0].as_ref().and_then(|k| k.stack.top()), f.machine[1].as_ref().and_then(|k| k.stack.top()))
                && matches!(ta.anim_type, 53..=55)
                && !matches!(tb.anim_type, 53..=55)
            {
                use crate::blend::{Hang, PartEv::*};
                if parts.gear.iter().all(|g| g.is_none()) {
                    parts.gear = GEAR.with(|c| c.get());
                }
                let evs = if ta.flags & 0x20 != 0 {
                    vec![Hang(1, Hang::RHand), Slot(1, true), Inactive(1), NoWeapon, AsGear(2)]
                } else {
                    vec![Hang(1, Hang::Spinelo), Inactive(1), AsGear(1)]
                };
                rep.gear_fed += apply_swap(&mut parts, q, evs)?;
                rep.swap_ends += 1;
            }
            // lane S38: the swap's start -- a swap's blend (53-55) pushed before the frame's PreTick ended (the last
            // frame's end another on top, the `a` stack's top a swap's): func_005A64C0 standing still (or prone) calls
            // ChangeToPistolMode(false) as it pushes it, either way -- the rifle onto the lower spine, kept in its slot,
            // inactive; the weapon's slot cleared (to the pistol, func_0057D5E0 readies it: the kit's, no part). Walker 6
            // at s34-refuseC frame 3329 (the push in the controller's PreTick, before the `a` line)
            if !PARENTS_KEPT.with(|c| c.get())
                && SWAP_OFF.with(|c| c.get()) & 1 == 0
                && let (Some(tp), Some(ta)) = (prev_kd.and_then(|k| k.stack.top()), f.machine[0].as_ref().and_then(|k| k.stack.top()))
                && !matches!(tp.anim_type, 53..=55)
                && matches!(ta.anim_type, 53..=55)
            {
                use crate::blend::{Hang, PartEv::*};
                for e in [Hang(1, Hang::Spinelo), Slot(1, true), Inactive(1), NoWeapon] {
                    parts.apply(e)?;
                }
                rep.swap_starts += 1;
            }
            // lane S38: the swap blend's callback run in Tick (the `a` stack's top a swap's with its callback, the `b`
            // stack's top the same blend without it: CBody's tick crossed its time -- 0.72, 0.82, 0.62 for 53-55, as
            // func_00588BC0 set it at the push): forwards ParentPistolToRHandCallback (the pistol into the hand,
            // slotted, inactive), backwards ParentPistolToRThighAsGearCallback (the pistol holstered on the thigh as
            // gear). Walker 6 at s34-refuseC frame 3615 (54 forwards: the pistol into the hand)
            if !PARENTS_KEPT.with(|c| c.get())
                && SWAP_OFF.with(|c| c.get()) & 2 == 0
                && let (Some(ta), Some(tb)) = (f.machine[0].as_ref().and_then(|k| k.stack.top()), f.machine[1].as_ref().and_then(|k| k.stack.top()))
                && matches!(ta.anim_type, 53..=55)
                && tb.anim_type == ta.anim_type
                && ta.callback.is_some()
                && tb.callback.is_none()
            {
                use crate::blend::{Hang, PartEv::*};
                if parts.gear.iter().all(|g| g.is_none()) {
                    parts.gear = GEAR.with(|c| c.get());
                }
                let evs = if ta.flags & 0x20 != 0 {
                    vec![Hang(2, Hang::RThigh), Slot(2, false), Inactive(2), AsGear(2)]
                } else {
                    vec![Hang(2, Hang::RHand), Slot(2, true), Inactive(2)]
                };
                rep.gear_fed += apply_swap(&mut parts, q, evs)?;
                rep.swap_callbacks += 1;
            }
            let moved_to = |name: &str| -> Option<i32> {
                let id = pose_id(&parts, name)?;
                let pp = q.parts.iter().find(|r| r.id as usize == id)?.parent?;
                let p = parts.parts.get(id)?.as_ref()?;
                (p.parent != pp && p.node_t.is_some()).then_some(pp)
            };
            if !PARENTS_KEPT.with(|c| c.get()) && SWAP_OFF.with(|c| c.get()) == 0 {
                use crate::blend::{Hang, PartEv::*};
                let spinelo = pose_id(&parts, "spinelo").map(|x| x as i32);
                let rhand = pose_id(&parts, "rhand").map(|x| x as i32);
                let rthigh = pose_id(&parts, "rthigh").map(|x| x as i32);
                let rifle = moved_to("rifle");
                let pistol = moved_to("pistol");
                let mut evs: Vec<crate::blend::PartEv> = vec![];
                if rifle.is_some() && rifle == spinelo {
                    // ChangeToPistolMode(hand): the pistol into the hand first when asked
                    if pistol.is_some() && pistol == rhand {
                        evs.extend([Hang(2, Hang::RHand), Slot(2, true), Inactive(2)]);
                    }
                    evs.extend([Hang(1, Hang::Spinelo), Slot(1, true), Inactive(1), NoWeapon]);
                } else if rifle.is_some() && rifle == rhand {
                    evs.extend([Hang(1, Hang::RHand), Slot(1, true), Inactive(1)]);
                    if pistol.is_some() && pistol == rthigh {
                        evs.extend([Hang(2, Hang::RThigh), Slot(2, false), Inactive(2), AsGear(2)]);
                    }
                    evs.push(NoWeapon);
                } else if pistol.is_some() && pistol == rhand {
                    // ParentPistolToRHandCallback alone (the swap overlay's event 6, later in the swap)
                    evs.extend([Hang(2, Hang::RHand), Slot(2, true), Inactive(2)]);
                } else if pistol.is_some() && pistol == rthigh {
                    evs.extend([Hang(2, Hang::RThigh), Slot(2, false), Inactive(2), AsGear(2)]);
                } else if rifle.is_some() || pistol.is_some() {
                    return Err("a weapon hung on a part no swap names");
                }
                if !evs.is_empty() {
                    for e in evs {
                        parts.apply(e)?;
                    }
                    rep.parents_fed += 1;
                }
            }
            // lane S36: IsChangingWeapons(true) for the pose's weapon slots -- a swap's blend on top (anims 53, 54, 55:
            // the standing, crouched and prone swaps; walker 6 at s34-refuseC frame 3329, its pistol left out of its
            // slot) -- ours from the stack after Tick; its other arms (the kit's asked item, the four statics' blends,
            // the walking swap's overlay) are not read here (an AI's kit is not traced)
            let swapping = !PARENTS_KEPT.with(|c| c.get()) && f.machine[1].as_ref().is_some_and(|kb| matches!(kb.curblend, 53..=55));
            if swapping {
                rep.swapping += 1;
            }
            stage_q(inp, &mut bl, &mut parts, f, q, mode == Mode::Staged || swapping)?;
            rep.note(0, f.n, parts.diff(q));
            // r
            let Some(r) = f.pose('r') else { return Err("no r line") };
            if mode == Mode::Staged {
                parts = parts_of(rec, q)?;
            }
            let look = stage_r(inp, vu0, &mut parts, rec, f, q, r)?;
            if let Some(l) = look {
                if !q.looks[0].done {
                    rep.look_turning += 1;
                }
                if l.curr_dir != [0.0, 0.0, -1.0] {
                    rep.look_off_ahead += 1;
                }
                rep.look_n += 1;
                let rl = &r.looks[0];
                if l.curr_dir.map(f32::to_bits) == rl.curr_dir.map(f32::to_bits)
                    && l.frac_t.to_bits() == rl.frac_t.to_bits()
                    && l.done == rl.done
                {
                    rep.look_same += 1;
                }
            }
            if let (Some(rx), Some(qx)) = (&r.ax, &q.ax) {
                let w = if qx.set_408 { 1.0 } else { qx.wep_weight };
                if w > 0.0 && qx.can_pitch == Some(true) && f.phases[1].as_ref().is_some_and(|b| b.st != 2) {
                    if rx.is_ai && !rx.aim_valid {
                        rep.pitch_goal += 1;
                    } else {
                        rep.pitch_aim += 1;
                    }
                }
            }
            rep.note(1, f.n, parts.diff(r));
            // b
            let Some(pb) = f.pose('b') else { return Err("no b pose line") };
            if mode == Mode::Staged {
                parts = parts_of(rec, r)?;
            }
            pose::smooth(&mut parts, (r.interp1, r.m_10d0), (pb.interp1, pb.m_10d0), r.interp2)?;
            rep.note(2, f.n, parts.diff(pb));
            rep.parts_b.insert(f.n, parts.clone());
            // d
            let Some(pdl) = f.pose('d') else { return Err("no d pose line") };
            if mode == Mode::Staged {
                parts = parts_of(rec, pb)?;
            }
            let rr = match mode {
                Mode::Staged => pd.parts.iter().find(|p| p.id == 0).ok_or("no root")?.rot,
                Mode::Free => root_r,
            };
            stage_d(vu0, &mut parts, rec, inp, f, pb, rr)?;
            rep.note(3, f.n, parts.diff(pdl));
            rep.parts_d.insert(f.n, parts.clone());
            ours = Some(parts);
            Ok(())
        })();
        if let Err(e) = res {
            *rep.refused.entry(e).or_default() += 1;
            // (start again from the record's next pose)
            ours = None;
        }
        prev_d = f.pose('d').or(prev_d);
        prev_kd = f.machine[3].as_ref().or(prev_kd);
        if mode == Mode::Free && ours.is_none() {
            ours = f.pose('d').and_then(|d| parts_of(rec, d).ok());
        }
    }
    rep
}

/// The head's place in the world as HandleDamageExplosive takes it (the head ray's far end):
/// `PartInSpace(m_head)` turned by the quaternion, plus the place.
pub fn head_w(parts: &Parts, vu0: &mut crate::body::Vu0, quat: [f32; 4], pos: [f32; 3]) -> R<[f32; 3]> {
    let h = pose::named(parts, "head").ok_or("no head")?;
    let (p, _) = parts.part_in_space(vu0, h, None)?;
    let p = vu0.apply(&crate::body::Quat(quat), p).ok_or("CQuat::Apply")?;
    Ok([p[0] + pos[0], p[1] + pos[1], p[2] + pos[2]])
}

/// What the foot pin's step reads off a SEAL's frame besides its posed parts (the `a` line's place and
/// quaternion, the `b` line's: the gate's groups, the move's m_next_quat).
pub struct PinFrame {
    /// m_animate_footsteps, m_is_turning, standing (CBody::m_state 0), m_weapon_id 0, the draw's linear
    /// weight 0, the top blend loops (flags 0x40).
    pub gate: bool,
    pub tfrac: f32,
    pub quat: [f32; 4],
    pub pos: [f32; 3],
    pub next_quat: [f32; 4],
}

impl PinFrame {
    /// From a frame's phase lines (the `a` line's place and quaternion: ComputeNextPosition's node; the `b`
    /// line's gate and next quaternion) -- `None` without them.
    pub fn of(f: &Frame) -> Option<PinFrame> {
        let (a, b) = (f.phases[0].as_ref()?, f.phases[1].as_ref()?);
        let ws = b.ws.as_ref()?;
        let top = b.top.as_ref()?;
        Some(PinFrame {
            gate: ws.animate_footsteps
                && ws.is_turning
                && ws.weapon_id == 0
                && ws.wep_linear_weight == 0.0
                && b.st == 0
                && top.flags & 0x40 != 0,
            tfrac: top.tfrac,
            quat: a.quat,
            pos: a.pos,
            next_quat: b.mv.as_ref()?.next_quat,
        })
    }
}

/// func_0054EA80 (ComputeNextPosition's foot pin, `crate::pose::foot_pin`) on a SEAL's posed parts (its
/// frame's `b` stage -- [`Report::parts_b`]): the step `m_f44` that keeps the planted foot's spot, or `None`
/// when the gate is shut. `along` is OVL1's data_003F3430; `pin` the latches (`FootPin::turn_setup` at each
/// TurnSetup: a turn in place begun).
pub fn foot_pin_step(parts: &Parts, vu0: &mut crate::body::Vu0, pin: &mut pose::FootPin, fr: &PinFrame, along: f32) -> R<Option<[f32; 3]>> {
    let mut node = gamez::chars::IDENTITY;
    gamez::chars::quat_to_matrix(&fr.quat, &mut node);
    node[12..15].copy_from_slice(&fr.pos);
    let i = pose::PinIn {
        gate: fr.gate,
        tfrac: fr.tfrac,
        node,
        next_quat: fr.next_quat,
        pos_w: fr.pos,
        along,
    };
    pose::foot_pin(parts, vu0, pin, &i)
}

/// A node's matrix from a rotation and a translation (`CNode::SetRotation`'s ToMatrix, the translation row).
/// Lane pworld4: a part's node matrix as OrientParts left it (`node_r`, `node_t`: [`rt_matrix`]); `None` for a
/// part without its node.
pub fn node_matrix(p: &pose::Part) -> Option<[f32; 16]> {
    Some(rt_matrix(p.node_r?, p.node_t?))
}

fn rt_matrix(r: [f32; 4], t: [f32; 3]) -> [f32; 16] {
    let mut m = gamez::chars::IDENTITY;
    gamez::chars::quat_to_matrix(&r, &mut m);
    m[12..15].copy_from_slice(&t);
    m
}

fn at_mut<'a>(mut n: &'a mut gamez::node::Node, path: &[usize]) -> Option<&'a mut gamez::node::Node> {
    for &i in path {
        n = n.children.get_mut(i)?;
    }
    Some(n)
}

/// Lane S30: a SEAL's node tree posed for the collision (`crate::collide::Collide::set_chars`): the made
/// SEAL's tree (`gamez::chars::Cast::make`: its bones' box DIs) with its matrix the body's quaternion and
/// place, each bone's node as OrientParts left it (`Part::node_r`, `node_t`), each box DI given the PERSON
/// material (AddDIPolys' SetMaterial), and the weapon in hand -- the kit's item model of the item's fire
/// class (`held`: "rifle", "pistol") -- hung under its part's parent (ReParentTo*) at its part's node; the aux
/// gear nodes named in `shown` made active.
/// (lane S35) the negative control of a dropped weapon: the weapon kept in the hand (at the hand part's own place)
pub static DROPPED_CTL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// (lane n40) AddDIPolys' SetMaterial on a SEAL's tree as it stands (a body the world holds, posed by its own
/// owner): every bone's box DI (a DI of type 3 with no points) given the PERSON material `person`, as
/// [`char_node`] does for the trees it poses. Without it a round meeting the player's own body took the
/// default material (ckl1's joiner 1225: its corpse's lfoot, a metal hit anim where the record's is the person's).
pub fn set_person(node: &mut gamez::node::Node, person: usize) {
    for d in node.dis.iter_mut() {
        let f = u32::from_le_bytes(d.head[8..12].try_into().unwrap());
        if f & 3 == 3 && d.points.is_empty() {
            let f = (f & !(0xFF << 10)) | ((person as u32 & 0xFF) << 10);
            d.head[8..12].copy_from_slice(&f.to_le_bytes());
        }
    }
    for c in node.children.iter_mut() {
        set_person(c, person);
    }
}

pub fn char_node(
    seal: &gamez::chars::Seal,
    parts: &Parts,
    quat: [f32; 4],
    pos: [f32; 3],
    person: usize,
    held: Option<&[u8]>,
    shown: &[&[u8]],
) -> R<gamez::node::Node> {
    let mut node = seal.node.clone();
    node.set_matrix(&rt_matrix(quat, pos));
    let bones = gamez::chars::BODY_OBJECTS as i32 - 4;
    for p in parts.parts.iter().flatten() {
        if p.id >= bones {
            continue;
        }
        let Some(path) = seal.parts.get(p.id as usize).and_then(|x| x.as_ref()).and_then(|x| x.node.as_ref()) else {
            continue;
        };
        let (Some(t), Some(r)) = (p.node_t, p.node_r) else { continue };
        let n = at_mut(&mut node, path).ok_or("a part's node path")?;
        n.set_matrix(&rt_matrix(r, t));
        for d in n.dis.iter_mut() {
            let f = u32::from_le_bytes(d.head[8..12].try_into().unwrap());
            if f & 3 == 3 && d.points.is_empty() {
                let f = (f & !(0xFF << 10)) | ((person as u32 & 0xFF) << 10);
                d.head[8..12].copy_from_slice(&f.to_le_bytes());
            }
        }
    }
    // the gear hung after the body's has-DI marks were made (PostCreateSeal's AddItem: AddChild carries the
    // mark up) -- every node over a DI marked
    fn mark(n: &mut gamez::node::Node) -> bool {
        let mut any = !n.dis.is_empty();
        for c in n.children.iter_mut() {
            any |= mark(c);
        }
        if any {
            n.set_flags(n.flags() | (1 << 12));
        }
        any
    }
    mark(&mut node);
    // the gear the caller shows (the satchel worn on the back: EnableMPBombGear(false) hides it at creation and
    // OnMissionStart's CZKit::PostSetupItems shows it again when the kit holds item 152 or 154 with rounds --
    // the caller's to know from the kit)
    for name in shown {
        node.walk_mut(&mut |n| {
            if n.name == *name {
                n.set_flags(n.flags() | 1);
            }
        });
    }
    if let Some(name) = held {
        let pid = pose::named(parts, std::str::from_utf8(name).unwrap_or("")).ok_or("the held weapon's part")?;
        let p = parts.parts[pid].as_ref().unwrap();
        // (lane S35) the weapon dropped at death: its node handed to the pickup (`run`'s nodes_dropped) -- the hand
        // holds nothing
        let (t, r) = match (p.node_t, p.node_r) {
            (Some(t), Some(r)) => (t, r),
            // (the negative control: the weapon kept in the hand, at the hand's own place)
            _ if DROPPED_CTL.load(std::sync::atomic::Ordering::Relaxed) => ([0.0; 3], [0.0, 0.0, 0.0, 1.0]),
            _ => return Ok(node),
        };
        let model = seal
            .kit
            .iter()
            .flatten()
            .find(|n| n.name == name)
            .ok_or("the kit has no model for the held weapon")?;
        let ppath = seal
            .parts
            .get(p.parent as usize)
            .and_then(|x| x.as_ref())
            .and_then(|x| x.node.as_ref())
            .ok_or("the held weapon's parent part has no node")?;
        let mut m = model.clone();
        m.set_matrix(&rt_matrix(r, t));
        let pn = at_mut(&mut node, ppath).ok_or("the parent's node path")?;
        let has_di = m.flags() & (1 << 12) != 0;
        gamez::node::add_child(pn, m);
        if has_di {
            // (the mark carried up: AddChild's UpdateHasDI)
            for k in 0..=ppath.len() {
                if let Some(a) = at_mut(&mut node, &ppath[..k]) {
                    a.set_flags(a.flags() | (1 << 12));
                }
            }
        }
    }
    Ok(node)
}

/// What [`foot_pins`] found: each gated frame's step (`m_f44` as func_0054EA80 leaves it), the turns begun
/// (TurnSetup: the latches cleared).
#[derive(Debug, Default)]
pub struct Pins {
    pub steps: BTreeMap<usize, [f32; 3]>,
    pub turn_setups: usize,
}

/// func_0054EA80 over a SEAL's record on this side's pose ([`Report::parts_b`], a [`run`] of the same record):
/// each frame's gate from its phase lines ([`PinFrame::of`]), the latches cleared at each TurnSetup -- a turn in
/// place's blend (16 standing, 21 crouched) pushed on top of a limping body in PreTick or Tick (`StandTurning`
/// / its crouched twin) -- the step where the gate is open. For the AI's step (lane S29's ComputeNextPosition):
/// `steps[frame]` is `m_f44` after the pin (the record's `c` line's when the gate is open).
pub fn foot_pins(rec: &Record, rep: &Report, vu0: &mut crate::body::Vu0, along: f32) -> R<Pins> {
    let mut out = Pins::default();
    let mut pin = pose::FootPin::default();
    let mut prev_top: Option<i16> = None;
    for f in &rec.frames {
        for k in [0usize, 1] {
            let Some(m) = f.machine[k].as_ref() else { continue };
            let top = m.stack.top().map(|t| t.anim_type as i16);
            if matches!(top, Some(16 | 21)) && top != prev_top && m.limp {
                pin.turn_setup();
                out.turn_setups += 1;
            }
            prev_top = top;
        }
        if let Some(m) = f.machine[4].as_ref().or(f.machine[3].as_ref()) {
            prev_top = m.stack.top().map(|t| t.anim_type as i16);
        }
        let (Some(parts), Some(fr)) = (rep.parts_b.get(&f.n), PinFrame::of(f)) else { continue };
        if let Some(s) = foot_pin_step(parts, vu0, &mut pin, &fr, along)? {
            out.steps.insert(f.n, s);
        }
    }
    Ok(out)
}

/// A part's id by its node's name (the record's names).
fn pose_id(parts: &Parts, name: &str) -> Option<usize> {
    pose::named(parts, name)
}

/// Lane pworld4: the world as a SEAL standing still at its first anim step asks it -- nothing: every
/// question refused (a first frame that asks one is not a still SEAL's, and is not computed here).
pub struct StillEnv;

impl crate::machine::Env for StillEnv {
    fn ok_to_stand(&mut self, _b: &crate::machine::Body, _state: i32) -> R<bool> {
        Err("the first frame asked OKToStand (not a still SEAL's)")
    }
    fn probe_54d620(&mut self, _b: &crate::machine::Body, _back: f32, _a: f32, _h: f32) -> R<bool> {
        Err("the first frame asked func_0054D620 (not a still SEAL's)")
    }
    fn slope(&mut self, _b: &crate::machine::Body, _z: &mut f32, _x: &mut f32) -> R<()> {
        Err("the first frame asked the slope (a SEAL moving)")
    }
    fn root_pos(&mut self, _b: &crate::machine::Body, _top: &crate::blend::Blend) -> R<[f32; 3]> {
        Err("the first frame asked the posed root (not a still SEAL's)")
    }
    fn root_below(&mut self, _b: &crate::machine::Body, _y: f32) -> R<bool> {
        Err("the first frame asked the root's height (not a still SEAL's)")
    }
}

/// Lane pworld4: the body's machine as the SEAL's creation leaves it, before its first tick -- the
/// constructor (seal.cpp 0x843's: `m_item` 1, `m_stancechanged`, `m_last_foot` 2, the quadrants -1,
/// alive) and func_0058C600 (OVL2, the constructor's: `BindAnimSet(set, 1, stateStand, false)` --
/// ClearBlendOverlay, ClearStack, the weapon id 0, func_00588BC0's push of type 1 in state 0 (the body's
/// PushBlend: SetLimp, the base anim's `m_curblend`), SetRepresentativeWt(1), `m_desiredState` 0 -- then
/// `m_interp1 = m_interp2 = 0`). `cx` the SEAL's anim set (the type's `m_anim_sets[0]`). Both anim sets
/// the set (`m_animset`, `m_default_animset` -- and `m_530`); `data_0064FC80` 1. `m_f68`/`m_f6c` are not
/// written before SealAnim sets them (-99): 0 here (the host's heap word in the port's record).
pub fn created_body(cx: &crate::machine::Ctx) -> R<crate::machine::Body> {
    let mut b = crate::machine::Body { item: 1, stance_changed: true, last_foot: 2, quadrant: -1, lastquadrant: -1, alive: true, fc80: 1.0, animset: 3, ..Default::default() };
    b.desired_state = 0;
    b.stack.state = 0;
    // (lane aibody20) func_0058C600: m_530 and m_default_animset the type's first set
    b.set_530 = Some(cx.set.get());
    b.set_default = Some(cx.set.get());
    if !b.push(cx, 1, 0, false)? {
        return Err("BindAnimSet's push of type 1 refused");
    }
    b.top_mut()?.anims[0].wt = 1.0;
    b.stack.interp1 = 0.0;
    b.stack.interp2 = 0.0;
    Ok(b)
}

/// Lane pworld4: func_0057D710 (OVL2, seal_body.cpp: the AI's weapon anim kind taken -- func_005605A0 via
/// func_0058C5D0): `m_weapon_id` set, each blend's representative's script looked up again for it (else
/// the kind 0's), the parts saved (`SaveParts()`, unconditional: logged for the pose as PushBlend's is -- lane n48: left to
/// "the caller", the viewer's followers never saved, and SEAL 7's blend source at cb-die-1's 1446 was a frame stale),
/// `m_interp1 = m_interp2` the top representative's blend-in.
pub fn take_weapon_kind(b: &mut crate::machine::Body, cx: &crate::machine::Ctx, weapon: i32) -> R<()> {
    b.weapon_id = weapon;
    for bl in b.stack.blends.iter_mut().rev() {
        let rep = bl.anims.first_mut().ok_or("a blend without its representative")?;
        let s = match cx.script(rep.id as i32, weapon)? {
            Some(s) => Some(s),
            None => cx.script(rep.id as i32, 0)?,
        };
        if let Some(s) = s {
            rep.script = Some(s);
        }
    }
    b.stack.note_save();
    let top = b.stack.top().ok_or("an empty stack")?;
    let t = top.anims[0].script.ok_or("no script")?.get(cx.motion).ok_or("a script the archives lack")?.tune.blend_time;
    b.stack.interp1 = t;
    b.stack.interp2 = t;
    Ok(())
}

/// Lane pworld4: the body's machine after each phase of a SEAL's first frame (`ka`..`kd`), from its
/// creation ([`created_body`]) with no record: PreTick changes no stack of a SEAL standing still (its
/// UpdateStance asks the state it is in; no peek, the stance's anims); Tick -- the AI's weapon anim kind
/// (`weapon`: func_005605A0's draw, the AI's -- [`take_weapon_kind`] when it changes the kind 0 the
/// creation left; `None` none taken), the anim step (`Body::tick_anim`: SealAnim in the standing state,
/// `m_f68`/`m_f6c` -99), Tick_0's step of the top blend (`Body::tick0`: propagated by `dt` and placed) and the
/// blend-in's run-down; PostPreTick and
/// PrePostTick none. A first frame that asks the world (a SEAL moving or turning) is refused.
pub fn first_stacks(cx: &crate::machine::Ctx, dt: f32, weapon: Option<i32>) -> R<[crate::machine::Body; 4]> {
    first_stacks_with(cx, dt, weapon).map(|(k, _)| k)
}

/// [`first_stacks`] and the interpolations before the run-down (Tick_0's: the q and r lines').
fn first_stacks_with(cx: &crate::machine::Ctx, dt: f32, weapon: Option<i32>) -> R<([crate::machine::Body; 4], (f32, f32))> {
    let mut b = created_body(cx)?;
    b.m_2e0 = dt;
    let ka = b.clone();
    if let Some(w) = weapon.filter(|&w| w != b.weapon_id) {
        take_weapon_kind(&mut b, cx, w)?;
    }
    b.tick_anim(cx, &mut StillEnv)?;
    b.tick0(cx, &mut StillEnv)?;
    let pre = (b.stack.interp1, b.stack.interp2);
    b.interp_rundown();
    Ok(([ka, b.clone(), b.clone(), b], pre))
}

/// Lane pworld4: what the AI's first tick hands the body's first frame -- the AI's, not computed here:
/// `weapon` the weapon anim kind func_005605A0 takes (its `rand()`; GetScript's weighted pick for it is
/// `cx.picks`' or refused), `look` the head's look as the AI's ScanTick left it before Tick_0 (`m_look`:
/// SetLookDir's goal and rate -- the rate an Rfloat draw -- with LookTick's start `m_quat0` and axis
/// `m_cross`). `None` none taken: the kind 0 the creation left, the look the creation's (the
/// constructor's SetLookDir(unit_nz, 0): done, ahead).
#[derive(Clone, Debug, Default)]
pub struct AiFirst {
    pub weapon: Option<i32>,
    pub look: Option<(crate::record::Look, [f32; 4], [f32; 3])>,
}

/// Lane pworld4: a SEAL's first frame as [`run_first`] reads it, with no record: the stacks
/// ([`first_stacks`]); the phase lines' place `pos` and turn `quat` (LoadVehicle's), standing (state 0),
/// still, the tick `dt` (`m_2e0`), the ground TeleportTo reset (no polygon: the normal up -- the first
/// tick's probe is answered after PrePostTick); the pose lines' flags (PreTick's `m_animate_me`; no
/// interpolate, lean or recoil), the interpolations (q and r before the run-down, b and d after), the
/// look (`ai.look`, else the creation's), the aim's goal and the look's direction ahead (the creation's),
/// the `ax` group: an AI, no aim point, `m_1464` 0, no weapon up (`m_wep_seq` 0), the 0x44D408 set from
/// the stack, CanHeadLook and CanPitch of the top blend. The lines carry no parts.
pub fn first_frame(cx: &crate::machine::Ctx, dt: f32, pos: [f32; 3], quat: [f32; 4], ai: &AiFirst) -> R<Frame> {
    let (ks, pre) = first_stacks_with(cx, dt, ai.weapon)?;
    frame_of(cx, ks, pre, dt, pos, quat, ai, Lod::default())
}

/// Lane pworld5: the SEAL's flags UpdateLODFlags sets (seal.cpp, OVL2 0x552850: the camera's SEAL's PreTick
/// over its targets -- `m_blink_eyes`, `m_interpolate_animations`, `m_lean_into_turns`, `m_do_weapon_recoil`),
/// as the frame's pose reads them. The creation's: all off (the first frame's, before any camera SEAL's PreTick
/// set them). An input here: the distance, the node's `Rendered(2)`, the AI's sleep bits and the controllers'
/// switch (`data_003DF1B0`) are the world's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lod {
    pub blink: bool,
    pub interpolate: bool,
    pub lean: bool,
    pub recoil: bool,
}

/// Lane pworld5: the frame after `prev` (a [`first_frame`] or a `next_frame`) for a SEAL that stays still
/// standing -- the body's machine from `prev`'s end (`kd`): PreTick's `m_2e0 = dT` (no stack change: the
/// stance asked is the one it is in), Tick's AI weapon anim kind (`ai.weapon`, taken when it changes), the anim
/// step, Tick_0's step and the blend-in's run-down; the look `ai.look` (else the creation's, done ahead: LookTick
/// leaves a done look where it is) and the flags `lod` (UpdateLODFlags', the world's). What the AI pushes on the
/// body (a move, a turn, a stance) is not modelled here: the caller refuses such a frame (the AI's tick, lane ai's).
#[allow(clippy::too_many_arguments)]
pub fn next_frame(cx: &crate::machine::Ctx, prev: &Frame, dt: f32, pos: [f32; 3], quat: [f32; 4], ai: &AiFirst, lod: Lod) -> R<Frame> {
    let mut b = prev.machine[3].clone().ok_or("the last frame's end not computed")?;
    b.m_2e0 = dt;
    let ka = b.clone();
    if let Some(w) = ai.weapon.filter(|&w| w != b.weapon_id) {
        take_weapon_kind(&mut b, cx, w)?;
    }
    b.tick_anim(cx, &mut StillEnv)?;
    b.tick0(cx, &mut StillEnv)?;
    let pre = (b.stack.interp1, b.stack.interp2);
    b.interp_rundown();
    let mut f = frame_of(cx, [ka, b.clone(), b.clone(), b], pre, dt, pos, quat, ai, lod)?;
    f.n = prev.n + 1;
    Ok(f)
}

/// Lane combat3: a dead body's tick (the frames after `machine::Body::die`; held by `tests/fall_record.rs` on
/// cb-shoot-3 and cb-shoot-1): `m_2e0 = dt`, the throttles none (a dead SEAL's controller drives none: every dead
/// frame's record agrees), Tick's anim step (`tick_anim`: the death blend run to its end, then held there dead --
/// SealAnim's state 8, after which Tick returns before the step), Tick_0's eased throttles kept and its step, the
/// blend-in's run-down (the interpolations before it handed back: the q and r lines'). Not here: the AI's weapon anim kind (its awareness band's func_005604D0, the AI's input --
/// `take_weapon_kind`), WeaponHitAnim's twitch (a new `die`), PostTick's stance asked on a body off its ground.
pub fn dead_step(b: &mut crate::machine::Body, cx: &crate::machine::Ctx, dt: f32) -> R<(f32, f32)> {
    b.m_2e0 = dt;
    (b.m_244, b.m_240, b.m_23c) = (0.0, 0.0, 0.0);
    b.tick_anim(cx, &mut StillEnv)?;
    (b.prevx, b.prevz) = (b.m_244, b.m_240);
    b.tick0(cx, &mut StillEnv)?;
    let pre = (b.stack.interp1, b.stack.interp2);
    b.interp_rundown();
    Ok(pre)
}

/// Lane combat3: the frame after `prev` for a dead SEAL ([`dead_step`] on `prev`'s end; `die` already applied to it),
/// in place, the look and flags as [`next_frame`]'s.
pub fn dead_frame(cx: &crate::machine::Ctx, prev: &Frame, dt: f32, lod: Lod) -> R<Frame> {
    let mut b = prev.machine[3].clone().ok_or("the last frame's end not computed")?;
    let ka = b.clone();
    let pre = dead_step(&mut b, cx, dt)?;
    let ph = prev.phases[0].as_ref().ok_or("no place")?;
    let mut f = frame_of(cx, [ka, b.clone(), b.clone(), b], pre, dt, ph.pos, ph.quat, &AiFirst::default(), lod)?;
    f.n = prev.n + 1;
    Ok(f)
}

/// Lane pworld5: the frame after `prev` for a SEAL whose AI's PreTick answers false (CSealCtrlAi::PreTick, OVL2
/// 0x56DE10: asleep or dozing -- bits 8/9, SETMODE 0's -- it only hears): CZSealBody::PreTick keeps `m_2e0 = dT`
/// and returns before the stance (`m_doPostTick` false); Tick returns at its `m_doPostTick` test (`m_f40` 0) and
/// PrePostTick at its `m_f40` test. The stacks are `prev`'s end with the new `m_2e0`; no pose line (the parts stay
/// as the last frame left them). Whether the AI sleeps is the AI's (an input here).
pub fn asleep_frame(prev: &Frame, dt: f32) -> R<Frame> {
    let mut b = prev.machine[3].clone().ok_or("the last frame's end not computed")?;
    b.m_2e0 = dt;
    let mut f = Frame { dt, n: prev.n + 1, ..Default::default() };
    f.phases = prev.phases.clone();
    f.machine = [Some(b.clone()), Some(b.clone()), Some(b.clone()), Some(b), None];
    f.pose = prev.pose.clone();
    Ok(f)
}

#[allow(clippy::too_many_arguments)]
fn frame_of(cx: &crate::machine::Ctx, ks: [crate::machine::Body; 4], pre: (f32, f32), dt: f32, pos: [f32; 3], quat: [f32; 4], ai: &AiFirst, lod: Lod) -> R<Frame> {
    let kb = &ks[1];
    let ahead = [0.0, 0.0, -1.0];
    let still = crate::record::Look { curr_dir: ahead, goal_dir: ahead, done: true, ..Default::default() };
    let (look, quat0, cross) = ai.look.clone().unwrap_or((still.clone(), [0.0, 0.0, 0.0, 1.0], [0.0; 3]));
    let ax = crate::record::PoseAx {
        aim_valid: false,
        is_ai: true,
        ap: None,
        fp: None,
        m_1464: [0.0; 3],
        wep_weight: 0.0,
        set_408: kb.animset & 8 != 0,
        can_head_look: Some(crate::mrun::can_head_look(cx, kb)?),
        can_pitch: Some(crate::mrun::can_pitch(cx, kb)?),
        vel: Some(([0.0; 3], [0.0; 3], -1)),
    };
    let line = |interp: (f32, f32)| PoseLine {
        animate_me: true,
        blink_eyes: lod.blink,
        interpolate: lod.interpolate,
        lean: lod.lean,
        recoil_on: lod.recoil,
        interp1: interp.0,
        interp2: interp.1,
        looks: [look.clone(), still.clone(), still.clone()],
        look_dir: look.curr_dir,
        aim_goal: ahead,
        look_q: Some((quat0, cross)),
        ax: Some(ax.clone()),
        ..Default::default()
    };
    let post = (kb.stack.interp1, kb.stack.interp2);
    let phase = || crate::record::Phase {
        pos,
        quat,
        st: 0,
        alt_pos: pos,
        alt_norm: [0.0, 1.0, 0.0],
        gate: Some(crate::record::Gate { input_enabled: true, zoom: 1.0, ..Default::default() }),
        mv: Some(crate::record::Move { next_quat: quat, m_2e0: dt, ..Default::default() }),
        ..Default::default()
    };
    let mut f = Frame { dt, ..Default::default() };
    f.phases = [Some(phase()), Some(phase()), Some(phase()), Some(phase()), None];
    let [a, b, c, d] = ks;
    f.machine = [Some(a), Some(b), Some(c), Some(d), None];
    f.pose = vec![('q', line(pre)), ('r', line(pre)), ('b', line(post)), ('d', line(post))];
    Ok(f)
}

/// Lane pworld5: frames after the first posed on from `start` (the parts the last frame's `d` stage left:
/// [`Report::parts_d`]) -- [`run_with`] in Mode::Free over `frames` (each a [`next_frame`]), the end before the
/// first `prev`'s `d` line.
pub fn run_next_free(prev: &Frame, frames: &[Frame], types: &std::collections::HashMap<String, i32>, inp: &Inputs, vu0: &mut crate::body::Vu0, start: &Parts) -> Report {
    let rec = Record { frames: frames.to_vec(), types: types.clone(), ..Default::default() };
    let Some(pd) = prev.pose('d') else { return Report::default() };
    run_with(&rec, inp, vu0, Mode::Free, Some((start.clone(), pd, prev.machine[3].as_ref())))
}

/// Lane pworld4: [`run_first`] on a computed first frame ([`first_frame`]) -- no record: `rec` only for
/// its anim type statics (`types`: EAE0, EF08 -- [`crate::kit::item_variants`]'s).
pub fn run_first_free(f: &Frame, types: &std::collections::HashMap<String, i32>, inp: &Inputs, vu0: &mut crate::body::Vu0, start: &Parts) -> Report {
    let rec = Record { frames: vec![f.clone()], types: types.clone(), ..Default::default() };
    run_first(&rec, inp, vu0, start)
}

/// Lane pworld5: a made SEAL's tree posed as `parts` leave it (each filed part's node by its index -- the part
/// ids [`created_parts`] keeps -- turned and placed as OrientParts left it); the SEAL's own node not touched.
/// Returns the nodes set.
pub fn pose_seal(seal: &mut gamez::chars::Seal, parts: &Parts) -> usize {
    let mut n = 0;
    for (i, gp) in seal.parts.iter_mut().enumerate() {
        let Some(gp) = gp.as_mut() else { continue };
        let Some(path) = gp.node.clone() else { continue };
        let Some(sp) = parts.parts.get(i).and_then(|p| p.as_ref()) else { continue };
        let (Some(pos), Some(rot)) = (sp.node_t, sp.node_r) else { continue };
        gp.pos = sp.pos;
        gp.rot = sp.rot;
        gp.known = true;
        let mut nd = &mut seal.node;
        for &k in &path {
            nd = &mut nd.children[k];
        }
        let mut m = nd.matrix();
        gamez::chars::quat_to_matrix(&rot, &mut m);
        m[12..15].copy_from_slice(&pos);
        nd.set_matrix(&m);
        nd.unknown = false;
        n += 1;
    }
    n
}
