//! The equipment the front end's scripts read and choose: the weapon list (`zweapon/zwep_reader.cpp`
//! ZWepReader::Read over `zweapon.rdr`, `zwep_weapon.cpp` GetWeaponId / GetIDType / GetEnableValve,
//! `zwep_list.cpp`), the custom character types a mission's `UiVehicles` makes
//! (`zfts/fts_mission.cpp` CreateCustomCharTypes, UpdateCharWeaponUiVars; `zchar/char_type.cpp`
//! the type's `default_weapons`, PadWeaponSlots; `zchar/vehicle_rdr.cpp` vehicles.rdr's entries),
//! and the UI variables (`zui/zui_var.cpp` CUIVarManager, `zui_cleanup.cpp` CUIVariableSpec).
//!
//! The handlers that walk the selected characters (`zanim/zanim_menu.cpp` CSelectedCharsItr and
//! the equipment commands) are [`Loadouts`]' methods; their valves go through the caller's
//! [`Zanim`](crate::exec::Zanim).

use crate::exec::Zanim;
use gamez::rdr::{self, Value};

/// `EQUIP_NONE`, `EQUIP_END` (a weapon's second slot's padding).
pub const NONE: u8 = 255;
pub const END: u8 = 254;

/// A ZWEAPON entry as the menus read it.
#[derive(Clone, Debug, PartialEq)]
pub struct Weapon {
    /// `InternalName` (`GetName`: what GetWeaponId compares, with strcmp).
    pub name: Vec<u8>,
    /// `DisplayName` (`GetDescription`).
    pub display: Vec<u8>,
    /// `Description` (+0xC, `func_003D2820`: what UpdateCharWeaponUiVars writes).
    pub description: Vec<u8>,
    /// `ID` (0 when absent).
    pub id: u8,
    /// `SlotCost` (1 when absent; `func_003C5970`).
    pub slot_cost: i32,
}

/// `CZWeapon::m_listWeapons`, in the file's order.
#[derive(Clone, Debug, Default)]
pub struct Weapons {
    pub list: Vec<Weapon>,
}

impl Weapons {
    /// `ZWepReader::Read`'s ZWEAPON entries (`ReadWeapon`: "NOT FOUND" for a missing name).
    pub fn read(rdr: &Value) -> Weapons {
        let mut list = vec![];
        if let Some(arr) = rdr::findtag(rdr, b"ZWEAPON").and_then(|f| f.value()) {
            for e in arr.items() {
                let s = |tag: &[u8]| rdr::find_string(e, tag).flatten().map_or(b"NOT FOUND".to_vec(), <[u8]>::to_vec);
                let (mut id, mut cost) = ([0i32], [1i32]);
                if !rdr::find_int(e, b"ID", &mut id) {
                    id[0] = 0;
                }
                if !rdr::find_int(e, b"SlotCost", &mut cost) {
                    cost[0] = 1;
                }
                list.push(Weapon {
                    name: s(b"InternalName"),
                    display: s(b"DisplayName"),
                    description: s(b"Description"),
                    id: id[0] as u8,
                    slot_cost: cost[0],
                });
            }
        }
        Weapons { list }
    }

    /// `CZWeapon::GetWeaponId`: the goggles' two ids of their own, else the list's first of the name.
    pub fn id(&self, name: Option<&[u8]>) -> u8 {
        let Some(n) = name else { return NONE };
        if n.eq_ignore_ascii_case(b"NVG") {
            191
        } else if n.eq_ignore_ascii_case(b"BINOCULARS") {
            190
        } else {
            self.list.iter().find(|w| w.name == n).map_or(NONE, |w| w.id)
        }
    }

    /// `CZWeaponList::GetWeapon(EQUIP_ITEM)`: the first of the id.
    pub fn get(&self, id: u8) -> Option<&Weapon> {
        self.list.iter().find(|w| w.id == id)
    }

