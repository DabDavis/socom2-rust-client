//! A weapon's hit on a SEAL (lane combat), written from the decomp's `zseal/seal_env.cpp` and
//! `zweapon/zwep_projectile.cpp`: what the shot does where it lands (CZProjectile::HandleImpact's
//! range and person bookkeeping) and what the SEAL makes of it -- CZSealBody::OnWeaponHit (OVL2
//! 0x5AC670) -> HandleDamage (0x5AB850) -> HandleDamageNonExplosive (0x5ABBC0) -> func_005A5A80 (a
//! location's damage from a projectile) -> func_005A5830 (damage and pierce at a location) ->
//! CZProjectile::ResolveDamage, then UpdateHealth (0x5A54D0: the health func_005A56D0's weighted
//! average of the six locations, dead when the head's or the body's runs out).
//!
//! The six locations (DAMAGE_LOCATION): 0 the head, 1 the right arm, 2 the left arm, 3 the body, 4 the
//! right leg, 5 the left leg. Each has a value (`m_ffc`), a full value (`m_1014`) and an armour
//! (`m_102c`), CCharacterType's HEALTH_PARAMS copied at the SEAL's making (seal.cpp), the body's armour
//! raised by the kit's vest (CZKit::PostSetupItems: func_005A0CD0 30, func_005A0DA0 60).
//!
//! Offline only (`theNetwork.m_9` clear): the online report and the remote SEALs are not written. Not
//! modelled here, handed back to the caller instead: the anims UpdateHealth plays (FindRandomDeathAnim /
//! FindRandomDamageAnim draw -- `Anim`), the controller's OnWeaponHit, the adrenaline, the stats, the
//! kill's credit (func_00547AA0) and NotifyTargetDown (`Out::killed_by`: the AI lanes' hook). Refused
//! (`Err`): a detonated explosive's damage (HandleDamageExplosive), a shotgun's pellets (kind 81: the
//! pellets' draws), the claymore's and item 159's cones, an AI navy SEAL's own grenades in state 10.

type R<T> = Result<T, &'static str>;
pub type P = [f32; 3];

thread_local! {
    static CONTROL: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// The tests' negative controls: 1 no armour (ResolveDamage's armour term left out); 2 the head not
/// weighted three times in the average; 3 the limbs not capped by the body's share; 4 no FTS scale
/// (ResolveFTSDamage's x14); 0 none.
pub fn set_control(k: u8) {
    CONTROL.with(|c| c.set(k));
}
fn control() -> u8 {
    CONTROL.with(|c| c.get())
}

pub const HEAD: usize = 0;
pub const RARM: usize = 1;
pub const LARM: usize = 2;
pub const BODY: usize = 3;
pub const RLEG: usize = 4;
pub const LLEG: usize = 5;

/// The SEAL's health: the six locations' values, full values and armours, `m_health`, `m_isAlive`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Health {
    pub ffc: [f32; 6],
    pub max: [f32; 6],
    pub armor: [f32; 6],
    pub health: f32,
    pub alive: bool,
}

impl Health {
    /// HEALTH_PARAMS' defaults (zchar.h's constructor: head 40, body 80, arms 50, legs 75; no armour;
    /// the maxima the values), `m_health` 1 (the SEAL's making).
    pub fn default_params() -> Health {
        let ffc = [40.0, 50.0, 50.0, 80.0, 75.0, 75.0];
        Health {
            ffc,
            max: ffc,
            armor: [0.0; 6],
            health: 1.0,
            alive: true,
        }
    }

    /// CZKit::PostSetupItems' vest: item 202 the body's armour at least 60, item 201 at least 30.
    pub fn vest(&mut self, items: &[u8]) {
        if items.contains(&202) {
            if self.armor[BODY] < 60.0 {
                self.armor[BODY] = 60.0;
            }
        } else if items.contains(&201) && self.armor[BODY] < 30.0 {
            self.armor[BODY] = 30.0;
        }
    }
}

/// `CZProjectile::ResolveDamage(health, armor, damage, pierce)`: the armour takes off its share by the
/// pierce (out of 10) and wears by a quarter of what it stopped; neither below 0.
pub fn resolve_damage(health: &mut f32, armor: &mut f32, damage: f32, pierce: f32) -> f32 {
    let a = if control() == 1 { 0.0 } else { *armor };
    let mut d = damage - a * ((10.0 - pierce) / 10.0);
    if d <= 0.0 {
        d = 0.0;
    }
    if control() != 1 {
        *armor -= (damage - d) / 4.0;
        if *armor <= 0.0 {
            *armor = 0.0;
        }
    }
    *health -= d;
    if *health <= 0.0 {
        *health = 0.0;
    }
    *health
}

