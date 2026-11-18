//! The blast's stun (lane S28), written from the decomp's `zseal/seal_env.cpp` and `zseal/seal_control.cpp`:
//! what a SEAL the blast reached makes of it once its head's ray has run -- `CZSealBody::HandleGrenadeExplosion`'s
//! walk of that ray's hits from the blast outward (past the SEAL's own nodes and anything a blast passes:
//! a particle system, a liquid, a pickup, a person), the blast's scale by the SEAL's distance, the stun by
//! the item (func_005A5250 into `HandleStunDamage`: the kind's highest amount kept), the pellets that
//! reach (func_005A18B0, its `rand()` draws the record's), `TickStun`'s run-down at the character's
//! recovery rate, and the player's controller's answer (`CSealCtrl::OnStunDamage`: the blind anim by how
//! near the blast was and how the player faced it).
//!
//! Not written: the pellets' damage (PelletDamage's location by its draw and func_005A5830 -- the
//! flashbang deals none), the ears' sound and the groups' volume, the AI controller's answer
//! (`CSealCtrlAi::OnStunDamage`: the senses and the stun state -- the AI lane's; a Navy SEAL, the
//! teammates, does nothing past its group's abort, which is written: `ai_goes`).

type P = [f32; 3];

thread_local! {
    static CONTROL: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// Negative controls: 1 the walk not passing the SEAL's own nodes, 2 the walk stopped by a person's
/// polygon (the PERSON material not passed), 3 the kind's amount not kept at its highest (each stun
/// taken as it comes), 4 the run-down without the recovery rate (dT alone), 5 the blind's facing
/// inverted, 6 the blast's scale by the distance (not its square), 7 nothing blocking the blast (the walk
/// ends at no hit); 0 none.
pub fn set_control(k: u8) {
    CONTROL.with(|c| c.set(k));
}

fn control() -> u8 {
    CONTROL.with(|c| c.get())
}

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn len_sq(d: P) -> f32 {
    d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
}

/// A hit of the head's ray as the walk reads it: the point, the material (`IntersectStruct::GetMaterial`),
/// whether the hit node is the SEAL's own (its node or under it).
#[derive(Clone, Debug)]
pub struct WalkHit {
    pub pos: P,
    pub material: usize,
    pub mine: bool,
}

/// HandleGrenadeExplosion's walk: the hits taken from the ray's tail (the blast) outward, each farther
/// than the last taken, the SEAL's own passed; the first whose material is none of a particle system,
/// a liquid, a pickup or the people's (`person`, zwep::personMaterialId) blocks the blast. Two hits at
/// the same distance: the later in the list is never taken (strictly farther). Whether blocked, and
/// the index of the hit that blocked it.
pub fn walk(tail: P, hits: &[WalkHit], mats: &crate::material::Materials, person: usize) -> Option<usize> {
    let mut best: Option<usize> = None;
    loop {
        let last = match best {
            None => 0.0f32,
            Some(b) => len_sq(sub(hits[b].pos, tail)),
        };
        best = None;
        let mut bestd = 0.0f32;
        for (i, h) in hits.iter().enumerate() {
            if h.mine && control() != 1 {
                continue;
            }
            let dd = len_sq(sub(h.pos, tail));
            if dd > last && (best.is_none() || dd < bestd) {
                best = Some(i);
                bestd = dd;
            }
        }
        let b = best?;
        let m = mats.ex(hits[b].material);
        let person_passes = control() != 2 && person == hits[b].material;
        if !m.particle && !m.liquid && !m.pickup && !person_passes && control() != 7 {
            return Some(b);
        }
    }
}

/// The blast's scale at the SEAL: 1 less the share of the radius's square its distance's square is
/// (`pos`, m_posW; `from`, the projectile's frame start), 0 past it; 1 without a radius.
pub fn blast_scale(radius: f32, pos: P, from: P) -> f32 {
    if radius > 0.0 {
        let r2 = radius * radius;
        let d = sub(pos, from);
        let dd = if control() == 6 { len_sq(d).sqrt() } else { len_sq(d) };
        if r2 > dd { 1.0 - dd / r2 } else { 0.0 }
    } else {
        1.0
    }
}

/// func_005A5250: a hit's stun by the item -- 123 (the flashbang) two of kind 0, 125 (tear gas) three
/// of kind 1, 122 (smoke) and 127 two of kind 3, anything else five of kind 4 scaled.
pub fn stun_by_item(item: u8, scale: Option<f32>) -> (usize, f32) {
    match item {
        123 => (0, 2.0),
        125 => (1, 3.0),
        122 | 127 => (3, 2.0),
        _ => (4, scale.map_or(5.0, |s| 5.0 * s)),
    }
}

/// A SEAL's stun: `m_stunned`, `m_stunval[7]`, `m_am_stunned`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stun {
    pub stunned: bool,
    pub val: [f32; 7],
    pub am_stunned: bool,
}

