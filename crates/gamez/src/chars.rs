//! The characters: `zchar/char_type.cpp` (CCharacterType::Open / Parse, the type list, its
//! constructor from a base), `zseal/seal_cfg.cpp`'s body-part ids (`func_0058CC30`, `func_0058CB30`,
//! `func_0058CA60`) and the gear list -- what CMission::Init reads at the engine's start-up
//! (`CCharacterType::Open("character.rdr")`) and a mission's SEALs and AIs are made from (oracle
//! op 25).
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

/// A default weapon: (weapon name, ammo name, ammo count, mag count).
pub type Weapon = (Vec<u8>, Option<Vec<u8>>, i32, i32);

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
    pub weapons: Vec<Weapon>,
    /// The base's place in the list (`m_parentID`), -1 none.
    pub parent: i32,
    /// `m_aiParams` (AI_PARAMS::Parse over the base's copy, or the defaults).
    pub ai_params: AiParams,
    /// (lane combat) HEALTH_PARAMS (zchar.h): `[health, armor, max]` by location (head, rarm, larm, body, rleg, lleg):
    /// the constructor's defaults, the base's copy, then Parse over the type's `health` / `armor` blocks.
    pub health: [[f32; 6]; 3],
    /// (lane n48) `m_arrSoundNames` (zchar.h 0x14): each CHARACTER_SOUND's sound name, the base's copied (memcpy in the
    /// constructor) and ParseSounds' pairs over it; `CHRSND_MAX` (85) long.
    pub sounds: Vec<Option<Vec<u8>>>,
}

/// (lane n48) `GetCharacterSoundTypeString` (char_type.cpp): each CHARACTER_SOUND's name, by number (0..CHRSND_MAX).
pub const CHRSND_NAMES: [&[u8]; 85] = [
    b"CHRSND_ABORT_PLAYER_TOO_FAR",
    b"CHRSND_WAITING_FOR_PLAYER",
    b"CHRSND_PLAYER_WARN_TOO_FAR",
    b"CHRSND_AREA_CLEARED",
    b"CHRSND_BREACH_COMPLETE",
    b"CHRSND_INTIMIDATE",
    b"CHRSND_CLEARING_BABBLE",
    b"CHRSND_GOTO_COMPLETE",
    b"CHRSND_LASE_STARTED",
    b"CHRSND_LASE_COMPLETE",
    b"CHRSND_BRAVO_IS_DISTANT",
    b"CHRSND_DEFUSE_BOMB_COMPLETE",
    b"CHRSND_MOVING_OUT",
    b"CHRSND_UNDER_FIRE",
    b"CHRSND_TANGO_DOWN",
    b"CHRSND_TANGO_ONE_OCLOCK",
    b"CHRSND_TANGO_TWO_OCLOCK",
    b"CHRSND_TANGO_THREE_OCLOCK",
    b"CHRSND_TANGO_FOUR_OCLOCK",
    b"CHRSND_TANGO_FIVE_OCLOCK",
    b"CHRSND_TANGO_SIX_OCLOCK",
    b"CHRSND_TANGO_SEVEN_OCLOCK",
    b"CHRSND_TANGO_EIGHT_OCLOCK",
    b"CHRSND_TANGO_NINE_OCLOCK",
    b"CHRSND_TANGO_TEN_OCLOCK",
    b"CHRSND_TANGO_ELEVEN_OCLOCK",
    b"CHRSND_TANGO_TWELVE_OCLOCK",
    b"CHRSND_TANGO_ONE_OCLOCK_HIGH",
    b"CHRSND_TANGO_TWO_OCLOCK_HIGH",
    b"CHRSND_TANGO_THREE_OCLOCK_HIGH",
    b"CHRSND_TANGO_FOUR_OCLOCK_HIGH",
    b"CHRSND_TANGO_FIVE_OCLOCK_HIGH",
    b"CHRSND_TANGO_SIX_OCLOCK_HIGH",
    b"CHRSND_TANGO_SEVEN_OCLOCK_HIGH",
    b"CHRSND_TANGO_EIGHT_OCLOCK_HIGH",
    b"CHRSND_TANGO_NINE_OCLOCK_HIGH",
    b"CHRSND_TANGO_TEN_OCLOCK_HIGH",
    b"CHRSND_TANGO_ELEVEN_OCLOCK_HIGH",
    b"CHRSND_TANGO_TWELVE_OCLOCK_HIGH",
    b"CHRSND_TANGO_MOVING",
    b"CHRSND_DEPLOY_GENERIC_COMPLETE",
    b"CHRSND_DEPLOY_BLUE_CHEM_COMPLETE",
    b"CHRSND_DEPLOY_RED_SMOKE_COMPLETE",
    b"CHRSND_DEPLOY_C4",
    b"CHRSND_SATCHEL_PLACED",
    b"CHRSND_DEPLOY_FRAG_COMPLETE",
    b"CHRSND_DEPLOY_SMOKE_COMPLETE",
    b"CHRSND_DEPLOY_FLASHBANG",
    b"CHRSND_DEPLOY_TOOFAR",
    b"CHRSND_WAIT_UP",
    b"CHRSND_DEPLOY_TOO_FAR",
    b"CHRSND_GRENADE_ALERT",
    b"CHRSND_GRENADE_I_GOT_IT",
    b"CHRSND_GRENADE_OH_HECK",
    b"CHRSND_COVER_CANT_SEE",
    b"CHRSND_YES",
    b"CHRSND_NO",
    b"CHRSND_TEAMMATE_DOWN",
    b"CHRSND_PLAYER_DOWN",
    b"CHRSND_DAMAGE",
    b"CHRSND_DEATH",
    b"CHRSND_DEATH_QUIET",
    b"CHRSND_ENEMY_SIGHTED",
    b"CHRSND_ENEMY_AWARE",
    b"CHRSND_ENEMY_HOSTILE",
    b"CHRSND_ENEMY_CLOSE",
    b"CHRSND_ENGAGING",
    b"CHRSND_NOAMMO",
    b"CHRSND_RELOAD",
    b"CHRSND_SUSPICIOUS",
    b"CHRSND_SURPRISED",
    b"CHRSND_BATTLE_CRY",
    b"CHRSND_PANIC_CRY",
    b"CHRSND_HELPME",
    b"CHRSND_SURRENDER",
    b"CHRSND_RESTRAINED",
    b"CHRSND_THANKYOU",
    b"CHRSND_GREETING",
    b"CHRSND_STATUS_OK",
    b"CHRSND_STATUS_HOT",
    b"CHRSND_PLAYER_IDLE",
    b"CHRSND_FRIENDLYFIRE",
    b"CHRSND_TURNCOAT",
    b"CHRSND_INPOSITION",
    b"CHRSND_NOTSURE",
];