    /// `func_003D3750`: the slots an item takes, 1 for an unknown one.
    pub fn slots(&self, id: u8) -> i32 {
        self.get(id).map_or(1, |w| w.slot_cost)
    }
}

/// `CZWeapon::GetIDType`: the item's class, from its range of ids.
pub fn id_type(item: u8) -> u8 {
    const STARTS: [u8; 17] = [4, 31, 51, 81, 91, 101, 121, 141, 145, 151, 171, 185, 190, 201, 205, 230, 254];
    for w in STARTS.windows(2) {
        if item >= w[0] && item < w[1] {
            return w[0];
        }
    }
    254
}

/// `IsPrimaryType` / `IsSecondaryType` / `IsLauncherType` of the item's class.
pub fn is_primary(item: u8) -> bool {
    matches!(id_type(item), 31 | 51 | 81 | 91 | 141 | 101)
}
pub fn is_secondary(item: u8) -> bool {
    id_type(item) == 4
}
pub fn is_launcher(item: u8) -> bool {
    id_type(item) == 145
}

/// `CZWeapon::GetMenuValue`: an item's place in the weapon menus (what `UiWeapon` and the
/// selection valves hold), -1 for none.
pub fn menu_value(item: u8) -> i32 {
    const VALUES: &[(u8, i32)] = &[(4, 80), (5, 81), (6, 77), (7, 82), (8, 78), (11, 83), (12, 84), (13, 85), (14, 79), (15, 75), (16, 76), (31, 3), (33, 2), (34, 23), (37, 9), (38, 32), (51, 1), (52, 24), (54, 18), (57, 8), (58, 4), (59, 5), (60, 7), (61, 19), (62, 20), (63, 33), (64, 30), (65, 29), (66, 31), (67, 65), (68, 28), (81, 26), (83, 25), (84, 27), (91, 11), (92, 12), (101, 15), (102, 10), (103, 17), (104, 34), (105, 14), (106, 13), (121, 36), (122, 49), (123, 39), (126, 37), (127, 53), (128, 58), (141, 252), (142, 22), (143, 21), (145, 50), (146, 51), (151, 42), (152, 54), (153, 41), (158, 38), (171, 43), (173, 44), (175, 45), (176, 48), (178, 47), (179, 46), (181, 55), (182, 56), (183, 57), (185, 254), (186, 40), (194, 35), (195, 52), (254, 255), (255, 0)];
    VALUES.iter().find(|v| v.0 == item).map_or(-1, |v| v.1)
}

/// `CZWeapon::GetEnableValve`'s names, by item (the rest have none).
const ENABLE_VALVES: &[(u8, &str)] = &[
    (4, "Enable_fiveseven"),
    (5, "Enable_beretta_m9"),
    (6, "Enable_Sig226"),
    (7, "Enable_desert_eagle"),
    (8, "Enable_HkP9s"),
    (12, "Enable_P228"),
    (13, "Enable_SR1_Gyurza"),
    (14, "Enable_glock18"),
    (15, "Enable_Mark23"),
    (16, "Enable_mark23sd"),
    (31, "Enable_mp5"),
    (33, "Enable_mp5sd"),
    (34, "Enable_FNP"),
    (37, "Enable_uzi"),
    (38, "Enable_MP5K"),
    (51, "Enable_M16"),
    (52, "Enable_M16203"),
    (54, "Enable_m4Acarbine"),
    (57, "Enablesig_commando"),
    (58, "Enable_ak47"),
    (59, "Enable_aks74"),
    (60, "Enable_m14_gun"),
    (61, "Enable_m4Acarbine_203"),
    (62, "Enable_M4A1_SD"),
    (63, "Enable_F2000"),
    (64, "Enable_SA-80"),
    (65, "Enable_AK105"),
    (66, "Enable_OC14"),
    (67, "Enable_552SD"),
    (68, "Enable_STEYR"),
    (81, "Enable_spas"),
    (83, "Enable_jack"),
    (84, "Enable_870"),
    (91, "Enable_m60e"),
    (92, "Enable_m63a"),
    (101, "Enable_barret_lightm82A1"),
    (102, "Enable_remington700"),
    (103, "Enable_EquipmcmillanM87"),
    (104, "Enable_Dragonov"),
    (105, "Enable_stoner_sr25_SD"),
    (106, "Enable_stoner_sr25"),
    (121, "Enable_frag"),
    (122, "Enable_smoke"),
    (123, "Enable_flash"),
    (124, "Enable_phos"),
    (126, "Enable_HEgren"),
    (127, "Enable_red_smoke"),
    (142, "Enable_mglmk1"),
    (143, "Enable_m79"),
    (145, "Enable_LAW"),
    (146, "Enable_RPG"),
    (151, "Enable_c4"),
    (152, "Enable_satchel"),
    (153, "Enable_claymore"),
    (158, "Enable_pmn"),
    (171, "Enable_203HE"),
    (172, "Enable_203ILL"),
    (173, "Enable_203SMK"),
    (175, "Enable_203FRAG"),
    (176, "Enable_GLHE"),
    (178, "Enable_GLSMK"),
    (179, "Enable_GLFRAG"),
    (181, "Enable_F2000HE"),
    (182, "Enable_F2000SMK"),
    (183, "Enable_F2000FRAG"),
    (186, "Enable_RPG"),
    (194, "Enable_2xammo"),
    (195, "Enable_ThermScope"),
];