/// What the stun hands the controller (`OnStunDamage(type, amount)`): each call, in order.
pub type Told = Vec<(usize, f32)>;

impl Stun {
    /// `HandleStunDamage`: stunned, the kind's highest kept, the controller told the kind's value.
    pub fn take(&mut self, kind: usize, amount: f32, told: &mut Told) {
        if kind < 8 {
            self.stunned = true;
            if kind < 7 {
                if self.val[kind] < amount || control() == 3 {
                    self.val[kind] = amount;
                }
                told.push((kind, self.val[kind]));
            }
        }
    }

    /// `TickStun(dT)`: each kind left run down at the recovery rate (an int, `m_charType`'s
    /// recovery_factor), the SEAL stunned while any is left, a kind recovered as it reaches zero
    /// (HandleStunRecovery: the bit cleared; kind 5 leaves twenty of kind 6); not stunned, the bit
    /// cleared.
    pub fn tick(&mut self, recovery: i32, dt: f32, told: &mut Told) {
        if self.stunned {
            self.stunned = false;
            for i in 0..7 {
                let was = self.val[i] > 0.0;
                if self.val[i] > 0.0 {
                    let rate = if control() == 4 { 1.0 } else { recovery as f32 };
                    self.val[i] -= rate * dt;
                    if self.val[i] > 0.0 {
                        self.stunned = true;
                    }
                }
                if was && self.val[i] <= 0.0 {
                    self.am_stunned = false;
                    if i == 5 {
                        self.take(6, 20.0, told);
                    }
                }
            }
        } else {
            self.am_stunned = false;
        }
    }
}

/// The blast as HandleGrenadeExplosion takes it, past the walk: the item, the projectile's GetFlag9,
/// its frame start, the ammunition's explosion radius (0 none), the SEAL's place.
pub struct Blast {
    pub item: u8,
    pub flag9: bool,
    pub from: P,
    pub radius: f32,
}

/// What HandleGrenadeExplosion decided: blocked (the hit's index), the scale, the stun taken (the
/// controller's calls), the ears rung (a player's, not the shotguns' 81-84).
#[derive(Debug, Default, PartialEq)]
pub struct Outcome {
    pub blocked: Option<usize>,
    pub scale: Option<f32>,
    pub told: Told,
    pub ears: bool,
}

/// HandleGrenadeExplosion past the projectile's checks: the walk, then -- not blocked, or a flag-9
/// shot -- the scale, and a positive scale's stun (`stun`) and ears. The pellets after it are the
/// caller's (func_005A18B0 draws).
pub fn explode(
    stun: &mut Stun,
    b: &Blast,
    pos: P,
    is_player: bool,
    tail: P,
    hits: &[WalkHit],
    mats: &crate::material::Materials,
    person: usize,
) -> Outcome {
    let mut o = Outcome {
        blocked: walk(tail, hits, mats, person),
        ..Default::default()
    };
    if o.blocked.is_none() || b.flag9 {
        let scale = blast_scale(b.radius, pos, b.from);
        o.scale = Some(scale);
        if scale > 0.0 {
            let (k, a) = stun_by_item(b.item, Some(scale));
            stun.take(k, a, &mut o.told);
            o.ears = is_player && !matches!(b.item, 81..=84);
        }
    }
    o
}

