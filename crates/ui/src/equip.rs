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
    /// `Ammo_Capacity` and `NumMags` (0 when absent): what `SetupCharacterWeapon` copies.
    pub ammo_capacity: i32,
    pub num_mags: i32,
    /// `GetDefaultAmmo`: the first `AMMO_TYPES` entry's `NAME` when the ammunition list holds it
    /// (an unknown name is pushed as a null: `AMMO_NONE`).
    pub default_ammo: Option<Vec<u8>>,
    /// `ModelName` ("NOT FOUND" when absent): what `CZKit::InitItemModel` asks the world for.
    pub model: Vec<u8>,
    /// What the kit's fire and reload read (lane S14): `FireWait` (`m_firewait`, 0.1 absent:
    /// GetFireDelay's), `ReloadTime` (`m_reloadtime`, 0 absent: CZSealBody::Reload's rate),
    /// `ReloadDelay` (func_003D2C30 / 2C40, 0.01 absent: SetFireDelay(-1, false)),
    /// `ReloadDelayAfterShot` (func_003D2C10 / 2C20, 0.01 absent), the `ReloadAfterShot` tag
    /// (`m_reloadAfterShot`) and `RecoilPct` (0 absent).
    pub fire_wait: f32,
    pub reload_time: f32,
    pub reload_delay: f32,
    pub reload_delay_after_shot: f32,
    pub reload_after_shot: bool,
    pub recoil_pct: f32,
    /// `Maximum_Range` as read (the reader scales it by the world's scale, OVL1 0x3DFE10).
    pub max_range: f32,
    /// (lane ai19) `m_ai_params` (CZWeapon::AI_PARAMS::Read, zwep_weapon.cpp, from the entry's `ai_params`): the
    /// optimal range (the constructor's 50 .. 1000; `optimal_range`'s two reals only when the first is below the
    /// second) and `hard_min` (the tag present) -- CAiWepHint::GetWeaponAccuracy's.
    pub ai_range: (f32, f32, bool),
    /// (lane aibody16) Sound_Radius as read (0 without it: zwep_reader.cpp), unscaled
    pub sound_radius: f32,
    /// `IconTextureName` ("NOT FOUND" absent; lane hud): the texture the weapon list's Hookup
    /// looks up (`m_icon` only when a loaded library has it) -- the HUD's item icon.
    pub icon: Option<Vec<u8>>,
    /// (lane n37) `FireAnimName` and `HitAnimName` ("NOT FOUND" absent): the weapon list's Hookup takes the anims of those
    /// names (the fire anim, `<name>_zoom` the zoomed one -- GetFireAnim(zoomed) answers that one, null if none) and
    /// `<hit>_<material>` per material.
    pub fire_anim: Vec<u8>,
    pub hit_anim: Vec<u8>,
    /// (lane n37) `DecalSet` ("NODECAL" absent): the decals.rdr set its marks take (GetDecalSetByName, null for none).
    pub decal_set: Vec<u8>,
    /// `MaxFireMode` (0 absent: `m_maxfiremode`) and `m_hasFireModes` as the constructor, then
    /// SetMaxFireMode (every mode up to it) and the `BurstMode` / `SingleMode` / `AutoMode` tags
    /// leave them (HasFireMode: true past mode 4).
    pub max_fire_mode: i32,
    pub has_fire_modes: [bool; 5],
    /// (lane pplayer8) `m_zoommode` (zwep_reader.cpp: `NumZoomModes`, 0 absent; each `ZoomMode<z>`,
    /// -1 absent): the weapon's zoom levels, the scope's states WEAPONDEF1.. (GetZoomRange).
    pub zoom_modes: Vec<f32>,
    /// (lane hud3) `targetmods[3]` (zwep_reader.cpp: `Reticule_Modifiers`' STANCE_STAND, _CROUCH, _PRONE,
    /// each starting from the stance before's; CZFTSWeapon::TargetMods(i) takes i > 2 as 0).
    pub target_mods: [TargetMods; 3],
    /// (lane hud3) `AccBurstCnt_Min` / `_Max` (0xFFFFFF absent) and `m_accuracy_slope` as the four setters
    /// leave it (`(scalar max - min) / float(count max - min)`, 0 for a zero count; the constructor's 0 when
    /// none is read) -- CZKit::Recoil's burst.
    pub acc_burst_min: i32,
    pub acc_burst_max: i32,
    pub acc_slope: f32,
}

