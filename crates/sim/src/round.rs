//! Lane combat2: a direct-fire round's one frame (CZProjectile with `m_shottype` ONE_FRAME), written from the
//! decomp's `zweapon/zwep_projectile.cpp`: SetProjectile (the frame at the start, the velocity the muzzle's along the
//! direction plus the carrier's, the range the weapon's `GetMaxRange`; a direct-fire weapon makes the shot ONE_FRAME),
//! PreTick's ONE_FRAME arm (the velocity normalised, the frame's end 1.1 of the range along it, the speed then 300;
//! the ray registered on the direct-fire set -- the port's `[di] B 50002 40 <owner>` --, the owner ignored),
//! HandleIntersections (the hits nearest the tail first, each strictly past the last dealt with and within the
//! range as it stands; a material of penetration 1 passed over) and HandleImpact for a class that does not bounce
//! (a person's hit taken up to its SEAL -- `m_78`, a second hit on the same SEAL `same`, a new one echoing --; out
//! of range spent (4); else the range cut by the material's penetration with a tenth of the ammunition's pierce
//! added, and on (2) while the hit is still within it). PostTick removes a direct-fire shot after its one walk.
//!
//! There is no flight to step: the game's bullet is the one ray -- no gravity, no muzzle step (PreTick's NORMAL arm
//! is the grenades', `crate::proj`). What a round does at each impact (the node extension's OnWeaponHit:
//! `crate::damage::on_weapon_hit` for a SEAL) is the caller's, in the walk's order.
//!
//! Refused (`Err`): an arming distance (a dud's bounce), an explosive round (the ammunition's explosion radius: the
//! detonation), a grenade launcher's (IsGrenadeLauncherAmmo). Not written (nothing a record compares): the marks,
//! the hit anims, the impact's AI noise (`impact_noise` hands the event's place and range back for the hearing
//! lane), the network's state.

type R<T> = Result<T, &'static str>;
pub type P = [f32; 3];

/// A hit as the walk reads it: the point and normal, the material's index (`GetMaterial`), and for a hit on a
/// person the SEAL it belongs to (HandleImpact's walk up to the node below the root: the caller's id). `owned`: a
/// hit under the shooter's own node (HandleIntersections skips it).
#[derive(Clone, Debug, PartialEq)]
pub struct RHit {
    pub pos: P,
    pub norm: P,
    pub material: usize,
    pub seal: Option<u32>,
    pub owned: bool,
}

/// One HandleImpact: the hit's index, the distance squared from the tail (`mindist`), the range before and after,
/// the answer (2 on, 4 spent), `same` (the SEAL the round hit last: no mark, no noise), the remembered SEAL
/// (`m_78`) and the echo after.
#[derive(Clone, Debug, PartialEq)]
pub struct Impact {
    pub hit: usize,
    pub dist: f32,
    pub range_before: f32,
    pub result: u8,
    pub range: f32,
    pub same: bool,
    pub m78: Option<u32>,
    pub echo: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Round {
    /// `m_startpos` / `m_framestartpos`: the fire position.
    pub tail: P,
    /// `m_frameendpos` after PreTick.
    pub tip: P,
    /// `m_vel` after PreTick (300 along the line).
    pub vel: P,
    pub currange: f32,
    pub m78: Option<u32>,
    pub echo: bool,
}

thread_local! {
    static CONTROL: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// Negative controls: 0 none; 1 the range not cut by the penetration (every impact goes on while in range); 2 the
/// the SEAL hit not remembered (`m_78` and the echo left: every person hit new); 3 the ray only the
/// range long (no 1.1).
pub fn set_control(k: u8) {
    CONTROL.with(|c| c.set(k));
}
fn control() -> u8 {
    CONTROL.with(|c| c.get())
}

/// `CPnt3D::Normalize()`: in place, a zero vector left.
fn normalize(a: P) -> P {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    if l != 0.0 {
        let inv = 1.0f32 / l;
        [a[0] * inv, a[1] * inv, a[2] * inv]
    } else {
        a
    }
}

/// What the round reads of the weapon and its ammunition (by the world's scale, as ZWepReader's).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoundK {
    pub muzzle: f32,
    pub max_range: f32,
    /// The ammunition's `ArmorPierce` (Piercing).
    pub pierce: f32,
    pub arming_distance: f32,
    pub explosion_radius: f32,
    pub launcher: bool,
}

impl Round {
    /// SetProjectile and the next frame's PreTick for a direct-fire weapon: `pos` the fire position, `dir` the
    /// perturbed aim (CZKit's), `carrier` the body's `m_velW`.
    pub fn launch(k: &RoundK, pos: P, dir: P, carrier: P) -> R<Round> {
        if k.arming_distance > 0.0 {
            return Err("an arming distance (HandleImpact's dud bounce): not written");
        }
        if k.explosion_radius != 0.0 {
            return Err("an explosive round (HandleImpact's detonation): not written");
        }
        if k.launcher {
            return Err("a grenade launcher's round: not written");
        }
        let v = [
            dir[0] * k.muzzle + carrier[0],
            dir[1] * k.muzzle + carrier[1],
            dir[2] * k.muzzle + carrier[2],
        ];
        let n = normalize(v);
        let reach = if control() == 3 { k.max_range } else { 1.1f32 * k.max_range };
        let tip = [pos[0] + n[0] * reach, pos[1] + n[1] * reach, pos[2] + n[2] * reach];
        Ok(Round {
            tail: pos,
            tip,
            vel: [n[0] * 300.0, n[1] * 300.0, n[2] * 300.0],
            currange: k.max_range,
            m78: None,
            echo: false,
        })
    }