/// (lane n48) `GetCharacterSoundType`: the number whose name matches, case ignored (strcasecmp).
pub fn chrsnd_of(name: &[u8]) -> Option<usize> {
    CHRSND_NAMES.iter().position(|n| n.eq_ignore_ascii_case(name))
}

/// (lane combat) HEALTH_PARAMS' constructor: head 40, body 80, the arms 50, the legs 75, no armour, the maxima the health.
pub const HEALTH_DEFAULT: [[f32; 6]; 3] = [[40.0, 50.0, 50.0, 80.0, 75.0, 75.0], [0.0; 6], [40.0, 50.0, 50.0, 80.0, 75.0, 75.0]];

/// (lane combat) `HEALTH_PARAMS::Parse` (OVL2 0x53DDB0, an automatched draft): a `health` block's head, body, larm,
/// rarm, rleg, lleg each where found, then the maxima copied from the health whole; an `armor` block's the same six
/// into the armour.
pub fn parse_health(h: &mut [[f32; 6]; 3], rdr: &Value) {
    const TAGS: [(&[u8], usize); 6] = [(b"head", 0), (b"body", 3), (b"larm", 2), (b"rarm", 1), (b"rleg", 4), (b"lleg", 5)];
    if let Some(b) = rdr::findtag(rdr, b"health").and_then(|f| f.value()) {
        for (t, i) in TAGS {
            rdr::find_real(b, t, std::slice::from_mut(&mut h[0][i]));
        }
        h[2] = h[0];
    }
    if let Some(b) = rdr::findtag(rdr, b"armor").and_then(|f| f.value()) {
        for (t, i) in TAGS {
            rdr::find_real(b, t, std::slice::from_mut(&mut h[1][i]));
        }
    }
}

/// AI_PARAMS (zchar.h): the defaults its constructor stores, `mask` the fields a file set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AiParams {
    pub mask: u32,
    pub accuracy: f32,
    pub courage: f32,
    pub surrender: f32,
    pub stealth: f32,
    pub training: f32,
    pub visual_sens: f32,
    pub visual_range: f32,
    pub visual_fov: f32,
    /// negative (Parse stores `-fabsf`): DecayTick's rate
    pub aware_decay: f32,
    pub thip_range: f32,
    pub respawn: u32,
    pub target_delay: f32,
    pub target_discipline: f32,
}

impl Default for AiParams {
    fn default() -> AiParams {
        AiParams {
            mask: 0,
            accuracy: 0.8,
            courage: 0.6,
            surrender: 0.2,
            stealth: 0.5,
            training: 0.5,
            visual_sens: 1.0,
            visual_range: 400.0,
            visual_fov: 60.0,
            aware_decay: -0.075,
            thip_range: 25.0,
            respawn: 0,
            target_delay: 0.75,
            target_discipline: 0.5,
        }
    }
}

impl AiParams {
    /// AI_PARAMS::Parse (OVL2 0x534040) over an `ai_params` block (None: nothing read). Each field found
    /// sets its mask bit; `sensors { visual_range visual_fov visual_sens aware_decay thip_range }` nested,
    /// aware_decay stored `-fabsf` when the mask has it (also when an earlier parse set it).
    pub fn parse(&mut self, rdr: Option<&Value>) {
        let Some(r) = rdr else { return };
        let f = |r: &Value, tag: &[u8], v: &mut f32, bit: u32, mask: &mut u32| {
            let mut o = [*v];
            if rdr::find_real(r, tag, &mut o) {
                *v = o[0];
                *mask |= bit;
            }
        };
        let mut m = self.mask;
        f(r, b"accuracy", &mut self.accuracy, 1, &mut m);
        f(r, b"courage", &mut self.courage, 2, &mut m);
        f(r, b"surrender", &mut self.surrender, 4, &mut m);
        f(r, b"stealth", &mut self.stealth, 8, &mut m);
        f(r, b"training", &mut self.training, 0x100, &mut m);
        f(r, b"target_delay", &mut self.target_delay, 0x800, &mut m);
        f(r, b"target_discipline", &mut self.target_discipline, 0x1000, &mut m);
        if let Some(s) = rdr::findtag(r, b"sensors").and_then(|t| t.value()) {
            f(s, b"visual_range", &mut self.visual_range, 0x20, &mut m);
            f(s, b"visual_fov", &mut self.visual_fov, 0x40, &mut m);
            f(s, b"visual_sens", &mut self.visual_sens, 0x10, &mut m);
            f(s, b"aware_decay", &mut self.aware_decay, 0x80, &mut m);
            f(s, b"thip_range", &mut self.thip_range, 0x200, &mut m);
            if m & 0x80 != 0 {
                self.aware_decay = -self.aware_decay.abs();
            }
        }
        let mut o = [self.respawn];
        if rdr::find_uint(r, b"respawn", &mut o) {
            self.respawn = o[0];
            m |= 0x400;
        }
        self.mask = m;
    }