/// (lane hud3) `CTargetMods` as CZKit::TickReticule and Recoil read it (the constructor's defaults:
/// zwep_ftsweapon.cpp -- all 0 but `m_target_dilateuponmovementmult` 1, `m_wiggle_report` 1, `m_socom2_6c`
/// (KnockCount, func_003C5A90/5AB0) 3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TargetMods {
    pub knock: f32,
    pub knock_return: f32,
    pub knock_max: f32,
    pub dilate_upon_fire: f32,
    pub dilate_upon_movement: f32,
    pub dilate_upon_movement_mult: f32,
    pub constrict: f32,
    pub min: f32,
    pub max: f32,
    pub knock_count: i32,
    pub wiggle_report: f32,
    /// (lane n37) `m_socom2_4c..68`: the fire's CAppCamera::BeginShake -- x base, rand, decr, dps, then y's (the
    /// constructor's 2, 1, 2, 2000, 1, 1, 2, 250)
    pub shake: [f32; 8],
}

impl Default for TargetMods {
    fn default() -> TargetMods {
        TargetMods {
            knock: 0.0,
            knock_return: 0.0,
            knock_max: 0.0,
            dilate_upon_fire: 0.0,
            dilate_upon_movement: 0.0,
            dilate_upon_movement_mult: 1.0,
            constrict: 0.0,
            min: 0.0,
            max: 0.0,
            knock_count: 3,
            wiggle_report: 1.0,
            shake: [2.0, 1.0, 2.0, 2000.0, 1.0, 1.0, 2.0, 250.0],
        }
    }
}

/// `CZWeapon::m_listWeapons`, in the file's order.
#[derive(Clone, Debug, Default)]
pub struct Weapons {
    pub list: Vec<Weapon>,
    /// `CZAmmo::m_ammolist`: each `ZAMMO` entry's `InternalName` and `ID`, in the file's order.
    pub ammo: Vec<(Vec<u8>, u8)>,
    /// Each ZAMMO entry's `NumProjectilesFired` (1 absent: ReadAmmo), parallel to `ammo`.
    pub ammo_projectiles: Vec<i32>,
}