/// func_005A5830: damage at a location -- the body's scaling the four limbs down to its share of
/// full, an empty limb passing 0.3 of it to the body at a pierce of 10 (the head's passing nothing);
/// whether a value took it; every value kept from going below 0.
pub fn damage_at(h: &mut Health, loc: usize, damage: f32, pierce: f32) -> bool {
    let mut took = false;
    if !(damage <= 0.0) {
        match loc {
            BODY => {
                if !(h.ffc[BODY] <= 0.0) {
                    took = true;
                    resolve_damage(&mut h.ffc[BODY], &mut h.armor[BODY], damage, pierce);
                    if control() != 3 {
                        let share = h.ffc[BODY] / h.max[BODY];
                        for i in [2, 1, 5, 4] {
                            h.ffc[i] = h.ffc[i].min(h.max[i] * share);
                        }
                    }
                }
            }
            0 | 1 | 2 | 4 | 5 => {
                if !(h.ffc[loc] <= 0.0) {
                    resolve_damage(&mut h.ffc[loc], &mut h.armor[loc], damage, pierce);
                    took = true;
                } else if loc != 0 {
                    took = damage_at(h, BODY, damage * 0.3, 10.0);
                }
            }
            _ => {}
        }
    }
    for i in [2, 1, 5, 4, 3, 0] {
        if h.ffc[i] < 0.0 {
            h.ffc[i] = 0.0;
        }
    }
    took
}

/// func_005A56D0: the six values' average weighted by their full values, the head's three times; 0
/// for a dead SEAL.
pub fn average(h: &Health) -> f32 {
    let mut sum = 0.0f32;
    let mut rate = 0.0f32;
    if h.alive {
        let k = if control() == 2 { 1.0 } else { 3.0 };
        sum += k * h.ffc[0];
        rate += k * h.max[0];
        for i in [3, 1, 2, 4, 5] {
            sum += h.ffc[i];
            rate += h.max[i];
        }
        sum = if rate != 0.0 { sum / rate } else { 0.0 };
    }
    sum
}

/// SEAL_DEATH_TYPE as UpdateHealth reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeathType {
    None = 0,
    KnifeKill = 1,
    Cqb = 2,
    Headshot = 3,
    Grenade = 4,
    Bullet = 5,
    Ghost = 6,
    Falling = 7,
}

/// The anim UpdateHealth plays (its draw is the caller's: FindRandomDeathAnim / FindRandomDamageAnim).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anim {
    /// WeaponHitAnim(FindRandomDeathAnim(where), stateDead).
    Death(usize),
    /// WeaponHitAnim(FindRandomDamageAnim(where), GetStance()).
    Damage(usize),
}

/// What UpdateHealth did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Update {
    pub anim: Option<Anim>,
    /// SetHudHitFlag.
    pub hud: bool,
    /// The type SetHealth was given (a bullet in the head of the dead made a head shot).
    pub died: Option<DeathType>,
}

/// `CZSealBody::SetHealth(health, type)` (seal.cpp): a change only; a living SEAL at 0 or below dies
/// (`m_health` 0, the type kept, OnDeath -- `m_isAlive` cleared: answered true), a dead one only takes a
/// health of 0 or below, anyone else the value (the controller's OnSetHealth: the caller's).
pub fn set_health(h: &mut Health, health: f32) -> bool {
    let old = h.health;
    if health != old && (h.alive || health <= 0.0) {
        if h.alive && health <= 0.0 {
            h.health = 0.0;
            h.alive = false;
            return true;
        }
        h.health = health;
    }
    false
}

/// `CZSealBody::UpdateHealth(where, type)` for a local SEAL: dead when the head's or the body's value
/// has run out or the SEAL was dead already -- the health 0 and, for one alive till now, the death anim
/// (not for a fall or a grenade) and the HUD's flag; else the health the weighted average and, when
/// that fell, a damage anim (the same exceptions) and the flag.
pub fn update_health(h: &mut Health, where_: usize, ty: DeathType) -> Update {
    let old = h.health;
    let alive = h.alive;
    let mut ty = ty;
    let mut out = Update::default();
    if h.ffc[0] <= 0.0 || h.ffc[3] <= 0.0 || !alive {
        if where_ == 0 && ty == DeathType::Bullet {
            ty = DeathType::Headshot;
        }
        if set_health(h, 0.0) {
            out.died = Some(ty);
        }
        if alive {
            if ty != DeathType::Falling && ty != DeathType::Grenade {
                out.anim = Some(Anim::Death(where_));
            }
            out.hud = true;
        }
    } else {
        let a = average(h);
        set_health(h, a);
        if h.health < old {
            if ty != DeathType::Falling && ty != DeathType::Grenade {
                out.anim = Some(Anim::Damage(where_));
            }
            out.hud = true;
        }
    }
    out
}

