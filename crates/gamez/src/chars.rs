//! The characters: `zchar/char_type.cpp` (CCharacterType::Open / Parse, the type list, its
//! constructor from a base), `zseal/seal_cfg.cpp`'s body-part ids (`func_0058CC30`, `func_0058CB30`,
//! `func_0058CA60`) and the gear list -- what CMission::Init reads at the engine's start-up
//! (`CCharacterType::Open("character.rdr")`) and a mission's SEALs and AIs are made from (oracle
//! op 21).
//!
//! The ids are handed out in the order the game asks for them, so a [`BodyIds`] is one per
//! engine run: the motion archive's read, character.rdr's body items, gear nodes and gears, then
//! every SEAL made (its parts' names, the scripts' objects its body adds).

use crate::rdr::{self, Value};
use std::collections::HashMap;

/// `siNumBodyObjects` (OVL1 data 0x3DE1E8): the slots a body's parts and a script's objects have.
pub const BODY_OBJECTS: u32 = 32;

/// `bodyPartNames_map` and its two counters: `func_0058CC30` fills it (skel_root 0, rifle,
/// pistol, grenade and weapon the top four slots, rifle_out the first id past them).
#[derive(Clone, Debug)]
pub struct BodyIds {
    pub map: HashMap<Vec<u8>, i32>,
    /// `data_003DE928`: the next part id (`func_0058CB30`'s), below `BODY_OBJECTS - 4`.
    pub next_part: u32,
    /// `data_003DE930`: the next name id (`func_0058CA60`'s), unbounded.
    pub next_name: i32,
}

impl Default for BodyIds {
    fn default() -> BodyIds {
        let n = BODY_OBJECTS as i32;
        let mut map = HashMap::new();
        map.insert(b"skel_root".to_vec(), 0);
        map.insert(b"rifle".to_vec(), n - 4);
        map.insert(b"pistol".to_vec(), n - 3);
        map.insert(b"grenade".to_vec(), n - 2);
        map.insert(b"weapon".to_vec(), n - 1);
        map.insert(b"rifle_out".to_vec(), n);
        BodyIds {
            map,
            next_part: 1,
            next_name: n + 1,
        }
    }
}

impl BodyIds {
    /// `func_0058CB30`: a body part's id, a new one while the parts' slots last (the last four
    /// kept back), else -1.
    pub fn part(&mut self, name: &[u8]) -> i32 {
        if let Some(&id) = self.map.get(name) {
            return id;
        }
        if self.next_part >= BODY_OBJECTS - 4 {
            return -1;
        }
        let id = self.next_part as i32;
        self.map.insert(name.to_vec(), id);
        self.next_part += 1;
        id
    }
    /// `func_0058CA60`: a name's id, a new one past the slots.
    pub fn name(&mut self, name: &[u8]) -> i32 {
        if let Some(&id) = self.map.get(name) {
            return id;
        }
        let id = self.next_name;
        self.map.insert(name.to_vec(), id);
        self.next_name += 1;
        id
    }
}

/// A piece of gear character.rdr's `gear` list makes (CCharacterGear).
#[derive(Clone, Debug, PartialEq)]
pub struct Gear {
    pub name: Vec<u8>,
    pub model_file: Vec<u8>,
    /// The file's name without its extension: the model's.
    pub model_name: Vec<u8>,
    pub offset: [f32; 3],
    /// Radians when the file's `AngleUnits` is "DEG" (Open converts), else as written.
    pub rotation: [f32; 3],
    /// The body part it hangs on (`func_0058CB30` of the `ofs` node).
    pub partid: i32,
}

/// A level of detail: the model's name (the file's without its extension) and its distance.
#[derive(Clone, Debug, PartialEq)]
pub struct Lod {
    pub file: Vec<u8>,
    pub dist: f32,
}

