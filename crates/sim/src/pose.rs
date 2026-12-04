//! The SEAL's pose per frame (lane S6), written from the decomp's `zseal/seal_anim.cpp` (CSealAnim:
//! AnimPush, AnimOverlay, CombineRotations, AnimBlend, AnimPop; func_00577EA0 the pose of the top
//! blend; func_00576860 the blend-in's smoothing), `zbody/body.cpp` (SaveParts, SmoothAnims,
//! SmoothPart, SetPartActive, OrientParts), `zseal/seal_body.cpp`'s Tick_0 after the pose (the root's
//! travel kept and its x and z zeroed, the look, the lean into turns) and `zbody/bone_math.cpp`'s
//! PartInSpace -- the parts (`CBody::m_body_parts`) as the tick leaves them, held to the port's
//! `[sim] P<tag>` lines (socom-port `PLAT_POSE_TRACE=1`).
//!
//! Every float is the game's single precision in the decomp's order: VU0's interpolations as the
//! port's vu0.c computes them (`sceVu0InterVectorXYZ`: `v1 * r + v2 * (1 - r)`), `func_00309280`
//! (`a * s + b`), `CQuat::Slerp` (`gamez::motion::slerp`), `CQuat::Mul` / `Normalize`
//! (`crate::body::Quat`).
//!
//! Lane S16 writes the overlays: an anim's (the pistol's item anims, the weapon up's fire pose: each
//! pushed at the anim's fraction and laid over at its weight, AnimOverlay), the body's (`m_overlay`
//! once started, laid over whole), func_005765F0's saves and func_00576700's easing by `m_10d0`, the
//! pistol's weapon slot. Lane S18 holds them (the record's slots, `Parts::slots`; the machine's part
//! events, `Parts::apply`) and writes the weapon up's pitch (PitchAnim) and the recoil's kick.
//!
//! Refused where it is not written: the 0x44D400 set's pickup anim, a carry, the look turning (CLook::LookTick while not done, the look
//! anims' tables for a look off straight ahead), the prone look (anim 82), the fast (nearest-frame)
//! readers, PitchAnim without the aim's points, Recoil on a turret.

use crate::blend::{ActiveAnim, Blend};
use crate::body::Quat;
use crate::record::{PoseLine, PosePart};
use gamez::motion::{Common, Motion, slerp};

type R<T> = Result<T, &'static str>;

/// `siNumBodyObjects` (OVL1 data 0x3DE1E8).
pub const N: usize = gamez::chars::BODY_OBJECTS as usize;

/// A body part (`CZBodyPart`): its own id, its parent's, its node's name, the live bit, the pose,
/// the saved pose (SaveParts') and its node's translation (what AnimPush reads for a part that
/// keeps its position; OrientParts writes it).
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub id: i32,
    pub parent: i32,
    pub name: String,
    pub active: bool,
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub saved_pos: [f32; 3],
    pub saved_rot: [f32; 4],
    pub node_t: Option<[f32; 3]>,
    /// The rotation last set on its node (OrientParts', func_00548090's for the root).
    pub node_r: Option<[f32; 4]>,
}

/// The body's parts: the parts by their own id and `m_body_parts`' slots (SetBodyPart moves the
/// weapon in hand between its own slot and the weapon's).
#[derive(Clone, Debug, PartialEq)]
pub struct Parts {
    pub parts: Vec<Option<Part>>,
    pub slots: [Option<usize>; N],
    /// Lane S18: the rifle's and the pistol's gear (`m_item_gear[1..2].m_gear`: character.rdr's
    /// `rifle` and `pistol`, their offset and QFromRot of their rotation) -- SetPartAsGear's pose.
    pub gear: [Option<([f32; 3], [f32; 4])>; 3],
    /// (lane ai29) the death's kit drops the machine asked for (func_005A2680's callback, `PartEv::DropKit`) and not yet
    /// done by the body's owner (`crate::pickup::death_drop`: it needs the kit, the team and the place) -- not state the
    /// records compare.
    pub kit_drops: KitDrops,
}

/// (lane ai29) A count equal to any other (`Parts::kit_drops`). (lane n40) With the parts as the callback found them
/// (func_005A0040 runs inside it: DropItem's PartInSpace reads the pose before Tick_0's -- ckl1's joiner 1212, the rifle
/// 0.57 low and 0.54 short from the pose after it).
#[derive(Clone, Debug, Default)]
pub struct KitDrops(pub u32, pub Option<Box<Parts>>);

impl PartialEq for KitDrops {
    fn eq(&self, _: &KitDrops) -> bool {
        true
    }
}

/// The rifle's and the pistol's gear as SetupGear finds them (FindGear("rifle"), FindGear("pistol"):
/// the first of character.rdr's gears by name), for [`Parts::gear`].
pub fn gear_of(chars: &gamez::chars::Characters) -> [Option<([f32; 3], [f32; 4])>; 3] {
    let find = |n: &[u8]| {
        chars
            .gears
            .iter()
            .find(|g| g.name == n)
            .map(|g| (g.offset, gamez::chars::quat_from_rot(&g.rotation)))
    };
    [None, find(b"rifle"), find(b"pistol")]
}

/// The ids of the named parts the code reads (`m_root`, `m_hips`, ...).
pub fn named(p: &Parts, name: &str) -> Option<usize> {
    p.parts.iter().flatten().find(|x| x.name == name).map(|x| x.id as usize)
}

impl Parts {
    /// The parts as a record's `PN` line names them and a pose line leaves them, each in the slot
    /// the line files it in (lane S18: `<id>@<slot>`, its own id's when the line says none, in no
    /// slot for `<id>@-`).
    pub fn from_record(names: &[(i32, i32, String)], line: &PoseLine) -> Option<Parts> {
        let mut parts: Vec<Option<Part>> = vec![None; N];
        let mut slots = [None; N];
        for (id, parent, name) in names {
            let p = line.parts.iter().find(|p| p.id == *id)?;
            let i = usize::try_from(*id).ok().filter(|&i| i < N)?;
            if let Some(s) = p.slot {
                slots[usize::try_from(s).ok().filter(|&s| s < N)?] = Some(i);
            }
            parts[i] = Some(Part {
                id: *id,
                // (lane S18: the line's parent when it prints one -- the weapons move)
                parent: p.parent.unwrap_or(*parent),
                name: name.clone(),
                active: p.active,
                pos: p.pos,
                rot: p.rot,
                saved_pos: p.saved_pos,
                saved_rot: p.saved_rot,
                node_t: p.node_t,
                // (a part's node turns with it: OrientParts, and the root's tilt sets both)
                node_r: p.node_t.map(|_| p.rot),
            });
        }
        Some(Parts {
            parts,
            slots,
            gear: [None; 3],
            kit_drops: Default::default(),
        })
    }

    /// The rifle's (1) or the pistol's (2) part.
    fn item_part(&self, item: u8) -> R<usize> {
        let n = match item {
            1 => "rifle",
            2 => "pistol",
            _ => return Err("a part event for an item other than the rifle or the pistol"),
        };
        self.id(n).ok_or("the rifle's or the pistol's part not named by the record")
    }

    /// One of the machine's part events (lane S18, `crate::blend::PartEv`) done on the parts: the
    /// saves, and the weapons' parenting -- each guarded by the part's node as the game's are.
    pub fn apply(&mut self, e: crate::blend::PartEv) -> R<()> {
        use crate::blend::{Hang, PartEv::*};
        match e {
            Save => self.save(),
            SaveOverlay => self.save_overlay_parts(),
            NoWeapon => self.slots[WEAPON] = None,
            Unknown => return Err("a blend's callback taken from the record (its function not traced)"),
            // (lane ai29) func_005A0040 is the owner's (crate::pickup::death_drop): counted here
            DropKit => {
                self.kit_drops.0 += 1;
                let mut at = self.clone();
                at.kit_drops = KitDrops::default();
                self.kit_drops.1 = Some(Box::new(at));
            }
            FindPoints(_) => {}
            Hang(item, h) => {
                let i = self.item_part(item)?;
                let to = self
                    .id(match h {
                        Hang::Spinelo => "spinelo",
                        Hang::RHand => "rhand",
                        Hang::RThigh => "rthigh",
                    })
                    .ok_or("a weapon's new parent not named by the record")?;
                let p = self.part_mut(i).unwrap();
                if p.node_t.is_some() {
                    p.parent = to as i32;
                }
            }
            Slot(item, on) => {
                let i = self.item_part(item)?;
                let p = self.part(i).unwrap();
                if p.node_t.is_some() {
                    let id = p.id as usize;
                    self.slots[id] = on.then_some(i);
                }
            }
            RootInactive => {
                let i = self.id("skel_root").ok_or("the root part not named by the record")?;
                self.part_mut(i).ok_or("no root part")?.active = false;
            }
            Inactive(item) => {
                let i = self.item_part(item)?;
                let p = self.part_mut(i).unwrap();
                if p.node_t.is_some() {
                    p.active = false;
                }
            }
            AsGear(item) => {
                let i = self.item_part(item)?;
                let g = self.gear[item as usize];
                let p = self.part_mut(i).unwrap();
                let (o, q) = g.ok_or("SetPartAsGear without the gear's pose (Parts::gear)")?;
                p.pos = o;
                p.rot = q;
                // (Orient: the node placed on the part)
                if p.node_t.is_some() {
                    p.node_t = Some(p.pos);
                    p.node_r = Some(p.rot);
                }
                let id = p.id as usize;
                self.slots[id] = None;
            }
        }
        Ok(())
    }

    pub fn part(&self, id: usize) -> Option<&Part> {
        self.parts.get(id)?.as_ref()
    }
    pub fn part_mut(&mut self, id: usize) -> Option<&mut Part> {
        self.parts.get_mut(id)?.as_mut()
    }
    pub fn id(&self, name: &str) -> Option<usize> {
        named(self, name)
    }

    /// `data_0066ACD0` as func_005483D0 sets it: the root node's matrix row 1 (its up).
    pub fn root_up(&self) -> Option<[f32; 3]> {
        let q = self.part(self.id("skel_root")?)?.node_r?;
        let mut m = [0.0f32; 16];
        gamez::chars::quat_to_matrix(&q, &mut m);
        Some([m[4], m[5], m[6]])
    }