/// The item's enable valve's name (`GetEnableValve`'s `CValve::GetByName`).
pub fn enable_valve(item: u8) -> Option<&'static str> {
    ENABLE_VALVES.iter().find(|e| e.0 == item).map(|e| e.1)
}

/// `CCharacterWeap`: the item, its ammunition (by name: the ids are not compared), the counts.
#[derive(Clone, Debug, PartialEq)]
pub struct CharWeap {
    pub id: u8,
    pub ammo: Option<Vec<u8>>,
    pub ammo_count: i32,
    pub mag_count: i32,
}

impl CharWeap {
    /// The default constructor (zchar.h's inline): no item, no ammunition.
    pub fn none() -> CharWeap {
        CharWeap { id: NONE, ammo: None, ammo_count: 0, mag_count: 0 }
    }
}

/// `GetCustomCharTypeName(i)`: data_003F02B0's 32 names, `UiCharType1` to `UiCharType32`.
pub fn custom_type_name(i: usize) -> Option<String> {
    (i < 32).then(|| format!("UiCharType{}", i + 1))
}

/// A UI variable's value (`_zrdr`'s types the menus use: 1 an int, 2 a real, 3 a string).
#[derive(Clone, Debug, PartialEq)]
pub enum UiValue {
    None,
    Int(i32),
    Real(f32),
    Str(Vec<u8>),
}

/// `CUIVarManager`: the variables by name, each with its longevity (zui.h's UIVAR_LONGEVITY:
/// `Add` only raises it, and a value is not set over a PERSISTENT or PERMANENT one).
#[derive(Clone, Debug, Default)]
pub struct UiVars {
    pub vars: Vec<(Vec<u8>, UiValue, u8)>,
}

/// zui.h's `UIVL_TEMPORARY`, `UIVL_PERMANENT`, `UIVL_PERSISTENT` (`UIVL_DORMANT` 0).
pub const UIVL_TEMPORARY: u8 = 1;
pub const UIVL_PERMANENT: u8 = 2;
pub const UIVL_PERSISTENT: u8 = 3;

