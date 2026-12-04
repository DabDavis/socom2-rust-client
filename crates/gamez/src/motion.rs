//! The motion scripts and a SEAL posed by one: `zbody/bone_init.cpp` (zBoneLoad, zBoneLoadMap),
//! `bone_archive.cpp` (CScriptArchive::LoadAll, ReadMotionRdr), `si_script.cpp` (CZSIScript::
//! CreateAndReadIt / ReadLIP), `si_object.cpp` (CZSIObject's LIP read and its frame readers),
//! `body.cpp` (CBody::BodyAddAnim's object slots, ACTIVE_ANIM::SetFrac, CZBodyPart::Orient) and
//! `zseal/seal_anim.cpp`'s blender (func_00577DF0: AnimPush, AnimPop) -- oracle op 26.

use crate::chars::{BODY_OBJECTS, BodyIds, Part, Seal};
use crate::files::Files;
use crate::rdr::{self, Value};
use crate::zar::Zar;

/// One object's track (CZSIObject over its LIP block).
#[derive(Clone, Debug, Default)]
pub struct Object {
    pub name: Vec<u8>,
    pub const_pos: bool,
    pub const_rot: bool,
    /// Three 8.8 shorts a frame (one when constant).
    pub pos: Vec<i16>,
    /// Four 1.15 shorts a frame (one when constant).
    pub rot: Vec<i16>,
    pub in_use: bool,
    pub body_part_id: u8,
}

/// A script's shared data (CZSIScriptCommon): what the pose reads.
#[derive(Clone, Debug, Default)]
pub struct Common {
    pub name: Vec<u8>,
    /// `m_nFrames` (ten bits).
    pub frames: u32,
    pub looped: bool,
    pub objects: Vec<Object>,
    /// `m_objects_for_body`: the object each body slot plays, once the first body added it.
    pub for_body: Vec<Option<usize>>,
    /// `m_nBodyObjects`: the slots the pose takes positions from (`siNumBodyObjects` until a
    /// body adds it, then lowered by each extra object).
    pub body_objects: u32,
    pub ready: bool,
    /// motion.rdr's `BlendOverlay` (`SetBlendOverlay`: PushBlend's overlay path).
    pub blend_overlay: bool,
    /// `m_10`: the LIP header's time, then ReadMotionRdr's (a looped script's divided by its
    /// `playback` unless `max_velocity` is negative, which sets it to `playback`; any other script
    /// takes `playback`, 0 without the tag).
    pub time: f32,
    /// `m_4a_7`: motion.rdr has no `NoTurn` (CanTurn).
    pub turn: bool,
    /// `m_4a_3`: motion.rdr has no `NoPitchtwist` (CanPitch: the spine bent toward the aim);
    /// SetDefaults' false for a script motion.rdr does not name.
    pub pitchtwist: bool,
    /// `m_4a_5`: motion.rdr has no `NoHeadlooks` (CanHeadLook); SetDefaults' false for a script motion.rdr
    /// does not name (lane pworld4).
    pub headlooks: bool,
    /// `m_root`: the object named skel_root (GetVelocity's), if any.
    pub root: Option<usize>,
    /// What the blend machine reads besides (lane S4): ReadMotionRdr's rates and times.
    pub tune: Tuning,
}