    /// AI_PARAMS::Merge(a, b): each field a's when a set it or b did not, else b's; the masks joined.
    pub fn merge(a: &AiParams, b: &AiParams) -> AiParams {
        let p = |bit: u32, x: f32, y: f32| if a.mask & bit != 0 || b.mask & bit == 0 { x } else { y };
        AiParams {
            accuracy: p(1, a.accuracy, b.accuracy),
            courage: p(2, a.courage, b.courage),
            surrender: p(4, a.surrender, b.surrender),
            stealth: p(8, a.stealth, b.stealth),
            visual_range: p(0x20, a.visual_range, b.visual_range),
            visual_fov: p(0x40, a.visual_fov, b.visual_fov),
            visual_sens: p(0x10, a.visual_sens, b.visual_sens),
            aware_decay: p(0x80, a.aware_decay, b.aware_decay),
            training: p(0x100, a.training, b.training),
            thip_range: p(0x200, a.thip_range, b.thip_range),
            respawn: if a.mask & 0x400 != 0 { a.respawn } else if b.mask & 0x400 != 0 { b.respawn } else { a.respawn },
            target_delay: p(0x800, a.target_delay, b.target_delay),
            target_discipline: p(0x1000, a.target_discipline, b.target_discipline),
            mask: a.mask | b.mask,
        }
    }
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
            ai_params: AiParams::default(),
            health: HEALTH_DEFAULT,
            sounds: vec![None; 85],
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
            t.ai_params = b.ai_params;
            t.health = b.health;
            t.sounds = b.sounds.clone();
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