    /// The parts in `m_body_parts`' slots, in the slots' order (a part in no slot -- the weapon
    /// not in hand -- is not among them).
    fn in_slots(&mut self) -> impl Iterator<Item = &mut Part> {
        let mut take = [false; N];
        for i in self.slots.iter().flatten() {
            take[*i] = true;
        }
        // (a part is in one slot at most: SetBodyPart moves the weapon in hand between two)
        self.parts.iter_mut().enumerate().filter(move |(i, _)| take[*i]).filter_map(|(_, p)| p.as_mut())
    }

    /// `CBody::SaveParts()`: the slots' parts' poses saved (lane S18: by the slots -- the weapon out
    /// of hand keeps its saved pose).
    pub fn save(&mut self) {
        for p in self.in_slots() {
            p.saved_pos = p.pos;
            p.saved_rot = p.rot;
        }
    }

    /// OrientParts as func_005762E0 runs it: every slot's part with an id and a node placed on it
    /// (the node's translation the part's position).
    pub fn orient(&mut self) {
        for p in self.in_slots() {
            if p.id >= 0
                && let Some(t) = &mut p.node_t
            {
                *t = p.pos;
                p.node_r = Some(p.rot);
            }
        }
    }

    /// `CBody::SmoothPart(t, part)` / SmoothAnims' body: a live part eased from its saved pose
    /// toward the new one (`sceVu0InterVectorXYZ(pos, saved, pos, t)`, `rot.Slerp(saved, t)`).
    fn smooth_one(p: &mut Part, t: f32) {
        if !p.active {
            return;
        }
        let s = 1.0f32 - t;
        let v: [f32; 3] = std::array::from_fn(|i| {
            let acc = p.saved_pos[i] * t;
            acc + p.pos[i] * s
        });
        p.pos = v;
        p.rot = slerp(&p.rot, &p.saved_rot, t);
    }

    /// The part in the slot of a named part's own id (`m_body_parts[part->m_id]`).
    fn slotted(&mut self, name: &str) -> Option<&mut Part> {
        // (lane S18: the weapons' parts by their fixed ids when the record's PN line does not name
        // them -- `m_weapon` (31) is never in a slot of its own, yet SetPartActive(m_weapon) reaches
        // the rifle or the pistol filed there)
        let id = match (self.id(name), name) {
            (Some(i), _) => self.part(i)?.id,
            (None, "rifle") => RIFLE as i32,
            (None, "pistol") => PISTOL as i32,
            (None, "weapon") => WEAPON as i32,
            _ => return None,
        };
        let j = (*self.slots.get(usize::try_from(id).ok()?)?)?;
        self.part_mut(j)
    }

    /// The twenty parts func_005765F0 saves and func_00576700 eases, in their order (lane S16).
    const OVERLAY_PARTS: [&'static str; 20] = [
        "skel_root",
        "aimnodes",
        "lhand",
        "rhand",
        "hips",
        "head",
        "neck",
        "spinehi",
        "spinelo",
        "rbicep",
        "rforearm",
        "lbicep",
        "lforearm",
        "lscap",
        "rscap",
        "lshoulder_wgt",
        "rshoulder_wgt",
        "rifle",
        "pistol",
        "weapon",
    ];

    /// `func_005765F0` (lane S16): the twenty parts' poses saved (`CBody::SavePart`, each through
    /// its id's slot).
    pub fn save_overlay_parts(&mut self) {
        for n in Self::OVERLAY_PARTS {
            if let Some(p) = self.slotted(n) {
                p.saved_pos = p.pos;
                p.saved_rot = p.rot;
            }
        }
    }

    /// `func_00576700` (lane S16): the twenty parts eased toward their saved poses by `m_10d0`
    /// itself (`CBody::SmoothPart(m_10d0, part)`: a live part only).
    fn smooth_overlay_parts(&mut self, t: f32) {
        for n in Self::OVERLAY_PARTS {
            if let Some(p) = self.slotted(n) {
                Parts::smooth_one(p, t);
            }
        }
    }

    /// `CBody::SmoothAnims(t)`: every live part in the parts' order.
    pub fn smooth_anims(&mut self, t: f32) {
        for slot in 0..N {
            if let Some(i) = self.slots[slot]
                && let Some(p) = self.parts[i].as_mut()
            {
                Parts::smooth_one(p, t);
            }
        }
    }

    /// `CBody::SetPartActive(1, part)` for the named parts.
    fn set_active(&mut self, name: &str) {
        // (lane S18: through the slot of the part's id -- `m_body_parts[part->m_id]`: the pistol out
        // of its slot is not touched)
        if let Some(p) = self.slotted(name) {
            p.active = true;
        }
    }

    /// `CBody::PartInSpace(part, offset, pos, rot)`: the part's spot (offset turned by the part,
    /// carried up through its parents' positions and rotations) and its rotation in the body.
    pub fn part_in_space(&self, vu0: &mut crate::body::Vu0, id: usize, offset: Option<[f32; 3]>) -> R<([f32; 3], [f32; 4])> {
        let mut part = self.part(id).ok_or("PartInSpace of a part the body lacks")?;
        let mut p = match offset {
            Some(o) => vu0.apply(&Quat(part.rot), o).ok_or("CQuat::Apply")?,
            None => [0.0; 3],
        };
        let mut q = Quat(part.rot);
        while part.parent >= 0 {
            let t = [p[0] + part.pos[0], p[1] + part.pos[1], p[2] + part.pos[2]];
            let parent = self.part(part.parent as usize).ok_or("a part's parent the body lacks")?;
            let prot = Quat(parent.rot);
            p = vu0.apply(&prot, t).ok_or("CQuat::Apply")?;
            q = prot.mul(&q);
            part = parent;
        }
        let pos = [p[0] + part.pos[0], p[1] + part.pos[1], p[2] + part.pos[2]];
        Ok((pos, q.normalize().0))
    }

    /// The first difference against a record's pose line: (part id, what), or None.
    pub fn diff(&self, line: &PoseLine) -> Option<String> {
        let b = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        for rp in &line.parts {
            let Some(p) = self.part(rp.id as usize) else {
                return Some(format!("part {} not here", rp.id));
            };
            let slot = (0..N).find(|&k| self.slots[k] == Some(rp.id as usize)).map(|k| k as i32);
            if let Some(pp) = rp.parent
                && pp != p.parent
            {
                return Some(format!("part {} ({}) parent {}, the port's {pp}", p.id, p.name, p.parent));
            }
            if line.slots_traced && slot != rp.slot {
                return Some(format!("part {} ({}) in slot {slot:?}, the port's {:?}", p.id, p.name, rp.slot));
            }
            let PosePart {
                active,
                pos,
                rot,
                saved_pos,
                saved_rot,
                node_t,
                ..
            } = rp;
            if p.active != *active {
                return Some(format!("part {} ({}) live {} the port's {}", p.id, p.name, p.active, active));
            }
            if b(&p.pos) != b(pos) {
                return Some(format!("part {} ({}) pos {:?} the port's {:?}", p.id, p.name, p.pos, pos));
            }
            if b(&p.rot) != b(rot) {
                return Some(format!("part {} ({}) rot {:?} the port's {:?}", p.id, p.name, p.rot, rot));
            }
            if b(&p.saved_pos) != b(saved_pos) {
                return Some(format!(
                    "part {} ({}) saved pos {:?} the port's {:?}",
                    p.id, p.name, p.saved_pos, saved_pos
                ));
            }
            if b(&p.saved_rot) != b(saved_rot) {
                return Some(format!(
                    "part {} ({}) saved rot {:?} the port's {:?}",
                    p.id, p.name, p.saved_rot, saved_rot
                ));
            }
            if p.node_t.map(|t| b(&t)) != node_t.map(|t| b(&t)) {
                return Some(format!("part {} ({}) node {:?} the port's {:?}", p.id, p.name, p.node_t, node_t));
            }
        }
        None
    }
}

/// One part's record in a blender frame (SOCOM 1's records: the position, the slot, whether the
/// position is the node's, the rotation).
#[derive(Clone, Copy, Debug)]
struct Rec {
    pos: [f32; 3],
    id: i16,
    nopos: bool,
    rot: [f32; 4],
}

const REC0: Rec = Rec {
    pos: [0.0; 3],
    id: -1,
    nopos: false,
    rot: [0.0; 4],
};

#[derive(Clone, Copy, Debug)]
struct Frame {
    wt: f32,
    recs: [Rec; N],
    lateral: bool,
}

/// `CSealAnim` (OVL1 bss 0x44CDE0): its eight frames. The records are kept across poses as the
/// game's are (AnimPush rewrites every record of the frame it takes).
#[derive(Clone, Debug)]
pub struct Blender {
    frames: [Frame; 8],
    count: usize,
}

impl Default for Blender {
    fn default() -> Blender {
        Blender {
            frames: [Frame {
                wt: 0.0,
                recs: [REC0; N],
                lateral: false,
            }; 8],
            count: 0,
        }
    }
}

/// What the pose reads off the body besides its parts.
pub struct Ctx<'a> {
    pub motion: &'a Motion,
    /// `m_interpolate_animations`: the raw (interpolating) readers.
    pub interpolate: bool,
    /// `m_item` (1 the rifle, 2 the pistol) and whether the weapons are changing.
    pub item: u8,
    pub changing: bool,
}

/// The body-part ids of the rifle, the pistol and the weapon (`data_003DF148`, `data_003DF150`,
/// `data_003DF160`: their names' ids).
pub const RIFLE: usize = N - 4;
pub const PISTOL: usize = N - 3;
pub const WEAPON: usize = N - 1;

fn common<'m>(m: &'m Motion, a: &ActiveAnim) -> R<&'m Common> {
    a.script
        .ok_or("an anim without a script")?
        .get(m)
        .ok_or("a script the archives lack")
}

impl Blender {
    /// `CSealAnim::AnimPush(anim, ffrac, wt, frame)`.
    fn push(&mut self, cx: &Ctx, parts: &Parts, c: &Common, ffrac: f32, wt: f32, frame: i32) -> R<()> {
        if self.count >= 8 {
            return Err("the blender's eight frames full");
        }
        let next = frame + 1;
        let f = &mut self.frames[self.count];
        f.lateral = c.tune.lateral;
        f.wt = wt;
        for r in f.recs.iter_mut() {
            r.id = -1;
            r.nopos = true;
        }
        for n in ["skel_root", "hips", "lbicep", "rbicep", "lshoulder_wgt", "rshoulder_wgt"] {
            if let Some(i) = parts.id(n) {
                f.recs[i].nopos = false;
            } else if n == "skel_root" {
                return Err("a body without its root");
            }
        }
        for j in (c.body_objects as usize).min(N)..N {
            f.recs[j].nopos = false;
        }
        for j in 0..N {
            let Some(part) = parts.slots[j].and_then(|i| parts.part(i)) else {
                continue;
            };
            let Some(node_t) = part.node_t else { continue };
            let Some(Some(o)) = c.for_body.get(j) else { continue };
            let o = &c.objects[*o];
            let r = &mut f.recs[j];
            // (lane S30: the fast readers, GetPosFast / GetRotFast, without m_interpolate_animations)
            let raw = cx.interpolate;
            r.pos = if !r.nopos {
                if raw { o.pos_raw(frame, next, ffrac) } else { o.pos_fast(frame, next, ffrac) }.ok_or("an object's position track ends")?
            } else {
                node_t
            };
            r.rot = if raw { o.rot_raw(frame, next, ffrac) } else { o.rot_fast(frame, next, ffrac) }.ok_or("an object's rotation track ends")?;
            r.id = j as i16;
        }
        self.count += 1;
        Ok(())
    }