/// A script's motion.rdr tuning (bone_archive.cpp's ReadMotionRdr, si_script.cpp's CalcDistance and
/// CalcRate) -- what the body's blends read: `m_14` (SetPlayback's rate), `m_18`, `m_1c`, `m_20`
/// (the blend-in time PushBlend and PopBlend set the interpolation to), `m_30` (NoInterrupt:
/// CanInterrupt's cut-in point), the flags and the transition speeds (AnimSet::AddBlendable's).
/// A script motion.rdr does not name keeps SetDefaults' (`rdr_id` -1).
#[derive(Clone, Debug)]
pub struct Tuning {
    /// `m_id`: the script's index in motion.rdr's animations.
    pub rdr_id: i32,
    pub rate: f32,
    pub dist: f32,
    pub scale: f32,
    pub blend_time: f32,
    pub no_interrupt: f32,
    /// `m_2c`: motion.rdr's `NoFire` (CanFire's fire point: its value, 1 bare, 0 absent; -1 a
    /// script motion.rdr does not name).
    pub no_fire: f32,
    pub flag7: bool,
    pub vertical: bool,
    pub speed_a: f32,
    pub speed_b: f32,
    /// Any `zanim_callback` (`GetCallbackIndex(0) > 0`: PushBlend's and SetBlendAnims' flag 1).
    pub callbacks: bool,
    /// `m_4a_4`: motion.rdr's `UseVelY` (ComputeNextPosition keeps the velocity's y).
    pub use_vel_y: bool,
    /// A tag this tuning reads was the animation's last item (the game reads past the array).
    pub past_end: bool,
    /// `m_4a_0`: motion.rdr's `Lateral` (CSealAnim::AnimBlend combines the lateral anims first).
    pub lateral: bool,
    /// `m_24`, `m_28`: motion.rdr's `Normalize` marks (func_00548090's span of the root's tilt onto
    /// the ground): its two items (the second 1 when alone), 0 and 0 for an empty tag, 1 and 1 without
    /// it, SetDefaults' -1 and -1 for a script motion.rdr does not name; `None` when the tag is the
    /// animation's last item (the game reads the packed slot past it).
    pub normalize: Option<(f32, f32)>,
    /// `m_34`: motion.rdr's `DropWeapon` (its first item; 1 without it or empty), SetDefaults' -1 for a
    /// script motion.rdr does not name -- the death's callback time (func_005A2490's HangDeathCallback:
    /// hung below 1, the kit dropped there).
    pub drop_weapon: f32,
    /// (lane n37) The archive callbacks (`m_callbacks.AddCallback`, the script's `SetCallbackIndex`): each
    /// `zanim_callback`'s ZAnim name and fraction (a `time` past 1 divided by `LoopTime()`), at most the four
    /// `GetCallbackIndex` reads. CZBodyAnimBlend::CallbackTick starts each when its fraction falls in a tick's step.
    pub zcallbacks: Vec<(Vec<u8>, f32)>,
}

impl Default for Tuning {
    fn default() -> Tuning {
        Tuning {
            rdr_id: -1,
            rate: 1.0,
            dist: -1.0,
            scale: 1.0,
            blend_time: -1.0,
            no_interrupt: -1.0,
            no_fire: -1.0,
            flag7: false,
            vertical: false,
            speed_a: 0.0,
            speed_b: 0.0,
            callbacks: false,
            use_vel_y: false,
            past_end: false,
            lateral: false,
            normalize: Some((-1.0, -1.0)),
            drop_weapon: -1.0,
            zcallbacks: Vec::new(),
        }
    }
}

impl Common {
    /// `TrueLoopTime`: all of a looped script, else up to its last frame.
    pub fn true_loop_time(&self) -> f32 {
        if self.looped {
            1.0
        } else if self.frames > 1 {
            let n = self.frames as f32;
            (n - 1.0) / n
        } else {
            1.0
        }
    }
    /// `LoopTime`: `m_10 * TrueLoopTime()`.
    pub fn loop_time(&self) -> f32 {
        self.time * self.true_loop_time()
    }
    /// `DistanceScale`.
    pub fn distance_scale(&self) -> f32 {
        if self.looped {
            if self.tune.flag7 { 1.0 } else { 100.0 }
        } else {
            1.0
        }
    }
}

/// An archive of scripts (CScriptArchive): its commons as read, motion.rdr's order.
#[derive(Clone, Debug, Default)]
pub struct Archive {
    pub commons: Vec<Common>,
    pub by_rdr: Vec<Option<usize>>,
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn shorts(b: &[u8], at: usize, n: usize) -> Option<Vec<i16>> {
    let s = b.get(at..at + 2 * n)?;
    Some(s.chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect())
}

impl Archive {
    /// `CScriptArchive::FindCommon`.
    pub fn find(&self, name: &[u8]) -> Option<usize> {
        self.commons.iter().position(|c| c.name == name)
    }