    /// `CreateCustomCharTypes`' `CCharacterType::Create(name, GetByNameMod(base), false)`, the copy
    /// then given `weapons` (the equipment screen's choices, `m_weapons` as DEPLOY leaves it): the
    /// new type's index, or the one of that name already made (Create answers none for it).
    pub fn create_custom(&mut self, name: &[u8], base: &[u8], weapons: Vec<Weapon>) -> Option<usize> {
        if let Some(i) = self.find(name) {
            return Some(i);
        }
        let b = self.find(base)?;
        let mut t = CharType::new(name, Some((b, &self.types[b])));
        t.weapons = weapons;
        self.types.push(t);
        Some(self.types.len() - 1)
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
        t.ai_params.parse(rdr::findtag(rdr, b"ai_params").and_then(|f| f.value()));
        parse_health(&mut t.health, rdr);
        // (lane n48) ParseSounds(zrdr_findtag(rdr, "sounds")): its pairs, a kind's name then a list whose first item is
        // the sound's name (an unknown kind -- "multiplayer" -- left alone)
        if let Some(list) = rdr::findtag(rdr, b"sounds").and_then(|f| f.value()) {
            let items = list.items();
            for pair in items.chunks(2) {
                let Some(k) = pair[0].string().and_then(chrsnd_of) else { continue };
                if let Some(v) = pair.get(1) {
                    t.sounds[k] = v.item(0).and_then(|x| x.string()).map(|x| x.to_vec());
                }
            }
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

// ---- a SEAL made: CZSealBody::Create (seal_create.cpp) and what it calls ----------------------

use crate::node::{self as nd, F_ACTIVE, F_BUMPMAP, F_DYNAMIC_LIGHT, F_DYNAMIC_MOTION, F_HAS_DI, F_HAS_VISUALS, Node};
use crate::world::{Assets, World};

/// `m_use_parent_bbox` (bit 30 of the flags word).
pub const F_USE_PARENT_BBOX: u32 = 1 << 30;

/// The controller a SEAL is made with (fts_player.cpp's SEAL_CONTROL_TYPE).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Player = 0,
    Ai = 1,
}

/// A body part (CZBodyPart): its node as a path of child indices from the SEAL's node (none for a
/// part whose node was taken away or never had one), its parent's id, the live bit, the pose.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub id: i32,
    pub node: Option<Vec<usize>>,
    /// The name of the node it was made for (the nodes the constructor makes outside the tree --
    /// rifle, pistol, launcher, weapon -- keep theirs here).
    pub name: Option<Vec<u8>>,
    pub parent: i32,
    pub live: bool,
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    /// Whether pos/rot are known here: set by a pose that moved the part. Made, a part's pose is
    /// the anim set's bind (`func_0058C600`: the set's first blend's first anim), not modelled.
    pub known: bool,
}

/// The unit matrix.
pub const IDENTITY: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// `CStack::Multiply(m)`'s product: `sceVu0MulMatrix(top, parent, child)` (the port's vu0.c's
/// sums in its order) -- row vectors, the child's applied first.
pub fn mul_rows(parent: &[f32; 16], child: &[f32; 16]) -> [f32; 16] {
    crate::world::vu0_mul(parent, child)
}

/// A cloned mesh's levels: (m_dist, the source model's head as hookupMesh left it).
#[derive(Clone, Debug, PartialEq)]
pub struct MeshLods {
    pub lods: Vec<(f32, Vec<u8>)>,
    /// `m_palette.size()`: InitMatrices' `m_numMatrices`, grown by SetMeshBuffer to reach every
    /// type-9 select's index.
    pub palette: u32,
    pub matrices: u32,
    /// Each level's select block where its source model's hookup left it: (the archive's id, the
    /// head's position, the `MESH_` block's position -- `SetMeshBuffer`'s base). The clone's copy
    /// is these quadwords with each matrix select (9) pointed at the clone's palette matrix and each
    /// data select (7, 10-12) at the block.
    pub src: Vec<(usize, usize, usize)>,
    /// The clone's `m_dynTexList`: the source's (Clone's `Add`), then each level's (AddLOD's), each
    /// texture once (texture ids).
    pub textures: Vec<u32>,
}

/// A SEAL as op 25 sees it.
#[derive(Clone, Debug)]
pub struct Seal {
    pub ty: usize,
    /// The controller it was made with: a player's SEAL gets a shadow (PostCreateSeal's
    /// `AddShadow`: a render map, a light map in the world's list).
    pub control: Control,
    pub node: Node,
    pub mesh: Option<MeshLods>,
    /// `m_body_parts`, by id (`BODY_OBJECTS` slots).
    pub parts: Vec<Option<Part>>,
    pub aux: Vec<Part>,
    /// The creation pose's script (archive 0 the common, 1 the map's; the common), or why it is
    /// not known; `None` without the anim sets.
    pub bind: Option<Result<(usize, usize), String>>,
    /// The kit's item models (`CZKit::m_itemptr`): the "null" model's first, then each weapon's
    /// that `SetItem` took -- an instance named by its fire class ("rifle", "pistol", "launcher"),
    /// `None` for no model or a grenade's. Made, not hung: the body's parts take them on its
    /// first tick (ChangeToRifleMode / ReParentTo*). Empty when [`Cast::weapons`] is.
    pub kit: Vec<Option<Node>>,
    /// The kit's items (`CZKit::m_item`) in slot order: each weapon id `SetItem` took. Empty when
    /// [`Cast::weapons`] is.
    pub items: Vec<u8>,
    /// (lane n50) Each item's type-given `m_ammoCount` and `m_magCount` (chartype.rdr's `ammo_count`, `mag_count`;
    /// 0 when not written), by slot as [`Seal::items`]: PostCreateSeal fills the magazines with them when their
    /// product is not 0, else SetItemAmmo(slot, ammo) takes the weapon's `Ammo_Capacity` x `NumMags`.
    pub item_counts: Vec<(i32, i32)>,
}

/// The engine's run-long state the SEALs share: the ids, the gears' models once acquired
/// (CCharacterGear::m_model, the model cache), the models whose mode tree was set.
#[derive(Clone, Debug, Default)]
pub struct Cast {
    pub ids: BodyIds,
    pub chars: Characters,
    /// Each gear's model once `Acquire` found it.
    pub gear_models: HashMap<usize, (usize, usize)>,
    /// The scripts the SEALs' bodies add (`func_0058C600`), when loaded.
    pub motion: Option<crate::motion::Motion>,
    /// animset.rdr's sets (the creation pose's), when loaded: without them a made SEAL's parts
    /// are not known ([`Part::known`]).
    pub animsets: Option<crate::animset::AnimSets>,
    /// zweapon.rdr's weapons as the kit reads them: (InternalName, ID, ModelName). Empty: the
    /// kit's item models are not made.
    pub weapons: Vec<(Vec<u8>, u8, Vec<u8>)>,
}

// the quaternion helpers as zmath_main.cpp and the port's vu0.c compute them

/// `CQuat::Mul` (sceVu0OuterProduct, ScaleVector, AddVector, InnerProduct in their order).
pub fn quat_mul(a: &[f32; 4], b: &[f32; 4]) -> [f32; 4] {
    let mut o = [
        a[1] * b[2] - b[1] * a[2],
        a[2] * b[0] - b[2] * a[0],
        a[0] * b[1] - b[0] * a[1],
        0.0f32,
    ];
    let t: [f32; 4] = std::array::from_fn(|i| a[i] * b[3]);
    for i in 0..4 {
        o[i] += t[i];
    }
    let t: [f32; 4] = std::array::from_fn(|i| b[i] * a[3]);
    for i in 0..4 {
        o[i] += t[i];
    }
    let dot = {
        let (x, y, z) = (a[0] * b[0], a[1] * b[1], a[2] * b[2]);
        (x + y) + z
    };
    o[3] -= t[3] + dot;
    o
}

/// `QFromRot`: z, then y, then x.
pub fn quat_from_rot(r: &[f32; 3]) -> [f32; 4] {
    let half = |a: f32| 0.5f32 * a;
    let qx = [half(r[0]).sin(), 0.0, 0.0, half(r[0]).cos()];
    let qy = [0.0, half(r[1]).sin(), 0.0, half(r[1]).cos()];
    let qz = [0.0, 0.0, half(r[2]).sin(), half(r[2]).cos()];
    let t = quat_mul(&qz, &qy);
    quat_mul(&t, &qx)
}

/// `CQuat::ToMatrix`: the 3x3 part of `m` only.
pub fn quat_to_matrix(q: &[f32; 4], m: &mut [f32; 16]) {
    let v2 = [q[0] + q[0], q[1] + q[1], q[2] + q[2]];
    let (xx, yy, xy, zz) = (q[0] * v2[0], q[1] * v2[1], q[0] * v2[1], q[2] * v2[2]);
    let (wx, yz, xz, wy, wz) = (q[3] * v2[0], q[1] * v2[2], q[2] * v2[0], q[3] * v2[1], q[3] * v2[2]);
    m[0] = 1.0 - yy - zz;
    m[1] = xy + wz;
    m[2] = xz - wy;
    m[4] = xy - wz;
    m[5] = 1.0 - zz - xx;
    m[6] = yz + wx;
    m[8] = xz + wy;
    m[9] = yz - wx;
    m[10] = 1.0 - xx - yy;
}

fn set_bbox(n: &mut Node, b: [f32; 6]) {
    for (i, x) in b.iter().enumerate() {
        n.params[0x40 + 4 * i..0x44 + 4 * i].copy_from_slice(&x.to_le_bytes());
    }
}

/// `CZWeapon::GetIDType(id)` (OVL1 0x3D1A60): an item's class, the first id of its range.
pub fn id_type(id: u8) -> u8 {
    const STARTS: [u8; 16] = [4, 31, 51, 81, 91, 101, 121, 141, 145, 151, 171, 185, 190, 201, 205, 230];
    let mut t = 254;
    for (k, &s) in STARTS.iter().enumerate() {
        let end = STARTS.get(k + 1).copied().unwrap_or(254);
        if id >= s && id < end {
            t = s;
        }
    }
    t
}

/// `CZKit::FireClassOfId` (kit.h): 1 a primary class (`IsPrimaryType`: 31, 51, 81, 91, 101, 141),
/// 2 the pistols' (4), 4 the launchers' (145), 3 a grenade's or an explosive's, else 0.
pub fn fire_class(id: u8) -> u8 {
    match id_type(id) {
        31 | 51 | 81 | 91 | 141 | 101 => 1,
        4 => 2,
        145 => 4,
        // IDTYPE_GRENADE, IDTYPE_EXPLOSIVE
        121 | 151 => 3,
        _ => 0,
    }
}

/// The node name PostCreateSeal gives an item's model by its fire class ("grenade": no node).
pub fn item_node_name(class: u8) -> &'static [u8] {
    match class {
        1 => b"rifle",
        2 => b"pistol",
        4 => b"launcher",
        _ => b"grenade",
    }
}