    /// `CSealAnim::AnimPop()`: the top frame's records onto the parts in their slots.
    fn pop(&mut self, parts: &mut Parts) {
        let f = &self.frames[self.count - 1];
        for r in f.recs.iter() {
            if r.id > -1
                && let Some(i) = parts.slots[r.id as usize]
                && let Some(p) = parts.parts[i].as_mut()
            {
                p.pos = r.pos;
                p.rot = r.rot;
            }
        }
        self.count -= 1;
    }

    /// `CSealAnim::AnimOverlay(t)` (lane S16): the top frame laid over the one under it at `t` --
    /// each record the top animates takes its slot, its position (unless neither keeps one) and
    /// its rotation eased toward the top's (`sceVu0InterVectorXYZ(rb, rb, ra, 1 - t)`, a slerp at
    /// `t`; whole past 0.999, none under 0.001) -- the top frame dropped.
    fn overlay(&mut self, t: f32) {
        let top = self.count - 1;
        let r = 1.0f32 - t;
        let (lo, hi) = self.frames.split_at_mut(top);
        let fb = &mut lo[top - 1];
        let fa = &hi[0];
        for i in 0..N {
            let ra = fa.recs[i];
            let rb = &mut fb.recs[i];
            if ra.id > -1 {
                rb.id = ra.id;
                if !rb.nopos || !ra.nopos {
                    if t >= 0.999 {
                        rb.pos = ra.pos;
                    } else if t > 0.001 {
                        let s = 1.0f32 - r;
                        rb.pos = std::array::from_fn(|c| {
                            let acc = rb.pos[c] * r;
                            acc + ra.pos[c] * s
                        });
                    }
                }
            }
        }
        for i in 0..N {
            let ra = fa.recs[i];
            let rb = &mut fb.recs[i];
            if ra.id > -1 {
                if rb.id == -1 || t >= 0.999 {
                    rb.rot = ra.rot;
                } else if t > 0.001 {
                    rb.rot = slerp(&rb.rot, &ra.rot, t);
                }
            }
        }
        self.count = top;
    }

    /// `CSealAnim::CombineRotations(a, b)`.
    fn combine(&mut self, a: usize, b: usize) {
        let sum = self.frames[a].wt + self.frames[b].wt;
        let mut frac = self.frames[b].wt / sum;
        if frac < 0.0 {
            frac = 0.0;
        }
        if frac > 1.0 {
            frac = 1.0;
        }
        for i in 0..N {
            let rb = self.frames[b].recs[i];
            let ra = &mut self.frames[a].recs[i];
            if ra.id != -1 {
                if rb.id != -1 {
                    if frac > 0.001 {
                        if frac >= 0.999 {
                            ra.rot = rb.rot;
                        } else {
                            ra.rot = slerp(&ra.rot, &rb.rot, frac);
                        }
                    }
                } else {
                    ra.rot = rb.rot;
                }
            }
        }
        self.frames[a].wt = sum;
    }

    /// `CSealAnim::AnimBlend(count)`: the top `count` frames into the lowest of them.
    fn blend(&mut self, count: usize) {
        if count < 2 {
            return;
        }
        let base = self.count - count;
        let wt = self.frames[base].wt;
        for r in self.frames[base].recs.iter_mut() {
            if !r.nopos && r.id > -1 {
                r.pos = r.pos.map(|v| v * wt);
            }
        }
        for k in base + 1..self.count {
            let w = self.frames[k].wt;
            for i in 0..N {
                let src = self.frames[k].recs[i];
                let dst = &mut self.frames[base].recs[i];
                if !dst.nopos && dst.id > -1 {
                    // func_00309280(dst, src, dst, w): src * w + dst
                    let t: [f32; 3] = std::array::from_fn(|c| src.pos[c] * w);
                    dst.pos = std::array::from_fn(|c| t[c] + dst.pos[c]);
                }
            }
        }
        let mut used = [0i32; 10];
        // the lateral anims first, then the others, then what is left
        for pass in 0..3 {
            let mut c = 0;
            for _ in 0..30 {
                let mut pick = [0usize; 10];
                let mut got = 0;
                for j in 0..self.count {
                    if used[j] >= 0 {
                        let take = match pass {
                            0 => self.frames[j].lateral,
                            1 => !self.frames[j].lateral,
                            _ => true,
                        };
                        if take {
                            pick[got] = j;
                            got += 1;
                            c += 1;
                        }
                        if got >= 2 {
                            break;
                        }
                    }
                }
                if c == 2 {
                    self.combine(pick[0], pick[1]);
                    used[pick[1]] = -1;
                } else if c < 2 {
                    break;
                }
                c = 0;
            }
        }
        let left = self.count;
        let mut j = 0;
        while j < left {
            if used[j] == 0 {
                break;
            }
            j += 1;
        }
        let last = base;
        if j != last {
            for i in 0..N {
                self.frames[last].recs[i].rot = self.frames[j].recs[i].rot;
            }
        }
        self.count = base + 1;
    }
}

/// `func_005763E0(seal, script)`: the weapon in hand put on the slot the script animates.
fn weapon_slot(parts: &mut Parts, item: u8, c: &Common) -> R<()> {
    let has = |id: usize| c.for_body.get(id).is_some_and(|o| o.is_some());
    let (own, part) = match item {
        1 => (RIFLE, parts.id("rifle")),
        2 => (PISTOL, parts.id("pistol")),
        _ => return Ok(()),
    };
    if has(own) {
        parts.slots[own] = part;
        parts.slots[WEAPON] = None;
    } else if has(WEAPON) {
        parts.slots[own] = None;
        parts.slots[WEAPON] = part;
    }
    Ok(())
}

/// func_00577EA0: the SEAL posed from the top blend's anims -- each pushed (its weapon put on its
/// slot first unless the weapons are changing), the anims blended, the pose popped onto the parts.
/// `overlay` the body's overlay running (`m_overlay`'s anim and state), `pickup_set` the 0x44D400 set.
pub fn pose(
    bl: &mut Blender,
    cx: &Ctx,
    parts: &mut Parts,
    top: &Blend,
    overlay: Option<&crate::overlay::BlendOverlay>,
    pickup_set: bool,
) -> R<()> {
    bl.count = 0;
    let mut n = 0;
    for a in &top.anims {
        let c = common(cx.motion, a)?;
        if !cx.changing {
            weapon_slot(parts, cx.item, c)?;
        }
        bl.push(cx, parts, c, a.ffrac, a.wt, a.frame as i32)?;
        n += 1;
        // (lane S16) each overlay hung on the anim -- Synch placed it at the anim's own fraction --
        // pushed and laid over at its weight (AnimOverlay)
        for (s, w) in &a.overlays {
            let s = s.ok_or("an anim's overlay without its script")?;
            let oc = s.get(cx.motion).ok_or("a script the archives lack")?;
            let mut o = ActiveAnim::new(s, -1);
            o.set_frac(oc, a.tfrac);
            if !cx.changing {
                weapon_slot(parts, cx.item, oc)?;
            }
            bl.push(cx, parts, oc, o.ffrac, *w, o.frame as i32)?;
            bl.overlay(*w);
        }
    }
    bl.blend(n);
    // (lane S16) the body's overlay once it has started, laid over whole
    if let Some(o) = overlay
        && o.state != 0
    {
        let c = common(cx.motion, &o.anim)?;
        bl.push(cx, parts, c, o.anim.ffrac, o.anim.wt, o.anim.frame as i32)?;
        bl.overlay(1.0);
    }
    if pickup_set {
        return Err("the 0x44D400 set's pickup anim over the pose: not written");
    }
    bl.pop(parts);
    Ok(())
}

/// `quadW(t)`.
pub fn quad_w(t: f32) -> f32 {
    if t <= 0.5 {
        return 2.0 * t * t;
    }
    let s = 2.0 * (t - 1.0);
    1.0 - 0.5 * s * s
}

/// func_00576860's smoothing, given the body's run-down as it was before (`interp1`, `m_10d0`)
/// and after (the machine's `interp_rundown`): the blend-in's quadratic weight eases the anims;
/// the overlay's eased parts refused; once a weight reaches 0, ten parts made live again.
pub fn smooth(parts: &mut Parts, before: (f32, f32), after: (f32, f32), interp2: f32) -> R<()> {
    let (i1b, d0b) = before;
    let (i1, d0) = after;
    let w_anims = || quad_w(i1 / interp2);
    let w_over = || quad_w(d0 / 0.4);
    let mut done = false;
    if d0b <= 0.0 {
        if !(i1b > 0.0) {
            return Ok(());
        }
        let w = w_anims();
        if w == 0.0 {
            done = true;
        } else {
            parts.smooth_anims(w);
        }
    } else if !(i1b > 0.0) {
        if w_over() == 0.0 {
            done = true;
        } else {
            parts.smooth_overlay_parts(d0);
        }
    } else if i1 <= 0.0 {
        if w_over() == 0.0 {
            done = true;
        } else {
            parts.smooth_overlay_parts(d0);
        }
    } else {
        let w = w_anims();
        if w == 0.0 {
            done = true;
        } else {
            parts.smooth_anims(w);
        }
    }
    if done {
        for n in [
            "skel_root",
            "rifle",
            "pistol",
            "weapon",
            "rthigh",
            "lthigh",
            "rcalf",
            "lcalf",
            "rfoot",
            "lfoot",
        ] {
            parts.set_active(n);
        }
    }
    Ok(())
}