impl UiVars {
    pub fn find(&self, name: &[u8]) -> Option<&UiValue> {
        self.vars.iter().find(|v| v.0 == name).map(|v| &v.1)
    }
    /// The string of a string variable.
    pub fn string(&self, name: &[u8]) -> Option<&[u8]> {
        match self.find(name) {
            Some(UiValue::Str(s)) => Some(s),
            _ => None,
        }
    }
    /// `Add(name, value, longevity)`: found, its value set (not over a persistent or permanent
    /// one); else made with the value.
    pub fn add(&mut self, name: &[u8], value: Option<UiValue>, longevity: u8) {
        if let Some(v) = self.vars.iter_mut().find(|v| v.0 == name) {
            if let Some(x) = value {
                if v.2 != UIVL_PERSISTENT && v.2 != UIVL_PERMANENT {
                    v.1 = x;
                }
            }
            v.2 = v.2.max(longevity);
        } else {
            self.vars.push((name.to_vec(), value.unwrap_or(UiValue::None), longevity));
        }
    }
    /// `*Add(name, 0, longevity) = str` (`CUIVariable::operator=(const char *)`).
    pub fn set_str(&mut self, name: &[u8], s: &[u8], longevity: u8) {
        self.add(name, None, longevity);
        if let Some(v) = self.vars.iter_mut().find(|v| v.0 == name) {
            v.1 = UiValue::Str(s.to_vec());
        }
    }
    /// A `UiVars` list's specs added (`CUIVariableSpec`: NAME, VALUE -- a one-item array's item --,
    /// LONGEVITY).
    pub fn add_specs(&mut self, list: &Value) {
        for it in list.items() {
            let Some(name) = rdr::find_string(it, b"NAME").flatten().map(<[u8]>::to_vec) else { continue };
            let mut value = rdr::findtag(it, b"VALUE").and_then(|f| f.value());
            if let Some(v) = value {
                if v.is_array() && v.count() == 1 {
                    value = v.item(0);
                }
            }
            let value = value.map(|v| {
                if let Some(s) = v.string() {
                    UiValue::Str(s.to_vec())
                } else if v.ty == 1 {
                    UiValue::Int(v.int())
                } else if v.ty == 2 {
                    UiValue::Real(v.real())
                } else {
                    UiValue::None
                }
            });
            let lg = match rdr::find_string(it, b"LONGEVITY").flatten() {
                Some(l) if l.eq_ignore_ascii_case(b"PERSISTENT") => UIVL_PERSISTENT,
                Some(l) if l.eq_ignore_ascii_case(b"PERMANENT") => UIVL_PERMANENT,
                _ => UIVL_TEMPORARY,
            };
            self.add(&name, value, lg);
        }
    }
}

/// The custom character types (`UiCharType<n>`), each a copy of its vehicle entry's character's
/// weapons, padded; the default types' names (`g_arrDefCharTypeNames`).
#[derive(Clone, Debug, Default)]
pub struct Loadouts {
    pub custom: Vec<Option<Vec<CharWeap>>>,
    pub def_names: Vec<Vec<u8>>,
    /// `data_003DD060[i].a`: what a character's slot held before a choice put a companion in it.
    pub saved: Vec<u8>,
}

/// The six UI variables of a custom type's weapons (`UpdateCharWeaponUiVars`' table).
const DESCR: [&str; 6] = ["PrimaryWeaponDescr", "SecondaryWeaponDescr", "Equip1Descr", "Equip2Descr", "Equip3Descr", "Equip4Descr"];

impl Loadouts {
    pub fn new() -> Loadouts {
        Loadouts { custom: vec![None; 32], def_names: vec![vec![]; 32], saved: vec![NONE; 32] }
    }