/// A character type (CCharacterType): what Parse reads, over what its base gave it.
#[derive(Clone, Debug, PartialEq)]
pub struct CharType {
    pub name: Vec<u8>,
    pub model_file: Option<Vec<u8>>,
    pub model_name: Option<Vec<u8>>,
    pub texture_asset: Option<Vec<u8>>,
    pub lods: Vec<Lod>,
    pub anim_sets: Vec<Vec<u8>>,
    /// Indices into [`Characters::gears`].
    pub gear: Vec<usize>,
    /// (weapon name, ammo name, ammo count, mag count) as written: the ids are the weapon table's.
    pub weapons: Vec<(Vec<u8>, Option<Vec<u8>>, i32, i32)>,
    /// The base's place in the list (`m_parentID`), -1 none.
    pub parent: i32,
}

impl CharType {
    /// `CCharacterType(name, base)`: cleared, or everything copied from the base.
    fn new(name: &[u8], base: Option<(usize, &CharType)>) -> CharType {
        let mut t = CharType {
            name: name.to_vec(),
            model_file: None,
            model_name: None,
            texture_asset: None,
            lods: vec![],
            anim_sets: vec![],
            gear: vec![],
            weapons: vec![],
            parent: -1,
        };
        if let Some((i, b)) = base {
            t.parent = i as i32;
            t.anim_sets = b.anim_sets.clone();
            t.model_file = b.model_file.clone();
            t.model_name = b.model_name.clone();
            t.texture_asset = b.texture_asset.clone();
            t.gear = b.gear.clone();
            t.weapons = b.weapons.clone();
            t.lods = b.lods.clone();
        }
        t
    }
}

/// character.rdr as `CCharacterType::Open` reads it.
#[derive(Clone, Debug, Default)]
pub struct Characters {
    pub types: Vec<CharType>,
    pub gears: Vec<Gear>,
}

/// A copy of a name without its extension (from the first '.').
fn base_name(s: &[u8]) -> Vec<u8> {
    s.split(|&c| c == b'.').next().unwrap_or(&[]).to_vec()
}

fn string_of(v: Option<&Value>) -> Option<&[u8]> {
    v.and_then(|v| v.string())
}

impl Characters {
    /// `CCharacterType::GetByNameMod`: the first type of the name.
    pub fn find(&self, name: &[u8]) -> Option<usize> {
        self.types.iter().position(|t| t.name == name)
    }

    /// `CCharacterType::Open` over the file's tree, the ids asked for in its order.
    pub fn open(rdr: &Value, ids: &mut BodyIds) -> Characters {
        let mut c = Characters::default();
        if let Some(items) = rdr::findtag(rdr, b"body_items").and_then(|f| f.value())
            && items.is_array()
        {
            for it in items.items() {
                if let Some(s) = it.string()
                    && !s.eq_ignore_ascii_case(b"gear_nodes")
                {
                    ids.part(s);
                }
            }
            if let Some(nodes) = rdr::findtag(rdr, b"gear_nodes").and_then(|f| f.value())
                && nodes.is_array()
            {
                for it in nodes.items() {
                    if let Some(s) = it.string() {
                        ids.name(s);
                    }
                }
            }
        }
        let deg = rdr::find_string(rdr, b"AngleUnits").flatten() == Some(b"DEG".as_slice());
        if let Some(gear) = rdr::findtag(rdr, b"gear").and_then(|f| f.value())
            && gear.is_array()
        {
            for g in gear.items() {
                let name = rdr::find_string(g, b"name").flatten();
                let model = rdr::find_string(g, b"model").flatten();
                let ofs = rdr::findtag(g, b"ofs").and_then(|f| f.value());
                let (Some(model), Some(ofs)) = (model, ofs) else { break };
                if ofs.count() != 3 {
                    break;
                }
                let node = string_of(ofs.item(0));
                let (mut pos, mut rot) = ([0f32; 3], [0f32; 3]);
                let (Some(node), true, true) = (node, rdr::to_real(ofs.item(1), &mut pos), rdr::to_real(ofs.item(2), &mut rot)) else {
                    break;
                };
                if deg {
                    for r in &mut rot {
                        *r *= 0.017453292f32;
                    }
                }
                let gname = name.map(|n| n.to_vec()).unwrap_or_else(|| base_name(model));
                let partid = ids.part(node);
                ids.name(&gname);
                c.gears.push(Gear {
                    name: gname,
                    model_file: model.to_vec(),
                    model_name: base_name(model),
                    offset: pos,
                    rotation: rot,
                    partid,
                });
            }
        }
        if let Some(chars) = rdr::findtag(rdr, b"characters").and_then(|f| f.value())
            && chars.is_array()
        {
            let items = chars.items();
            let (mut i, mut state, mut name, mut base): (usize, i32, Option<Vec<u8>>, Option<usize>) = (0, 0, None, None);
            while state >= 0 {
                let Some(item) = items.get(i) else { break };
                match state {
                    0 => {
                        name = item.string().map(|s| s.to_vec());
                        state = if name.is_some() { 1 } else { 0 };
                        i += 1;
                    }
                    1 => {
                        if item.string() == Some(b":".as_slice()) {
                            i += 1;
                            state = 2;
                        } else {
                            state = 3;
                        }
                    }
                    2 => {
                        base = item.string().and_then(|b| c.find(b));
                        state = if base.is_some() { 3 } else { -2 };
                        i += 1;
                    }
                    _ => {
                        if item.is_array() {
                            let n = name.take().unwrap_or_default();
                            let mut t = CharType::new(&n, base.map(|b| (b, &c.types[b])));
                            c.parse(&mut t, item);
                            c.types.push(t);
                            state = 0;
                            i += 1;
                        } else {
                            state = -3;
                        }
                        base = None;
                    }
                }
            }
        }
        c
    }