/// What Tick_0 reads after the pose.
pub struct After<'t> {
    /// IsCurrentBlend(0x3DEAE0): the root's rotation the identity.
    pub eae0: bool,
    pub animate_me: bool,
    pub top_state: i32,
    /// `m_wep_seq.Weight()` (1 under the 0x44D408 set).
    pub wep_weight: f32,
    /// CBody::m_state.
    pub state: i32,
    /// The top blend is 26 (the prone look's anim).
    pub blend_26: bool,
    /// The head's look: its direction and whether it is done.
    pub look_dir: [f32; 3],
    pub look_done: bool,
    pub lean: bool,
    pub airborne: bool,
    pub vel_r_y: f32,
    pub vel_m_z: f32,
    pub recoil_on: bool,
    pub recoil: f32,
    /// CanHeadLook / CanPitch (their anims' Headlooks and pitch flags: not read here).
    pub can_head_look: Option<bool>,
    /// Lane S18: CanPitch (`crate::machine::Body::can_pitch`) and PitchAnim's inputs -- `None`
    /// refuses the weapon up's pitch.
    pub pitch: Option<(bool, Pitch)>,
    /// Lane S18: Recoil's inputs (`None`: refused past a kick).
    pub recoil_in: Option<RecoilIn>,
    /// Lane S30: the look written (LookTick from the look's state, ApplyLookAnim by the tables) -- `None`: the
    /// player's path above (straight ahead only).
    pub look: Option<LookIn<'t>>,
    /// Lane S30: an AI's PitchAnim (CanPitch, its inputs) -- `None`: `pitch`'s.
    pub ai_pitch: Option<(bool, AiPitch)>,
}

/// Lane S30: Tick_0's look as it reads it.
#[derive(Clone, Copy, Debug)]
pub struct LookIn<'t> {
    pub state: LookState,
    pub can_head_look: bool,
    /// `m_2e0` (LookTick's dT).
    pub dt: f32,
    pub tables: &'t LookTables,
    /// The prone look's script (the animset's GetScript(82)); `None` refuses a prone look.
    pub prone: Option<&'t Common>,
}

/// `func_00577BA0(seal, script, f0, f1, t)` (lane S30, the prone look): each of the script's objects with a
/// body part turns that part by half `t` of the swing of -z from its frame `f0` rotation to its `f1` one
/// (Conjugate(q0) * q1 applied to -z, crossed with -z: CQuat::Exp of it scaled by t / 2).
pub fn prone_look(parts: &mut Parts, vu0: &mut crate::body::Vu0, c: &Common, f0: i32, f1: i32, t: f32) -> R<()> {
    for o in &c.objects {
        let id = o.body_part_id as usize;
        if id >= N {
            continue;
        }
        let q0 = o.rot_fast(f0, f0, 0.0).ok_or("a rotation track ends")?;
        let q1 = o.rot_fast(f1, f1, 0.0).ok_or("a rotation track ends")?;
        let qd = Quat([-q0[0], -q0[1], -q0[2], q0[3]]).mul(&Quat(q1));
        let z = [0.0f32, 0.0, -1.0];
        let to = vu0.apply(&qd, z).ok_or("CQuat::Apply")?;
        let axis = [z[1] * to[2] - to[1] * z[2], z[2] * to[0] - to[2] * z[0], z[0] * to[1] - to[0] * z[1]];
        let k = 0.5f32 * t;
        let qd = Quat::exp(axis.map(|v| v * k));
        // (the slot's part: parts[id], which the game reads without a test)
        let i = parts.slots[id].ok_or("the prone look's part not in the body")?;
        let p = parts.part_mut(i).ok_or("the prone look's part")?;
        p.rot = Quat(p.rot).mul(&qd).0;
    }
    Ok(())
}

/// What PitchAnim reads besides the parts (lane S18).
#[derive(Clone, Copy, Debug)]
pub struct Pitch {
    /// `m_aim_goal` (Tick_0 hands it).
    pub goal: [f32; 3],
    /// `m_quat` and `m_posW`; the node's matrix is the quaternion's.
    pub quat: [f32; 4],
    pub pos_w: [f32; 3],
    /// The aim (m_1464, its last frame's copy, the normal, the aim and fire points).
    pub aim: crate::aim::Aim,
    /// theCharacterDynamics' `m_maxSlopeCos`.
    pub max_slope_cos: f32,
    /// The kit's current weapon in its M203 mode (`CurWeaponIsM203Mode`).
    pub m203: bool,
    /// (lane n26) `IsRemote()`: a remote SEAL (a CRemoteCtrl) bends to the goal as it is -- the aim point's path is
    /// `!(IsAi && !m_aim_point_valid) && !IsRemote()` (seal_env.cpp's PitchAnim)
    pub remote: bool,
}