    /// zBoneLoad's / zBoneLoadMap's read: every key of the ZAR's root through CreateAndReadIt
    /// (the common of the key's name shared or made, the LIP block read over it), then
    /// ReadMotionRdr's settings. `None` where the block does not hold what ReadLIP reads.
    pub fn read(file: &[u8], motion: Option<&Value>) -> Option<Archive> {
        let z = Zar::open(file, 0, 1)?;
        let mut a = Archive::default();
        for k in &z.root.children {
            let Some(name) = &k.name else { continue };
            let data = z.fetch(k)?;
            let at = match a.find(name) {
                Some(i) => i,
                None => {
                    a.commons.push(Common {
                        name: name.clone(),
                        body_objects: BODY_OBJECTS,
                        ..Default::default()
                    });
                    a.commons.len() - 1
                }
            };
            let c = &mut a.commons[at];
            c.frames = u32_at(data, 8)? & 0x3FF;
            c.time = f32::from_bits(u32_at(data, 4)?);
            let n = u32_at(data, 12)? as usize & 0xFF;
            let mut names = u32_at(data, 0x18)? as usize;
            let mut track = u32_at(data, 0x1C)? as usize;
            c.objects.clear();
            for _ in 0..n {
                let end = data.get(names..)?.iter().position(|&b| b == 0)?;
                let oname = data[names..names + end].to_vec();
                let len = end + 1;
                let pad = (len + 4) & 3;
                names += len + if pad != 0 { 4 - pad } else { 0 };
                let flags = u32_at(data, track)?;
                let (cp, cr) = (flags & 0x20 != 0, flags & 0x10 != 0);
                let mut t = track + 4;
                let np = if cp { 1 } else { c.frames as usize + 1 };
                let pos = shorts(data, t, 3 * np)?;
                t += 6 * np;
                // the rotations from the next word boundary (the block is quadword aligned)
                if t & 3 != 0 {
                    t += 4 - (t & 3);
                }
                let nr = if cr { 1 } else { c.frames as usize + 1 };
                let rot = shorts(data, t, 4 * nr)?;
                t += 8 * nr;
                track = t;
                c.objects.push(Object {
                    name: oname,
                    const_pos: cp,
                    const_rot: cr,
                    pos,
                    rot,
                    in_use: false,
                    body_part_id: 255,
                });
            }
            c.root = c.objects.iter().position(|o| o.name == b"skel_root");
        }
        if let Some(m) = motion
            && let Some(anims) = rdr::findtag(m, b"animations").and_then(|f| f.value())
        {
            for anim in anims.items() {
                let name = rdr::find_string(anim, b"anim_name").flatten().unwrap_or_default();
                match a.find(name) {
                    None => a.by_rdr.push(None),
                    Some(i) => {
                        a.by_rdr.push(Some(i));
                        a.commons[i].looped = rdr::find_bool(anim, b"looped").unwrap_or(false);
                        a.commons[i].blend_overlay = rdr::findtag(anim, b"BlendOverlay").is_some();
                        let real = |t: &[u8]| {
                            let mut v = [0.0f32];
                            rdr::find_real(anim, t, &mut v);
                            v[0]
                        };
                        let (maxv, playback) = (real(b"max_velocity"), real(b"playback"));
                        let c = &mut a.commons[i];
                        c.time = if c.looped && !(maxv < 0.0) { c.time / playback } else { playback };
                        c.turn = rdr::findtag(anim, b"NoTurn").is_none();
                        c.pitchtwist = rdr::findtag(anim, b"NoPitchtwist").is_none();
                        c.headlooks = rdr::findtag(anim, b"NoHeadlooks").is_none();
                        c.tune = tuning(anim, c, a.by_rdr.len() as i32 - 1, maxv, &real);
                    }
                }
            }
        }
        Some(a)
    }
}

/// The two archives a world's SEALs pose from, as zBoneLoad and LoadWorld's zBoneLoadMap read
/// them, with motion.rdr (read once by CMission::Init, kept for the map's).
#[derive(Clone, Debug, Default)]
pub struct Motion {
    pub common: Archive,
    pub map: Option<Archive>,
}

impl Motion {
    /// `run/motion_p.zar` (else `run/motion.zar`), and the map's `run/<mp|sp>/<db>/motion_s.zar`
    /// through the mounted package.
    pub fn load(files: &mut Files, db: &str) -> Option<Motion> {
        let rdr = crate::chars::read_rdr(files, b"motion.rdr");
        let file = files.open("run/motion_p.zar").or_else(|| files.open("run/motion.zar"))?;
        let common = Archive::read(&file, rdr.as_ref())?;
        let dir = if db.starts_with("mp") { "mp/" } else { "sp/" };
        let map = files
            .open(&format!("run/{dir}{db}/motion_s.zar"))
            .and_then(|f| Archive::read(&f, rdr.as_ref()))
            .filter(|a| !a.commons.is_empty());
        Some(Motion { common, map })
    }