    /// `CreateCustomCharTypes(m_vehicle_rdr, rdr)` (offline): for each `UiVehicles` item, the
    /// vehicle entry its `Name` names (strcasecmp), that entry's character type copied as
    /// `UiCharType<i+1>`, its weapons padded, its UI variables written. `char_weapons` is a type's
    /// weapons by name (`GetByNameMod`: none for a type not there). A type made by an earlier
    /// mission is kept (Create answers 0 for it: see the body).
    pub fn create_custom(
        &mut self,
        mission: &Value,
        vehicles: Option<&Value>,
        char_weapons: &dyn Fn(&[u8]) -> Option<Vec<CharWeap>>,
        weapons: &Weapons,
        vars: &mut UiVars,
    ) -> Result<(), String> {
        for n in self.def_names.iter_mut() {
            n.clear();
        }
        let Some(list) = rdr::findtag(mission, b"UiVehicles").and_then(|f| f.value()) else { return Ok(()) };
        let count = if list.is_array() { list.count() } else { 0 };
        for i in 0..count {
            if i >= 32 {
                break;
            }
            let want = list.item(i).and_then(|it| rdr::find_string(it, b"Name").flatten());
            let entry = vehicles.and_then(|v| v.item(0)).and_then(|l| {
                let w = want?;
                l.items().iter().find(|e| rdr::find_string(e, b"name").flatten().is_some_and(|n| n.eq_ignore_ascii_case(w)))
            });
            let Some(entry) = entry else { continue };
            // CVehicleRdrEntry::Load: "character", else "vehicle"
            let base = rdr::find_string(entry, b"character")
                .flatten()
                .or_else(|| rdr::find_string(entry, b"vehicle").flatten())
                .unwrap_or(b"")
                .to_vec();
            self.def_names[i] = base.clone();
            if self.custom[i].is_some() {
                // Create answers 0 for a type that is there (the briefing sets the mission again
                // after the cinematic did): `custom->m_custom = 1` and PadWeaponSlots then go
                // through a null pointer -- the image's low memory (the port maps it; its run goes
                // on), taken here as an empty vector: the type kept as it is, its UI variables
                // written again
                self.update_ui_vars(i, weapons, vars);
                continue;
            }
            let mut w = char_weapons(&base).unwrap_or_default();
            pad_weapon_slots(&mut w, weapons);
            self.custom[i] = Some(w);
            self.update_ui_vars(i, weapons, vars);
        }
        Ok(())
    }

    /// `UpdateCharWeaponUiVars(i)`: the first six weapons' descriptions ("(unknown)" for an item
    /// the list does not hold), "<NONE>" for the rest.
    pub fn update_ui_vars(&self, i: usize, weapons: &Weapons, vars: &mut UiVars) {
        if i >= 8 {
            return;
        }
        let Some(Some(list)) = self.custom.get(i) else { return };
        let mut n = 0;
        for w in list.iter().take(6) {
            let d = weapons.get(w.id).map_or(b"(unknown)".to_vec(), |x| x.description.clone());
            vars.set_str(format!("Char{}{}", i + 1, DESCR[n]).as_bytes(), &d, UIVL_TEMPORARY);
            n += 1;
        }
        for k in n..6 {
            vars.set_str(format!("Char{}{}", i + 1, DESCR[k]).as_bytes(), b"<NONE>", UIVL_TEMPORARY);
        }
    }

    /// `CSelectedCharsItr(valve)`'s walk: the indices of the valve's mask whose custom type is there.
    pub fn selected(&self, z: &Zanim, valve: &[u8]) -> Vec<usize> {
        let mask = z.valve_by_name(valve).map_or(0, |v| z.valves[v].value as u32);
        (0..32).filter(|&i| mask & (1 << i) != 0 && self.custom[i].is_some()).collect()
    }

    fn slot_item(&self, c: usize, slot: usize) -> u8 {
        self.custom[c].as_ref().and_then(|w| w.get(slot)).map_or(NONE, |w| w.id)
    }

    /// `FindItemSlot`: the first of the item past `skip` among the first five, or -1.
    pub fn find_item_slot(&self, c: usize, item: u8, skip: i32) -> i32 {
        let w = self.custom[c].as_deref().unwrap_or(&[]);
        w.iter().take(5).enumerate().find(|(i, x)| x.id == item && *i as i32 != skip).map_or(-1, |(i, _)| i as i32)
    }

    /// The enable valve's value, when the item has one and it is there.
    fn enable_value(z: &Zanim, item: u8) -> Option<u16> {
        enable_valve(item).and_then(|n| z.valve_by_name(n.as_bytes())).map(|v| z.valves[v].value)
    }

