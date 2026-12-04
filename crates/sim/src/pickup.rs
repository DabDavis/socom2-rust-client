//! Lane ai29: the pickups and the death's kit drop -- pickup_main.cpp's CPickup list (Create, GetNext's range walk,
//! IsWeaponNear) and seal_env.cpp's func_005A0040 (the death's callback, func_005A2680, once the death anim passes its
//! `DropWeapon` fraction): DropAmmo(-1) (CZKit::FillAmmoPickupInstance's stash, an ammunition box at the SEAL's place)
//! then DropItem of the primary and the pistol (offline only where no such weapon lies within 50) -- the item's gear
//! part's node let go into the world at the part's place (PartInSpace, turned by the body's quaternion), the part left
//! without its node, a pickup of kind 8 the SEAL owns.
//!
//! Offline only: online (`theNetwork.m_9`) the launcher's drop, the ghost / unfelt tests and the net create are not
//! written (refused by the caller passing `online`). The kit's `m_ammo[i]` is taken to be present wherever the item is
//! (the kit is made from the loadout, each weapon with its own ammunition: `kit::KitWeapon`'s note); a removal that
//! would move the primary or the pistol down the kit (CompactItems before DropItem reads the indices it took first) is
//! refused. The drop anim (`ZAnim "drop_item"`, ActivateArg(1, 3, node)) is the caller's: its OBJECT_MOTION is
//! `ui::exec`'s (lane M14).

use crate::body::{Quat, Vu0};
use crate::kit::Kit;
use crate::pose::Parts;

type R<T> = Result<T, &'static str>;

/// `PU_WEAPON`, `PU_AMMO`.
pub const PU_WEAPON: u8 = 8;
pub const PU_AMMO: u8 = 9;

/// One listed pickup (`CPickup`): its kind, owner, id (`nextPickupId++`), the weapon's item (-1 ammunition), its
/// node's place and turn as made, the pistol flag (`m_secondary`), and the stash's rounds (ammunition).
#[derive(Clone, Debug, PartialEq)]
pub struct Pickup {
    pub owner: u32,
    pub kind: u8,
    pub id: u16,
    pub item: i32,
    pub pos: [f32; 3],
    pub quat: [f32; 4],
    pub secondary: bool,
    pub stash: Vec<(i32, i32)>,
}

/// `CPickup::m_list`, `nextPickupId` (OVL1 0x3DF170: 1 at the start), `m_isOpen` (CMission's Open). `start_made`:
/// the mission's own pickups (ftsFixupAiMap: each AI map reader's PICKUP, a WEAPON's model and an AMMO box, set
/// down by aiMapPlaceItem -- M51 makes 11 before the first frame) are listed; without them IsWeaponNear's answer and
/// the ids are not known and the death's drop refuses.
#[derive(Clone, Debug)]
pub struct Pickups {
    pub list: Vec<Pickup>,
    pub next_id: u16,
    pub open: bool,
    pub start_made: bool,
}

impl Default for Pickups {
    fn default() -> Self {
        Pickups { list: vec![], next_id: 1, open: true, start_made: false }
    }
}

impl Pickups {
    /// `CPickup::Create(owner, type, node, data)`: none with the list shut; else listed with the next id.
    pub fn create(&mut self, mut p: Pickup) -> Option<&Pickup> {
        if !self.open {
            return None;
        }
        p.id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        self.list.push(p);
        self.list.last()
    }

    /// `CPickup::IsWeaponNear(item, pos, range)`: GetNext's walk -- a weapon pickup whose node is within the range
    /// (squared, strictly) holding that item.
    pub fn is_weapon_near(&self, item: u8, pos: [f32; 3], range: f32) -> bool {
        let r2 = range * range;
        self.list.iter().any(|p| {
            if p.kind != PU_WEAPON {
                return false;
            }
            let d = [p.pos[0] - pos[0], p.pos[1] - pos[1], p.pos[2] - pos[2]];
            d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < r2 && p.item == item as i32
        })
    }
}

/// `CZWeapon::IsPrimary` / `IsSecondary` by the item's class (`zoom::id_type`).
fn is_primary(id: u8) -> bool {
    matches!(crate::zoom::id_type(id), 31 | 51 | 81 | 91 | 101 | 141)
}
fn is_secondary(id: u8) -> bool {
    crate::zoom::id_type(id) == 4
}

fn ids(kit: &Kit) -> Vec<Option<u8>> {
    kit.weapons.iter().map(|w| w.map(|w| w.id)).collect()
}