/// PitchAnim's answer: the aim it may have put back (m_1464) and whether it cleared `m_258` bit 0.
#[derive(Clone, Copy, Debug, Default)]
pub struct PitchOut {
    pub reticle: Option<[f32; 3]>,
    pub cleared_258: bool,
    /// Lane S18: `m_recoilParam` after Recoil's decay (when run).
    pub recoil: Option<f32>,
    /// Lane S30: the look after LookTick (when it ran).
    pub look: Option<LookState>,
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `CZSealBody::PitchAnim(goal)` (OVL2 0x5ACA70; lane S18): the player's aim direction in the
/// body's frame -- from the aim point (or the fire point) to m_1464, which a fire point too near a
/// wall puts back to the last frame's or pulls in front of him -- and the low and high spine turned
/// toward it by 0.1 and 0.4 of the weapon's weight. The player's path, and (lane n26) a remote SEAL's: the goal as it
/// is (`Pitch::remote`; an AI's is [`pitch_ai`]).
pub fn pitch_anim(parts: &mut Parts, vu0: &mut crate::body::Vu0, state: i32, w: f32, p: &Pitch) -> R<PitchOut> {
    let mut out = PitchOut::default();
    if state == 2 || w <= 0.0 {
        return Ok(out);
    }
    let mut dir = p.goal;
    let inv = Quat([-p.quat[0], -p.quat[1], -p.quat[2], p.quat[3]]);
    let a = &p.aim;
    let add = |x: [f32; 3], y: [f32; 3]| [x[0] + y[0], x[1] + y[1], x[2] + y[2]];
    let sub = |x: [f32; 3], y: [f32; 3]| [x[0] - y[0], x[1] - y[1], x[2] - y[2]];
    // GetAP, else the fire point (lane n26: a remote SEAL takes neither -- the goal as it is)
    let ap = if p.remote {
        None
    } else if a.aimpt {
        Some(add(a.aimpos, p.pos_w))
    } else if p.m203 {
        return Err("PitchAnim's fire point in the M203's mode (GetFirepointPos by name): not written");
    } else if a.firept {
        Some(add(a.firepos, p.pos_w))
    } else {
        return Err("PitchAnim without the aim or fire point's node (GetFirepointPos by name): not written");
    };
    if let Some(ap) = ap {
        let mut at = a.reticle;
        let mut m = [0.0f32; 16];
        gamez::chars::quat_to_matrix(&p.quat, &mut m);
        let row2 = [m[8], m[9], m[10]];
        let root_y = parts.part(parts.id("skel_root").ok_or("no root")?).ok_or("no root")?.pos[1];
        if a.firept {
            let mut d = p.pos_w;
            d[1] += root_y;
            d = sub(at, d);
            let dt = dot3(row2, d);
            let ahead = dt > 1.0;
            if dot3(d, d) < 900.0 && ahead {
                let fire = add(a.firepos, p.pos_w);
                let fire = sub(fire, at);
                let fire = [-fire[0], -fire[1], -fire[2]];
                let norm = a.have_norm;
                if norm && !(a.norm[1] < p.max_slope_cos) {
                    if !(dot3(row2, fire) <= 0.7) {
                        out.reticle = Some(a.prev_reticle);
                        at = a.prev_reticle;
                    }
                } else if norm && a.norm[1] < p.max_slope_cos {
                    let mut back = [-row2[0], -row2[1], -row2[2]];
                    let reach = dot3(a.firepos, back) * 1.06f32;
                    back = back.map(|v| v * reach);
                    if !(reach <= dt) {
                        out.reticle = Some(a.prev_reticle);
                        at = a.prev_reticle;
                    }
                    let mut d = p.pos_w;
                    d[1] += root_y;
                    d = sub(at, d);
                    if !(reach <= dot3(row2, d)) {
                        let root = parts.part(parts.id("skel_root").unwrap()).unwrap().pos;
                        let b2 = add(add(back, p.pos_w), root);
                        out.reticle = Some(b2);
                        at = b2;
                        out.cleared_258 = true;
                    }
                }
            }
        }
        let d = sub(at, ap);
        let d = vu0.apply(&inv, d).ok_or("CQuat::Apply")?;
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        dir = if len != 0.0 {
            let k = 1.0f32 / len;
            [d[0] * k, d[1] * k, d[2] * k]
        } else {
            d
        };
    }
    let lo_i = parts.id("spinelo").ok_or("no spinelo")?;
    let hi_i = parts.id("spinehi").ok_or("no spinehi")?;
    let (_, lo) = parts.part_in_space(vu0, lo_i, None)?;
    let lo = Quat([-lo[0], -lo[1], -lo[2], lo[3]]);
    let (_, hi) = parts.part_in_space(vu0, hi_i, None)?;
    let hi = Quat([-hi[0], -hi[1], -hi[2], hi[3]]);
    let nz = [0.0, 0.0, -1.0];
    let lofwd = vu0.apply(&lo, nz).ok_or("CQuat::Apply")?;
    let hifwd = vu0.apply(&hi, nz).ok_or("CQuat::Apply")?;
    let cross = |a: [f32; 3], b: [f32; 3]| {
        let x = a[1] * b[2] - b[1] * a[2];
        let y = a[2] * b[0] - b[2] * a[0];
        let z = a[0] * b[1] - b[0] * a[1];
        [x, y, z]
    };
    let lorot = Quat(parts.part(lo_i).unwrap().rot);
    let hirot = Quat(parts.part(hi_i).unwrap().rot);
    let d = vu0.apply(&lo, dir).ok_or("CQuat::Apply")?;
    let k = 0.1f32 * w;
    let turn = cross(lofwd, d).map(|v| v * k);
    let m = lorot.mul(&Quat::exp(turn));
    parts.part_mut(lo_i).unwrap().rot = m.0;
    let d = vu0.apply(&hi, dir).ok_or("CQuat::Apply")?;
    let k = 0.4f32 * w;
    let turn = cross(hifwd, d).map(|v| v * k);
    let m2 = hirot.mul(&Quat::exp(turn));
    parts.part_mut(hi_i).unwrap().rot = m2.0;
    Ok(out)
}

/// `GetFractionalRotations(v)`: (yaw, pitch) -- only straight ahead written.
fn straight_ahead(v: [f32; 3]) -> bool {
    v[0] == 0.0 && v[1] == 0.0 && v[2] == -1.0
}

/// Tick_0 after the pose (seal_body.cpp, OVL2 0x57A330's tail): the root's place kept (returned:
/// `RootPrev`), the root's rotation the identity under 0x3DEAE0, its x and z zeroed; then the look
/// (straight ahead: every look quaternion the identity, the parts unchanged), the pitch (the weapon
/// down), the recoil (no kick), the lean into turns.
pub fn after_pose(parts: &mut Parts, a: &After) -> R<[f32; 3]> {
    after_pose_pitched(parts, a, None).map(|(p, _)| p)
}

/// [`after_pose`] with VU0 for the weapon up's pitch (lane S18: PitchAnim, `a.pitch`).
pub fn after_pose_pitched(parts: &mut Parts, a: &After, vu0: Option<&mut crate::body::Vu0>) -> R<([f32; 3], PitchOut)> {
    let mut pout = PitchOut::default();
    let root = parts.id("skel_root").ok_or("no root")?;
    let prev = parts.part(root).ok_or("no root")?.pos;
    if a.eae0 {
        parts.part_mut(root).unwrap().rot = Quat::IDENTITY.0;
    }
    {
        let r = parts.part_mut(root).unwrap();
        r.pos[0] = 0.0;
        r.pos[2] = 0.0;
    }
    // func_0059B870: the root's move kept in m_alt (the step's: crate::step)
    if !a.animate_me {
        return Ok((prev, pout));
    }
    if a.top_state != 8
        && let Some(li) = &a.look
    {
        // (lane S30) the look written: LookTick, then the prone look's anim (refused) or ApplyLookAnim
        let w = a.wep_weight;
        let vu0 = vu0.ok_or("the look without VU0")?;
        if (w == 0.0 || !li.state.done) && li.can_head_look {
            let mut st = li.state;
            st.tick(vu0, li.dt)?;
            pout.look = Some(st);
            if a.state == 2 {
                if a.blend_26 {
                    let c = li.prone.ok_or("the prone look's anim (anim 82) without its script")?;
                    let (yaw, _) = fractional_rotations(st.curr_dir);
                    if !(yaw < 0.0) {
                        prone_look(parts, vu0, c, 1, 2, yaw)?;
                    } else {
                        prone_look(parts, vu0, c, 1, 0, -yaw)?;
                    }
                }
            } else {
                let (yaw, pitch) = fractional_rotations(st.curr_dir);
                apply_look_anim(parts, li.tables, yaw, pitch)?;
            }
        }
        if !(w <= 0.0) {
            match &a.ai_pitch {
                Some((true, p)) => pitch_ai(parts, vu0, a.state, w, p)?,
                Some((false, _)) => {}
                None => return Err("the pitch (PitchAnim) without its inputs"),
            }
        }
    } else if a.top_state != 8 {
        let w = a.wep_weight;
        if w == 0.0 || !a.look_done {
            // LookTick and the look anims, when CanHeadLook
            if !a.look_done && a.can_head_look != Some(false) {
                return Err("the head's look turning (CLook::LookTick): not written");
            }
            if !straight_ahead(a.look_dir) && a.can_head_look != Some(false) {
                return Err("a look off straight ahead (GetLookQuat's tables): not written");
            }
            // straight ahead: yaw and pitch 0 -- GetLookQuat's Exp of a zero axis, the identity;
            // the prone look's anim 82 turned by a zero share, the identity
        }
        // the eyes and the blink turn parts the body's table lacks (the eyeballs and lids)
        if !(w <= 0.0) {
            match (&a.pitch, vu0) {
                (Some((true, p)), Some(vu0)) => pout = pitch_anim(parts, vu0, a.state, w, p)?,
                (Some((false, _)), _) => {}
                _ => return Err("the pitch (PitchAnim: the weapon up) without its inputs"),
            }
        }
    }
    match &a.recoil_in {
        Some(ri) => {
            let mut k = a.recoil;
            recoil(parts, &mut k, ri)?;
            pout.recoil = Some(k);
        }
        None if a.recoil_on && !(a.recoil < 0.01) => return Err("the recoil's kick (CZSealBody::Recoil) without its inputs"),
        None => {}
    }
    if a.lean
        && !a.airborne
        && a.vel_r_y != 0.0
        && a.vel_m_z != 0.0
        && let Some(sl) = parts.id("spinelo")
    {
        let ang = a.vel_r_y * (-0.000375f32 * a.vel_m_z);
        let half = 0.5f32 * ang;
        let q = Quat([0.0, 0.0, half.sin(), half.cos()]);
        let p = parts.part_mut(sl).unwrap();
        p.rot = q.mul(&Quat(p.rot)).normalize().0;
    }
    Ok((prev, pout))
}

/// `CQuat::Align(from, to)` (zmath_main.cpp): about the cross of `from` and the half-way vector.
pub fn align(from: [f32; 3], to: [f32; 3]) -> [f32; 4] {
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let mut half = [from[0] + to[0], from[1] + to[1], from[2] + to[2]];
    if half != [0.0; 3] {
        // CPnt3D::Normalize
        let len = (half[0] * half[0] + half[1] * half[1] + half[2] * half[2]).sqrt();
        if len != 0.0 {
            let inv = 1.0 / len;
            half = half.map(|v| v * inv);
        }
        let (a, b) = (from, half);
        let c = [a[1] * b[2] - b[1] * a[2], a[2] * b[0] - b[2] * a[0], a[0] * b[1] - b[0] * a[1]];
        if c != [0.0; 3] || !(dot(from, to) < 0.0) {
            return [c[0], c[1], c[2], dot(from, half)];
        }
    }
    if from[0] == 0.0 {
        [1.0, 0.0, 0.0, 0.0]
    } else {
        let inv = 1.0 / (from[0] * from[0] + from[1] * from[1]).sqrt();
        [from[1] * inv, -from[0] * inv, 0.0, 0.0]
    }
}

/// `CPnt3D::Interp(b, t)`: the ends exact, else `a * (1 - t) + b * t`.
fn interp(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    if t == 0.0 {
        return a;
    }
    if t == 1.0 {
        return b;
    }
    let s = 1.0 - t;
    std::array::from_fn(|i| {
        let o = a[i] * s;
        o + b[i] * t
    })
}

/// What func_00548090 reads.
pub struct Tilt {
    pub airborne: bool,
    pub top_state: i32,
    pub tfrac: f32,
    /// The top blend's first anim's `Normalize` marks (`m_24`, `m_28`).
    pub marks: Option<(f32, f32)>,
    /// IsCurrentBlend(0x3DEF08), IsCurrentBlend(19) or (25).
    pub ef08: bool,
    pub blend_19_25: bool,
    /// m_state == stateProne.
    pub prone: bool,
    /// m_last_altitude's normal, m_quat (the step's).
    pub norm: [f32; 3],
    pub quat: [f32; 4],
}

/// `func_00548090` (PrePostTick's last pose step, after OrientParts): the root tilted onto the
/// ground through the top blend's span -- the ground's normal blended in from straight up, turned
/// into the SEAL's frame, a prone SEAL's eased from the root node's up as the step found it
/// (`data_0066ACD0`, func_005483D0's), the root part's and its node's turn.
pub fn tilt(parts: &mut Parts, vu0: &mut crate::body::Vu0, t: &Tilt, up_static: [f32; 3]) -> R<()> {
    let (a, b) = if !t.airborne {
        if t.ef08 {
            (0.5, 0.9)
        } else {
            t.marks.ok_or("a Normalize tag read past its array")?
        }
    } else if t.top_state == 8 {
        (0.8, 0.99)
    } else {
        return Ok(());
    };
    let x = t.tfrac;
    let w: f32 = if a == b {
        if x <= a {
            0.0
        } else if x > b {
            1.0
        } else {
            return Err("func_00548090's weight unset (equal marks)");
        }
    } else if !(b <= a) {
        if x <= a {
            0.0
        } else if x >= b {
            1.0
        } else {
            (x - a) / (b - a)
        }
    } else if x <= b {
        1.0
    } else if x >= a {
        0.0
    } else {
        1.0 - (x - b) / (a - b)
    };
    if w <= 0.0 {
        return Ok(());
    }
    let n = interp([0.0, 1.0, 0.0], t.norm, w);
    let q = [-t.quat[0], -t.quat[1], -t.quat[2], t.quat[3]];
    let up = vu0.apply(&Quat(q), n).ok_or("CQuat::Apply")?;
    let n = if t.prone && !t.blend_19_25 {
        interp(up_static, up, 0.2)
    } else {
        up
    };
    let r = align([0.0, 1.0, 0.0], n);
    let root = parts.id("skel_root").ok_or("no root")?;
    let p = parts.part_mut(root).unwrap();
    p.rot = r;
    p.node_r = Some(r);
    Ok(())
}

/// The foot pin's latches (`m_bit6`, `m_bit7`: the left and right foot's spot taken) and the spots
/// (`m_lfootW`, `m_rfootW`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FootPin {
    pub left: Option<[f32; 3]>,
    pub right: Option<[f32; 3]>,
}

impl FootPin {
    /// `CZSealBody::TurnSetup`: both latches cleared.
    pub fn turn_setup(&mut self) {
        self.left = None;
        self.right = None;
    }
}

/// What func_0054EA80 reads besides the parts.
pub struct PinIn {
    /// The gate: the top blend loops (0x40), m_is_turning, standing, no weapon, the draw's linear weight 0.
    pub gate: bool,
    pub tfrac: f32,
    /// The node's matrix as ComputeNextPosition finds it (m_quat, the node's place), m_next_quat, m_posW.
    pub node: [f32; 16],
    pub next_quat: [f32; 4],
    pub pos_w: [f32; 3],
    /// `data_003F3430`: how far along its part a planted foot's spot sits.
    pub along: f32,
}