impl Weapons {
    /// `ZWepReader::Read`'s ZWEAPON entries (`ReadWeapon`: "NOT FOUND" for a missing name).
    pub fn read(rdr: &Value) -> Weapons {
        let mut list = vec![];
        // ReadAmmo: the ZAMMO entries first (ZWepReader::Read), each InternalName ("NOT FOUND") and ID
        let mut ammo = vec![];
        let mut ammo_projectiles = vec![];
        if let Some(arr) = rdr::findtag(rdr, b"ZAMMO").and_then(|f| f.value()) {
            for e in arr.items() {
                let name = rdr::find_string(e, b"InternalName").flatten().map_or(b"NOT FOUND".to_vec(), <[u8]>::to_vec);
                let mut id = [0i32];
                if !rdr::find_int(e, b"ID", &mut id) {
                    id[0] = 0;
                }
                ammo.push((name, id[0] as u8));
                let mut np = [1i32];
                if !rdr::find_int(e, b"NumProjectilesFired", &mut np) {
                    np[0] = 1;
                }
                ammo_projectiles.push(np[0]);
            }
        }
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
                let (mut cap, mut mags) = ([0i32], [0i32]);
                if !rdr::find_int(e, b"Ammo_Capacity", &mut cap) {
                    cap[0] = 0;
                }
                if !rdr::find_int(e, b"NumMags", &mut mags) {
                    mags[0] = 0;
                }
                // AMMO_TYPES' first NAME (zrdr_findSTRING; "NOT FOUND"), kept when m_ammolist has it
                let first = rdr::findtag(e, b"AMMO_TYPES")
                    .and_then(|f| f.value())
                    .and_then(|t| t.item(0))
                    .map(|t| rdr::find_string(t, b"NAME").flatten().map_or(b"NOT FOUND".to_vec(), <[u8]>::to_vec));
                let default_ammo = first.filter(|n| ammo.iter().any(|(a, _)| a == n));
                // MaxFireMode (SetMaxFireMode: modes 0 to it), then the three tags
                let mut max_mode = [0i32];
                if !rdr::find_int(e, b"MaxFireMode", &mut max_mode) {
                    max_mode[0] = 0;
                }
                let mut modes = [true, false, false, false, false];
                for m in 0..=max_mode[0].clamp(-1, 4) {
                    if m >= 0 {
                        modes[m as usize] = true;
                    }
                }
                for (tag, m) in [(&b"BurstMode"[..], 2), (b"SingleMode", 1), (b"AutoMode", 3)] {
                    if rdr::findtag(e, tag).is_some() {
                        modes[m] = true;
                    }
                }
                // ReadWeapon's reals, each with its default when the tag is absent
                let real = |tag: &[u8], d: f32| {
                    let mut v = [d];
                    if !rdr::find_real(e, tag, &mut v) {
                        v[0] = d;
                    }
                    v[0]
                };
                // Reticule_Modifiers: three stances, each a copy of the one before, then its tags
                let mut target_mods = [TargetMods::default(); 3];
                if let Some(ret) = rdr::findtag(e, b"Reticule_Modifiers").and_then(|f| f.value()) {
                    for st in 0..3 {
                        if st > 0 {
                            target_mods[st] = target_mods[st - 1];
                        }
                        let tag: &[u8] = [&b"STANCE_STAND"[..], b"STANCE_CROUCH", b"STANCE_PRONE"][st];
                        let Some(sv) = rdr::findtag(ret, tag).and_then(|f| f.value()) else { continue };
                        let m = &mut target_mods[st];
                        for (t, f) in [
                            (&b"ReticuleKnock"[..], &mut m.knock),
                            (b"ReticuleKnockReturn", &mut m.knock_return),
                            (b"ReticuleKnockMax", &mut m.knock_max),
                            (b"TargetDilateUponFire", &mut m.dilate_upon_fire),
                            (b"TargetDilateUponMovement", &mut m.dilate_upon_movement),
                            (b"TargetDilateUponMovementMult", &mut m.dilate_upon_movement_mult),
                            (b"TargetConstrict", &mut m.constrict),
                            (b"TargetMin", &mut m.min),
                            (b"TargetMax", &mut m.max),
                            (b"KnockEntryStrength", &mut m.wiggle_report),
                        ] {
                            let mut v = [0.0f32];
                            if rdr::find_real(sv, t, &mut v) {
                                *f = v[0];
                            }
                        }
                        let mut n = [0i32];
                        if rdr::find_int(sv, b"KnockCount", &mut n) {
                            m.knock_count = n[0];
                        }
                    }
                }
                // (lane n37) ScreenShake, read in each stance's pass after its tags (zwep_reader.cpp) -- but from the
                // weapon's ENTRY, not the stance: `xaxis` / `yaxis` are zrdr_findtag(entry) (recursive: the first anywhere
                // in the entry), only when the entry has a ScreenShake array; so every stance takes the same
                if rdr::findtag(e, b"Reticule_Modifiers").and_then(|f| f.value()).is_some()
                    && rdr::findtag(e, b"ScreenShake").and_then(|f| f.value()).is_some_and(|v| v.ty == rdr::ARRAY)
                {
                    for (axis, at) in [(&b"xaxis"[..], 0usize), (b"yaxis", 4)] {
                        let Some(av) = rdr::findtag(e, axis).and_then(|f| f.value()).filter(|v| v.ty == rdr::ARRAY) else { continue };
                        for (k, t) in [&b"base"[..], b"rand", b"decr", b"dps"].iter().enumerate() {
                            let mut v = [0.0f32];
                            if rdr::find_real(av, t, &mut v) {
                                for m in target_mods.iter_mut() {
                                    m.shake[at + k] = v[0];
                                }
                            }
                        }
                    }
                }
                // the accuracy's four setters, each recomputing the slope from the fields as they stand
                let (mut bmin, mut bmax, mut smin, mut smax, mut slope) = (0xFFFFFFi32, 0xFFFFFFi32, 1.0f32, 1.0f32, 0.0f32);
                let mut any = false;
                let mut iv = [0i32];
                if rdr::find_int(e, b"AccBurstCnt_Min", &mut iv) {
                    bmin = iv[0];
                    any = true;
                }
                if rdr::find_int(e, b"AccBurstCnt_Max", &mut iv) {
                    bmax = iv[0];
                    any = true;
                }
                let mut fv = [0.0f32];
                if rdr::find_real(e, b"AccScalar_Min", &mut fv) {
                    smin = fv[0];
                    any = true;
                }
                if rdr::find_real(e, b"AccScalar_Max", &mut fv) {
                    smax = fv[0];
                    any = true;
                }
                if any {
                    let count = bmax.wrapping_sub(bmin) as f32;
                    slope = if count != 0.0 { (smax - smin) / count } else { 0.0 };
                }
                list.push(Weapon {
                    target_mods,
                    acc_burst_min: bmin,
                    acc_burst_max: bmax,
                    acc_slope: slope,
                    name: s(b"InternalName"),
                    display: s(b"DisplayName"),
                    description: s(b"Description"),
                    id: id[0] as u8,
                    slot_cost: cost[0],
                    ammo_capacity: cap[0],
                    num_mags: mags[0],
                    default_ammo,
                    model: s(b"ModelName"),
                    fire_anim: s(b"FireAnimName"),
                    hit_anim: s(b"HitAnimName"),
                    decal_set: rdr::find_string(e, b"DecalSet").flatten().map_or(b"NODECAL".to_vec(), <[u8]>::to_vec),
                    fire_wait: real(b"FireWait", 0.1),
                    reload_time: real(b"ReloadTime", 0.0),
                    reload_delay: real(b"ReloadDelay", 0.01),
                    reload_delay_after_shot: real(b"ReloadDelayAfterShot", 0.01),
                    reload_after_shot: rdr::findtag(e, b"ReloadAfterShot").is_some(),
                    recoil_pct: real(b"RecoilPct", 0.0),
                    max_range: real(b"Maximum_Range", 0.0),
                    sound_radius: real(b"Sound_Radius", 0.0),
                    ai_range: {
                        let mut r = (50.0f32, 1000.0f32, false);
                        if let Some(a) = rdr::findtag(e, b"ai_params").and_then(|f| f.value()) {
                            let mut v = [0f32; 2];
                            if rdr::find_real(a, b"optimal_range", &mut v) && v[0] < v[1] {
                                r.0 = v[0];
                                r.1 = v[1];
                            }
                            r.2 = rdr::findtag(a, b"hard_min").is_some();
                        }
                        r
                    },
                    icon: Some(s(b"IconTextureName")),
                    max_fire_mode: max_mode[0],
                    has_fire_modes: modes,
                    zoom_modes: {
                        let mut n = [0i32];
                        if !rdr::find_int(e, b"NumZoomModes", &mut n) {
                            n[0] = 0;
                        }
                        (0..n[0].max(0)).map(|z| real(format!("ZoomMode{z}").as_bytes(), -1.0)).collect()
                    },
                });
            }
        }
        Weapons { list, ammo, ammo_projectiles }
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
    /// `CZAmmo::GetAmmoId(name)`: the ammunition's ID, `AMMO_NONE` (255) for none or one not listed.
    pub fn ammo_id(&self, name: Option<&[u8]>) -> u8 {
        name.and_then(|n| self.ammo.iter().find(|(a, _)| a == n)).map_or(255, |a| a.1)
    }

    /// `CCharacterWeap::SetupCharacterWeapon(item)`: the item stored, then -- when the list knows
    /// it -- its magazine size, magazines and default ammunition; an unknown item (EQUIP_NONE,
    /// EQUIP_END) leaves the weapon's old ammunition and counts as they were.
    pub fn setup(&self, w: &mut CharWeap, item: u8) {
        w.id = item;
        if let Some(x) = self.get(item) {
            w.ammo_count = x.ammo_capacity;
            w.mag_count = x.num_mags;
            w.ammo = x.default_ammo.clone();
        }
    }

    /// A fresh `CCharacterWeap` set up as the item.
    pub fn made(&self, item: u8) -> CharWeap {
        let mut w = CharWeap::none();
        self.setup(&mut w, item);
        w
    }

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
    /// (lane ai31) a list of strings (CCareerStats::SetUIVars' SPCareerStats: `Set(&rdr)`)
    List(Vec<Vec<u8>>),
    /// (lane n7) an rdr tree (`Set(&rdr)`: the MP lists -- NETCNF_DB, GAMELISTVAR, PLAYLISTVAR ...)
    Rdr(gamez::rdr::Value),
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
    /// `data_003DD060[i].b`: the second (an M203 rifle's second grenade's slot). Both start
    /// EQUIP_NONE (the image's 16 bytes of 0xFF: eight characters).
    pub saved_b: Vec<u8>,
}