    /// The archive (0 the common, 1 the map's) and the common of a name, as op 26 looks it up.
    pub fn find(&self, name: &[u8]) -> Option<(usize, usize)> {
        if let Some(i) = self.common.find(name) {
            return Some((0, i));
        }
        self.map.as_ref()?.find(name).map(|i| (1, i))
    }

    fn archive_mut(&mut self, a: usize) -> &mut Archive {
        if a == 0 { &mut self.common } else { self.map.as_mut().unwrap() }
    }

    /// `func_0058C600`'s first half, as the SEAL's constructor runs it: every script of both
    /// archives (motion.rdr's order, from the second) added to the body -- `CBody::BodyAddAnim`:
    /// the first body to add a script fixes its slots, each part's object found by its node's
    /// name, every unused object but "do_not_use" given an id (and a slot from the top down when
    /// the id is past the parts').
    pub fn add_body(&mut self, tree: &crate::node::Node, parts: &[Option<Part>], ids: &mut BodyIds) {
        let named: Vec<(i32, Vec<u8>)> = parts
            .iter()
            .flatten()
            .map(|p| (p.id, part_node_name(tree, p).unwrap_or_default()))
            .collect();
        self.add_body_named(&named, ids);
    }

    /// [`Motion::add_body`] over the body's parts in slot order as (id, its node's name) -- a body
    /// known by its parts' names alone (the sim's record of the player SEAL).
    pub fn add_body_named(&mut self, parts: &[(i32, Vec<u8>)], ids: &mut BodyIds) {
        for a in 0..2 {
            if a == 1 && self.map.is_none() {
                continue;
            }
            let by = self.archive_mut(a).by_rdr.clone();
            for (index, c) in by.iter().enumerate() {
                if index == 0 {
                    continue;
                }
                let Some(ci) = *c else { continue };
                let c = &mut self.archive_mut(a).commons[ci];
                if c.ready {
                    continue;
                }
                c.for_body = vec![None; BODY_OBJECTS as usize];
                for (id, name) in parts.iter() {
                    let slot = *id as usize;
                    if slot < c.for_body.len() && c.for_body[slot].is_some() {
                        continue;
                    }
                    if let Some(o) = c.objects.iter().position(|o| o.name.eq_ignore_ascii_case(name)) {
                        c.objects[o].in_use = true;
                        c.objects[o].body_part_id = *id as u8;
                        if slot < c.for_body.len() {
                            c.for_body[slot] = Some(o);
                        }
                    }
                }
                c.body_objects = BODY_OBJECTS - 4;
                for o in 0..c.objects.len() {
                    if !c.objects[o].in_use && c.objects[o].name != b"do_not_use" {
                        let id = ids.part(&c.objects[o].name) as u32;
                        if id >= BODY_OBJECTS {
                            c.objects[o].body_part_id = id as u8;
                            c.body_objects -= 1;
                            c.for_body[c.body_objects as usize] = Some(o);
                        }
                    }
                }
                c.ready = true;
            }
        }
    }
}

/// (Lane pworld3: a part filed with no node in the tree -- AddWeapon's rifle and pistol, the "weapon" -- had its
/// own new node, named as the part, when BodyAddAnim read it: that name.)
fn part_node_name(tree: &crate::node::Node, p: &Part) -> Option<Vec<u8>> {
    if p.node.is_none() {
        return p.name.clone();
    }
    let mut n = tree;
    for &i in p.node.as_ref()? {
        n = &n.children[i];
    }
    Some(n.name.clone())
}

/// `ACTIVE_ANIM::SetFrac(t)`: (frame, the fraction past it).
pub fn set_frac(c: &Common, mut t: f32) -> (i32, f32) {
    while t > 1.0 {
        t -= 1.0;
    }
    while t < 0.0 {
        t += 1.0;
    }
    let n = c.frames as i32;
    let mut ffrac = t * n as f32;
    let f = ffrac.floor();
    let mut frame = f as i32;
    ffrac -= f;
    if !c.looped && frame + 1 >= n {
        frame = n - 1;
        ffrac = 0.0;
    }
    (frame, ffrac)
}

/// vitof15 of four shorts.
fn rot_of(r: &[i16]) -> [f32; 4] {
    std::array::from_fn(|k| r[k] as f32 * (1.0 / 32768.0))
}

/// vitof0 of three shorts, times 1/256.
fn pos_of(p: &[i16]) -> [f32; 3] {
    std::array::from_fn(|k| p[k] as f32 * 0.00390625)
}

/// `CQuat::Normalize`: scaled by 1 / sqrt(w*w + xyz.xyz).
fn quat_normalize(q: &mut [f32; 4]) {
    let ww = q[3];
    let dot = (q[0] * q[0] + q[1] * q[1]) + q[2] * q[2];
    let s = 1.0f32 / (ww * ww + dot).sqrt();
    for v in q.iter_mut() {
        *v *= s;
    }
}

/// `CQuat::Slerp(this a, b, t)`.
pub fn slerp(a: &[f32; 4], b: &[f32; 4], t: f32) -> [f32; 4] {
    if t <= 0.0 {
        return *a;
    }
    if t >= 1.0 {
        return *b;
    }
    let bw = b[3];
    let mut cosom = bw * a[3] + ((a[0] * b[0] + a[1] * b[1]) + a[2] * b[2]);
    let to = if cosom < 0.0 {
        cosom = -cosom;
        [-b[0], -b[1], -b[2], -bw]
    } else {
        *b
    };
    if cosom > 0.95 {
        let (s0, s1) = (1.0f32 - t, t);
        let mut o: [f32; 4] = std::array::from_fn(|i| a[i] * s0 + to[i] * s1);
        quat_normalize(&mut o);
        o
    } else {
        let omega = cosom.acos();
        let sinom = 1.0f32 / omega.sin();
        let (s0, s1) = (sinom * ((1.0f32 - t) * omega).sin(), sinom * (t * omega).sin());
        std::array::from_fn(|i| a[i] * s0 + to[i] * s1)
    }
}

/// ReadMotionRdr's tuning of one animation (after its `m_10`), then CalcDistance and CalcRate.
fn tuning(anim: &Value, c: &Common, id: i32, maxv: f32, real: &dyn Fn(&[u8]) -> f32) -> Tuning {
    let mut t = Tuning { rdr_id: id, ..Default::default() };
    t.flag7 = maxv < 0.0;
    let maxv = if maxv < 0.0 { 0.0 } else { maxv };
    t.scale = if c.looped {
        let s = 10.0f32 * maxv / 100.0;
        if s == 0.0 { 1.0 } else { s }
    } else {
        1.0
    };
    t.speed_a = real(b"transition_speed_A");
    t.speed_b = real(b"transition_speed_B");
    t.callbacks = rdr::findtag(anim, b"zanim_callback").is_some();
    // zrdr_findtag then zrdr_nexttag: every tag in the depth-first walk, the value after it
    fn walk<'a>(v: &'a Value, out: &mut Vec<&'a Value>) {
        let items = v.items();
        for (i, it) in items.iter().enumerate() {
            if it.ty == rdr::ARRAY {
                walk(it, out);
            } else if it.string().is_some_and(|s| s.starts_with(b"zanim_callback"))
                && let Some(n) = items.get(i + 1)
            {
                out.push(n);
            }
        }
    }
    let mut cbs = Vec::new();
    if anim.ty == rdr::ARRAY {
        walk(anim, &mut cbs);
    }
    for cb in cbs {
        let name = rdr::find_string(cb, b"name").flatten().unwrap_or_default().to_vec();
        let mut tv = [0.0f32];
        rdr::find_real(cb, b"time", &mut tv);
        let mut tf = tv[0];
        if tf > 1.0 {
            tf /= c.loop_time();
        }
        if t.zcallbacks.len() < 4 {
            t.zcallbacks.push((name, tf));
        }
    }
    t.vertical = rdr::findtag(anim, b"VerticalMotion").is_some();
    t.use_vel_y = rdr::findtag(anim, b"UseVelY").is_some();
    t.lateral = rdr::findtag(anim, b"Lateral").is_some();
    t.normalize = match rdr::findtag(anim, b"Normalize") {
        None => Some((1.0, 1.0)),
        Some(rdr::Found::PastEnd) => None,
        Some(rdr::Found::Value(v)) => {
            let n = v.count();
            if n > 0 {
                let a = v.item(0).map_or(0.0, |x| x.real());
                let b = if n > 1 { v.item(1).map_or(0.0, |x| x.real()) } else { 1.0 };
                Some((a, b))
            } else {
                Some((0.0, 0.0))
            }
        }
    };
    // a tag's first item: (found, count > 0, Real of item 0)
    let mut past_end = false;
    let mut first = |tag: &[u8]| -> Option<Option<f32>> {
        match rdr::findtag(anim, tag)? {
            rdr::Found::PastEnd => {
                past_end = true;
                Some(None)
            }
            rdr::Found::Value(v) => Some(if v.count() > 0 { Some(v.item(0).map_or(0.0, |x| x.real())) } else { None }),
        }
    };
    t.no_fire = match first(b"NoFire") {
        Some(Some(r)) => r,
        Some(None) => 1.0,
        None => 0.0,
    };
    t.no_interrupt = match first(b"NoInterrupt") {
        Some(Some(r)) => r,
        Some(None) => 1.0,
        None => 0.0,
    };
    t.blend_time = match first(b"BlendTime") {
        Some(Some(r)) => r,
        _ => 0.4,
    };
    t.drop_weapon = match first(b"DropWeapon") {
        Some(Some(r)) => r,
        _ => 1.0,
    };
    t.past_end = past_end;
    // CalcDistance: the root's run from the first frame to the last
    t.dist = match c.root.and_then(|r| c.objects.get(r)) {
        Some(o) => {
            let at = |f: usize| -> Option<[f32; 3]> {
                let f = if o.const_pos { 0 } else { f };
                Some(pos_of(o.pos.get(3 * f..3 * f + 3)?))
            };
            match (at(0), at(c.frames.saturating_sub(1) as usize)) {
                (Some(p0), Some(p1)) => {
                    let mut d: [f32; 3] = std::array::from_fn(|k| p1[k] - p0[k]);
                    if c.looped && c.frames > 1 {
                        let n = c.frames as f32;
                        let k = n / (n - 1.0);
                        d = d.map(|v| v * k);
                    }
                    let len = (d[0] * d[0] + d[2] * d[2]).sqrt();
                    if t.vertical { d[1] } else { len }
                }
                _ => -1.0,
            }
        }
        None => 0.0,
    };
    // CalcRate
    t.rate = if !c.looped {
        1.0
    } else if !(t.dist <= 0.2) {
        if t.flag7 { c.time / t.dist } else { 100.0 * c.time / t.dist }
    } else {
        1.0
    };
    t
}