    /// `IsSlotLocked`.
    pub fn is_slot_locked(&self, z: &Zanim, c: usize, slot: usize, item: u8) -> bool {
        let cur = self.slot_item(c, slot);
        let def = Self::enable_value(z, cur);
        if cur == item {
            return false;
        }
        cur == 141
            || cur == 185
            || (cur == 186 && self.find_item_slot(c, cur, slot as i32) == -1)
            || cur == END
            || def.is_some_and(|v| v & 0x30 != 0)
    }

    /// `AnySlotLocked`.
    pub fn any_slot_locked(&self, z: &Zanim, slot: usize, item: u8) -> bool {
        self.selected(z, b"UiCharSet").into_iter().any(|c| self.is_slot_locked(z, c, slot, item))
    }

    /// `SelCharsHaveLockedEquip(equip)`: `UiCharLocked` the mask of the characters (all four
    /// offline) whose slot `equip + 2` is locked; whether any selected one's is.
    pub fn sel_chars_have_locked_equip(&self, z: &mut Zanim, equip: usize) -> Option<bool> {
        let slot = equip + 2;
        let set = z.valve_by_name(b"UiCharSet")?; // (GetByName's null: the game faults)
        let mask = z.valves[set].value;
        z.set_valve(set, 15);
        let locked = z.valve_create(b"UiCharLocked", 1);
        z.set_valve(locked, 0);
        let mut bit = 1u16;
        for c in self.selected(z, b"UiCharSet") {
            let cur = self.slot_item(c, slot);
            let def = Self::enable_value(z, cur);
            if (cur == 186 && self.find_item_slot(c, cur, slot as i32) == -1)
                || cur == 185
                || cur == 141
                || cur == END
                || def.is_some_and(|v| v & 0x30 != 0)
            {
                let v = z.valves[locked].value;
                z.set_valve(locked, (v.wrapping_add(bit)) as i32);
            }
            bit <<= 1;
        }
        z.set_valve(set, mask as i32);
        Some(self.any_slot_locked(z, slot, NONE))
    }

    /// `UpdateSelItemValves`: from the first selected character, its weapons padded to five
    /// (`SetupCharacterWeapon(EQUIP_NONE)`), each slot's item's menu value into `primsel`, `secsel`,
    /// `equip1sel`-`equip3sel` (made TEMP when missing); false with nothing selected. A sixth slot
    /// would set through a null valve (none on the disc's types: refused).
    pub fn update_sel_item_valves(&mut self, z: &mut Zanim) -> Result<bool, String> {
        let Some(&c) = self.selected(z, b"UiCharSet").first() else { return Ok(false) };
        let w = self.custom[c].as_mut().unwrap();
        while w.len() < 5 {
            w.push(CharWeap::none());
        }
        if w.len() > 5 {
            return Err(format!("UpdateSelItemValves over {} weapons (a null valve past the fifth)", w.len()));
        }
        const NAMES: [&[u8]; 5] = [b"primsel", b"secsel", b"equip1sel", b"equip2sel", b"equip3sel"];
        for (i, x) in w.iter().enumerate() {
            let v = z.valve_by_name(NAMES[i]).unwrap_or_else(|| z.valve_create(NAMES[i], 2));
            z.set_valve(v, menu_value(x.id));
        }
        Ok(true)
    }

    /// `UIDoAllSelCharsHaveWeapon`: whether every selected character carries one of the items
    /// the argument lists, anywhere in its weapons.
    pub fn sel_chars_have_weapon(&self, z: &Zanim, arg: &[u8], weapons: &Weapons) -> bool {
        let items = word_list(arg).into_iter().map(|w| weapons.id(Some(&w))).collect::<Vec<_>>();
        self.selected(z, b"UiCharSet")
            .into_iter()
            .all(|c| self.custom[c].as_deref().unwrap_or(&[]).iter().any(|w| items.contains(&w.id)))
    }