/// The dying SEAL as func_005A0040 reads it.
pub struct Dying<'a> {
    pub id: u32,
    pub team: u32,
    pub remote: bool,
    pub online: bool,
    /// (lane n36) Online, the arms that keep the kit: func_002C2FD0 on the SEAL (the local player's: the lobby's
    /// JoinAsSpectator), a ghost's death (`m_deathType == DEATH_GHOST`), the game's respawns (the net game's `m_dc`,
    /// `mp_allow_respawn`). Unread offline.
    pub spectator: bool,
    pub ghost: bool,
    pub respawns: bool,
    pub pos: [f32; 3],
    pub quat: [f32; 4],
    /// The item's gear part's world place by its name ("rifle", "pistol"), its node let go ([`part_place`] on the
    /// body's parts); `None` where the part or its node is missing (DropItem's null).
    pub place: &'a mut dyn FnMut(&'static str) -> R<Option<([f32; 3], [f32; 4])>>,
}

/// What a drop made (for the world: the box `fiftycal_box`, a weapon's own model) and the kit's events.
#[derive(Clone, Debug, PartialEq)]
pub enum Made {
    Ammo { pickup: Pickup },
    Weapon { pickup: Pickup, index: usize, part: &'static str },
    /// FillAmmoPickupInstance's selection fell off: `WepWaitOn` on the body (the dead body's: not modelled).
    WaitOn,
}

/// (lane n36) func_005A0040 run by the player's own tick where the death anim's callback (func_005A2680) lands -- before
/// that tick's UpdateAimParams, which then finds the weapon's node gone -- from the inputs the owner armed it with (its
/// pickups lent for the tick: `pickups` goes back after). Each drop's answer in `done`, the owner's to report.
#[derive(Clone, Debug)]
pub struct KitDrop {
    pub pickups: Pickups,
    pub id: u32,
    pub team: u32,
    pub online: bool,
    pub spectator: bool,
    pub ghost: bool,
    pub respawns: bool,
    pub done: Vec<R<Vec<Made>>>,
}

/// `func_005A0040(seal)`. (lane n36) Online: no drop for a spectator, a ghost's death or a game that respawns; the
/// primary and the pistol dropped whatever lies near (no IsWeaponNear); a launcher (GetClass145Index, an item of class
/// 145) refused -- its ammunition test (ItemHasAmmo of item 185 or 186) not written.
pub fn death_drop(pk: &mut Pickups, kit: &mut Kit, mut s: Dying) -> R<Vec<Made>> {
    let mut out = vec![];
    if s.team & 2 != 0 || s.remote {
        return Ok(out);
    }
    if s.online {
        if s.spectator || s.ghost || s.respawns {
            return Ok(out);
        }
        let it = ids(kit);
        if it.iter().flatten().any(|&id| crate::zoom::id_type(id) == 145) {
            return Err("the death's kit drop online with a launcher (GetClass145Index: its ammunition's test and DropItem): not written");
        }
        let n = kit.items.len().min(it.len());
        let primary = (0..n).find(|&i| it[i].is_some_and(is_primary));
        let secondary = (0..n).find(|&i| it[i].is_some_and(is_secondary));
        drop_ammo(pk, kit, &s, &mut out, [primary, secondary])?;
        if let Some(i) = primary {
            drop_item(pk, kit, &mut s, i, &mut out)?;
        }
        if let Some(i) = secondary {
            drop_item(pk, kit, &mut s, i, &mut out)?;
        }
        return Ok(out);
    }
    if !pk.start_made {
        return Err("the death's kit drop: the mission's own pickups (ftsFixupAiMap) not listed -- IsWeaponNear and the ids unknown");
    }
    let it = ids(kit);
    let n = kit.items.len().min(it.len());
    let primary = (0..n).find(|&i| it[i].is_some_and(is_primary));
    let secondary = (0..n).find(|&i| it[i].is_some_and(is_secondary));
    let (pe, se) = (primary.and_then(|i| it[i]), secondary.and_then(|i| it[i]));
    drop_ammo(pk, kit, &s, &mut out, [primary, secondary])?;
    if let (Some(i), Some(e)) = (primary, pe)
        && !pk.is_weapon_near(e, s.pos, 50.0)
    {
        drop_item(pk, kit, &mut s, i, &mut out)?;
    }
    if let (Some(i), Some(e)) = (secondary, se)
        && !pk.is_weapon_near(e, s.pos, 50.0)
    {
        drop_item(pk, kit, &mut s, i, &mut out)?;
    }
    Ok(out)
}

/// `DropAmmo(-1)`: CZKit::FillAmmoPickupInstance (every item with a weapon: its rounds in the stash when a magazine
/// holds any and its class is not 185 -- a rifle's or pistol's entry without the weapon --, its ammunition let go,
/// its magazines emptied, the item let go but a primary, a pistol or a launcher; then CompactItems), and the box made
/// at the SEAL's place (`m_quat.Apply(zero)` + posW, MakeYXZRot(0, 0, 0)) when an entry holds rounds.
fn drop_ammo(pk: &mut Pickups, kit: &mut Kit, s: &Dying, out: &mut Vec<Made>, keep: [Option<usize>; 2]) -> R<()> {
    if !pk.open {
        return Ok(());
    }
    let it = ids(kit);
    let n = kit.items.len().min(it.len());
    let mut stash = vec![];
    let mut removed = vec![];
    for i in 0..n {
        let Some(id) = it[i] else { continue };
        let kept = is_primary(id) || is_secondary(id);
        let total: i32 = kit.reloads.get(i).map_or(0, |r| r.iter().sum());
        let has = kit.reloads.get(i).is_some_and(|r| r.iter().any(|&x| x > 0));
        if has && crate::zoom::id_type(id) != 185 {
            stash.push((if kept { -1 } else { id as i32 }, total));
        }
        if !kept && crate::zoom::id_type(id) != 145 {
            removed.push(i);
        }
        if let Some(r) = kit.reloads.get_mut(i) {
            *r = [0; 10];
        }
    }
    if removed.iter().any(|&r| keep.iter().flatten().any(|&k| r < k)) {
        return Err("DropAmmo's CompactItems moving the primary or the pistol down the kit (DropItem's index then another item's): not written");
    }
    // CompactItems with every removal past the kept items: the tail closed up
    for &r in removed.iter().rev() {
        if r < kit.weapons.len() {
            kit.weapons.remove(r);
        }
        if r < kit.items.len() {
            kit.items.remove(r);
        }
        if r < kit.reloads.len() {
            kit.reloads.remove(r);
        }
        if r < kit.cur_mag.len() {
            kit.cur_mag.remove(r);
        }
        if r < kit.fire_modes.len() {
            kit.fire_modes.remove(r);
        }
    }
    if !removed.is_empty() && (kit.selected < 0 || kit.selected as usize >= kit.items.len() || kit.weapons.get(kit.selected as usize).is_none_or(|w| w.is_none())) {
        kit.selected = 0;
        out.push(Made::WaitOn);
    }
    if stash.iter().all(|&(_, r)| r == 0) {
        return Ok(());
    }
    let p = Pickup { owner: s.id, kind: PU_AMMO, id: 0, item: -1, pos: s.pos, quat: [0.0, 0.0, 0.0, 1.0], secondary: false, stash };
    if let Some(p) = pk.create(p) {
        out.push(Made::Ammo { pickup: p.clone() });
    }
    Ok(())
}

/// `DropItem(index, false)`: the item's gear part by its fire class (1 the rifle, 2 the pistol; 4 the launcher's --
/// refused: no such part here) with its node; the part's place in the body (PartInSpace of a zero offset), turned by
/// the body's quaternion onto its place; the node let go (the part keeps no node), a weapon pickup, the pistol's flag.
fn drop_item(pk: &mut Pickups, kit: &mut Kit, s: &mut Dying, index: usize, out: &mut Vec<Made>) -> R<()> {
    if !pk.open {
        return Ok(());
    }
    if kit.items.len() < index {
        return Ok(());
    }
    let Some(id) = kit.weapons.get(index).copied().flatten().map(|w| w.id) else { return Ok(()) };
    let fc = gamez::chars::fire_class(id);
    let name = match fc {
        1 => "rifle",
        2 => "pistol",
        4 => return Err("DropItem of a launcher (fire class 4's gear part): not written"),
        _ => return Ok(()),
    };
    let Some((at, quat)) = (s.place)(name)? else { return Ok(()) };
    let made = Pickup { owner: s.id, kind: PU_WEAPON, id: 0, item: id as i32, pos: at, quat, secondary: fc == 2, stash: vec![] };
    if let Some(p) = pk.create(made) {
        out.push(Made::Weapon { pickup: p.clone(), index, part: name });
    }
    Ok(())
}

/// DropItem's place for the part `name` of `parts` (PartInSpace of a zero offset, `m_quat.Apply` + posW, the turn
/// `m_quat * rot`) and the node let go from the part (`part->m_node = 0`: the part keeps no node). `None`: no such
/// part or no node on it.
pub fn part_place(parts: &mut Parts, vu0: &mut Vu0, name: &str, pos: [f32; 3], quat: [f32; 4]) -> R<Option<([f32; 3], [f32; 4])>> {
    let Some(part) = crate::pose::named(parts, name) else { return Ok(None) };
    if parts.parts[part].as_ref().is_none_or(|p| p.node_t.is_none()) {
        return Ok(None);
    }
    let (off, rot) = parts.part_in_space(vu0, part, Some([0.0; 3]))?;
    let q = Quat(quat);
    let at = vu0.apply(&q, off).ok_or("CQuat::Apply")?;
    let at = [at[0] + pos[0], at[1] + pos[1], at[2] + pos[2]];
    let p = parts.parts[part].as_mut().unwrap();
    p.node_t = None;
    p.node_r = None;
    Ok(Some((at, q.mul(&Quat(rot)).0)))
}