/// `func_0054EA80` (ComputeNextPosition's, when the SEAL animates its footsteps): through a turn in
/// place the foot about the anim's middle (the right within 0.2499 of 0.65, else the left) keeps the
/// spot it had when first planted -- the step `m_f44` made what keeps it there. `None`: the gate shut.
pub fn foot_pin(parts: &Parts, vu0: &mut crate::body::Vu0, pin: &mut FootPin, i: &PinIn) -> R<Option<[f32; 3]>> {
    let (Some(lf), Some(rf)) = (named(parts, "lfoot"), named(parts, "rfoot")) else {
        return Ok(None);
    };
    if !i.gate {
        return Ok(None);
    }
    let right = (i.tfrac - 0.65f32).abs() <= 0.2499;
    let (part, spot, other) = if right {
        (rf, &mut pin.right, &mut pin.left)
    } else {
        (lf, &mut pin.left, &mut pin.right)
    };
    let (p, _) = parts.part_in_space(vu0, part, Some([i.along, 0.0, 0.0]))?;
    if spot.is_none() {
        let m = &i.node;
        *spot = Some(std::array::from_fn(|k| {
            let acc = m[k] * p[0];
            let acc = acc + m[4 + k] * p[1];
            let acc = acc + m[8 + k] * p[2];
            acc + m[12 + k] * 1.0
        }));
        *other = None;
    }
    let w = spot.unwrap();
    let q = vu0.apply(&Quat(i.next_quat), p).ok_or("CQuat::Apply")?;
    let d = [w[0] - q[0], w[1] - q[1], w[2] - q[2]];
    Ok(Some([d[0] - i.pos_w[0], d[1] - i.pos_w[1], d[2] - i.pos_w[2]]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quad_weight() {
        assert_eq!(quad_w(0.0), 0.0);
        assert_eq!(quad_w(1.0), 1.0);
        assert_eq!(quad_w(0.5), 0.5);
    }
}
/// Recoil's tables (seal_body.cpp's CZSealBody::Recoil, transcribed by script): per stance and
/// item, each part's offset (`true`, RecoilScale) or rotation axis (`false`, `CQuat::Exp(axis, w)`);
/// any part not listed keeps the identity and no offset.
const RECOIL: [(&str, u8, &[(bool, &str, [f32; 3])]); 6] = [
    ("crouch", 1, &[
        (true, "hips", [-0.000467, 0.0, 0.094615]),
        (true, "rbicep", [-0.082743, -0.071263, -0.025372]),
        (true, "rshoulder_wgt", [-0.082744, -0.071263, -0.025372]),
        (false, "spinelo", [0.026072, 0.000632, -0.005229]),
        (false, "spinehi", [-0.006573, -0.009303, 0.01548]),
        (false, "lbicep", [0.007432, -0.007066, 0.008696]),
        (false, "lforearm", [0.0, 0.0, -0.037121]),
        (false, "lhand", [0.002951, -0.002902, 0.022555]),
        (false, "rbicep", [-0.003263, 0.000732, -0.000108]),
        (false, "rforearm", [0.0, 0.0, -0.004036]),
        (false, "rshoulder_wgt", [-0.005449, 0.035174, -0.007502]),
        (false, "lshoulder_wgt", [0.006184, -0.010409, 0.006705]),
        (false, "rscap", [-0.017693, 0.022068, -0.004278]),
        (false, "lthigh", [0.003437, 0.000612, -0.002599]),
        (false, "lcalf", [0.0, 0.000001, -0.007748]),
        (false, "lfoot", [0.000595, 0.000743, 0.011995]),
        (false, "rthigh", [0.009803, 0.0066, -0.007671]),
        (false, "rcalf", [0.0, 0.0, 0.009801]),
        (false, "rfoot", [0.000158, 0.00011, 0.004287]),
    ]),
    ("crouch", 2, &[
        (true, "hips", [0.0, -0.000001, 0.131876]),
        (false, "spinelo", [0.007025, -0.002077, 0.00019]),
        (false, "spinehi", [-0.005202, -0.000631, 0.000199]),
        (false, "lbicep", [0.016825, 0.02406, -0.019762]),
        (false, "lforearm", [0.000001, 0.0, -0.012323]),
        (false, "lhand", [0.050053, -0.038887, -0.02299]),
        (false, "rbicep", [-0.009803, 0.0115, -0.010364]),
        (false, "rforearm", [-0.000002, 0.0, -0.035221]),
        (false, "rhand", [-0.01896, 0.075736, -0.019627]),
        (false, "rshoulder_wgt", [-0.010802, 0.009695, -0.011523]),
        (false, "lshoulder_wgt", [0.014205, 0.011816, -0.032678]),
        (false, "lthigh", [0.004688, -0.000415, -0.001454]),
        (false, "lcalf", [-0.000001, -0.000001, -0.010688]),
        (false, "lfoot", [-0.000518, -0.000633, 0.015546]),
        (false, "rthigh", [0.012607, 0.00614, -0.007235]),
        (false, "rcalf", [0.0, 0.0, 0.014621]),
        (false, "rfoot", [0.001681, 0.001706, 0.000976]),
    ]),
    ("prone", 1, &[
        (true, "hips", [0.0, 0.0, 0.031129]),
        (true, "rbicep", [-0.032738, -0.002479, -0.016733]),
        (true, "rshoulder_wgt", [-0.032737, -0.002479, -0.016733]),
        (false, "lbicep", [0.007835, -0.007862, -0.007845]),
        (false, "lforearm", [0.0, 0.0, -0.042349]),
        (false, "lhand", [0.007701, -0.002592, 0.031954]),
        (false, "rbicep", [-0.00023, -0.000164, -0.009173]),
        (false, "rforearm", [0.0, 0.0, -0.015064]),
        (false, "rshoulder_wgt", [0.000055, 0.001005, -0.009372]),
        (false, "lshoulder_wgt", [0.016509, 0.003302, -0.00267]),
        (false, "rscap", [-0.002128, 0.008386, 0.002922]),
        (false, "neck", [0.002319, -0.000692, -0.00198]),
        (false, "head", [0.003897, 0.001094, -0.010441]),
        (false, "lthigh", [0.006298, -0.005139, -0.003464]),
        (false, "lcalf", [0.0, 0.0, 0.017269]),
        (false, "lfoot", [0.000057, 0.000501, -0.008447]),
        (false, "rthigh", [0.00297, 0.000321, 0.002151]),
        (false, "rcalf", [0.0, 0.0, 0.003491]),
        (false, "rfoot", [-0.000277, -0.000238, 0.000171]),
    ]),
    ("prone", 2, &[
        (true, "hips", [0.0, 0.0, 0.036443]),
        (true, "rbicep", [-0.041599, 0.000939, -0.023483]),
        (true, "rshoulder_wgt", [-0.041599, 0.000939, -0.023483]),
        (false, "lbicep", [0.004498, -0.005562, -0.008127]),
        (false, "lforearm", [0.0, 0.0, -0.01812]),
        (false, "lhand", [0.06044, -0.031837, -0.02536]),
        (false, "rbicep", [0.0027, -0.001746, 0.000973]),
        (false, "rforearm", [-0.000001, 0.0, -0.012243]),
        (false, "rhand", [-0.033487, 0.019365, -0.068799]),
        (false, "rshoulder_wgt", [0.005535, 0.001265, 0.001057]),
        (false, "lshoulder_wgt", [0.006141, -0.00396, -0.007437]),
        (false, "rscap", [-0.001878, 0.011042, 0.003769]),
        (false, "lthigh", [0.007315, -0.005974, -0.004027]),
        (false, "lcalf", [0.0, -0.000001, 0.020069]),
        (false, "lfoot", [0.000068, 0.000586, -0.00982]),
        (false, "rthigh", [0.003478, 0.000376, 0.002519]),
        (false, "rcalf", [0.0, 0.0, 0.004086]),
        (false, "rfoot", [-0.000324, -0.000279, 0.000203]),
    ]),
    ("stand", 1, &[
        (true, "hips", [0.011489, 0.0, 0.075324]),
        (true, "rbicep", [-0.102813, -0.130555, -0.039765]),
        (true, "rshoulder_wgt", [-0.102813, -0.130555, -0.039766]),
        (false, "spinelo", [0.005387, -0.012874, 0.006357]),
        (false, "spinehi", [-0.005118, -0.000446, 0.00003]),
        (false, "lbicep", [0.007894, -0.004139, 0.001756]),
        (false, "lforearm", [0.0, 0.0, -0.018294]),
        (false, "lhand", [0.002943, 0.009859, 0.022242]),
        (false, "rbicep", [0.001201, 0.009856, -0.015212]),
        (false, "rforearm", [0.0, 0.0, 0.020098]),
        (false, "rhand", [0.02925, -0.006348, -0.021838]),
        (false, "rshoulder_wgt", [0.000557, 0.031965, -0.016739]),
        (false, "lshoulder_wgt", [0.007853, -0.003765, 0.002166]),
        (false, "rscap", [-0.0349, 0.02906, -0.005172]),
        (false, "lthigh", [-0.001482, -0.000474, -0.003307]),
        (false, "lcalf", [0.0, 0.0, -0.005571]),
        (false, "lfoot", [0.000292, 0.003642, 0.005507]),
        (false, "rthigh", [0.007847, 0.001516, -0.002758]),
        (false, "rcalf", [0.0, 0.0, 0.012274]),
        (false, "rfoot", [-0.000168, 0.004046, -0.004852]),
    ]),
    ("stand", 2, &[
        (true, "root", [0.005375, 0.059233, 0.075169]),
        (true, "rshoulder_wgt", [-0.033543, -0.095054, -0.053353]),
        (true, "rbicep", [-0.033543, -0.095054, -0.053353]),
        (false, "spinelo", [-0.000163, -0.000066, -0.000185]),
        (false, "spinehi", [0.000039, -0.000079, 0.000142]),
        (false, "lbicep", [0.008493, 0.040414, -0.045407]),
        (false, "lforearm", [-0.000002, 0.0, -0.014087]),
        (false, "lhand", [0.007872, -0.008518, -0.015933]),
        (false, "rbicep", [-0.001706, 0.015955, -0.04503]),
        (false, "rforearm", [0.0, 0.0, -0.001521]),
        (false, "rhand", [-0.001086, 0.043668, -0.004971]),
        (false, "rshoulder_wgt", [-0.006629, -0.01915, -0.062511]),
        (false, "lshoulder_wgt", [0.01061, 0.074667, -0.023115]),
        (false, "rscap", [-0.03003, 0.008851, 0.00311]),
        (false, "lthigh", [-0.007393, 0.001074, -0.000452]),
        (false, "lcalf", [0.0, 0.0, -0.020223]),
        (false, "lfoot", [0.000168, 0.001642, 0.012923]),
        (false, "rthigh", [-0.002807, -0.002019, -0.004672]),
        (false, "rcalf", [0.0, 0.0, -0.013229]),
        (false, "rfoot", [0.000326, 0.004175, 0.009199]),
    ]),
];

/// `CQuat::Exp(axis, t)`: about the axis by `t` times its length.
fn exp_t(axis: [f32; 3], t: f32) -> Quat {
    let len2 = axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2];
    if len2 == 0.0 {
        return Quat::IDENTITY;
    }
    let len = len2.sqrt();
    let a = t * len;
    let (sn, w) = (a.sin(), a.cos());
    let k = sn / len;
    Quat([axis[0] * k, axis[1] * k, axis[2] * k, w])
}

/// What Recoil reads (lane S18).
#[derive(Clone, Copy, Debug)]
pub struct RecoilIn {
    pub on: bool,
    /// `m_2e0`, CBody::m_state, `m_desiredState`, `m_item`, `m_eb8` set (a turret takes the kick).
    pub dt: f32,
    pub state: i32,
    pub desired: i32,
    pub item: i32,
    pub eb8: bool,
}

/// `CZSealBody::Recoil()` (OVL2 0x57B550; lane S18): the kick (`m_recoilParam`) decays by the time
/// step (dropped under 0.01); then, standing, crouched or prone (else the stance wanted), for the
/// rifle or the pistol, the 21 parts each turned by `CQuat::Exp(axis, kick)` (the identity where the
/// tables give none: the product still normalised) and moved by `kick * offset`.
pub fn recoil(parts: &mut Parts, param: &mut f32, i: &RecoilIn) -> R<()> {
    if !i.on {
        return Ok(());
    }
    if *param < 0.01 {
        *param = 0.0;
        return Ok(());
    }
    *param += -1.1f32 * *param * i.dt;
    if *param < 0.01 {
        *param = 0.0;
        return Ok(());
    }
    let w = *param;
    if i.eb8 {
        return Err("the recoil with m_eb8 set (a turret takes the kick): not written");
    }
    let st = match i.state {
        0 => "stand",
        1 => "crouch",
        2 => "prone",
        _ => match i.desired {
            0 => "stand",
            1 => "crouch",
            2 => "prone",
            _ => return Ok(()),
        },
    };
    if !(1..=2).contains(&i.item) {
        return Ok(());
    }
    let (_, _, table) = RECOIL.iter().find(|(s, it, _)| *s == st && *it as i32 == i.item).unwrap();
    for n in [
        "skel_root",
        "hips",
        "spinelo",
        "spinehi",
        "lbicep",
        "lforearm",
        "lhand",
        "rbicep",
        "rforearm",
        "rhand",
        "lshoulder_wgt",
        "rshoulder_wgt",
        "rscap",
        "neck",
        "head",
        "lthigh",
        "lcalf",
        "lfoot",
        "rthigh",
        "rcalf",
        "rfoot",
    ] {
        let key = if n == "skel_root" { "root" } else { n };
        let q = table
            .iter()
            .find(|(t, p, _)| !*t && *p == key)
            .map_or(Quat::IDENTITY, |(_, _, a)| exp_t(*a, w));
        let t = table
            .iter()
            .find(|(t, p, _)| *t && *p == key)
            .map_or([0.0f32; 3], |(_, _, o)| [w * o[0], w * o[1], w * o[2]]);
        let Some(id) = parts.id(n) else { continue };
        let p = parts.part_mut(id).unwrap();
        p.rot = q.mul(&Quat(p.rot)).normalize().0;
        p.pos = [p.pos[0] + t[0], p.pos[1] + t[1], p.pos[2] + t[2]];
    }
    Ok(())
}

// ---- lane S30: the look (CLook::LookTick, ApplyLookAnim) and an AI's PitchAnim ----

/// `Rlookhead`, `Rlookneck`, `Rlookspinehi`, `Rlookspinelo` (OVL1 bss): the axes `CZSealBody::InitLookAnims`
/// builds from OVL2's four look tables (`func_005AE980`), in ApplyLookAnim's order (the head, then up the spine).
#[derive(Clone, Debug, PartialEq)]
pub struct LookTables {
    pub axes: [[[f32; 3]; 12]; 4],
}

impl LookTables {
    /// OVL2's tables (data_00650820 the head's, 006507B0 the neck's, 00650740 the upper spine's, 006506D0
    /// the lower's: nine Euler rotations each) through func_005AE980: twelve ComputeDeltaLookQuat's axes.
    pub fn from_overlay(zsealetc: &overlay::Overlay, vu0: &mut crate::body::Vu0) -> Option<LookTables> {
        let mut axes = [[[0.0f32; 3]; 12]; 4];
        for (k, base) in [0x0065_0820u32, 0x0065_07B0, 0x0065_0740, 0x0065_06D0].into_iter().enumerate() {
            let b = zsealetc.at(base, 9 * 12)?;
            let rot: Vec<[f32; 3]> = (0..9)
                .map(|i| std::array::from_fn(|c| f32::from_le_bytes(b[12 * i + 4 * c..12 * i + 4 * c + 4].try_into().unwrap())))
                .collect();
            const PAIRS: [(usize, usize); 12] =
                [(1, 2), (5, 2), (4, 5), (4, 1), (1, 0), (3, 0), (4, 3), (7, 8), (5, 8), (4, 7), (7, 6), (3, 6)];
            for (j, (a, c)) in PAIRS.into_iter().enumerate() {
                // ComputeDeltaLookQuat: QFromRot of both, the first's vector negated, their product; -z turned
                // by it, crossed with -z (VU0's outer product)
                let qa = gamez::chars::quat_from_rot(&rot[a]);
                let qb = gamez::chars::quat_from_rot(&rot[c]);
                let qa = Quat([-qa[0], -qa[1], -qa[2], qa[3]]);
                let dq = qa.mul(&Quat(qb));
                let z = [0.0f32, 0.0, -1.0];
                let r = vu0.apply(&dq, z)?;
                axes[k][j] = [z[1] * r[2] - r[1] * z[2], z[2] * r[0] - r[2] * z[0], z[0] * r[1] - r[0] * z[1]];
            }
        }
        Some(LookTables { axes })
    }
}

/// `GetLookQuat(table, yaw, pitch)`: half the yaw's size about the table's axis 2 (yaw >= 0) or 6, half the
/// pitch's about 3 (pitch >= 0) or 9, the pitch's left out within 0.01 of none.
pub fn look_quat(table: &[[f32; 3]; 12], yaw: f32, pitch: f32) -> Quat {
    let (ay, ap) = (yaw.abs(), pitch.abs());
    let flat = crate::blend::close_enough(pitch, 0.0, 0.01);
    let ky = if yaw >= 0.0 { 2 } else { 6 };
    let kp = if pitch >= 0.0 { 3 } else { 9 };
    let s = 0.5f32 * ay;
    let qy = Quat::exp(table[ky].map(|v| v * s));
    if flat {
        return qy;
    }
    let s = 0.5f32 * ap;
    let qp = Quat::exp(table[kp].map(|v| v * s));
    qy.mul(&qp)
}

/// SafeAcos: 0 at or past 1, pi at or below -1.
fn safe_acos(x: f32) -> f32 {
    if x >= 1.0 {
        0.0
    } else if x <= -1.0 {
        3.1415927
    } else {
        x.acos()
    }
}

/// `GetFractionalRotations(v)` (bone_math.cpp): the yaw as a fraction of a right angle and the pitch of 80
/// degrees, signed by the direction's x and y (the yaw 0 straight up or down).
pub fn fractional_rotations(v: [f32; 3]) -> (f32, f32) {
    let mut p = 0.0f32;
    let y;
    if v[1] == 0.0 {
        y = safe_acos(-v[2]);
    } else {
        let len = (v[0] * v[0] + v[2] * v[2]).sqrt();
        p = if len < 0.01 { 1.5707964 } else { safe_acos(len) };
        // (Dot with unit_y written out: x*0 + y*1 + z*0)
        let d = v[0] * 0.0 + v[1] * 1.0 + v[2] * 0.0;
        y = if d.abs() > 0.999 { 0.0 } else { safe_acos(-v[2] / len) };
    }
    let mut fy = y / 1.5707964f32;
    let mut fp = p / 1.3962635f32;
    if fy > 1.0 {
        fy = 1.0;
    }
    if fp > 1.0 {
        fp = 1.0;
    }
    if v[0] < 0.0 {
        fy = -fy;
    }
    if v[1] < 0.0 {
        fp = -fp;
    }
    (fy, fp)
}

/// A `CLook` as LookTick reads it: `m_curr_dir`, `m_quat0`, `m_cross`, `m_deltaT`, `m_fracT`, `m_done`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LookState {
    pub curr_dir: [f32; 3],
    pub quat0: [f32; 4],
    pub cross: [f32; 3],
    pub delta_t: f32,
    pub frac_t: f32,
    pub done: bool,
    /// (lane ai28) `m_goal_dir` and `m_rate` (SetDir's; LookTick reads neither)
    pub goal_dir: [f32; 3],
    pub rate: f32,
}