impl Cast {
    /// `CZKit::InitItemModel(model, name)` (OVL2 0x5C72C0): the world's model of that name, its
    /// tree mode 2 (as the character model cache acquires it), lit dynamically through its tree
    /// (`SetDynamicLight(true, true)`), and -- unless `name` is "grenade" -- an instance of it at
    /// the origin, named. `None` for no node (no model, or the grenade's).
    pub fn item_model(&mut self, assets: &mut Assets, model: &[u8], name: &[u8]) -> Option<Node> {
        let at = assets.find_model(model)?;
        let m = &mut assets.libs[at.0].models[at.1].node;
        set_mode_tree(m, 2);
        or_flags_tree(m, F_DYNAMIC_LIGHT);
        if name == b"grenade" {
            return None;
        }
        let mut n = assets.instance_of(at)?;
        n.name = name.to_vec();
        Some(n)
    }
}

fn set_mode_tree(n: &mut Node, mode: u32) {
    n.walk_mut(&mut |n| {
        let w = u32::from_le_bytes(n.params[0x58..0x5C].try_into().unwrap());
        let w = (w & !(3 << 16)) | (mode & 3) << 16;
        n.params[0x58..0x5C].copy_from_slice(&w.to_le_bytes());
    });
}

fn or_flags_tree(n: &mut Node, on: u32) {
    n.walk_mut(&mut |n| n.set_flags(n.flags() | on));
}

/// `SetDescendantDI(true)` / `SetDescendantVisuals(true)`: each node's bit from its own and below.
fn descend(n: &mut Node, bit: u32, own: &dyn Fn(&Node) -> bool) -> bool {
    let mut any = false;
    for c in &mut n.children {
        any |= descend(c, bit, own);
    }
    let on = own(n) || any;
    n.set_flags(if on { n.flags() | bit } else { n.flags() & !bit });
    on
}

fn at<'a>(mut n: &'a mut Node, path: &[usize]) -> &'a mut Node {
    for &i in path {
        n = &mut n.children[i];
    }
    n
}

fn at_ref<'a>(mut n: &'a Node, path: &[usize]) -> &'a Node {
    for &i in path {
        n = &n.children[i];
    }
    n
}

/// `CNode::FindChild(name, true)` as a path.
fn find_child(n: &Node, name: &[u8], path: &mut Vec<usize>) -> bool {
    if let Some(i) = n.children.iter().position(|c| c.name == name) {
        path.push(i);
        return true;
    }
    for (i, c) in n.children.iter().enumerate() {
        path.push(i);
        if find_child(c, name, path) {
            return true;
        }
        path.pop();
    }
    false
}

impl Cast {
    /// The run's start-up: the ids as the motion archive's read leaves them (skel_root, already
    /// filed), then character.rdr's.
    pub fn open(rdr: &Value) -> Cast {
        let mut ids = BodyIds::default();
        let chars = Characters::open(rdr, &mut ids);
        Cast {
            ids,
            chars,
            gear_models: HashMap::new(),
            motion: None,
            animsets: None,
            weapons: vec![],
        }
    }