    /// `CanTakeItem(item, character)`.
    pub fn can_take_item(&self, c: usize, item: u8) -> bool {
        let primary = self.slot_item(c, 0);
        let m203 = primary == 52 || primary == 61; // CZFTSWeapon::IsM203Weapon
        !((id_type(primary) != 101 && item == 195)
            || (item == 186 && self.find_item_slot(c, 146, -1) == -1)
            || (item == 146 && self.find_item_slot(c, 146, -1) != -1)
            || (item == 145 && self.find_item_slot(c, 145, -1) != -1)
            || (!m203 && primary != 142 && matches!(item, 171 | 173 | 175))
            || (primary != 143 && matches!(item, 176 | 178 | 179))
            || (primary != 63 && matches!(item, 181 | 182 | 183)))
    }

    /// `UICanCharactersSelectUIWeapon`: the first item below EQUIP_END whose menu value `UiWeapon`
    /// holds (254 past them: the loop's last), and whether every selected character may take it.
    pub fn can_characters_select_ui_weapon(&self, z: &Zanim) -> bool {
        let Some(v) = z.valve_by_name(b"UiWeapon") else { return false };
        let want = z.valves[v].value as i32;
        let item = (0..254u8).find(|&i| menu_value(i) == want).unwrap_or(253);
        self.selected(z, b"UiCharSet").into_iter().all(|c| self.can_take_item(c, item))
    }

    /// `SelCharsHaveEquip(equip)`: whether every selected character's slot `equip + 2` holds one
    /// of the items the argument lists (words split at spaces and commas).
    pub fn sel_chars_have_equip(&self, z: &Zanim, equip: usize, arg: &[u8], weapons: &Weapons) -> bool {
        let items = word_list(arg).into_iter().map(|w| weapons.id(Some(&w))).collect::<Vec<_>>();
        let slot = equip + 2;
        self.selected(z, b"UiCharSet").into_iter().all(|c| items.contains(&self.slot_item(c, slot)))
    }
}

/// `CWordList`'s words: spaces and commas between them skipped, a word read up to a comma or the
/// end (spaces inside kept).
pub fn word_list(text: &[u8]) -> Vec<Vec<u8>> {
    let mut out = vec![];
    let mut pos = 0;
    let sep = |c: u8| c == b' ' || c == b',';
    loop {
        while pos < text.len() && sep(text[pos]) {
            pos += 1;
        }
        if pos >= text.len() {
            break;
        }
        let start = pos;
        while pos < text.len() && text[pos] != b',' {
            pos += 1;
        }
        out.push(text[start..pos].to_vec());
    }
    out
}

/// `CCharacterWeapList::PadWeaponSlots`: a weapon taking more than one slot (its class not 145)
/// followed by an `EQUIP_END` for each slot past its first (`InsertWeapon`: each moved up by one).
pub fn pad_weapon_slots(w: &mut Vec<CharWeap>, weapons: &Weapons) {
    let mut i = 0;
    while i < w.len() {
        let item = w[i].id;
        if id_type(item) != 145 {
            let slots = weapons.slots(item);
            for j in 0..(slots - 1).max(0) as usize {
                // SetupCharacterWeapon(EQUIP_END): the item, no ammunition
                let e = CharWeap { id: END, ammo: None, ammo_count: 0, mag_count: 0 };
                let at = (i + j + 1).min(w.len());
                w.insert(at, e);
            }
        }
        i += 1;
    }
}

/// A character type's `default_weapons` as `CCharacterType::Parse` keeps them: each `wep_name`'s
/// id, an unknown one dropped.
pub fn type_weapons(t: &gamez::chars::CharType, weapons: &Weapons) -> Vec<CharWeap> {
    t.weapons
        .iter()
        .filter_map(|(name, ammo, ac, mc)| {
            let id = weapons.id(Some(name));
            (id != NONE).then(|| CharWeap { id, ammo: ammo.clone(), ammo_count: *ac, mag_count: *mc })
        })
        .collect()
}