impl LookState {
    /// (lane ai28) `CLook::CLook()` (OVL2 0x5AE450): straight ahead, done, the goal the direction, the rate 0 (the
    /// start's quaternion, axis, time and fraction the heap's: 0 here -- read by nothing until SetDir writes them).
    pub fn new() -> LookState {
        LookState { curr_dir: [0.0, 0.0, -1.0], quat0: [0.0; 4], cross: [0.0; 3], delta_t: 0.0, frac_t: 0.0, done: true, goal_dir: [0.0, 0.0, -1.0], rate: 0.0 }
    }

    /// (lane ai28) `CLook::SetDir(dir, rate)` (OVL2 0x5AD9D0): nothing when it is the goal already; the start's
    /// quaternion Align(-z, the current direction), the rate; a zero rate done at once; else the angle (the dot's
    /// SafeAcos) over the rate the time, the goal, and the axis (the VU0 outer product of the current direction and
    /// the goal) scaled to half the angle -- straight up when under 0.001 long.
    pub fn set_dir(&mut self, dir: [f32; 3], rate: f32) {
        if dir == self.goal_dir {
            return;
        }
        self.quat0 = align([0.0, 0.0, -1.0], self.curr_dir);
        self.rate = rate;
        if rate == 0.0 {
            self.frac_t = 1.0;
            self.done = true;
            return;
        }
        self.frac_t = 0.0;
        self.done = false;
        let c = self.curr_dir;
        let d = dir[0] * c[0] + dir[1] * c[1] + dir[2] * c[2];
        let angle = if d >= 1.0 {
            0.0
        } else if d <= -1.0 {
            3.1415927
        } else {
            d.acos()
        };
        self.delta_t = angle / self.rate;
        self.goal_dir = dir;
        let r = [c[1] * dir[2] - dir[1] * c[2], c[2] * dir[0] - dir[2] * c[0], c[0] * dir[1] - dir[0] * c[1]];
        let len = (r[0] * r[0] + r[1] * r[1] + r[2] * r[2]).sqrt();
        self.cross = if len < 0.001 {
            let k = 0.5f32 * angle;
            [0.0 * k, 1.0 * k, 0.0 * k]
        } else {
            let k = 0.5f32 * angle / len;
            r.map(|v| v * k)
        };
    }