    /// `CCharacterType::Parse`: the parts the render and the body read.
    fn parse(&self, t: &mut CharType, rdr: &Value) {
        let model = rdr::find_string(rdr, b"model_name").flatten();
        let texture = rdr::find_string(rdr, b"texture_asset").flatten();
        if let Some(sets) = rdr::findtag(rdr, b"anim_set").and_then(|f| f.value())
            && sets.is_array()
        {
            t.anim_sets = sets.items().iter().map(|s| s.string().unwrap_or_default().to_vec()).collect();
        }
        if let Some(gear) = rdr::findtag(rdr, b"default_gear").and_then(|f| f.value())
            && gear.is_array()
        {
            t.gear = gear
                .items()
                .iter()
                .filter_map(|g| g.string().and_then(|n| self.gears.iter().position(|x| x.name == n)))
                .collect();
        }
        if let Some(w) = rdr::findtag(rdr, b"default_weapons").and_then(|f| f.value())
            && w.is_array()
        {
            t.weapons = w
                .items()
                .iter()
                .filter_map(|it| {
                    let wep = rdr::find_string(it, b"wep_name").flatten()?.to_vec();
                    let ammo = rdr::find_string(it, b"ammo_name").flatten().map(|a| a.to_vec());
                    let (mut ac, mut mc) = ([0i32], [0i32]);
                    rdr::find_int(it, b"ammo_count", &mut ac);
                    rdr::find_int(it, b"mag_count", &mut mc);
                    Some((wep, ammo, ac[0], mc[0]))
                })
                .collect();
        }
        if let Some(lods) = rdr::findtag(rdr, b"lods").and_then(|f| f.value()) {
            t.lods.clear();
            for it in lods.items() {
                if let Some(s) = string_of(it.item(0)) {
                    t.lods.push(Lod {
                        file: base_name(s),
                        dist: it.item(1).map_or(0.0, |v| v.real()),
                    });
                }
            }
        }
        if let Some(m) = model {
            t.model_file = Some(m.to_vec());
            t.model_name = Some(base_name(m));
        }
        if let Some(x) = texture {
            t.texture_asset = Some(x.to_vec());
        }
    }
}

/// An .rdr as `zrdr_read(name)` finds it in the archives CMission::Init registers
/// (`run/ui/readerc.zar`, then `run/readerc.zar`): the first archive whose root holds the name.
pub fn read_rdr(files: &mut crate::files::Files, name: &[u8]) -> Option<Value> {
    for a in ["run/ui/readerc.zar", "run/readerc.zar"] {
        let Some(b) = files.disc_file(a) else { continue };
        let Some(z) = crate::zar::Zar::open(&b, 0, 1) else { continue };
        if let Some(k) = z.root.find(name) {
            return rdr::create(z.fetch(k)?);
        }
    }
    None
}
