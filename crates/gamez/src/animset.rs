//! The SEALs' anim sets (`zseal/anim.cpp`: AnimSet::Load over animset.rdr, Inherit, GetScript,
//! BaseAnim; `CAnimTypeRec`'s variant groups and `MarkState`, `zbody/bone_archive.cpp`'s Register)
//! and the creation pose they give a SEAL (`seal_cfg.cpp`'s func_0058C600: the type's first anim
//! set bound standing -- `BindAnimSet(set, 1, stateStand)`, func_00588BC0's PushBlend of the rifle's
//! Stand -- and the SEAL posed by the top blend's first anim, an ACTIVE_ANIM as Clear left it:
//! frame 0, no fraction).
//!
//! The anim types are named by the engine's table (`data_00661060`, OVL2's 137 names: the caller
//! reads them out of the image), then each set's new ones in order. Kind 0 is "default".
//!
//! Refused (`Err`): a pick among weighted variants (`PickVariant` draws with `rand()`), a variant
//! pair the loader read past an empty array for, a script of an archive no Register marked, a
//! blend overlay (`BlendOverlay`: AddBlendOverlay's path), a set or type not there.

use crate::motion::Motion;
use crate::rdr::{self, Value};
use std::collections::HashMap;

/// The engine's built-in anim types (`numAnimTypes` at the load).
pub const BUILTIN_TYPES: usize = 137;

/// A variant group (`ANIM_VARIANT_GROUP` and its pairs).
#[derive(Clone, Debug, Default)]
struct Group {
    kind: i32,
    /// The group's one anim (fewer than two), or its pairs' (anim, weight).
    anim: i32,
    pairs: Vec<(i32, f32)>,
    /// A pair read past an empty array: what the game takes there is not known.
    unread: bool,
    state: u32,
}

/// An anim type's record (`CAnimTypeRec`).
#[derive(Clone, Debug, Default)]
struct Rec {
    id: i32,
    base: i32,
    groups: Option<Vec<Group>>,
    state: u32,
    /// `m_bit1` (DefineFPAnims' SetTypeBit1: the types a pistol plays its own variant of).
    bit1: bool,
}