impl Object {
    /// `CZSIObject::GetVelRaw(script, f0, f1)`: the positions' difference over the script's frame
    /// time (`nFrames / m_10`); zero for a constant position, the pair moved back one when f1 runs
    /// off the last frame.
    pub fn vel_raw(&self, c: &Common, mut f0: i32, mut f1: i32) -> Option<[f32; 3]> {
        if self.const_pos {
            return Some([0.0; 3]);
        }
        if f1 as u32 == c.frames {
            if f0 > 0 {
                f0 -= 1;
            }
            f1 -= 1;
        }
        let at = |f: i32| -> Option<[f32; 3]> {
            let f = usize::try_from(f).ok()?;
            Some(pos_of(self.pos.get(3 * f..3 * f + 3)?))
        };
        let (p1, p0) = (at(f1)?, at(f0)?);
        let k = c.frames as f32 / c.time;
        Some(std::array::from_fn(|i| (p1[i] - p0[i]) * k))
    }

    /// `GetPosRaw`: both frames converted, interpolated by t (VU0's d = b - a, d *= t, d + a).
    pub fn pos_raw(&self, f0: i32, f1: i32, t: f32) -> Option<[f32; 3]> {
        if self.const_pos {
            return Some(pos_of(self.pos.get(0..3)?));
        }
        let a = pos_of(self.pos.get(3 * f0 as usize..3 * f0 as usize + 3)?);
        let b = pos_of(self.pos.get(3 * f1 as usize..3 * f1 as usize + 3)?);
        Some(std::array::from_fn(|k| (b[k] - a[k]) * t + a[k]))
    }
    /// `GetRotRaw`: the nearer frame close to either, else the two slerped.
    pub fn rot_raw(&self, f0: i32, f1: i32, t: f32) -> Option<[f32; 4]> {
        if !(0.01..=0.99).contains(&t) {
            return self.rot_fast(f0, f1, t);
        }
        let r = |f: i32| {
            let f = if self.const_rot { 0 } else { f as usize };
            self.rot.get(4 * f..4 * f + 4).map(rot_of)
        };
        Some(slerp(&r(f0)?, &r(f1)?, t))
    }
    /// `GetPosFast`: the nearer frame's.
    #[allow(dead_code)]
    pub fn pos_fast(&self, f0: i32, f1: i32, t: f32) -> Option<[f32; 3]> {
        let i = if self.const_pos {
            0
        } else if t < 0.5 {
            3 * f0 as usize
        } else {
            3 * f1 as usize
        };
        Some(pos_of(self.pos.get(i..i + 3)?))
    }
    /// `GetRotFast`: `GetRot` of the nearer frame (frame 0 when constant).
    pub fn rot_fast(&self, f0: i32, f1: i32, t: f32) -> Option<[f32; 4]> {
        let f = if t < 0.5 { f0 } else { f1 };
        let f = if self.const_rot { 0 } else { f as usize };
        Some(rot_of(self.rot.get(4 * f..4 * f + 4)?))
    }
}