/// func_005A18B0: how many of a projectile's pellets reach the SEAL offline -- 8 within 30, 1-7 by the
/// first draw (`r`, `rand()` over 2^31), one fewer crouched and three fewer prone for any weapon kind
/// but the shotgun's (81), none below zero; past 30 the count falls with the distance's square, its
/// fraction kept by the second draw. `draw` hands the `rand()` values in order. `stance`: 1 crouched,
/// 2 prone (GetStance), else standing.
pub fn pellets(pos: P, from: P, id_type: u8, stance: i32, draw: &mut dyn FnMut() -> Option<i32>) -> Option<i32> {
    let d = sub(pos, from);
    let dist = len_sq(d);
    let mut n = 0i32;
    if dist < 900.0 {
        n += 8;
    }
    let r = rand01(draw()?);
    n += if r < 0.05 {
        1
    } else if r < 0.15 {
        2
    } else if r < 0.5 {
        4
    } else if r < 0.85 {
        5
    } else if r < 0.95 {
        6
    } else if r <= 1.0 {
        7
    } else {
        0
    };
    if id_type != 81 {
        match stance {
            2 => n -= 3,
            1 => n -= 1,
            _ => {}
        }
    }
    if n < 0 {
        n = 0;
    }
    if n > 0 && !(dist <= 900.0) {
        let mut f = 900.0f32 * n as f32 / dist;
        n = f as i32;
        f -= n as f32;
        // RandBetween(0, 1): lo + (hi - lo) * Rand01()
        if 0.0f32 + (1.0f32 - 0.0f32) * rand01(draw()?) <= f {
            n += 1;
        }
    }
    Some(n)
}

/// seal_env.cpp's Rand01: `rand()` times 2^-31 (as 4.656612873e-10f).
pub fn rand01(r: i32) -> f32 {
    4.656612873e-10f32 * r as f32
}

/// seal_control.cpp's FLASHBANG_DOT: the cosine of 75 degrees (`__sinit`'s cosf).
pub fn flashbang_dot() -> f32 {
    (0.017453292f32 * 75.0f32).cos()
}

/// `CSealCtrl::OnStunDamage` (the player's controller): a flash (kind 0) from a point within 150 picks
/// the blind anim's level -- 1 when the player faced away from it (the blast behind: the forward axis
/// within 75 degrees of the way from the blast) or the projectile has bit 19, else by `1 - dot * f`
/// (f 1 within 80, falling off to 150): 3 under 0.3, 2 under 0.6, else 1. `fwd` the node's matrix's
/// third row; `b19` the body's m_tempprojectile's bit (none: false). None: no anim.
pub fn blind_level(kind: usize, from: Option<P>, pos: P, fwd: P, b19: bool) -> Option<u8> {
    let from = from?;
    if kind != 0 {
        return None;
    }
    let mut dir = sub(pos, from);
    let l = len_sq(dir).sqrt();
    if l != 0.0 {
        let inv = 1.0f32 / l;
        dir = [dir[0] * inv, dir[1] * inv, dir[2] * inv];
    }
    let dot = fwd[0] * dir[0] + fwd[1] * dir[1] + fwd[2] * dir[2];
    let d2 = len_sq(sub(pos, from));
    let facing = (dot > flashbang_dot()) != (control() == 5);
    if !(d2 < 22500.0) {
        return None;
    }
    let mut f = 1.0f32;
    if !(d2 <= 6400.0) {
        f = 1.0 - 6.2e-5f32 * (d2 - 6400.0);
    }
    let s = 1.0 - dot * f;
    Some(if !facing || b19 {
        1
    } else if s < 0.3 {
        3
    } else if s < 0.6 {
        2
    } else {
        1
    })
}

/// `CSealCtrlAi::OnStunDamage`'s gate: a SEAL not a Navy SEAL (or the switch at OVL2 0x66B190 set) and
/// not already in the stun's state (AI state 28) answers the stun -- the senses and the state, not
/// written (the AI lane's); a Navy SEAL only aborts its group.
pub fn ai_goes(navy_seal: bool, switch: bool, in_stun_state: bool) -> bool {
    (!navy_seal || switch) && !in_stun_state
}