    /// `ftsCreateSeal(type, name, control)` then LoadVehicle's `SetName` and `TeleportTo(m)`:
    /// the SEAL's node tree, mesh levels and parts. `None` where the game makes none (no type
    /// model in the world). Not modelled (none of it reaches the tree op 25 reports): the AI, the
    /// kit's item models, the DIs' boxes and materials (only the has-DI bit), the shadow.
    pub fn make(&mut self, assets: &mut Assets, world: &World, ty: usize, name: &[u8], control: Control, m: &[f32; 16]) -> Option<Seal> {
        let t = self.chars.types[ty].clone();
        // Acquire: the type's model, each gear's (cache, else the world), mode tree 2
        let model_at = assets.find_model(t.model_name.as_deref()?)?;
        for &g in &t.gear {
            if !self.gear_models.contains_key(&g)
                && let Some(gm) = assets.find_model(&self.chars.gears[g].model_name)
            {
                set_mode_tree(&mut assets.libs[gm.0].models[gm.1].node, 2);
                self.gear_models.insert(g, gm);
            }
        }
        set_mode_tree(&mut assets.libs[model_at.0].models[model_at.1].node, 2);
        // PreCreateSeal: the instance, named; dynamic; its LODs; the world's child; bump-mapped
        let mut node = assets.instance_of(model_at)?;
        node.name = name.to_vec();
        or_flags_tree(&mut node, F_DYNAMIC_MOTION | F_DYNAMIC_LIGHT);
        let mesh = self.mesh_lods(assets, world, &node, &t);
        node.set_flags(node.flags() | F_BUMPMAP);
        // m_socom2_a1's bit 2 (AddCustomCharacters passes it by)
        node.character = true;
        // the constructor's body on skel_root
        let mut root = vec![];
        if !find_child(&node, b"skel_root", &mut root) {
            return None; // exit(-1)
        }
        let mut parts: Vec<Option<Part>> = vec![None; BODY_OBJECTS as usize];
        self.body_setup(&node, &root, -1, &mut parts);
        let find = |parts: &[Option<Part>], n: &[u8]| parts.iter().flatten().find(|p| p.name.as_deref() == Some(n)).map(|p| p.id);
        let (rhand, hips) = (find(&parts, b"rhand"), find(&parts, b"hips"));
        let file = |ids: &mut BodyIds, parts: &mut Vec<Option<Part>>, n: &[u8], parent: Option<i32>, filed: bool| -> i32 {
            let id = ids.part(n);
            if id >= 0 && filed && (id as usize) < parts.len() {
                parts[id as usize] = Some(Part {
                    id,
                    node: None,
                    name: Some(n.to_vec()),
                    parent: parent.unwrap_or(-2),
                    live: true,
                    pos: [0.0; 3],
                    rot: [0.0, 0.0, 0.0, 1.0],
                    known: false,
                });
            }
            id
        };
        file(&mut self.ids, &mut parts, b"rifle", rhand, true); // AddWeapon(1): m_item 1, in hand
        file(&mut self.ids, &mut parts, b"pistol", hips, true); // AddWeapon(2): holstered
        file(&mut self.ids, &mut parts, b"launcher", None, false); // NewBodyPart: not filed
        file(&mut self.ids, &mut parts, b"weapon", None, true);
        let mut aux = vec![];
        // AddItem("rifle_out"): a bare part, aux, its name's id, not live
        let id = self.ids.name(b"rifle_out");
        aux.push(Part {
            id,
            node: None,
            name: None,
            parent: -2,
            live: false,
            pos: [0.0; 3],
            rot: [0.0, 0.0, 0.0, 1.0],
            known: false,
        });
        // func_0058C600: every script added to the body (the first body fixes their slots)
        if let Some(m) = self.motion.as_mut() {
            m.add_body(&node, &parts, &mut self.ids);
        }
        // AddDIPolys: a box DI on every bone's node (the slots but the last four)
        for p in parts.iter().flatten() {
            if (p.id as u32) < BODY_OBJECTS - 4
                && let Some(path) = &p.node
            {
                let n = at(&mut node, path);
                n.set_flags(n.flags() | F_HAS_DI);
                // (`new CDIBBox`: CDI's constructor inlines tag_DI_HEAD's -- the region and the count zeroed,
                // bit 26 set and the three bits at 28 set to 4 -- then SetDIBBox's type 3: 0x44000003)
                n.dis.push(nd::Di {
                    head: [0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0x44],
                    points: vec![],
                });
            }
        }
        // the upper spine's box capped at 3.01 across
        if let Some(p) = parts.iter().flatten().find(|p| p.name.as_deref() == Some(b"spinehi".as_slice()))
            && let Some(path) = p.node.clone()
        {
            let n = at(&mut node, &path);
            if f32::from_le_bytes(n.params[0x4C..0x50].try_into().unwrap()) > 3.01 {
                n.params[0x4C..0x50].copy_from_slice(&3.01f32.to_le_bytes());
            }
        }
        // skel_root's tree borrows its parent's box; the parent not; that box the body's
        {
            let r = at(&mut node, &root);
            r.walk_mut(&mut |n| n.set_flags(n.flags() | F_USE_PARENT_BBOX));
        }
        let rp = &root[..root.len() - 1];
        {
            let p = at(&mut node, rp);
            p.set_flags(p.flags() & !F_USE_PARENT_BBOX);
            set_bbox(p, [-12.0, 0.0, -14.0, 12.0, 20.0, 14.0]);
        }
        descend(&mut node, F_HAS_DI, &|n| !n.dis.is_empty());
        descend(&mut node, F_HAS_VISUALS, &|n| !n.visuals.is_empty());
        // the constructor's end: the five items' parts lose their nodes (rifle, pistol, launcher)
        for p in parts.iter_mut().flatten() {
            if p.id == (BODY_OBJECTS - 4) as i32 || p.id == (BODY_OBJECTS - 3) as i32 {
                p.name = None;
            }
        }
        // PostCreateSeal: the box again, the gear, the satchel put away, the eyes
        set_bbox(&mut node, [-12.0, 0.0, -14.0, 12.0, 20.0, 14.0]);
        for &g in &t.gear {
            let gear = self.chars.gears[g].clone();
            let Some(&gm) = self.gear_models.get(&g) else { continue };
            let Some(mut inst) = assets.instance_of(gm) else { continue };
            inst.name = gear.name.clone();
            let pid = gear.partid;
            let Some(parent) = (pid >= 0).then(|| parts.get(pid as usize).cloned().flatten()).flatten() else {
                continue; // no part: the instance is made and left
            };
            let Some(ppath) = parent.node.clone() else { continue };
            let q = quat_from_rot(&gear.rotation);
            let mut mm = inst.matrix();
            mm[12..15].copy_from_slice(&gear.offset);
            quat_to_matrix(&q, &mut mm);
            inst.set_matrix(&mm);
            let pn = at(&mut node, &ppath);
            nd::add_child(pn, inst);
            let mut path = ppath.clone();
            path.push(pn.children.len() - 1);
            // SetParentHasVisuals: the mark carried up from the parent
            if at_ref(&node, &path).flags() & F_HAS_VISUALS != 0 {
                for k in 0..ppath.len() {
                    let a = at(&mut node, &ppath[..k]);
                    a.set_flags(a.flags() | F_HAS_VISUALS);
                }
            }
            let id = self.ids.name(&gear.name);
            aux.push(Part {
                id,
                node: Some(path),
                name: Some(gear.name.clone()),
                parent: parent.id,
                live: false,
                pos: gear.offset,
                rot: q,
                known: true,
            });
        }
        // EnableMPBombGear(false): the aux node "Satchel" inactive
        if let Some(p) = aux.iter().find(|p| p.name.as_deref() == Some(b"Satchel".as_slice())) {
            let n = at(&mut node, p.node.as_ref().unwrap());
            n.set_flags(n.flags() & !F_ACTIVE);
        }
        // SetupEyes: each found under an aux node gets its name's id
        for e in [b"right_eyeball".as_slice(), b"left_eyeball", b"right_lid", b"left_lid"] {
            let found = aux.iter().any(|p| {
                p.node.as_ref().is_some_and(|path| {
                    let mut q = vec![];
                    find_child(at_ref(&node, path), e, &mut q)
                })
            });
            if found {
                self.ids.name(e);
            }
        }
        // the kit (PostCreateSeal): InitItemModel("null", "null"), then each of the type's weapons
        // SetItem takes (an id the list holds; the padding EQUIP_END and EQUIP_NONE take none),
        // its model named by its fire class
        let mut kit = vec![];
        let mut items = vec![];
        let mut item_counts = vec![];
        if !self.weapons.is_empty() {
            kit.push(self.item_model(assets, b"null", b"null"));
            for w in &t.weapons {
                let Some((_, id, model)) = self.weapons.iter().find(|x| x.0 == w.0).cloned() else { continue };
                if id == 254 || id == 255 {
                    continue;
                }
                let name = item_node_name(fire_class(id));
                kit.push(self.item_model(assets, &model, name));
                items.push(id);
                item_counts.push((w.2, w.3));
            }
        }
        // Create: a player's camera-effects node
        if control == Control::Player {
            let mut fx = Node::new(nd::Kind::Node, b"camera_effects".to_vec(), nd::default_params());
            fx.set_flags(fx.flags() & !(F_HAS_DI | F_HAS_VISUALS));
            fx.unset = crate::world::F_MTX_IS_IDENTITY; // a node the game makes: as allocated
            nd::add_child(&mut node, fx);
        }
        // TeleportTo(m): the node's matrix
        node.set_matrix(m);
        let mut seal = Seal {
            ty,
            control,
            node,
            mesh,
            parts,
            aux,
            bind: None,
            kit,
            items,
            item_counts,
        };
        // func_0058C600's bind: the type's first anim set standing, the top blend's first anim
        // posing the parts at frame 0 (the nodes keep theirs until a tick's OrientParts)
        if let (Some(sets), Some(motion)) = (&self.animsets, &self.motion) {
            seal.bind = Some(sets.creation_script(&t.anim_sets, motion).map_err(|e| e.to_string()));
            if let Some(Ok((a, c))) = &seal.bind {
                let common = if *a == 0 { &motion.common.commons[*c] } else { &motion.map.as_ref()?.commons[*c] };
                seal.pose_at(common, 0, 0.0, false, false)?;
                // (the weapons' parts had their new nodes at the bind: posed too)
                seal.pose_items_at(common, 0, 0.0)?;
            }
        }
        Some(seal)
    }