/// A pose's result: each part the script moved (its id), and which parts it did.
#[derive(Clone, Debug, Default)]
pub struct Posed {
    pub frame: i32,
    pub ffrac: f32,
    pub frames: u32,
    /// The ids AnimPop wrote.
    pub moved: Vec<i32>,
}

impl Seal {
    /// `func_00577DF0` with an ACTIVE_ANIM of the script at weight 1 placed by `SetFrac(t)`
    /// (op 26): AnimPush -- each slot with a part, its node and the script's object: the rotation
    /// at the nearer frame, the position too unless the slot keeps its own (the root, hips, both
    /// biceps and shoulder weights, and the slots past the script's `m_nBodyObjects`: from the
    /// part's node) -- then AnimPop onto the parts. The raw (interpolating) readers: the
    /// SEAL's `m_interpolate_animations`, which CEntity's constructor sets.
    /// With `root_xz`, the root's x and z zeroed as CZSealBody::Tick_0 does after a pose (op 26's
    /// flag 4). With `orient`, OrientParts: every part's node placed and turned (only the moved parts'
    /// are known here: [`Part::known`]).
    pub fn pose(&mut self, c: &Common, t: f32, orient: bool, root_xz: bool) -> Option<Posed> {
        let (frame, ffrac) = set_frac(c, t);
        self.pose_at(c, frame, ffrac, orient, root_xz)
    }