/// What the damage reads of the shot (the projectile, its weapon and ammunition).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    /// The shooter's entity id (`m_shooterID`), the weapon's EQUIP id and kind (`GetIDType`).
    pub shooter: u32,
    pub item: u8,
    pub id_type: u8,
    /// `m_isfirsthit`.
    pub first_hit: bool,
    /// The instance's place (GetDamage's distance is from it).
    pub inst: P,
    /// The ammunition's impact damage, explosion damage and radius, armour pierce; the weapon's damage
    /// bonus, effective and maximum ranges; `WasDetonated()`.
    pub impact: f32,
    pub explosion: f32,
    pub radius: f32,
    pub pierce: f32,
    pub bonus: f32,
    pub effective: f32,
    pub max_range: f32,
    pub detonated: bool,
}

/// `CZProjectile::GetDamage(pos, minimum)` for a shot that has not gone off: the impact damage plus
/// the bonus, falling off linearly from the effective range to the maximum (0 past an empty span);
/// below the minimum or 0, none; else x14 (ResolveFTSDamage).
pub fn get_damage(s: &Shot, pos: P, minimum: f32) -> R<f32> {
    if s.detonated {
        return Err("a detonated shot's damage (the explosion's falloff): not written");
    }
    if s.item == 155 || s.item == 159 {
        return Err("the claymore's or item 159's cone (GetDamage's IsInCone): not written");
    }
    let mut damage = s.impact;
    damage += s.bonus;
    let d = [s.inst[0] - pos[0], s.inst[1] - pos[1], s.inst[2] - pos[2]];
    let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let eff = s.effective;
    if dist > eff {
        let span = s.max_range - eff;
        let over = dist - eff;
        if span <= 0.0 {
            damage = 0.0;
        } else {
            damage *= 1.0 - over / span;
        }
    }
    Ok(if damage != 0.0 && !(damage < minimum) {
        if control() == 4 { damage } else { 14.0 * damage }
    } else {
        0.0
    })
}

/// The location HandleDamageNonExplosive gives the part a hit node is (by the part's name: m_head
/// and m_neck the head, the biceps and forearms the arms, m_spinehi / m_spinelo / m_hips the body,
/// the thighs and calves the legs); none for the rest (the hands, the scapulas, the toes, ...).
pub fn part_location(name: &[u8]) -> Option<usize> {
    Some(match name {
        b"head" | b"neck" => HEAD,
        b"lbicep" | b"lforearm" => LARM,
        b"rbicep" | b"rforearm" => RARM,
        b"spinehi" | b"spinelo" | b"hips" => BODY,
        b"lthigh" | b"lcalf" => LLEG,
        b"rthigh" | b"rcalf" => RLEG,
        _ => return None,
    })
}

/// The SEAL's side of the hit, carried between hits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Victim {
    pub id: u32,
    pub pos: P,
    pub health: Health,
    /// The node's `m_active`.
    pub active: bool,
    /// Whether `m_lastprojectile` is this shot (a key the caller gives the shot).
    pub last_projectile: Option<u64>,
    pub last_shooter: u32,
}

/// What a hit did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Out {
    /// The location HandleDamage gave UpdateHealth (0 when no part took it).
    pub where_: usize,
    /// func_005A5A80's answer (None: not called).
    pub took: Option<bool>,
    /// The damage dealt (GetDamage).
    pub damage: Option<f32>,
    pub update: Option<Update>,
    /// The anim a dead SEAL's hit throws it into (OnWeaponHit's else: FindRandomDeathAnim(3)).
    pub dead_hit_anim: bool,
    /// The shooter credited with the kill (NotifyTargetDown, func_00547AA0) -- the AI's hook.
    pub killed_by: Option<u32>,
    /// The shooter's first hit counted (the stats' Hit / WasHit).
    pub first_hit_counted: bool,
}

