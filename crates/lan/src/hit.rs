//! The Hit on the victim's console (fts_remote.cpp `HitPacketHandler`, OVL1 0x2BBBD0; seal_env.cpp
//! `CZSealBody::RemoteWeaponDamageVictim`, OVL2 0x5A1B80), for the local victim: the shooter decided the hit
//! (docs/lan-lane-scope.md 1.4), the victim's console applies its damage -- `func_005A5830` at the part
//! (`sim::damage::damage_at`: the armour, the body's share capping the limbs), then `UpdateHealth(where,
//! DEATH_BULLET)` (`sim::damage::update_health`) -- and on a death keeps the killer (`func_00547AA0`, the
//! shooter's id) and the weapon (`func_00547A90`: the item, `m_fc0` -> the SealState's `m_89`).
//!
//! Not here: the stats (`CSealStats::Hit`/`WasHit`/`HeadShot`, `m_count[1]`), the anims UpdateHealth plays (handed
//! back in `Update::anim`), func_0057E770. Refused: a shotgun's pellets (item kind 81: `Rand01` draws a location per
//! pellet).

use net::app::Hit;
use sim::damage::{self, DeathType, Health, Update};

/// What the handler did with one Hit for the local victim.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Taken {
    pub update: Update,
    /// Killed by this hit: the killer's id (the shooter's) and the weapon (the item byte).
    pub death: Option<(u16, u8)>,
}

/// `HitPacketHandler`'s guard: nothing unless the abort valve takes hits (not 1 or 2) and the game is in play.
pub fn handled(abort_valve: i32, major_state: u8) -> bool {
    !(abort_valve == 1 || abort_valve == 2) && major_state == 3
}

/// `RemoteWeaponDamageVictim(where, damage, 0.05 * pierce, victim, shooter, item, hit)` with `victim == this`.
/// `shooter_id`: the shooter's body's entity id (`GetBodyFromObjectIndex(p->shooter)->m_id`).
pub fn victim(h: &mut Health, hit: &Hit, shooter_id: u16) -> Result<Taken, &'static str> {
    let kind = gamez::chars::id_type(hit.item);
    if kind == 81 {
        return Err("a shotgun's pellets: a Rand01 location each");
    }
    let damage = hit.damage as f32;
    let pierce = 0.05f32 * hit.pierce as f32;
    let loc = hit.part as usize;
    if loc > 5 {
        return Err("a body part past the six locations");
    }
    let alive = h.alive;
    // the head (not a grenade's) and every other part take func_005A5830 alike; the head's stats are not modelled
    damage::damage_at(h, loc, damage, pierce);
    let update = damage::update_health(h, loc, DeathType::Bullet);
    let death = (alive && !h.alive).then_some((shooter_id, hit.item));
    Ok(Taken { update, death })
}

/// `UpdateLocalSeal`'s six health bytes (fields 17-22: `m_82..m_87`), each location's value over its full value
/// saturated to 0..1, `ceilf(255 * f)`: the head, the body, the left leg, the right leg, the left arm, the right arm.
pub fn health_bytes(h: &Health) -> [u8; 6] {
    [0usize, 3, 5, 4, 2, 1].map(|i| {
        let f = (h.ffc[i] / h.max[i]).clamp(0.0, 1.0);
        (255.0f32 * f).ceil() as u8
    })
}