    /// Lane pworld3: the weapons' parts in the creation pose. The constructor's AddWeapon(1/2) and the "weapon"
    /// part each get a NEW node (`new zdb::CNode`, AddBodyPart) and func_0058C600's bind poses them with the
    /// body, before the constructor's end takes the items' nodes away (`m_item_gear[i].m_part->m_node = 0`);
    /// [`Cast::make`] keeps no node for them, so [`Seal::pose_at`] passes them by. Here: each part of id at or past
    /// the script's body objects that has no node, posed as AnimPop would (its position the script's: no kept
    /// node translation is read past `m_nBodyObjects`). A part the script has no object for keeps its pose.
    pub fn pose_items_at(&mut self, c: &Common, frame: i32, ffrac: f32) -> Option<()> {
        let next = frame + 1;
        for j in (c.body_objects as usize)..BODY_OBJECTS as usize {
            let Some(Some(part)) = self.parts.get(j) else { continue };
            if part.node.is_some() {
                continue;
            }
            let Some(Some(o)) = c.for_body.get(j) else { continue };
            let o = &c.objects[*o];
            let (pos, rot) = (o.pos_raw(frame, next, ffrac)?, o.rot_raw(frame, next, ffrac)?);
            let p = self.parts[j].as_mut().unwrap();
            p.pos = pos;
            p.rot = rot;
        }
        Some(())
    }