    /// `CBody::BodySetup`: a part for each node whose name has a part id, filed by it; a node
    /// without one ends its branch. The pose read back (`ReadParts`) is not kept here.
    fn body_setup(&mut self, tree: &Node, path: &[usize], parent: i32, parts: &mut [Option<Part>]) {
        let n = at_ref(tree, path);
        let id = self.ids.part(&n.name);
        if id < 0 {
            return;
        }
        if (id as usize) < parts.len() {
            parts[id as usize] = Some(Part {
                id,
                node: Some(path.to_vec()),
                name: Some(n.name.clone()),
                parent: if parent < 0 { -2 } else { parent },
                live: true,
                pos: [0.0; 3],
                rot: [0.0, 0.0, 0.0, 1.0],
                known: false,
            });
        }
        for i in 0..n.children.len() {
            let mut p = path.to_vec();
            p.push(i);
            self.body_setup(tree, &p, id, parts);
        }
    }

    /// The clone's levels: Clone's (the source's first, at 1e12), then CreateLODs' AddLOD for
    /// each LOD model with one mesh visual, the level before it given the distance squared.
    fn mesh_lods(&self, assets: &Assets, world: &World, node: &Node, t: &CharType) -> Option<MeshLods> {
        let head_of = |n: &Node| -> Option<(Vec<u8>, (usize, usize, usize))> {
            let h = n.mesh.as_ref()?;
            let mdl = n.visuals.first()?.borrow().mdl?;
            let m = world.mdls.iter().find(|m| m.id == mdl)?;
            let mut b = m.head(h.head)?.to_vec();
            b[8..12].copy_from_slice(&[0; 4]);
            Some((b, (mdl, h.head, h.block)))
        };
        let (h0, s0) = head_of(node)?;
        let mut lods = vec![(1e12f32, h0)];
        let mut src = vec![s0];
        let mut textures: Vec<u32> = vec![];
        let add = |textures: &mut Vec<u32>, n: &Node| {
            for &x in &n.visuals[0].borrow().textures {
                if !textures.contains(&x) {
                    textures.push(x);
                }
            }
        };
        add(&mut textures, node);
        let matrices = node.mesh.as_ref()?.matrices;
        let mut palette = matrices;
        let grow = |h: &[u8], p: &mut u32| {
            for q in h.chunks(16).skip(1) {
                if q[2] == 9 {
                    let idx = u32::from_le_bytes(q[4..8].try_into().unwrap());
                    *p = (*p).max(idx + 1);
                }
            }
        };
        grow(&lods[0].1, &mut palette);
        for l in &t.lods {
            let Some((ml, mm)) = assets.find_model(&l.file) else { continue };
            let lm = &assets.libs[ml].models[mm].node;
            if lm.visuals.len() == 1 && node.visuals.len() == 1 && lm.is_mesh() && node.is_mesh() {
                let (h, s) = head_of(lm)?;
                grow(&h, &mut palette);
                add(&mut textures, lm);
                let k = lods.len();
                lods.push((1e12, h));
                src.push(s);
                lods[k - 1].0 = l.dist * l.dist;
            }
        }
        Some(MeshLods {
            lods,
            palette,
            matrices,
            src,
            textures,
        })
    }
}