/// `CZSealBody::OnWeaponHit(hit, proj)` offline for a projectile that has not gone off, the hit's
/// node `part` (its name, or None when no body part is that node): the shooter kept; a living, active
/// SEAL's damage (HandleDamage); a dead one's death anim. `key` names the projectile (m_lastprojectile).
pub fn on_weapon_hit(v: &mut Victim, s: &Shot, part: Option<&[u8]>, key: u64) -> R<Out> {
    let mut out = Out::default();
    v.last_shooter = s.shooter;
    if s.id_type == 121 && !s.detonated {
        return Ok(out);
    }
    if v.health.alive && v.active {
        if matches!(s.item, 121 | 126 | 159) {
            return Err("an AI navy SEAL's own grenades in state 10 / item 159 from a team-mate: not written");
        }
        // (the controller's OnWeaponHit, AdrenalineIncr(0.99), m_wephit kept: the caller's)
        handle_damage(v, s, part, key, &mut out)?;
    } else {
        out.dead_hit_anim = true;
    }
    Ok(out)
}

/// `CZSealBody::HandleDamage(proj)` offline.
fn handle_damage(v: &mut Victim, s: &Shot, part: Option<&[u8]>, key: u64, out: &mut Out) -> R<()> {
    let alive = v.health.alive;
    if v.last_projectile == Some(key) {
        return Ok(());
    }
    if s.explosion > 0.0 && s.detonated {
        v.last_projectile = Some(key);
    }
    let mut where_ = 0usize;
    if let Some(name) = part {
        if s.radius > 0.0 && s.detonated {
            return Err("a detonated explosive's hit (HandleDamageExplosive): not written");
        }
        non_explosive(v, s, name, key, &mut where_, out)?;
    }
    out.where_ = where_;
    out.update = Some(update_health(&mut v.health, where_, DeathType::Bullet));
    if alive && !v.health.alive && out.killed_by.is_none() {
        // HandleDamage's own credit (the killer a SEAL: NotifyTargetDown, func_00547AA0)
        out.killed_by = Some(s.shooter);
    }
    Ok(())
}

/// `CZSealBody::HandleDamageNonExplosive(proj, part, &where)` offline.
fn non_explosive(v: &mut Victim, s: &Shot, name: &[u8], key: u64, where_: &mut usize, out: &mut Out) -> R<()> {
    if v.last_projectile == Some(key) && (s.id_type == 171 || s.id_type == 121) {
        return Ok(());
    }
    if s.id_type == 81 {
        return Err("a shotgun's pellets (func_005A1620, the random locations): not written");
    }
    let Some(loc) = part_location(name) else {
        return Ok(());
    };
    *where_ = loc;
    loc_damage(v, s, loc, out)?;
    if loc == HEAD || loc == BODY {
        v.last_projectile = Some(key);
    }
    Ok(())
}

/// func_005A5A80 offline: the first hit counted, the damage taken, a kill credited.
fn loc_damage(v: &mut Victim, s: &Shot, loc: usize, out: &mut Out) -> R<()> {
    let alive = v.health.alive;
    if s.first_hit {
        out.first_hit_counted = true;
    }
    let d = get_damage(s, v.pos, 0.0)?;
    out.damage = Some(d);
    out.took = Some(damage_at(&mut v.health, loc, d, s.pierce));
    if alive && !v.health.alive {
        out.killed_by = Some(s.shooter);
    }
    Ok(())
}

/// What HandleImpact does with the shot's range (a bullet: not a grenade-launcher round, no arming
/// distance): past the range spent (4); the range cut by the material's penetration, the pierce
/// stretching it a tenth a point; past the cut range spent, else the shot goes on (HIT_GOES_ON, 2). `person`: the hit
/// is a SEAL's (the person material) -- whether it is the one the shot last hit (`same`).
pub fn impact_range(currange: f32, dist: f32, penetration: f32, pierce: f32) -> (u8, f32) {
    if dist > currange * currange {
        return (4, currange);
    }
    let mut cur = currange;
    let mut nr = cur + cur * (0.1 * pierce);
    nr *= penetration;
    if nr < cur {
        cur = nr;
    }
    if dist > cur * cur {
        return (4, cur);
    }
    (2, cur)
}