    /// PostTick's HandleIntersections over the ray's hits (any order: the walk picks), HandleImpact at each; the
    /// impacts in the order dealt with.
    pub fn walk(&mut self, hits: &[RHit], mats: &crate::material::Materials, person: usize, pierce: f32) -> Vec<Impact> {
        let tail = self.tail;
        let d2 = |p: P| {
            let d = [p[0] - tail[0], p[1] - tail[1], p[2] - tail[2]];
            d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
        };
        let mut out = vec![];
        let mut closest: Option<usize> = None;
        loop {
            let range = self.currange * self.currange;
            let mut mindist = 0.0f32;
            let lastdist = closest.map_or(mindist, |c| d2(hits[c].pos));
            closest = None;
            for (i, h) in hits.iter().enumerate() {
                if h.owned {
                    continue;
                }
                let dist = d2(h.pos);
                let past = !(dist <= lastdist);
                if past && (closest.is_none() || dist < mindist) && dist < range {
                    closest = Some(i);
                    mindist = dist;
                }
            }
            let Some(c) = closest else {
                // DoMiss: the end as moved (within the range: 1.1 of it at most is never past GetMaxRange's
                // test? -- the frame's length is 1.1 of the range, so DoMiss answers spent off the network; either
                // way the shot is done and removed)
                break;
            };
            let h = &hits[c];
            let pen = mats.ex(h.material).penetration;
            if pen == 1.0 {
                continue;
            }
            let r = self.impact(h, c, mindist, pen, person, pierce);
            let go = r.result == 2;
            out.push(r);
            if !go {
                break;
            }
        }
        out
    }

    /// `HandleImpact` (a bullet's: no arming distance, no explosion, no launcher).
    fn impact(&mut self, h: &RHit, i: usize, dist: f32, pen: f32, person: usize, pierce: f32) -> Impact {
        let mut same = false;
        if h.material == person
            && let Some(s) = h.seal
        {
            if self.m78 == Some(s) {
                same = true;
            } else if control() != 2 {
                self.m78 = Some(s);
                self.echo = true;
            }
        }
        let before = self.currange;
        let result = if dist > self.currange * self.currange {
            4
        } else {
            let range = self.currange;
            let mut nr = range + range * (0.1f32 * pierce);
            nr *= pen;
            if nr < range && control() != 1 {
                self.currange = nr;
            }
            if dist > self.currange * self.currange { 4 } else { 2 }
        };
        Impact {
            hit: i,
            dist,
            range_before: before,
            result,
            range: self.currange,
            same,
            m78: self.m78,
            echo: self.echo,
        }
    }
}

/// HandleImpact's noise for the AI (a type-6 event, 0.1 s, the shooter's): the weapon's impact radius scaled by
/// the material's `impact_radius_mod`, raised past a unit for a new SEAL or a world hit before the round echoes --
/// the place and the range squared, or none. The hearing is lane sense3's.
pub fn impact_noise(imp: &Impact, h: &RHit, impact_radius: f32, mats: &crate::material::Materials, echo_before: bool) -> Option<(P, f32)> {
    if imp.same {
        return None;
    }
    let mut r = impact_radius;
    r *= mats.ex(h.material).impact_radius_mod;
    (r > 1.0 && !echo_before).then_some((h.pos, r * r))
}