impl Rec {
    /// `MarkState(state, anim)`.
    fn mark(&mut self, state: u32, anim: i32) {
        match &mut self.groups {
            None => {
                if anim == self.id {
                    self.state = state;
                }
            }
            Some(gs) => {
                for g in gs.iter_mut() {
                    if g.pairs.is_empty() && !g.unread {
                        if g.anim == anim {
                            g.state = state;
                            return;
                        }
                    } else if g.pairs.iter().any(|p| p.0 == anim) {
                        g.state = state;
                        return;
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Set {
    name: Vec<u8>,
    included: Vec<Vec<u8>>,
    /// Indices into [`AnimSets::recs`] (shared between sets as Inherit shares the pointers).
    types: Vec<Option<usize>>,
    ready: bool,
    /// The set's own records before the includes (DefineFPAnims runs on them, ahead of Inherit).
    own: Vec<Option<usize>>,
    /// `CAnimsByFP`'s groups by rifle type: the pistol, first-person rifle and first-person pistol
    /// types (-1 none).
    fp: HashMap<i32, [i32; 3]>,
}

/// Every set animset.rdr holds, as `AnimSet::Load(false)` leaves them (`list`'s order).
#[derive(Clone, Debug, Default)]
pub struct AnimSets {
    sets: Vec<Set>,
    recs: Vec<Rec>,
    /// motion.rdr's anim names by index (`data_0044C440`'s map).
    anims: HashMap<Vec<u8>, i32>,
    /// Every type's name to its number (the engine's then the sets' new ones).
    type_names: HashMap<Vec<u8>, i32>,
    /// DefineFPAnims run ([`AnimSets::define_fp_anims`]): the pistol's and first-person variants known.
    fp_defined: bool,
    /// Lane aistate3: the variant kinds by name (`data_0044C460`: "default" 0, then each new "modes" name in read order).
    kinds: HashMap<Vec<u8>, i32>,
}

fn s(v: Option<&Value>) -> Option<&[u8]> {
    v?.string()
}

impl AnimSets {
    /// `AnimSet::Load(false)`: `builtin` the engine's type names, `motion` motion.rdr, `animset`
    /// animset.rdr; then the scripts' states as the two archives' Register marks them (the common
    /// archive's index 1 at the load, the map's 2 after).
    pub fn read(builtin: &[Vec<u8>], motion_rdr: &Value, animset: &Value, motion: &Motion) -> Option<AnimSets> {
        let mut types: HashMap<Vec<u8>, i32> = HashMap::new();
        for (i, n) in builtin.iter().enumerate() {
            types.insert(n.clone(), i as i32);
        }
        let mut ntypes = BUILTIN_TYPES as i32;
        let mut kinds: HashMap<Vec<u8>, i32> = HashMap::new();
        kinds.insert(b"default".to_vec(), 0);
        let mut nkinds = 1;
        let mut a = AnimSets::default();
        let anims = rdr::findtag(motion_rdr, b"animations")?.value()?;
        for (j, an) in anims.items().iter().enumerate() {
            let name = rdr::find_string(an, b"anim_name").flatten()?;
            a.anims.insert(name.to_vec(), j as i32);
        }
        for item in animset.items() {
            let Some(nm) = rdr::findtag(item, b"anim_set_name").and_then(|f| f.value()) else { continue };
            let mut set = Set {
                name: s(nm.item(0))?.to_vec(),
                ..Default::default()
            };
            if let Some(inc) = rdr::findtag(item, b"include").and_then(|f| f.value())
                && inc.is_array()
            {
                set.included = inc.items().iter().filter_map(|v| v.string().map(|x| x.to_vec())).collect();
            }
            if let Some(list) = rdr::findtag(item, b"anim_set_anims").and_then(|f| f.value()) {
                set.types.resize(list.count().max(set.types.len()), None);
                for it in list.items() {
                    let mut anim = -1i32;
                    let tname = s(it.item(1).and_then(|v| v.item(0)))?;
                    let ty = match types.get(tname) {
                        Some(&t) => t,
                        None => {
                            types.insert(tname.to_vec(), ntypes);
                            ntypes += 1;
                            ntypes - 1
                        }
                    } as usize;
                    // the map's operator[]: a missing name is 0, which counts as none
                    let id_of = |a: &AnimSets, n: &[u8]| a.anims.get(n).copied().unwrap_or(0);
                    let new_rec = |set: &mut Set, a: &mut AnimSets, anim: i32| {
                        while ty >= set.types.len() {
                            set.types.push(None);
                        }
                        a.recs.push(Rec {
                            id: anim,
                            base: ty as i32,
                            groups: None,
                            state: 0,
                            bit1: false,
                        });
                        set.types[ty] = Some(a.recs.len() - 1);
                    };
                    if let Some(t) = rdr::findtag(it, b"anim_name").and_then(|f| f.value()) {
                        let id = id_of(&a, s(t.item(0))?);
                        if id > 0 {
                            anim = id;
                        }
                        new_rec(&mut set, &mut a, anim);
                    }
                    if let Some(modes) = rdr::findtag(it, b"modes").and_then(|f| f.value()) {
                        new_rec(&mut set, &mut a, -1);
                        let r = set.types[ty].unwrap();
                        let n = modes.count();
                        let mut groups = vec![];
                        for m in modes.items() {
                            let kname = s(m.item(0))?;
                            let kind = match kinds.get(kname) {
                                Some(&k) => k,
                                None => {
                                    kinds.insert(kname.to_vec(), nkinds);
                                    nkinds += 1;
                                    nkinds - 1
                                }
                            };
                            let second = m.item(1)?;
                            if second.is_array() {
                                let mut g = Group {
                                    kind,
                                    anim: -1,
                                    ..Default::default()
                                };
                                for j in 1..m.count() {
                                    let p = m.item(j)?;
                                    let (Some(nm), Some(w)) = (s(p.item(0)), p.item(1)) else {
                                        g.unread = true;
                                        continue;
                                    };
                                    let id = id_of(&a, nm);
                                    if id > 0 {
                                        anim = id;
                                    }
                                    if a.recs[r].id < 0 {
                                        a.recs[r].id = anim;
                                    }
                                    g.pairs.push((anim, w.real()));
                                }
                                groups.push(g);
                            } else {
                                let id = id_of(&a, second.string()?);
                                if id > 0 {
                                    anim = id;
                                }
                                if a.recs[r].id < 0 {
                                    a.recs[r].id = anim;
                                }
                                if n == 1 {
                                    break;
                                }
                                groups.push(Group {
                                    kind,
                                    anim,
                                    ..Default::default()
                                });
                            }
                        }
                        let single = n == 1 && !modes.item(0).and_then(|m| m.item(1)).is_some_and(|v| v.is_array());
                        a.recs[r].groups = (!single).then_some(groups);
                    }
                }
            }
            a.sets.push(set);
        }
        // Register: each archive's commons in order, by their motion.rdr index (ReadMotionRdr's)
        for (state, arch) in [(1u32, Some(&motion.common)), (2, motion.map.as_ref())] {
            let Some(arch) = arch else { continue };
            for ci in 0..arch.commons.len() {
                let Some(id) = arch.by_rdr.iter().position(|b| *b == Some(ci)) else { continue };
                for r in a.recs.iter_mut() {
                    r.mark(state, id as i32);
                }
            }
        }
        // the includes resolved, in list order (each set's own records kept for DefineFPAnims, which
        // the game runs between Register and the includes: `define_fp_anims` resolves again)
        for set in a.sets.iter_mut() {
            set.own = set.types.clone();
        }
        for k in 0..a.sets.len() {
            a.resolve(k, 0);
        }
        a.type_names = types;
        a.kinds = kinds;
        Some(a)
    }

    /// Lane aistate3: `FindAnimKind(name)` (OVL2 0x5E4F20): a variant kind by name, -1 for none.
    pub fn find_kind(&self, name: &[u8]) -> i32 {
        self.kinds.get(name).copied().unwrap_or(-1)
    }

    /// `func_005E3940(set)`: each included set found by name and inherited.
    fn resolve(&mut self, k: usize, depth: usize) {
        if depth > 16 {
            return;
        }
        for name in self.sets[k].included.clone() {
            if let Some(b) = self.find(&name) {
                self.inherit(k, b, depth);
            }
        }
    }

    /// `AnimSet::Inherit(base)`: the base's includes first while this one is not ready, then
    /// each of its records with an anim at its type's place here.
    fn inherit(&mut self, k: usize, b: usize, depth: usize) {
        if k == b {
            return;
        }
        if !self.sets[k].ready {
            self.resolve(b, depth + 1);
        }
        let base = self.sets[b].types.clone();
        for (i, r) in base.iter().enumerate() {
            if let Some(r) = *r
                && self.recs[r].id > -1
            {
                while i >= self.sets[k].types.len() {
                    self.sets[k].types.push(None);
                }
                self.sets[k].types[i] = Some(r);
            }
        }
        // the other's anims by the item in hand copied over where set (each of the three)
        let groups: Vec<(i32, [i32; 3])> = self.sets[b].fp.iter().map(|(k, v)| (*k, *v)).collect();
        for (rifle, g) in groups {
            let e = self.sets[k].fp.entry(rifle).or_insert([-1; 3]);
            for j in 0..3 {
                if g[j] > -1 {
                    e[j] = g[j];
                }
            }
        }
        self.sets[k].ready = true;
    }

    /// `AnimSet::Find(name)`: the first set of the name.
    pub fn find(&self, name: &[u8]) -> Option<usize> {
        self.sets.iter().position(|s| s.name == name)
    }

    fn rec(&self, set: usize, ty: i32) -> Option<&Rec> {
        let r = (*self.sets.get(set)?.types.get(usize::try_from(ty).ok()?)?)?;
        self.recs.get(r)
    }

    /// `BaseAnim(type)`.
    pub fn base_anim(&self, set: usize, ty: i32) -> i32 {
        self.rec(set, ty).map_or(-1, |r| r.base)
    }

    /// `GetScript(type, kind)`: (the archive, 1 the common or 2 the map's, and the motion.rdr
    /// index), or `None` for no script; a weighted draw refused.
    pub fn get_script(&self, set: usize, ty: i32, kind: i32) -> Result<Option<(u32, usize)>, &'static str> {
        self.get_script_drawn(set, ty, kind, &mut || Err("a weighted variant (PickVariant draws with rand())"))
    }

    /// [`Self::get_script`] with PickVariant's `rand()` taken from `draw` (called only for a
    /// weighted group of the kind: one draw, as the game's).
    pub fn get_script_drawn(
        &self,
        set: usize,
        ty: i32,
        kind: i32,
        draw: &mut dyn FnMut() -> Result<i32, &'static str>,
    ) -> Result<Option<(u32, usize)>, &'static str> {
        let Some(r) = self.rec(set, ty) else { return Ok(None) };
        if let Some(gs) = &r.groups {
            // PickVariant(kind): -1 for no group of the kind (the record's own anim only without groups)
            let mut v = -1;
            for g in gs {
                if g.kind == kind {
                    v = Self::variant(g, draw)?;
                    break;
                }
            }
            if v >= 0 {
                // GetGroup(v): the group holding it
                let g = gs.iter().find(|g| g.anim == v || g.pairs.iter().any(|p| p.0 == v));
                if let Some(g) = g
                    && (g.state == 1 || g.state == 2)
                {
                    return Ok(Some((g.state, v as usize)));
                }
            }
        }
        if r.id >= 0 && (r.state == 1 || r.state == 2) {
            return Ok(Some((r.state, r.id as usize)));
        }
        Ok(None)
    }

    /// A kind's group's anim (CAnimTypeRec::PickVariant, OVL2 0x5E5970): the one anim of a group of
    /// fewer than two, else `r = (float)rand() * 4.656613e-10f` against the weights' running f32 sum
    /// -- the first pair with `r <= sum`, the last when the draw passes them all.
    fn variant(g: &Group, draw: &mut dyn FnMut() -> Result<i32, &'static str>) -> Result<i32, &'static str> {
        if g.unread {
            return Err("a variant group the loader read past an empty array for");
        }
        if g.pairs.len() < 2 {
            return Ok(if g.pairs.is_empty() { g.anim } else { g.pairs[0].0 });
        }
        let r = draw()? as f32 * 4.656613e-10f32;
        let mut sum = 0.0f32;
        for p in &g.pairs {
            sum += p.1;
            if r <= sum {
                return Ok(p.0);
            }
        }
        Ok(g.pairs[g.pairs.len() - 1].0)
    }

    /// The creation pose's script (func_0058C600 for a SEAL of anim sets `sets`): the first set
    /// found, Stand (type 1) for the rifle in hand, its base for the weapon (0), kind 0 -- the
    /// archive (0 common, 1 map) and the common's index there.
    pub fn creation_script(&self, sets: &[Vec<u8>], motion: &Motion) -> Result<(usize, usize), &'static str> {
        let set = self
            .find(sets.first().ok_or("a type with no anim set")?)
            .ok_or("an anim set animset.rdr lacks")?;
        // func_0058C820(seal, 1, rifle): BaseAnim(1) when it has one
        let b = self.base_anim(set, 1);
        let ty = if b >= 0 { b } else { 1 };
        let Some((st, id)) = self.get_script(set, ty, 0)? else {
            return Err("no Stand script (PushBlend refused)");
        };
        let arch = if st == 1 { Some(&motion.common) } else { motion.map.as_ref() };
        let common = arch.and_then(|a| *a.by_rdr.get(id)?).and_then(|c| arch?.commons.get(c));
        if common.is_some_and(|c| c.blend_overlay) {
            return Err("a blend overlay (AddBlendOverlay's path): not written");
        }
        // func_00588BC0: base = BaseAnim(type), again through the item
        let b0 = self.base_anim(set, 1);
        let b1 = self.base_anim(set, b0);
        let base = if b1 >= 0 { b1 } else { b0 };
        let Some((state, id)) = self.get_script(set, base, 0)? else { return Err("no base script (PushBlend refused)") };
        let arch = if state == 1 { Some(&motion.common) } else { motion.map.as_ref() };
        let c = arch.and_then(|a| *a.by_rdr.get(id)?).ok_or("a script its archive does not hold (m_byRdr null)")?;
        Ok(((state - 1) as usize, c))
    }
}

/// A move blend's slot (anim.cpp's `BLENDABLE_ANIM`): the type and its two speeds (motion.rdr's
/// transition speeds times ten).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlendableAnim {
    pub ty: i32,
    pub t0: f32,
    pub t1: f32,
}

/// `CBlendable`: four slots, the first unused one's type -1.
pub type Blendable = [BlendableAnim; 4];

/// A set's eight move blends in AnimSet's order: move, moveback, strafeL, strafeR, crouchmove,
/// crouchmoveback, crouchstrafeL, crouchstrafeR.
pub type MoveBlends = [Blendable; 8];

impl AnimSets {
    /// The sets' names, in list order.
    pub fn names(&self) -> Vec<&[u8]> {
        self.sets.iter().map(|s| s.name.as_slice()).collect()
    }

    /// A type's number by its name (`AnimTypes::*` statics are set by name at the load).
    pub fn type_named(&self, name: &[u8]) -> Option<i32> {
        self.type_names.get(name).copied()
    }

    /// A type's name by its number (the inverse of [`AnimSets::type_named`]; a trace's reading aid).
    pub fn type_name(&self, ty: i32) -> Option<&[u8]> {
        self.type_names.iter().find(|(_, v)| **v == ty).map(|(k, _)| k.as_slice())
    }

    /// Whether `GetScript(type, kind)` / `PickVariant` would draw among weighted variants (rand()).
    pub fn weighted(&self, set: usize, ty: i32, kind: i32) -> bool {
        let Some(r) = self.rec(set, ty) else { return false };
        let Some(gs) = &r.groups else { return false };
        gs.iter().find(|g| g.kind == kind).is_some_and(|g| !g.unread && g.pairs.len() >= 2)
    }

    /// `AnimId(type)`: the type's record's anim, -1 without one.
    pub fn anim_id(&self, set: usize, ty: i32) -> i32 {
        self.rec(set, ty).map_or(-1, |r| r.id)
    }

    /// `PickVariant(type, kind)`: the record's own anim with no groups, the kind's group's one anim,
    /// -1 for no group of the kind; a weighted draw refused.
    pub fn pick_variant(&self, set: usize, ty: i32, kind: i32) -> Result<i32, &'static str> {
        self.pick_variant_drawn(set, ty, kind, &mut || Err("a weighted variant (PickVariant draws with rand())"))
    }

    /// [`Self::pick_variant`] with the weighted draw's `rand()` taken from `draw`.
    pub fn pick_variant_drawn(
        &self,
        set: usize,
        ty: i32,
        kind: i32,
        draw: &mut dyn FnMut() -> Result<i32, &'static str>,
    ) -> Result<i32, &'static str> {
        let Some(r) = self.rec(set, ty) else { return Ok(-1) };
        let Some(gs) = &r.groups else { return Ok(r.id) };
        for g in gs {
            if g.kind == kind {
                return Self::variant(g, draw);
            }
        }
        Ok(-1)
    }

    /// The set's move blends as the load leaves them: for each script of the common archive
    /// motion.rdr gives transition speeds (`m_transitions`, ReadMotionRdr's order),
    /// `AnimSet::AddBlendable(index, A, B)` -- the first type whose record plays that anim, its
    /// speeds times ten put in the blend its type belongs to (`crouch_strafe_left` is the type of
    /// `AnimTypes::CrouchStrafeLeft`).
    pub fn move_blends(&self, set: usize, motion: &Motion, crouch_strafe_left: i32) -> MoveBlends {
        let none = BlendableAnim { ty: -1, t0: 0.0, t1: 0.0 };
        let mut mb: MoveBlends = [[none; 4]; 8];
        let Some(s) = self.sets.get(set) else { return mb };
        let arch = &motion.common;
        for (i, c) in arch.by_rdr.iter().enumerate() {
            let Some(c) = c.and_then(|c| arch.commons.get(c)) else { continue };
            let (a, b) = (c.tune.speed_a, c.tune.speed_b);
            if a == 0.0 && b == 0.0 {
                continue;
            }
            let Some(ty) = s.types.iter().position(|r| r.is_some_and(|r| self.recs[r].id as i16 == i as i16)) else {
                continue;
            };
            let ty = ty as i32;
            let (t0, t1) = (a * 10.0, b * 10.0);
            let k = match ty {
                2 | 3 | 4 => 0,
                5 | 6 => 1,
                13 | 15 | 67 => 2,
                12 | 14 | 66 => 3,
                20 => 4,
                24 => 5,
                22 | 23 => 7,
                _ if ty == crouch_strafe_left => 6,
                _ => continue,
            };
            for slot in mb[k].iter_mut() {
                if slot.ty == ty as i16 as i32 {
                    slot.t0 = t0;
                    slot.t1 = t1;
                    break;
                }
                if slot.ty == -1 {
                    *slot = BlendableAnim { ty, t0, t1 };
                    break;
                }
            }
        }
        mb
    }
}

/// `data_00661060`: the engine's anim type names (r0001 OVL2: a table of 137 string pointers).
pub const TYPE_NAMES: u32 = 0x0066_1060;

/// The built-in type names out of the engine's image (`at(address, len)` reads it).
pub fn builtin_names(at: &dyn Fn(u32, usize) -> Option<Vec<u8>>) -> Option<Vec<Vec<u8>>> {
    (0..BUILTIN_TYPES as u32)
        .map(|i| {
            let p = u32::from_le_bytes(at(TYPE_NAMES + 4 * i, 4)?.try_into().ok()?);
            let b = at(p, 64)?;
            Some(b[..b.iter().position(|&c| c == 0)?].to_vec())
        })
        .collect()
}

/// `InitializeAnimNames` (r0001 OVL2 0x5E1DF0): the `AnimTypes` statics set by name, each a
/// `LookupAnimType(name)` stored to an OVL1 short.
pub const INIT_ANIM_NAMES: u32 = 0x005E_1DF0;

/// The statics `InitializeAnimNames` sets, (OVL1 address, name), read off its code: each
/// `lui a0,hi; jal LookupAnimType; addiu a0,a0,lo` then `lui at,hi; sh v0,lo(at)` -- the strings
/// read through `at`. `None` if the code is not of that shape (a decoder that cannot fail lies).
pub fn anim_type_vars(at: &dyn Fn(u32, usize) -> Option<Vec<u8>>) -> Option<Vec<(u32, Vec<u8>)>> {
    let mut out = vec![];
    let mut hi = [0u32; 32];
    let mut name: Option<u32> = None;
    let mut pc = INIT_ANIM_NAMES;
    for _ in 0..4096 {
        let w = u32::from_le_bytes(at(pc, 4)?.try_into().ok()?);
        pc += 4;
        let op = w >> 26;
        let rs = ((w >> 21) & 31) as usize;
        let rt = ((w >> 16) & 31) as usize;
        let imm = (w & 0xFFFF) as i16 as i32;
        match op {
            0x0F => hi[rt] = (w & 0xFFFF) << 16,
            0x09 if rt == 4 && rs == 4 => name = Some(hi[4].wrapping_add(imm as u32)),
            0x29 if rt == 2 => {
                let var = hi[rs].wrapping_add(imm as u32);
                let p = name.take()?;
                let b = at(p, 64)?;
                out.push((var, b[..b.iter().position(|&c| c == 0)?].to_vec()));
            }
            0x03 | 0x2B => {}
            0x23 | 0x37 | 0x3F if rs == 29 => {}
            0x09 if rs == 29 => {}
            0 if w == 0x03E0_0008 => return (!out.is_empty()).then_some(out),
            0 if w & 0x3F == 0x25 || w == 0 => {}
            _ => return None,
        }
    }
    None
}

impl AnimSets {
    /// `AnimSet::DefineFPAnims` over every set (the game's order: after Register, before the
    /// includes -- so the includes are resolved again here, now carrying the variants), with the
    /// `AnimTypes` statics by OVL1 address (`vars`, [`anim_type_vars`], each looked up by name).
    /// Err when a static the definitions name is not among `vars`.
    pub fn define_fp_anims(&mut self, vars: &[(u32, Vec<u8>)]) -> Result<(), &'static str> {
        let v = |a: u32| -> Result<i32, &'static str> {
            let (_, n) = vars.iter().find(|x| x.0 == a).ok_or("an AnimTypes static InitializeAnimNames does not set")?;
            Ok(self.type_names.get(n).copied().unwrap_or(-1))
        };
        // (DefineFPAnims' three lists; an address is an AnimTypes static, else the type itself)
        enum T {
            N(i32),
            V(u32),
        }
        use T::*;
        let pistol: &[(T, T)] = &[
            (N(1), N(83)), (N(18), N(84)), (N(26), N(85)), (N(34), N(86)), (N(45), N(87)), (N(39), N(115)),
            (N(2), N(88)), (N(3), N(89)), (N(4), N(90)), (N(5), N(91)), (N(6), N(92)), (N(7), N(93)),
            (N(12), N(94)), (N(13), N(95)), (N(14), N(94)), (N(15), N(95)), (N(16), N(98)), (N(17), N(99)),
            (N(19), N(100)), (N(20), N(101)), (N(21), N(102)), (N(22), N(103)), (N(23), N(103)),
            (V(0x3DECB0), V(0x3DECB8)), (N(24), N(104)), (N(27), N(105)), (N(29), N(106)), (N(30), N(107)),
            (N(31), N(108)), (N(32), N(109)), (V(0x3DEB00), V(0x3DEB10)), (V(0x3DEB08), V(0x3DEB18)),
            (V(0x3DEB20), V(0x3DEB28)), (V(0x3DEB30), V(0x3DEB38)), (N(33), N(110)), (N(35), N(111)),
            (N(36), N(112)), (N(37), N(113)), (N(38), N(114)), (N(40), N(116)), (N(41), N(117)),
            (N(42), N(118)), (N(43), N(119)), (N(44), N(120)), (N(46), N(121)), (N(47), N(122)),
            (N(48), N(123)), (N(49), N(124)), (N(56), N(126)), (N(57), N(127)), (N(58), N(128)),
            (N(59), N(129)), (N(61), N(130)), (N(62), N(131)), (N(63), N(132)), (N(64), N(133)),
            (N(65), N(134)), (N(66), N(135)), (N(67), N(136)), (V(0x3DEBC8), V(0x3DEBD0)),
            (V(0x3DEBB8), V(0x3DEBC0)), (V(0x3DEBA8), V(0x3DEBB0)), (V(0x3DEBE8), V(0x3DEBF0)),
            (V(0x3DEBB8), V(0x3DEBC0)), (V(0x3DEBD8), V(0x3DEBE0)), (V(0x3DEC18), V(0x3DEC20)),
            (V(0x3DEC28), V(0x3DEC30)), (V(0x3DEC38), V(0x3DEC40)), (V(0x3DEC48), V(0x3DEC50)),
            (V(0x3DEC58), V(0x3DEC60)), (V(0x3DECF0), V(0x3DECF8)), (V(0x3DED00), V(0x3DED08)),
            (V(0x3DED10), V(0x3DED18)), (V(0x3DED20), V(0x3DED28)), (V(0x3DED30), V(0x3DED38)),
            (V(0x3DED40), V(0x3DED48)), (V(0x3DED50), V(0x3DED58)), (V(0x3DED60), V(0x3DED68)),
            (V(0x3DED70), V(0x3DED78)), (V(0x3DED80), V(0x3DED88)), (V(0x3DED90), V(0x3DED98)),
            (V(0x3DEDA0), V(0x3DEDA8)), (V(0x3DEE08), V(0x3DEE10)), (V(0x3DEE20), V(0x3DEE28)),
            (V(0x3DEB48), V(0x3DEB50)), (V(0x3DEB60), V(0x3DEB58)), (V(0x3DEB80), V(0x3DEB78)),
            (V(0x3DEB90), V(0x3DEB88)), (V(0x3DEBA0), V(0x3DEB98)), (V(0x3DECC0), V(0x3DECC8)),
            (V(0x3DECD0), V(0x3DECD8)), (V(0x3DECE0), V(0x3DECE8)), (V(0x3DEC80), V(0x3DEC88)),
            (V(0x3DEC90), V(0x3DEC98)), (V(0x3DECA0), V(0x3DECA8)), (V(0x3DEE68), V(0x3DEE70)),
            (V(0x3DEE88), V(0x3DEE90)), (V(0x3DEEA0), V(0x3DEEA8)), (V(0x3DEEB8), V(0x3DEEC0)),
            (V(0x3DEF10), V(0x3DEF18)), (V(0x3DEF20), V(0x3DEF28)), (V(0x3DEF30), V(0x3DEF38)),
        ];
        let rifle_fp: &[(T, T)] = &[
            (N(1), V(0x3DEA10)), (N(18), V(0x3DEA18)), (N(26), V(0x3DEA20)), (N(2), V(0x3DEA30)),
            (N(3), V(0x3DEA38)), (N(4), V(0x3DEA40)), (N(5), V(0x3DEA48)), (N(6), V(0x3DEA50)),
            (N(16), V(0x3DEA60)), (N(20), V(0x3DEA28)), (N(24), V(0x3DEA58)), (N(21), V(0x3DEAC8)),
        ];
        let pistol_fp: &[(T, T)] = &[
            (N(1), V(0x3DEA68)), (N(18), V(0x3DEA70)), (N(26), V(0x3DEA78)), (N(2), V(0x3DEA88)),
            (N(3), V(0x3DEA90)), (N(4), V(0x3DEA98)), (N(5), V(0x3DEAA0)), (N(6), V(0x3DEAA8)),
            (N(16), V(0x3DEAB8)), (N(20), V(0x3DEA80)), (N(24), V(0x3DEAB0)), (N(21), V(0x3DEAD0)),
            (N(12), N(94)), (N(13), N(95)), (N(14), N(94)), (N(15), N(95)), (N(66), N(135)), (N(67), N(136)),
        ];
        let bit1: &[T] = &[
            N(1), N(18), N(26), N(34), N(16), N(45), N(39), N(33), N(35), V(0x3DEB60), V(0x3DEB80),
            V(0x3DEB90), V(0x3DEBA0), V(0x3DEE08), V(0x3DEE20), V(0x3DEE48), V(0x3DEE68), V(0x3DEE88),
            V(0x3DEEA0), V(0x3DEEB8), V(0x3DEB20), V(0x3DEB30), V(0x3DEF40), V(0x3DEF50), V(0x3DEF60),
            V(0x3DEF10), V(0x3DEF20), V(0x3DEF30),
        ];
        let ty = |t: &T| -> Result<i32, &'static str> {
            match *t {
                N(n) => Ok(n),
                V(a) => v(a),
            }
        };
        let lists: Vec<Vec<(i32, i32)>> = [pistol, rifle_fp, pistol_fp]
            .iter()
            .map(|l| l.iter().map(|(a, b)| Ok((ty(a)?, ty(b)?))).collect::<Result<Vec<_>, _>>())
            .collect::<Result<_, _>>()?;
        let bits: Vec<i32> = bit1.iter().map(ty).collect::<Result<_, _>>()?;
        // (CAnimsByFP holds MAX_TYPES groups: a type out of range is ignored by its accessors)
        for k in 0..self.sets.len() {
            let own = self.sets[k].own.clone();
            let id = |t: i32| -> i32 {
                usize::try_from(t).ok().and_then(|t| *own.get(t)?).map_or(-1, |r| self.recs[r].id)
            };
            let mut fp: HashMap<i32, [i32; 3]> = HashMap::new();
            let mut bases = vec![];
            for (j, l) in lists.iter().enumerate() {
                for &(rifle, var) in l {
                    if id(rifle) > -1 && id(var) > -1 {
                        fp.entry(rifle).or_insert([-1; 3])[j] = var;
                        bases.push((var, rifle));
                    }
                }
            }
            for (var, rifle) in bases {
                if let Some(r) = own[var as usize] {
                    self.recs[r].base = rifle;
                }
            }
            for &t in &bits {
                if let Some(r) = usize::try_from(t).ok().and_then(|t| *own.get(t)?) {
                    self.recs[r].bit1 = true;
                }
            }
            self.sets[k].fp = fp;
        }
        for set in self.sets.iter_mut() {
            set.types = set.own.clone();
            set.ready = false;
        }
        for k in 0..self.sets.len() {
            self.resolve(k, 0);
        }
        self.fp_defined = true;
        Ok(())
    }

    fn fp(&self, set: usize, ty: i32, j: usize) -> Result<i32, &'static str> {
        if !self.fp_defined {
            return Err("the anim sets' item variants (DefineFPAnims: AnimSets::define_fp_anims) not defined");
        }
        // (CAnimsByFP::MAX_TYPES bounds the groups: a group never set reads -1)
        Ok(self.sets.get(set).and_then(|s| s.fp.get(&ty)).map_or(-1, |g| g[j]))
    }

    /// `CAnimsByFP::PistolAnim(type)`.
    pub fn pistol_anim(&self, set: usize, ty: i32) -> Result<i32, &'static str> {
        self.fp(set, ty, 0)
    }

    /// `CAnimsByFP::RifleFPAnim(type)`.
    pub fn rifle_fp_anim(&self, set: usize, ty: i32) -> Result<i32, &'static str> {
        self.fp(set, ty, 1)
    }

    /// `CAnimsByFP::PistolFPAnim(type)`.
    pub fn pistol_fp_anim(&self, set: usize, ty: i32) -> Result<i32, &'static str> {
        self.fp(set, ty, 2)
    }

    /// `AnimSet::TypeBit1(type)`.
    pub fn type_bit1(&self, set: usize, ty: i32) -> Result<bool, &'static str> {
        if !self.fp_defined {
            return Err("the anim sets' item variants (DefineFPAnims: AnimSets::define_fp_anims) not defined");
        }
        Ok(self.rec(set, ty).is_some_and(|r| r.bit1))
    }
}

impl AnimSets {
    /// motion.rdr and animset.rdr read through the reader archives, then [`AnimSets::read`].
    pub fn load(files: &mut crate::files::Files, builtin: &[Vec<u8>], motion: &Motion) -> Option<AnimSets> {
        let m = crate::chars::read_rdr(files, b"motion.rdr")?;
        let a = crate::chars::read_rdr(files, b"animset.rdr")?;
        AnimSets::read(builtin, &m, &a, motion)
    }
}

impl crate::chars::Seal {
    /// The creation pose drawn as a tick draws it: the bind's script at frame 0 again, the parts
    /// placed on their nodes (OrientParts), the root's x and z zeroed (`root_xz`, Tick_0). `None`
    /// when the bind is not known.
    pub fn orient_bind(&mut self, motion: &Motion, root_xz: bool) -> Option<()> {
        let (a, c) = self.bind.clone()?.ok()?;
        let common = if a == 0 { &motion.common.commons[c] } else { &motion.map.as_ref()?.commons[c] };
        self.pose_at(common, 0, 0.0, true, root_xz)?;
        Some(())
    }
}