impl Seal {
    /// Lane pworld3: the kit's first frame on the body's tree (`CZKit::FirstFrame`'s `ChangeItemModel(_, _, 0, true)`,
    /// seal_kit.cpp): item 0 a rifle's (fire class 1) -- ChangeToRifleMode(true): ReParentToRifle gives the rifle part
    /// the kit's primary model (`m_itemptr[index + 1]`; with no primary, index -1 takes `m_itemptr[0]`, the "null"
    /// model) and the pistol part the secondary's, each hung on its parent's node (the rifle the right hand's, the
    /// pistol the right thigh's), not live, the pistol made gear (SetPartAsGear: `gear[2]`'s offset and rotation,
    /// Oriented onto its node); else ChangeToPistolMode(true): the pistol into the right hand, the rifle onto the
    /// lower spine and made gear (`gear[1]`). The models stay as made (the unit matrix) until OrientParts. `gear`:
    /// [`crate::chars`]' rifle and pistol gears ([None, rifle, pistol]). Refused (Err): no kit made (the weapons not
    /// loaded); a launcher model to hang (ReParentTo*'s third arm, the launcher's gear: not modelled). Returns the
    /// models hung -- 0 for an unarmed SEAL (no item 0 or 1: FirstFrame changes no part).
    pub fn kit_first_frame(&mut self, gear: [Option<([f32; 3], [f32; 4])>; 3]) -> Result<usize, String> {
        if self.kit.is_empty() {
            return Err("no kit made (Cast::weapons not loaded)".into());
        }
        if self.items.is_empty() {
            // an unarmed SEAL (the kit made, no weapon taken): FirstFrame calls no ChangeItemModel
            return Ok(0);
        }
        let index = |c: u8| self.items.iter().position(|&i| fire_class(i) == c).map(|i| i as i64).unwrap_or(-1);
        let (pi, si, li) = (index(1), index(2), index(4));
        let model = |i: i64| self.kit.get((i + 1) as usize).cloned().flatten();
        let rifle_class = fire_class(self.items[0]) == 1;
        if model(li).is_some() {
            return Err("a launcher's model to hang (the launcher's gear not modelled)".into());
        }
        let rm = if rifle_class || pi != -1 { model(pi) } else { None };
        let pm = if rifle_class || si != -1 { model(si) } else { None };
        let part_path = |s: &Seal, n: &[u8]| s.parts.iter().flatten().find(|p| p.name.as_deref() == Some(n)).and_then(|p| Some((p.id, p.node.clone()?)));
        let (rifle, pistol) = ((BODY_OBJECTS - 4) as usize, (BODY_OBJECTS - 3) as usize);
        let mut hung = 0;
        let mut hang = |s: &mut Seal, id: usize, m: Option<Node>, parent: &[u8], as_gear: Option<([f32; 3], [f32; 4])>| -> Result<(), String> {
            let Some(mut m) = m else { return Ok(()) };
            let (pid, ppath) = part_path(s, parent).ok_or_else(|| format!("no {} part", String::from_utf8_lossy(parent)))?;
            if let Some((o, q)) = as_gear {
                let mut mm = m.matrix();
                mm[12..15].copy_from_slice(&o);
                quat_to_matrix(&q, &mut mm);
                m.set_matrix(&mm);
            }
            let pn = at(&mut s.node, &ppath);
            nd::add_child(pn, m);
            let mut path = ppath;
            path.push(pn.children.len() - 1);
            if let Some(Some(p)) = s.parts.get_mut(id) {
                p.node = Some(path);
                p.parent = pid;
                p.live = false;
                if let Some((o, q)) = as_gear {
                    p.pos = o;
                    p.rot = q;
                }
            }
            hung += 1;
            Ok(())
        };
        if rifle_class {
            hang(self, rifle, rm, b"rhand", None)?;
            hang(self, pistol, pm, b"rthigh", gear[2])?;
        } else {
            hang(self, pistol, pm, b"rhand", None)?;
            hang(self, rifle, rm, b"spinelo", gear[1])?;
        }
        Ok(hung)
    }
}

impl Seal {
    /// What `CWorld::AddTextureAssetCharacter("clib", n)` (PreCreateSeal: before the body, the gear
    /// and the eyes) gathers with `FindMeshTextures(n, false, &list)`: every visual's
    /// `m_dynTexList` -- the clone's for the mesh -- and after each, a visual's resolved specular
    /// material's texture (the world's specular map when the band has none), down the tree in
    /// preorder; the gear the constructor adds later left out. Texture ids in the order they are
    /// added (each list's `Add` keeps a texture once: the caller's list does). `None` where the
    /// game reads a null handle (a material past the table, a band wanting a specular map the world
    /// has none of).
    pub fn mesh_textures(&self, world: &World) -> Option<Vec<u32>> {
        let gear: Vec<&Vec<usize>> = self.aux.iter().filter_map(|p| p.node.as_ref()).collect();
        let mut out = vec![];
        fn walk(n: &Node, path: &mut Vec<usize>, root_mesh: Option<&[u32]>, gear: &[&Vec<usize>], world: &World, out: &mut Vec<u32>) -> Option<()> {
            if gear.iter().any(|g| g.as_slice() == path.as_slice()) {
                return Some(());
            }
            for (i, v) in n.visuals.iter().enumerate() {
                let v = v.borrow();
                match (i, path.is_empty(), root_mesh) {
                    (0, true, Some(t)) if v.ty == 1 => out.extend_from_slice(t),
                    _ => out.extend_from_slice(&v.textures),
                }
                let mat = v.vparams.map_or(0, |p| p[7]);
                if mat != 0 {
                    let m = world.materials.get(mat as usize - 1)?;
                    if m.ty() == 2 {
                        out.push(match m.tex {
                            Some(t) => t,
                            None => world.spec_map_texture?,
                        });
                    }
                }
            }
            for (k, c) in n.children.iter().enumerate() {
                path.push(k);
                walk(c, path, root_mesh, gear, world, out)?;
                path.pop();
            }
            Some(())
        }
        let mesh = self.mesh.as_ref().map(|m| m.textures.as_slice());
        walk(&self.node, &mut vec![], mesh, &gear, world, &mut out)?;
        Some(out)
    }

    /// The SEAL's node a child of the world (`CWorld::AddChild`: appended, `m_grid.Insert`) and
    /// moved in the grid by TeleportTo's `SetMatrix` (`UpdateGrid`: removed, added again from its
    /// matrix and its own box) -- the grid as op 18 sees it after op 25. Its index among the
    /// world's children.
    pub fn enter_world(&self, world: &mut World) -> usize {
        let i = world.tree.children.len();
        world.tree.children.push(self.node.clone());
        if let Some(m) = &self.mesh {
            world.clones.insert(i, m.clone());
        }
        if self.control == Control::Player {
            // PostCreateSeal: `data_003DF138` (on in the image) and no `m_shadow_node` yet --
            // AddShadow: the render map on the next shadow texture, listed as a light map too
            world.shadows += 1;
            let m = crate::world::RenderMap::new(world, i);
            world.render_maps.push(m);
        }
        world.cells.remove(i);
        world.cells.insert(i, &self.node.matrix(), &self.node.bbox());
        i
    }
}