/// What [`Shot`] reads of the weapon and its ammunition (ZWepReader, zwep_reader.cpp): the first AMMO_TYPES'
/// ZAMMO entry's `ImpactDamage`, `Piercing`, `Explosion_Damage`, `Explosion_Radius` (by the world's scale); the
/// weapon's `Effective_Range`, `Maximum_Range` (by the scale) and `Damage_Modifier` (func_003D2060's, which
/// GetDamageBonus answers: held to the record's `bon`). Absent reals read 0, as the reader's defaults.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeaponK {
    pub impact: f32,
    pub pierce: f32,
    pub explosion: f32,
    pub radius: f32,
    pub effective: f32,
    pub max_range: f32,
    pub bonus: f32,
    /// (lane combat2) `Muzzle_Velocity` by the scale (SetProjectile's), `ArmingDistance` by the scale (0 absent),
    /// and the item's class (`GetIDType`: the caller's, `with_class`; 0 unset) -- `sim::round`'s.
    pub muzzle: f32,
    pub arming_distance: f32,
    pub id_type: u8,
    /// `Sound_Radius` by the scale (0 absent): Fire's type-7 noise. `ImpactRadius` by the scale -- `None` absent
    /// (the constructor's value, not read here): HandleImpact's type-6 noise.
    pub sound_radius: f32,
    pub impact_radius: Option<f32>,
}

impl WeaponK {
    pub fn with_class(mut self, id_type: u8) -> WeaponK {
        self.id_type = id_type;
        self
    }
    /// `CZFTSWeapon::IsGrenadeLauncherAmmo`: class 171 or 185.
    pub fn launcher(&self) -> bool {
        matches!(self.id_type, 171 | 185)
    }
    /// `CZWeapon::IsDirectFire`: none of 171, 185, 121, 151, 190, 230 (a ONE_FRAME shot); `None` the class unset.
    pub fn direct(&self) -> Option<bool> {
        (self.id_type != 0).then(|| !matches!(self.id_type, 171 | 185 | 121 | 151 | 190 | 230))
    }

    pub fn read(rdr: &gamez::rdr::Value, id: u8, scale: f32) -> Option<WeaponK> {
        use gamez::rdr;
        let real = |e: &gamez::rdr::Value, tag: &[u8]| {
            let mut v = [0f32];
            if rdr::find_real(e, tag, &mut v) { v[0] } else { 0.0 }
        };
        let w = rdr::findtag(rdr, b"ZWEAPON")?.value()?.items().iter().find(|e| {
            let mut i = [0i32];
            rdr::find_int(e, b"ID", &mut i) && i[0] == id as i32
        })?;
        let ammo_name = rdr::findtag(w, b"AMMO_TYPES")
            .and_then(|f| f.value())
            .and_then(|t| t.item(0))
            .and_then(|t| rdr::find_string(t, b"NAME").flatten())?;
        let a = rdr::findtag(rdr, b"ZAMMO")?
            .value()?
            .items()
            .iter()
            .find(|e| rdr::find_string(e, b"InternalName").flatten() == Some(ammo_name))?;
        Some(WeaponK {
            impact: real(a, b"ImpactDamage"),
            pierce: real(a, b"Piercing"),
            explosion: real(a, b"Explosion_Damage"),
            radius: real(a, b"Explosion_Radius") * scale,
            effective: real(w, b"Effective_Range") * scale,
            max_range: real(w, b"Maximum_Range") * scale,
            bonus: real(w, b"Damage_Modifier"),
            muzzle: real(w, b"Muzzle_Velocity") * scale,
            arming_distance: real(w, b"ArmingDistance") * scale,
            id_type: 0,
            sound_radius: real(w, b"Sound_Radius") * scale,
            impact_radius: {
                let mut v = [0f32];
                rdr::find_real(w, b"ImpactRadius", &mut v).then(|| v[0] * scale)
            },
        })
    }
}

/// (lane combat2) `AnimSet::ReadDeathAndFlinchAnims` (OVL2 0x5A4840): `damanim.rdr` (data/common) read into the
/// location-by-stance tables -- HEAD/RARM/LARM/BODY/RLEG/LLEG_DEATH_ANIMATIONS (`deathanim`), TEAMMATE_*_DEATH
/// (`teammatedeathanim`), *_FLINCH (`damageanim`), each block's STAND, CROUCH, PRONE lists of NAME (the rifle's
/// type, FindAnimType: -1 unknown) and PISTOL_NAME (the pistol tables, kept: SetPistolAnim maps them per set).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeathAnims {
    pub death: [[Vec<i32>; 3]; 6],
    pub pistol_death: [[Vec<i32>; 3]; 6],
    pub mate_death: [[Vec<i32>; 3]; 6],
    pub mate_pistol_death: [[Vec<i32>; 3]; 6],
    pub damage: [[Vec<i32>; 3]; 6],
    pub pistol_damage: [[Vec<i32>; 3]; 6],
}