    /// [`Seal::pose`] at a frame and a fraction past it (an ACTIVE_ANIM as Clear leaves it: 0, 0).
    pub fn pose_at(&mut self, c: &Common, frame: i32, ffrac: f32, orient: bool, root_xz: bool) -> Option<Posed> {
        let next = frame + 1;
        let keep: Vec<i32> = [&b"skel_root"[..], b"hips", b"lbicep", b"rbicep", b"lshoulder_wgt", b"rshoulder_wgt"]
            .iter()
            .filter_map(|n| self.parts.iter().flatten().find(|p| p.name.as_deref() == Some(*n)).map(|p| p.id))
            .collect();
        let mut moved = vec![];
        let mut recs = vec![];
        for j in 0..BODY_OBJECTS as usize {
            let Some(Some(part)) = self.parts.get(j) else { continue };
            let Some(path) = &part.node else { continue };
            let Some(Some(o)) = c.for_body.get(j) else { continue };
            let o = &c.objects[*o];
            let nopos = !(keep.contains(&(j as i32)) || j as u32 >= c.body_objects);
            let pos = if nopos {
                let m = node_at(&self.node, path).matrix();
                [m[12], m[13], m[14]]
            } else {
                o.pos_raw(frame, next, ffrac)?
            };
            recs.push((j, pos, o.rot_raw(frame, next, ffrac)?));
        }
        for (j, pos, rot) in recs {
            let p = self.parts[j].as_mut().unwrap();
            p.pos = pos;
            p.rot = rot;
            p.known = true;
            moved.push(j as i32);
        }
        // CZSealBody::Tick_0 after posing: the root's travel is the movement's (its x and z
        // zeroed), its height drawn
        if root_xz
            && let Some(p) = self
                .parts
                .iter_mut()
                .flatten()
                .find(|p| p.name.as_deref() == Some(b"skel_root".as_slice()))
        {
            p.pos[0] = 0.0;
            p.pos[2] = 0.0;
        }
        if orient {
            for p in self.parts.iter().flatten() {
                let Some(path) = &p.node else { continue };
                let n = node_at_mut(&mut self.node, path);
                let mut m = n.matrix();
                m[12..15].copy_from_slice(&p.pos);
                crate::chars::quat_to_matrix(&p.rot, &mut m);
                n.set_matrix(&m);
                n.unknown = !p.known;
            }
        }
        Some(Posed {
            frame,
            ffrac,
            frames: c.frames,
            moved,
        })
    }

    /// The palette as `CNode::BuildMatrixPalette` builds it: each sub-mesh node's matrix composed
    /// down from the mesh's node (the unit matrix there), into its index; `None` for a matrix
    /// some node on its way does not know.
    pub fn palette(&self) -> Vec<Option<[f32; 16]>> {
        let n = self.mesh.as_ref().map_or(0, |m| m.palette as usize);
        let mut out = vec![Some(crate::chars::IDENTITY); n];
        fn walk(n: &crate::node::Node, acc: Option<[f32; 16]>, out: &mut Vec<Option<[f32; 16]>>) {
            if n.flags() & crate::node::F_ACTIVE == 0 {
                return;
            }
            let acc = acc.and_then(|a| (!n.unknown).then(|| crate::chars::mul_rows(&a, &n.matrix())));
            if let Some(v) = n.visuals.first() {
                let v = v.borrow();
                if v.ty == 2
                    && let Some(i) = v.matrix_id
                    && (i as usize) < out.len()
                {
                    out[i as usize] = acc;
                }
            }
            for c in &n.children {
                let first = c.visuals.first().map(|v| v.borrow().ty);
                if matches!(first, Some(1 | 2)) {
                    walk(c, acc, out);
                }
            }
        }
        for c in &self.node.children {
            let first = c.visuals.first().map(|v| v.borrow().ty);
            if matches!(first, Some(1 | 2)) {
                walk(c, Some(crate::chars::IDENTITY), &mut out);
            }
        }
        out
    }
}

fn node_at<'a>(mut n: &'a crate::node::Node, path: &[usize]) -> &'a crate::node::Node {
    for &i in path {
        n = &n.children[i];
    }
    n
}

fn node_at_mut<'a>(mut n: &'a mut crate::node::Node, path: &[usize]) -> &'a mut crate::node::Node {
    for &i in path {
        n = &mut n.children[i];
    }
    n
}