/// The six UI variables of a custom type's weapons (`UpdateCharWeaponUiVars`' table).
const DESCR: [&str; 6] = ["PrimaryWeaponDescr", "SecondaryWeaponDescr", "Equip1Descr", "Equip2Descr", "Equip3Descr", "Equip4Descr"];

impl Loadouts {
    pub fn new() -> Loadouts {
        Loadouts { custom: vec![None; 32], def_names: vec![vec![]; 32], saved: vec![NONE; 32], saved_b: vec![NONE; 32] }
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

    /// (lane n10) `CreateCustomCharTypes(rdr)` (networked, OVL1 0x2AF8C0): for each `UiVehicles` item (up to
    /// the 32 names), the type `CCharacterType::RdrFetch_CharacterType(Name)` answers -- chartype.rdr's
    /// navyseals, terrorists, then escortees group searched for the name (strcasecmp), the match's
    /// `character` taken by GetByNameMod -- copied as `UiCharType<i+1>`: its weapons NOT padded (no
    /// PadWeaponSlots on this path), its UI variables written, its name kept as the default. A name no
    /// group holds (or a type not there) is the game's null `type->m_name`: refused.
    pub fn create_custom_net(
        &mut self,
        mission: &Value,
        chartype: Option<&Value>,
        char_weapons: &dyn Fn(&[u8]) -> Option<Vec<CharWeap>>,
        weapons: &Weapons,
        vars: &mut UiVars,
    ) -> Result<(), String> {
        for n in self.def_names.iter_mut() {
            n.clear();
        }
        let Some(list) = rdr::findtag(mission, b"UiVehicles").and_then(|f| f.value()) else { return Ok(()) };
        let count = if list.is_array() { list.count() } else { 0 };
        let Some(ct) = chartype else { return Err("RdrFetch_CharacterType with no chartype.rdr".into()) };
        // CCharacterType::match_name_to_chartype: a group (an array) searched by "name", its "character"
        let matched = |group: &[u8], name: &[u8]| -> Option<Vec<u8>> {
            let l = rdr::findtag(ct, group).and_then(|f| f.value())?;
            if !l.is_array() {
                return None;
            }
            l.items().iter().find_map(|e| {
                let n = rdr::find_string(e, b"name").flatten()?;
                n.eq_ignore_ascii_case(name).then(|| rdr::find_string(e, b"character").flatten().map(<[u8]>::to_vec))?
            })
        };
        for i in 0..count.min(32) {
            let want = list.item(i).and_then(|it| rdr::find_string(it, b"Name").flatten()).unwrap_or(b"");
            let ty = matched(b"navyseals", want).or_else(|| matched(b"terrorists", want)).or_else(|| matched(b"escortees", want));
            let Some(w) = ty.as_deref().and_then(char_weapons) else {
                return Err(format!(
                    "RdrFetch_CharacterType({}): no type (the game's null m_name)",
                    String::from_utf8_lossy(want)
                ));
            };
            self.def_names[i] = ty.unwrap();
            if self.custom[i].is_some() {
                // Create answers 0 for a type that is there: the type kept (see create_custom)
                self.update_ui_vars(i, weapons, vars);
                continue;
            }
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

/// The equipment choosers (`zanim/zanim_menu.cpp`: ChoosePrimary, ChooseSecondary, ChooseEquip1-3
/// and the per-character picks under them -- ChoosePrimaryForCharacter, ChooseSecondaryForCharacter,
/// ChooseSlotForCharacter, PutInSlot, ReleaseSlotItem, NextPick, NextPickBesides, NextFreeSlot,
/// HasSlotsForItem). Each walks `UiCharSet`'s characters ([`Loadouts::selected`]), updates their UI
/// variables (`UpdateCharWeaponUiVars`) and the selection's valves (`UpdateSelItemValves`). What the
/// game reads out of a vector's bounds (`(*weapons)[slot]` past its size, `[-1]`) is refused.
pub struct Choose<'a> {
    pub z: &'a mut Zanim,
    pub weapons: &'a Weapons,
    pub vars: &'a mut UiVars,
}

/// `IsPickItem`: the items a character's picks cycle through.
fn is_pick_item(item: u8) -> bool {
    matches!(item, 194 | 154 | 152 | 195 | 254 | 151 | 255 | 141 | 193 | 175 | 171 | 173 | 179 | 176 | 178 | 143 | 142 | 183 | 181 | 182 | 145 | 146)
}

/// The slots a weapon takes, as HasSlotsForItem's two switches count them.
fn slot_need(item: u8) -> i32 {
    match item {
        61 | 52 => 2,
        63 | 142 | 143 => 1,
        145 | 146 | 152 => 2,
        _ => 0,
    }
}

impl Loadouts {
    fn weaps(&self, c: usize) -> &Vec<CharWeap> {
        self.custom[c].as_ref().expect("a selected character's type")
    }
    fn weaps_mut(&mut self, c: usize) -> &mut Vec<CharWeap> {
        self.custom[c].as_mut().expect("a selected character's type")
    }

    /// `(*weapons)[slot].m_wepId` where the game does not test the bound first.
    fn at(&self, c: usize, slot: i32) -> Result<u8, String> {
        let w = self.weaps(c);
        if slot < 0 || slot as usize >= w.len() {
            return Err(format!("an equipment chooser reads weapon {slot} of {} (past the vector)", w.len()));
        }
        Ok(w[slot as usize].id)
    }

    /// The end of a chooser's change: `UpdateCharWeaponUiVars(i)`.
    fn ui(&self, k: &mut Choose, c: usize) {
        self.update_ui_vars(c, k.weapons, k.vars);
    }

    /// `UpdateSelItemValves()` inside a chooser (its result unread).
    fn sel_valves(&mut self, k: &mut Choose) -> Result<(), String> {
        self.update_sel_item_valves(k.z).map(|_| ())
    }

    /// `HasSlotsForItem(it, item, slot)`.
    pub fn has_slots_for_item(&self, z: &Zanim, c: usize, item: u8, slot: i32) -> bool {
        let need = slot_need(item);
        let keep = if matches!(item, 61 | 52) { 141 } else { NONE };
        let mut free = 3;
        let w = self.weaps(c);
        // (`slot < weapons->size()`: an int against the unsigned size, -1 never below it)
        if slot >= 0 && (slot as usize) < w.len() {
            free += slot_need(w[slot as usize].id);
        }
        for s in 2..5 {
            if self.any_slot_locked(z, s, keep) {
                free -= 1;
            }
        }
        free >= need
    }

    /// `NextFreeSlot(it, slot)`.
    fn next_free_slot(&self, z: &Zanim, c: usize, slot: i32) -> Result<i32, String> {
        let mut s = self.find_item_slot(c, NONE, slot);
        if s == -1 {
            s = slot + 1;
            if s >= 5 {
                s = 2;
            }
            if s < 2 {
                s = 2;
            }
            let mut n = 0;
            while s == -1 || self.is_slot_locked(z, c, s as usize, NONE) {
                s += 1;
                if s >= 5 {
                    s = 2;
                }
                n += 1;
                if n > 3 {
                    return Err("NextFreeSlot with every equipment slot locked (the game loops)".into());
                }
            }
        }
        Ok(s)
    }

    /// `NextPick(it, item, index)`.
    fn next_pick(&self, k: &Choose, c: usize, item: u8, mut index: i32) -> Result<u8, String> {
        if item == NONE {
            return Ok(NONE);
        }
        if self.find_item_slot(c, item, -1) != -1 && is_pick_item(item) {
            let list = &k.weapons.list;
            let count = list.len() as i32;
            let team0 = k.z.valve_by_name(b"player_team").is_some_and(|v| k.z.valves[v].value == 0);
            if index == -1 {
                if let Some(i) = list.iter().position(|w| w.id == item) {
                    index = i as i32;
                }
            }
            let mut ok = false;
            let mut next = NONE;
            let mut n = 0;
            while !ok {
                index += 1;
                if index >= count {
                    index = 0;
                }
                next = list[index as usize].id;
                if !is_primary(next) && !is_secondary(next) && !is_launcher(next) && self.can_take_item(c, next) {
                    if let Some(v) = Self::enable_value(k.z, next) {
                        ok = v & if team0 { 1 } else { 8 } != 0;
                    }
                }
                n += 1;
                if n > count + 1 {
                    return Err("NextPick finds no item to move on to (the game loops)".into());
                }
            }
            return self.next_pick(k, c, next, index);
        }
        Ok(item)
    }

    /// `NextPickBesides(it, index, item, other)` (the callers pass a pick as the index).
    fn next_pick_besides(&self, k: &Choose, c: usize, mut index: i32, item: u8, other: u8) -> Result<u8, String> {
        let mut slot = -1;
        if is_pick_item(item) {
            slot = self.find_item_slot(c, item, -1);
        }
        if slot != -1 || item == NONE {
            let list = &k.weapons.list;
            let count = list.len() as i32;
            let team0 = k.z.valve_by_name(b"player_team").is_some_and(|v| k.z.valves[v].value == 0);
            if index == -1 {
                if let Some(i) = (0..count).find(|&i| item == list[i as usize].id && i != index) {
                    index = i;
                }
            }
            let mut ok = false;
            let mut next = NONE;
            let mut n = 0;
            while !ok {
                index += 1;
                if index >= count {
                    index = 0;
                }
                next = list[index as usize].id;
                let can = next != 195;
                if !is_primary(next) && !is_secondary(next) && !is_launcher(next) && next != other && can {
                    if let Some(v) = Self::enable_value(k.z, next) {
                        ok = v & if team0 { 1 } else { 8 } != 0;
                    }
                }
                n += 1;
                if n > count + 1 {
                    return Err("NextPickBesides finds no item to move on to (the game loops)".into());
                }
            }
            return self.next_pick_besides(k, c, index, next, NONE);
        }
        Ok(item)
    }

    /// `ReplaceAccessory`: every slot holding `what` given a pick (the first the kept item).
    fn replace_accessory(&mut self, k: &mut Choose, c: usize, what: u8, pick: &mut u8, first: &mut bool, keep: u8) -> Result<(), String> {
        let mut s = self.find_item_slot(c, what, 1);
        while s != -1 {
            self.saved[c] = NONE;
            *pick = self.next_pick_besides(k, c, *pick as i32, NONE, NONE)?;
            let item = if *first { *pick } else { keep };
            self.choose_slot_for(k, c, item, s)?;
            s = self.find_item_slot(c, what, 1);
            *first = true;
        }
        Ok(())
    }

    /// `ReplaceGrenade`: the same for an M203 rifle's grenades.
    fn replace_grenade(&mut self, k: &mut Choose, c: usize, what: u8, pick: &mut u8, used: &mut bool, keep: u8, keep_slot: i32) -> Result<(), String> {
        let mut s = self.find_item_slot(c, what, 1);
        while s != -1 {
            self.saved[c] = NONE;
            *pick = self.next_pick_besides(k, c, *pick as i32, NONE, NONE)?;
            let first = !*used;
            let kk = first && s == 3;
            self.choose_slot_for(k, c, if kk { keep } else { *pick }, s)?;
            s = self.find_item_slot(c, what, 1);
            *used = if first { keep_slot == 3 } else { false };
        }
        Ok(())
    }

    /// `ReleaseSlotItem(it, slot, item)`: the old item's companions elsewhere replaced by picks.
    fn release_slot_item(&mut self, k: &mut Choose, c: usize, slot: i32, item: u8) -> Result<(), String> {
        let len = self.weaps(c).len();
        if slot < 0 || slot as usize >= len {
            return Ok(());
        }
        let old = self.weaps(c)[slot as usize].id;
        let mut pick = NONE;
        if old == NONE {
            return Ok(());
        }
        let pb = self.saved_b[c];
        let mut a = self.next_pick(k, c, self.saved[c], -1)?;
        let mut b = self.next_pick(k, c, pb, -1)?;
        if item == a && (a == 145 || a == 146) {
            a = NONE;
        }
        if item == b && (b == 145 || b == 146) {
            b = NONE;
        }
        let m203 = |x: u8| x == 52 || x == 61;
        let slots = |x: u8| k.weapons.slots(x);
        let (mut wa, mut wb) = (CharWeap::none(), CharWeap::none());
        if m203(old) || old == 143 || slots(old) == 2 || old == 142 || old == 63 {
            k.weapons.setup(&mut wa, a);
            k.weapons.setup(&mut wb, b);
        }
        let (ia, ib) = (wa.id, wb.id);
        if slots(old) == 1 {
            if id_type(old) == 101 && id_type(item) != 101 {
                let s = self.find_item_slot(c, 195, 1);
                if s != -1 {
                    self.saved[c] = NONE;
                    self.choose_slot_for(k, c, wa.id, s)?;
                }
            } else if m203(old) || old == 142 {
                let mut used = false;
                let s141 = self.find_item_slot(c, 141, 1);
                if s141 != -1 {
                    self.saved[c] = NONE;
                    self.choose_slot_for(k, c, wa.id, s141)?;
                }
                for g in [175, 171, 173] {
                    self.replace_grenade(k, c, g, &mut pick, &mut used, ib, s141)?;
                }
            } else if old == 143 {
                let mut first = false;
                for x in [179, 178, 176] {
                    self.replace_accessory(k, c, x, &mut pick, &mut first, ia)?;
                }
            } else if old == 63 {
                let mut first = false;
                for x in [183, 182, 181] {
                    self.replace_accessory(k, c, x, &mut pick, &mut first, ia)?;
                }
            }
            return Ok(());
        }
        if slots(old) == 2 {
            let second = match old {
                145 => 185,
                146 => 186,
                _ => END,
            };
            let mut first = ia == item;
            let mut s = self.find_item_slot(c, second, slot);
            while s != -1 {
                self.saved[c] = NONE;
                pick = self.next_pick_besides(k, c, pick as i32, NONE, NONE)?;
                let mut n = 0;
                while pick == item {
                    pick = self.next_pick_besides(k, c, -1, NONE, item)?;
                    n += 1;
                    if n > 2 {
                        return Err("ReleaseSlotItem's pick stays the new item (the game loops)".into());
                    }
                }
                self.choose_slot_for(k, c, if first { pick } else { ia }, s)?;
                s = self.find_item_slot(c, second, 1);
                first = true;
            }
        }
        Ok(())
    }

    /// `PutInSlot(it, w, slot)`.
    fn put_in_slot(&mut self, k: &mut Choose, c: usize, w: CharWeap, slot: i32) -> Result<(), String> {
        if k.weapons.slots(w.id) == 2 {
            let mut s = self.find_item_slot(c, NONE, slot);
            if s == -1 {
                s = slot + 1;
                if s >= 5 {
                    s = 2;
                }
                let mut n = 0;
                while s == -1 || self.is_slot_locked(k.z, c, s as usize, NONE) {
                    s += 1;
                    if s >= 5 {
                        s = 2;
                    }
                    n += 1;
                    if n > 3 {
                        return Err("PutInSlot with every equipment slot locked (the game loops)".into());
                    }
                }
            }
            let id = w.id;
            let second = match id {
                145 => 185,
                146 => 186,
                _ => END,
            };
            if (s as usize) < self.weaps(c).len() {
                self.release_slot_item(k, c, s, id)?;
                self.saved[c] = self.at(c, s)?;
                let tmp = k.weapons.made(second);
                self.weaps_mut(c)[s as usize] = tmp;
            } else {
                self.saved[c] = NONE;
                let tmp = k.weapons.made(second);
                self.weaps_mut(c).push(tmp);
            }
        }
        if slot < 0 || slot as usize >= self.weaps(c).len() {
            return Err(format!("PutInSlot writes weapon {slot} of {} (past the vector)", self.weaps(c).len()));
        }
        self.weaps_mut(c)[slot as usize] = w;
        self.ui(k, c);
        self.sel_valves(k)
    }

    /// `ChooseSlotForCharacter(it, item, slot)` (slot -1: the first free -- refused, the game reads
    /// weapon -1 first).
    pub fn choose_slot_for(&mut self, k: &mut Choose, c: usize, item: u8, mut slot: i32) -> Result<bool, String> {
        if !self.has_slots_for_item(k.z, c, item, slot) {
            return Ok(false);
        }
        if item == self.at(c, slot)? {
            return Ok(true);
        }
        if slot == -1 {
            // (unreachable past `at`: kept as the game has it)
            slot = 2;
            while (slot as usize) < self.weaps(c).len() {
                slot += k.weapons.slots(self.weaps(c)[slot as usize].id);
            }
            if slot >= 5 {
                return Ok(false);
            }
        }
        let w = k.weapons.made(item);
        let len = self.weaps(c).len();
        let cur = if (slot as usize) < len { self.weaps(c)[slot as usize].id } else { NONE };
        if cur == item {
            self.ui(k, c);
            return Ok(true);
        }
        self.release_slot_item(k, c, slot, item)?;
        if cur == NONE {
            while slot as usize >= self.weaps(c).len() {
                let pad = k.weapons.made(NONE);
                self.weaps_mut(c).push(pad);
            }
            self.put_in_slot(k, c, w, slot)?;
        } else if k.weapons.slots(cur) == 1 || k.weapons.slots(cur) == 2 {
            self.put_in_slot(k, c, w, slot)?;
        }
        self.ui(k, c);
        Ok(true)
    }

    /// `ChoosePrimaryForCharacter(it, item)`.
    pub fn choose_primary_for(&mut self, k: &mut Choose, c: usize, item: u8) -> Result<bool, String> {
        if !self.has_slots_for_item(k.z, c, item, 0) {
            return Ok(false);
        }
        let first = self.at(c, 0)?;
        if item == first {
            return Ok(true);
        }
        self.release_slot_item(k, c, 0, item)?;
        let mut w0 = self.weaps(c)[0].clone();
        k.weapons.setup(&mut w0, item);
        self.weaps_mut(c)[0] = w0;
        let known = k.weapons.get(item).is_some();
        let companions: &[(u8, bool)] = if known && (item == 52 || item == 61) {
            &[(141, false), (175, true)]
        } else if item == 143 {
            &[(179, false)]
        } else if item == 142 {
            &[(175, false)]
        } else if item == 63 {
            &[(183, false)]
        } else {
            &[]
        };
        for &(x, second) in companions {
            let slot = self.next_free_slot(k.z, c, -1)?;
            if (slot as usize) < self.weaps(c).len() {
                let held = self.weaps(c)[slot as usize].id;
                if second {
                    self.saved_b[c] = held;
                } else {
                    self.saved[c] = held;
                }
            }
            self.choose_slot_for(k, c, x, slot)?;
        }
        self.ui(k, c);
        self.sel_valves(k)?;
        Ok(true)
    }

    /// `ChooseSecondaryForCharacter(it, item)`: always true.
    pub fn choose_secondary_for(&mut self, k: &mut Choose, c: usize, item: u8) -> Result<bool, String> {
        let id = self.at(c, 1)?;
        if item == id {
            return Ok(true);
        }
        let mut w = self.weaps(c)[1].clone();
        k.weapons.setup(&mut w, item);
        self.weaps_mut(c)[1] = w;
        self.ui(k, c);
        self.sel_valves(k)?;
        Ok(true)
    }

    /// The commands: `ChoosePrimary` (true when every selected character took it), `ChooseSecondary`
    /// and `ChooseEquip<n>` (n 1-3: slots 2-4; true when any did). `what` is 0 primary, 1
    /// secondary, 2-4 a slot.
    pub fn choose(&mut self, k: &mut Choose, what: usize, arg: &[u8]) -> Result<bool, String> {
        let item = k.weapons.id(Some(arg));
        let sel = self.selected(k.z, b"UiCharSet");
        let mut all = true;
        let mut any = false;
        // (CSelectedCharsItr takes the mask once, at its construction)
        for c in sel {
            let r = match what {
                0 => self.choose_primary_for(k, c, item)?,
                1 => self.choose_secondary_for(k, c, item)?,
                s => self.choose_slot_for(k, c, item, s as i32)?,
            };
            all &= r;
            any |= r;
        }
        Ok(if what == 0 { all } else { any })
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