const LOCS: [&[u8]; 6] = [b"HEAD", b"RARM", b"LARM", b"BODY", b"RLEG", b"LLEG"];

impl DeathAnims {
    /// `find`: FindAnimType (the type map's number for a name; -1 none).
    pub fn read(rdr: &gamez::rdr::Value, find: &dyn Fn(&[u8]) -> i32) -> DeathAnims {
        use gamez::rdr;
        let mut d = DeathAnims::default();
        let mut read = |name: &[u8], rifles: &mut [[Vec<i32>; 3]; 6], pistols: &mut [[Vec<i32>; 3]; 6], loc: usize| {
            let Some(block) = rdr::findtag(rdr, name).and_then(|f| f.value()) else { return };
            for (st, tag) in [b"STAND".as_slice(), b"CROUCH", b"PRONE"].iter().enumerate() {
                let Some(list) = rdr::findtag(block, tag).and_then(|f| f.value()) else { continue };
                for e in list.items() {
                    let n = rdr::find_string(e, b"NAME").flatten();
                    let p = rdr::find_string(e, b"PISTOL_NAME").flatten();
                    rifles[loc][st].push(n.map_or(-1, find));
                    pistols[loc][st].push(p.map_or(-1, find));
                }
            }
        };
        let (mut a, mut b) = (std::mem::take(&mut d.death), std::mem::take(&mut d.pistol_death));
        for (l, n) in LOCS.iter().enumerate() {
            read(&[n, &b"_DEATH_ANIMATIONS"[..]].concat(), &mut a, &mut b, l);
        }
        let (mut c, mut e) = (std::mem::take(&mut d.mate_death), std::mem::take(&mut d.mate_pistol_death));
        for (l, n) in LOCS.iter().enumerate() {
            read(&[&b"TEAMMATE_"[..], n, b"_DEATH_ANIMATIONS"].concat(), &mut c, &mut e, l);
        }
        let (mut f, mut g) = (std::mem::take(&mut d.damage), std::mem::take(&mut d.pistol_damage));
        for (l, n) in LOCS.iter().enumerate() {
            read(&[n, &b"_FLINCH_ANIMATIONS"[..]].concat(), &mut f, &mut g, l);
        }
        DeathAnims { death: a, pistol_death: b, mate_death: c, mate_pistol_death: e, damage: f, pistol_damage: g }
    }

    /// `func_005A0950(seal, loc, state)` (OVL2): one of the table's at random -- a SEAL of the player's team (not the
    /// player) by the teammates' table, its location 3's for the stance, then standing's, when the pick is none;
    /// anyone else by the deaths' (location 3's for the stance when none); the deaths' location 3 standing anim when
    /// all else is none. One draw (`rand() % n`) only when the list has more than one. `Err`: a fallback the table
    /// leaves empty (the game indexes an empty vector).
    pub fn pick_death(&self, loc: usize, state: usize, teammate: bool, rand: &mut dyn FnMut() -> i32) -> R<i32> {
        let first = |t: &[[Vec<i32>; 3]; 6], l: usize, s: usize| t[l][s].first().copied().ok_or("an empty death table's first (the game reads past the vector)");
        let mut anim = -1;
        let t = if teammate { &self.mate_death } else { &self.death };
        let n = t[loc][state].len();
        if n > 0 {
            anim = t[loc][state][if n == 1 { 0 } else { (rand() % n as i32) as usize }];
            if anim == -1 {
                anim = first(t, 3, state)?;
            }
            if teammate && anim == -1 {
                anim = first(t, 3, 0)?;
            }
        }
        if anim == -1 {
            anim = first(&self.death, 3, 0)?;
        }
        Ok(anim)
    }

    /// Lane combat3: FindRandomDamageAnim's pick (OVL2, seal_env.cpp) offline, the stance given (the caller's
    /// [`crate::machine::Body::damage_stance`]): none (`-1`) for an empty list, the one, else `rand() % n` (the online
    /// re-pick away from 0x3DEDF0/F8/E00 is the network's: not here).
    pub fn pick_damage(&self, loc: usize, state: usize, rand: &mut dyn FnMut() -> i32) -> i32 {
        let l = &self.damage[loc][state];
        match l.len() {
            0 => -1,
            1 => l[0],
            n => l[(rand() % n as i32) as usize],
        }
    }
}