    /// (lane ai28) `CLook::SetLookDir(seal, dir, rate)` (OVL2 0x5ADC70): the head's look (none: straight ahead,
    /// taken whole); the goal already: true; a direction far enough ahead or behind in the ground plane and within the
    /// yaw's cosine taken whole, else CalcGoalDir within the head's limits from the current direction; SetDir. The
    /// eyes' turn after (SetEyeLookDir: m_eyelook, a drawn eye's -- read by no gameplay) is not made. Answers whether
    /// it was taken whole.
    pub fn set_look_dir(&mut self, vu0: &mut crate::body::Vu0, lim: &crate::aim::Limits, dir: Option<[f32; 3]>, rate: f32) -> R<bool> {
        let mut r = false;
        let mut dir = match dir {
            Some(d) => d,
            None => {
                r = true;
                [0.0, 0.0, -1.0]
            }
        };
        if dir == self.goal_dir {
            return Ok(true);
        }
        if !r {
            let mut ok = true;
            let len = (dir[0] * dir[0] + dir[2] * dir[2]).sqrt();
            let c = if len != 0.0 { -dir[2] / len } else { 1.0 };
            if dir[2] >= 0.0 {
                if len < lim.cos_look_up {
                    ok = false;
                }
            } else if len < lim.cos_look_down {
                ok = false;
            }
            if c < lim.cos_look_yaw {
                ok = false;
            }
            if ok {
                r = true;
            }
        }
        if !r {
            let (rr, g) = crate::aim::calc_goal_dir(vu0, self.curr_dir, dir, lim.look_up, lim.look_down, -lim.look_yaw, lim.look_yaw)?;
            r = rr;
            dir = g;
        }
        self.set_dir(dir, rate);
        Ok(r)
    }

    /// (lane ai28) `CZSealBody::SetLookDir(dir, rate)` (OVL2 0x5AE640): CLook::SetLookDir when the head may look
    /// (`can_head_look`: CanHeadLook), else false.
    pub fn seal_set_look_dir(&mut self, vu0: &mut crate::body::Vu0, lim: &crate::aim::Limits, can_head_look: bool, dir: [f32; 3], rate: f32) -> R<bool> {
        if can_head_look { self.set_look_dir(vu0, lim, Some(dir), rate) } else { Ok(false) }
    }
    /// `CLook::LookTick(dT)`: the fraction run up to 1 (done there), the direction -z turned by the start's
    /// quaternion times Exp of the axis scaled by quadW of the fraction.
    pub fn tick(&mut self, vu0: &mut crate::body::Vu0, dt: f32) -> R<()> {
        if self.done {
            return Ok(());
        }
        self.frac_t += dt / self.delta_t;
        if self.frac_t >= 1.0 {
            self.frac_t = 1.0;
            self.done = true;
        }
        let w = quad_w(self.frac_t);
        let q = Quat::exp(self.cross.map(|c| c * w));
        let r = Quat(self.quat0).mul(&q);
        self.curr_dir = vu0.apply(&r, [0.0, 0.0, -1.0]).ok_or("CQuat::Apply")?;
        Ok(())
    }
}

/// (lane ai4) `CBlink` (a CLook, `m_org`, `m_nextT`) and the body's `m_blink_eyes` (UpdateLODFlags'): Tick_0's blink.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blink {
    pub eyes: bool,
    pub org: i32,
    pub next_t: f32,
    pub look: LookState,
}

impl Blink {
    /// `CBlink::CBlink()`: the look straight ahead and done, `m_org` 0, the first wait `2 + 6 r` (the making's draw).
    pub fn new(next_t: f32) -> Blink {
        Blink { eyes: false, org: 0, next_t, look: LookState::new() }
    }

    /// `CBlink::Blink(org)` (OVL2 0x5AD870): with the last look done and none under way, down by the angle (1) --
    /// MakeXRot(angle) applied to -z -- or back to straight ahead, at `rate` (`k`: rate, angle).
    pub fn blink(&mut self, vu0: &mut crate::body::Vu0, org: i32, k: (f32, f32)) -> R<()> {
        if self.look.done && self.org == 0 {
            if org == 1 {
                self.org = 1;
                let h = 0.5f32 * k.1;
                let q = Quat([h.sin(), 0.0, 0.0, h.cos()]);
                let dir = vu0.apply(&q, [0.0, 0.0, -1.0]).ok_or("CQuat::Apply")?;
                self.look.set_dir(dir, k.0);
            } else {
                self.org = -1;
                self.look.set_dir([0.0, 0.0, -1.0], k.0);
            }
        }
        Ok(())
    }

    /// `CBlink::BlinkTick(dT)` (OVL2 0x5AD730): a look under way stepped -- the way down done turns into the way back
    /// up --; between blinks the wait runs down to 0.
    pub fn blink_tick(&mut self, vu0: &mut crate::body::Vu0, dt: f32, k: (f32, f32)) -> R<()> {
        if !self.look.done {
            self.look.tick(vu0, dt)?;
            if self.look.done {
                if self.org == 1 {
                    self.org = 0;
                    self.blink(vu0, 0, k)?;
                    self.look.done = false;
                } else {
                    self.org = 0;
                }
            }
        } else {
            self.next_t -= dt;
            if self.next_t < 0.0 {
                self.next_t = 0.0;
            }
        }
        Ok(())
    }
}

/// `CZSealBody::ApplyLookAnim(yaw, pitch)`: the head and the three parts above it (each its last's parent)
/// turned by their tables' GetLookQuat.
pub fn apply_look_anim(parts: &mut Parts, t: &LookTables, yaw: f32, pitch: f32) -> R<()> {
    let mut id = parts.id("head").ok_or("no head")?;
    for k in 0..4 {
        let q = look_quat(&t.axes[k], yaw, pitch);
        let p = parts.part_mut(id).ok_or("a look part the body lacks")?;
        p.rot = Quat(p.rot).mul(&q).0;
        if k < 3 {
            id = usize::try_from(p.parent).map_err(|_| "a look part without its parent")?;
        }
    }
    Ok(())
}

/// What an AI's PitchAnim reads (the pose line's `ax` group, as Tick_0's tail finds it).
#[derive(Clone, Copy, Debug)]
pub struct AiPitch {
    pub is_ai: bool,
    pub aim_valid: bool,
    /// GetAP, else GetFP (the M203's fire point refused by the caller).
    pub ap: Option<[f32; 3]>,
    pub m_1464: [f32; 3],
    pub goal: [f32; 3],
    pub quat: [f32; 4],
}

/// PitchAnim's spine bend (its second half): the low and high spine turned toward `dir` (the body's frame)
/// by 0.1 and 0.4 of the weight.
fn bend(parts: &mut Parts, vu0: &mut crate::body::Vu0, w: f32, dir: [f32; 3]) -> R<()> {
    let lo_i = parts.id("spinelo").ok_or("no spinelo")?;
    let hi_i = parts.id("spinehi").ok_or("no spinehi")?;
    let (_, lo) = parts.part_in_space(vu0, lo_i, None)?;
    let lo = Quat([-lo[0], -lo[1], -lo[2], lo[3]]);
    let (_, hi) = parts.part_in_space(vu0, hi_i, None)?;
    let hi = Quat([-hi[0], -hi[1], -hi[2], hi[3]]);
    let nz = [0.0, 0.0, -1.0];
    let lofwd = vu0.apply(&lo, nz).ok_or("CQuat::Apply")?;
    let hifwd = vu0.apply(&hi, nz).ok_or("CQuat::Apply")?;
    let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - b[1] * a[2], a[2] * b[0] - b[2] * a[0], a[0] * b[1] - b[0] * a[1]];
    let lorot = Quat(parts.part(lo_i).unwrap().rot);
    let hirot = Quat(parts.part(hi_i).unwrap().rot);
    let d = vu0.apply(&lo, dir).ok_or("CQuat::Apply")?;
    let k = 0.1f32 * w;
    let m = lorot.mul(&Quat::exp(cross(lofwd, d).map(|v| v * k)));
    parts.part_mut(lo_i).unwrap().rot = m.0;
    let d = vu0.apply(&hi, dir).ok_or("CQuat::Apply")?;
    let k = 0.4f32 * w;
    let m2 = hirot.mul(&Quat::exp(cross(hifwd, d).map(|v| v * k)));
    parts.part_mut(hi_i).unwrap().rot = m2.0;
    Ok(())
}

/// `CZSealBody::PitchAnim(goal)` on an AI (or any SEAL but the player's fire-point path): an AI without a
/// valid aim point bends to the goal; else from the aim point to m_1464, in the body's frame (the
/// quaternion's inverse), normalised -- an AI's facing away from -z the goal again. Not prone (state 2),
/// a positive weight (the caller's: 1 under the 0x44D408 set).
pub fn pitch_ai(parts: &mut Parts, vu0: &mut crate::body::Vu0, state: i32, w: f32, p: &AiPitch) -> R<()> {
    if state == 2 || w <= 0.0 {
        return Ok(());
    }
    let mut dir = p.goal;
    if !(p.is_ai && !p.aim_valid) {
        if let Some(ap) = p.ap {
            let inv = Quat([-p.quat[0], -p.quat[1], -p.quat[2], p.quat[3]]);
            let d = [p.m_1464[0] - ap[0], p.m_1464[1] - ap[1], p.m_1464[2] - ap[2]];
            let d = vu0.apply(&inv, d).ok_or("CQuat::Apply")?;
            let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            dir = if len != 0.0 {
                let k = 1.0f32 / len;
                [d[0] * k, d[1] * k, d[2] * k]
            } else {
                d
            };
        }
        if dir[0] * 0.0 + dir[1] * 0.0 + dir[2] * -1.0 <= 0.0 && p.is_ai {
            dir = p.goal;
        }
    }
    bend(parts, vu0, w, dir)
}
