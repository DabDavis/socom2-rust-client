//! A thrown grenade in flight (lane S24), written from the decomp's `zweapon/zwep_projectile.cpp`
//! (CZProjectile::SetProjectile, PreTick, PostTick, HandleIntersections, HandleBounce, DoMiss,
//! HandleTimers, HandleDelayedDetonate, HandleDetonateExplosion, RegisterNextHit, HandleNextHit,
//! SetProjectileState), `zweapon/zwep_projlist.cpp` (CZProjectileList's PreTick and PostTick: the
//! `weapon_pre_tick` task at 3.0 and `weapon_post_tick` at 8.0, CWorld::diTick's delayed queries
//! at 5.0 between them -- st_core.cpp, fts_mission.cpp) and `zweapon/zwep_reader.cpp` (what the
//! flight reads of the weapon and its ammunition, lengths by the world's scale).
//!
//! The frame: PreTick (`pre_tick`) moves the shot -- the frame starts where the last ended, the
//! weapon's gravity pulled into the velocity, the end one step on -- and registers its ray from the
//! start to the end (a delayed set, `[di] B` in the port's record: the indirect-fire table's, its
//! ignored node the owner); the world answers it; PostTick (`post_tick`) runs the timers and walks
//! the hits nearest first (`HandleIntersections`): a bounce (`HandleBounce`) through a liquid damps
//! the velocity and goes on, off anything else reflects it, damped by the material's elasticity
//! (three quarters more on the first hit), the point lifted a tenth off the hit along its normal,
//! and a slow one turned upward comes to rest; none left, a miss (`DoMiss`: the end as moved, or
//! the start once it has rested). The fuse out (`HandleTimers`), it is to be detonated: the next
//! PreTick registers the blast's proximity (a sphere of the ammunition's radius), the PostTick
//! detonates (`HandleDelayedDetonate`: the ground under it asked at 0.5 and, with a radius, 10 --
//! two altitudes --, the point lifted 1); then each hit node's extension is reached by a ray of its
//! own (`RegisterNextHit`, the direct-fire table's second set, from the lifted point to the node's
//! box) one a frame, and once none is left the shot is to be removed: it falls again each frame
//! from where it ended (its velocity cleared by every PostTick since it rested) until the removal
//! timer runs out.
//!
//! Fed (the caller's): each frame's dT, the launch (CZKit::Fire's place and velocity -- lane S23's
//! `sim::throw` computes them; the port's `Wf` line), the ray's hits (`crate::collide`'s, or the
//! record's), the proximity's hits (a sphere set: `crate::collide` refuses type 4) and the second
//! set's far end (the hit node's box: a SEAL's).
//!
//! Not written (nothing the record shows reads them): the model's tumble (DoMiss's turn of the
//! instance), its orientation and shadow level, the hit and blast anims, the marks, the AI's
//! events, CheckHit and the node extensions' OnWeaponHit (the SEALs' reaction to the blast), the
//! network's grenade state. Refused (`Err`): an impact (HandleImpact: a shot of a class that does
//! not bounce), a hit under the owner (a SEAL's limb: the owner's node tree is not here), a proximity
//! hit on a world node (its extension is not known here), a launcher's push (item 185), the shot
//! past the weapon's range.

type R<T> = Result<T, &'static str>;
pub type P = [f32; 3];

/// What the flight reads of the weapon and its ammunition (ZWepReader: lengths by the world's
/// scale).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjK {
    /// The item's id and class (`GetIDType`).
    pub id: u8,
    pub id_type: u8,
    /// `Gravity_Acceleration` (9.8 absent) by the scale.
    pub gravity: f32,
    /// `Muzzle_Velocity` by the scale.
    pub muzzle: f32,
    /// `Maximum_Range` by the scale (`m_currange` at the launch).
    pub max_range: f32,
    /// `Timer1`, `Timer2` (9999999 absent): the fuse and the removal.
    pub timers: [f32; 2],
    /// The ammunition's `Explosion_Radius` by the scale.
    pub explosion_radius: f32,
    /// The ammunition's `IgnoreExplosionDI` tag (flag 9).
    pub ignore_explosion_di: bool,
    /// `zwep::personMaterialId` (CZWeapon::Open: ResolveMaterialIndex of OVL1 0x3FD328's name).
    pub person_material: usize,
}

/// `PROJECTILE_STATE`.
pub const FLYOUT: u8 = 1;
pub const AT_REST: u8 = 2;
pub const TO_BE_DETONATED: u8 = 3;
pub const DETONATION_TO_BE_HANDLED: u8 = 4;
pub const WAS_DETONATED: u8 = 5;
pub const TO_BE_REMOVED: u8 = 6;
pub const REMOVED: u8 = 7;

const NEVER: f32 = 9999999.0;

/// A hit as the projectile reads it (`IntersectStruct`): the point, the normal, the material's
/// index (`GetMaterial`: the polygon's, the default for 0; 0 without a polygon), the node's name.
#[derive(Clone, Debug, PartialEq)]
pub struct PHit {
    pub pos: P,
    pub norm: P,
    pub material: usize,
    pub node: Vec<u8>,
}

/// What a PreTick registered (the delayed query the world answers before PostTick).
#[derive(Clone, Debug, PartialEq)]
pub enum Reg {
    None,
    /// The frame's ray (RegIntersectDelayed on the first set, the owner ignored); `delayed` the
    /// set's bit 19 (set once it was to be detonated).
    Ray {
        tail: P,
        tip: P,
        delayed: bool,
    },
    /// The blast's proximity (RegProximityDelayed: the sphere at the start).
    Prox {
        at: P,
        radius: f32,
    },
    /// RegisterNextHit's ray from the start to the node's box on the second set, the node ignored
    /// (its far end the caller's).
    Next {
        tail: P,
        node: Vec<u8>,
    },
}

/// What a PostTick asked of the world at once (HandleDelayedDetonate's and HandleDetonateExplosion's
/// GetAltitude: the point and the reach).
#[derive(Clone, Debug, PartialEq)]
pub struct Alt {
    pub at: P,
    pub reach: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Proj {
    pub k: ProjK,
    pub state: u8,
    pub vel: P,
    pub start: P,
    pub end: P,
    /// `m_startpos` (the launch: HandleImpact's arming distance, not written).
    pub launch: P,
    pub time: f32,
    pub removal: f32,
    pub done: bool,
    pub first_hit: bool,
    pub has_rested: bool,
    /// `m_restnode`'s name (the node it came to rest on; taken active).
    pub rest_node: Option<Vec<u8>>,
    pub currange: f32,
    /// A query registered this frame (`m_intersecthandle != -1`).
    pub handle: bool,
    pub m_98: f32,
    pub b9: bool,
    pub b17: bool,
    pub b18: bool,
    /// The first set's bit 19 (`m_delayed`).
    pub delayed: bool,
    /// The proximity's hits once answered (the first set's, after the blast), the index walked.
    pub prox: Vec<PHit>,
    pub hit_index: usize,
    /// The second set taken (`m_di2`).
    pub di2: bool,
    /// Bounces and rests here, for the report.
    pub bounces: u32,
    pub rests: u32,
    /// Liquids passed through here, for the report.
    pub liquids: u32,
}

fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: P, s: f32) -> P {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: P, b: P) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn len(a: P) -> f32 {
    dot(a, a).sqrt()
}
/// `CPnt3D::Normalize()`: in place, a zero vector left.
fn normalize(a: P) -> P {
    let l = len(a);
    if l != 0.0 {
        let inv = 1.0f32 / l;
        [a[0] * inv, a[1] * inv, a[2] * inv]
    } else {
        a
    }
}
/// `CPnt3D::Reflect(n)`: `n * (-2 dot(v, n))`, then the vector added.
fn reflect(v: P, n: P) -> P {
    let r = mul(n, -2.0f32 * dot(v, n));
    add(r, v)
}

thread_local! {
    static CONTROL: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// The tests' negative controls: 0 none; 1 the first hit undamped (no three quarters off its
/// elasticity); 2 a liquid stops the shot like a solid (no pass through); 3 the fuse counted from
/// the launch frame (the timers run on the frame it was fired, whose PostTick returns before them);
/// 4 (lane S26) the person material's PENETRATION taken as 0 in CheckHit (a SEAL's limb stops the
/// blast).
pub fn set_control(k: u8) {
    CONTROL.with(|c| c.set(k));
}
fn control() -> u8 {
    CONTROL.with(|c| c.get())
}

impl Proj {
    /// `CZProjectile::SetProjectile(owner, weapon, ammo, pos, dir, vel)` for a thrown grenade
    /// (CZKit::Fire hands the launch's velocity as the direction and a zero vector as the
    /// carrier's): the range, the frames' ends at the place, the velocity the direction by the
    /// muzzle's speed plus the carrier's, the timers, flying, flag 9 the ammunition's. Fired from
    /// inside the entities' tick, after the list's PreTick: its first query is the next frame's.
    pub fn launch(k: ProjK, pos: P, dir: P, carrier: P) -> R<Proj> {
        if k.id_type == 185 {
            return Err("a launcher's round (item 185's push): not written");
        }
        let mut vel = mul(dir, k.muzzle);
        vel = add(vel, carrier);
        Ok(Proj {
            k,
            state: FLYOUT,
            vel,
            start: pos,
            end: pos,
            launch: pos,
            time: k.timers[0],
            removal: k.timers[1],
            done: false,
            first_hit: true,
            has_rested: false,
            rest_node: None,
            currange: k.max_range,
            handle: false,
            m_98: 0.0,
            b9: k.ignore_explosion_di,
            b17: false,
            b18: false,
            delayed: false,
            prox: vec![],
            hit_index: 0,
            di2: false,
            bounces: 0,
            rests: 0,
            liquids: 0,
        })
    }

    /// `CZProjectile::PreTick(dT)` (a NORMAL shot; the world's intersections allowed): what it
    /// registered. `prox` (on the frame a proximity was registered: none yet) is answered by the
    /// caller's `answer_prox` before PostTick.
    pub fn pre_tick(&mut self, dt: f32) -> Reg {
        if self.b18 && self.b17 {
            return Reg::None;
        }
        // (at rest on a node: flying again once the node or one above it is switched off -- the
        // world's nodes stay on: not met)
        if self.state == DETONATION_TO_BE_HANDLED || self.state == REMOVED {
            return Reg::None;
        }
        if self.state == WAS_DETONATED {
            if !self.b18 {
                return self.register_next_hit();
            }
            return Reg::None;
        }
        self.handle = false;
        self.start = self.end;
        let mut reg = Reg::None;
        if self.state == FLYOUT || self.state == TO_BE_REMOVED {
            let g = self.k.gravity;
            let gv = [0.0f32 * g, -1.0f32 * g, 0.0f32 * g];
            self.vel = add(self.vel, mul(gv, dt));
            self.end = add(self.start, mul(self.vel, dt));
        } else if self.state == TO_BE_DETONATED {
            self.delayed = true;
            reg = Reg::Prox {
                at: self.start,
                radius: self.k.explosion_radius,
            };
            self.handle = true;
            self.state = DETONATION_TO_BE_HANDLED;
        }
        if self.m_98 > 0.0 {
            self.m_98 -= dt;
        }
        if self.state != DETONATION_TO_BE_HANDLED {
            self.handle = true;
            reg = Reg::Ray {
                tail: self.start,
                tip: self.end,
                delayed: self.delayed,
            };
        }
        reg
    }

    /// The proximity's answer (diTick's sphere set: the record's).
    pub fn answer_prox(&mut self, hits: Vec<PHit>) {
        self.prox = hits;
    }

    /// `RegisterNextHit`: the next proximity hit on a node extension no earlier hit reached -- a ray
    /// to it on the second set (taken once) -- or, none left, the second set given back.
    fn register_next_hit(&mut self) -> Reg {
        while self.hit_index < self.prox.len() && self.hit_index < 127 {
            let i = self.hit_index;
            // (each SEAL's node its own extension: a hit is the first of its node's)
            let node = &self.prox[i].node;
            if !node.is_empty() && node != b"-" && !self.prox[..i].iter().any(|h| &h.node == node) {
                self.di2 = true;
                return Reg::Next {
                    tail: self.start,
                    node: node.clone(),
                };
            }
            self.hit_index += 1;
        }
        self.di2 = false;
        Reg::None
    }

    /// (lane S26) `CZProjectile::CheckHit(di2, hit)`: whether the blast reaches past the second
    /// set's hits to the node the proximity hit (`target`) -- none counts for a flag-9 projectile,
    /// nor a hit on the target's node; a material that stops blasts (PENETRATION under 0.0001) ends
    /// it, each other shrinks the reach (the radius squared times each PENETRATION) until it falls
    /// short of the set's length squared (`tail`, `tip`). An index past the list reads the first.
    pub fn check_hit(&self, tail: P, tip: P, hits: &[PHit], target: &[u8], mats: &crate::material::Materials) -> bool {
        if self.b9 {
            return true;
        }
        let r = self.k.explosion_radius;
        let mut reach = r * r;
        let mut len: Option<f32> = None;
        for h in hits {
            if h.node == target {
                continue;
            }
            let mat = if h.material >= mats.list.len() { 0 } else { h.material };
            let resist = mats.ex(mat).penetration;
            let resist = if control() == 4 && mat == self.k.person_material { 0.0 } else { resist };
            if resist < 0.0001 {
                return false;
            }
            let l = *len.get_or_insert_with(|| {
                let d = [tip[0] - tail[0], tip[1] - tail[1], tip[2] - tail[2]];
                d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
            });
            reach *= resist;
            if reach < l {
                return false;
            }
        }
        true
    }

    /// `HandleNextHit`: with both sets the hit handed on (CheckHit, OnWeaponHit: not written) and
    /// the index moved on; true without the second set.
    fn handle_next_hit(&mut self) -> bool {
        if self.di2 {
            self.hit_index += 1;
            return false;
        }
        true
    }

    fn set_state(&mut self, s: u8) {
        self.state = s;
        if s == AT_REST {
            self.has_rested = true;
        }
    }

    /// `CZProjectile::PostTick(dT)` with the ray's hits (`hits`: the first set's, as diTick left
    /// them) and the materials: the altitudes it asked, and whether the list frees it (true).
    pub fn post_tick(&mut self, dt: f32, hits: &[PHit], mats: &crate::material::Materials, alts: &mut Vec<Alt>) -> R<bool> {
        let state = self.state;
        if state == REMOVED || (self.b18 && self.b17) {
            return Ok(true);
        }
        if state == WAS_DETONATED {
            if self.b18 || self.handle_next_hit() {
                self.state = if self.b17 { REMOVED } else { TO_BE_REMOVED };
            }
            return Ok(false);
        }
        if state == DETONATION_TO_BE_HANDLED {
            self.handle_delayed_detonate(alts);
            return Ok(false);
        }
        if state == TO_BE_REMOVED {
            if self.b17 {
                self.state = REMOVED;
            } else if self.removal <= 0.0 && self.removal != NEVER {
                self.state = REMOVED;
            }
        }
        if !self.handle {
            return Ok(false);
        }
        if self.time != NEVER {
            self.time -= dt;
        }
        if self.removal != NEVER {
            self.removal -= dt;
        }
        let hit = self.handle_intersections(dt, hits, mats)?;
        if hit && self.state != TO_BE_DETONATED && self.state != DETONATION_TO_BE_HANDLED && self.state != TO_BE_REMOVED {
            self.state = REMOVED;
        }
        let r = self.handle_timers();
        if self.state == REMOVED {
            return Ok(false);
        }
        Ok(r)
    }

    /// `HandleIntersections`: the hits nearest the tail first, past the last dealt with and within
    /// the range (none while the delay at 0x98 runs); a material that stops nothing (penetration 1)
    /// skipped; the bouncing classes bounce; none left, a miss. The end the walk's point.
    fn handle_intersections(&mut self, dt: f32, hits: &[PHit], mats: &crate::material::Materials) -> R<bool> {
        if self.state == AT_REST {
            return Ok(false);
        }
        let n = if self.m_98 > 0.0 { 0 } else { hits.len() };
        let tail = self.start;
        let mut closest: Option<usize> = None;
        let mut result;
        let mut pos = [0.0f32; 3];
        loop {
            let range = self.currange * self.currange;
            let mut mindist = 0.0f32;
            let lastdist = match closest {
                None => mindist,
                Some(c) => {
                    let e = sub(hits[c].pos, tail);
                    e[0] * e[0] + e[1] * e[1] + e[2] * e[2]
                }
            };
            closest = None;
            for (i, h) in hits.iter().enumerate().take(n) {
                // (a hit under the owner's node is skipped: the owner's tree is not here -- the
                // world's nodes are never under a SEAL's)
                let d = sub(h.pos, tail);
                let dist = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
                if !(dist <= lastdist) && (closest.is_none() || dist < mindist) && dist < range {
                    closest = Some(i);
                    mindist = dist;
                }
            }
            let done;
            if let Some(c) = closest {
                let ex = mats.ex(hits[c].material);
                if ex.penetration != 1.0 {
                    let t = self.k.id_type;
                    let id = self.k.id;
                    let rest = self.rest_node.is_some();
                    let r = if t == 121 || t == 151 || id == 172 || id == 173 || id == 178 || (id == 185 && rest) || (id == 186 && rest) {
                        self.handle_bounce(&hits[c], dt, &mut pos, mats)
                    } else {
                        return Err("an impact (HandleImpact: a class that does not bounce): not written");
                    };
                    if r == 0 || r == 4 {
                        result = true;
                        done = true;
                    } else if r == 1 {
                        result = false;
                        done = true;
                    } else {
                        result = false;
                        done = false;
                    }
                } else {
                    result = false;
                    done = false;
                    // (penetration 1: passed over, the walk goes on beyond it)
                }
            } else {
                result = self.do_miss(&mut pos)? != 3;
                done = true;
            }
            if done {
                break;
            }
        }
        self.end = pos;
        Ok(result)
    }

    /// `DoMiss`: the point reached -- the frame's start once it has rested, its velocity cleared --
    /// (the tumble of a type-121's model not written: nothing here reads it); past the range spent.
    fn do_miss(&mut self, pos: &mut P) -> R<u8> {
        let d = sub(self.end, self.start);
        let dist = len(d);
        if self.has_rested {
            *pos = self.start;
            self.vel = [0.0; 3];
        } else {
            *pos = self.end;
        }
        if dist > self.k.max_range {
            return Err("the shot past the weapon's range (DoMiss's spent): not met");
        }
        Ok(3)
    }

    /// `HandleBounce`: through a liquid (or a material the shot passes: penetration 0.99 or more)
    /// damped and on (2); off anything else reflected and damped -- three quarters more the first
    /// time --, a slow one coming to rest where the bounce turned it upward (a person's undamped),
    /// the point a tenth off the hit along its normal, or the start once it had rested (1).
    fn handle_bounce(&mut self, hit: &PHit, _dt: f32, pos: &mut P, mats: &crate::material::Materials) -> u8 {
        let mat = hit.material;
        let ex = mats.ex(mat);
        if (ex.liquid || !(ex.penetration < 0.99)) && control() != 2 {
            self.liquids += 1;
            self.vel = mul(self.vel, ex.elasticity);
            *pos = add(hit.pos, mul(self.vel, 0.0001f32));
            return 2;
        }
        self.bounces += 1;
        if !hit.node.is_empty() && self.k.person_material != mat {
            self.rest_node = Some(hit.node.clone());
        }
        let down = self.vel[1] < 0.0;
        let v = if self.has_rested {
            [0.0f32; 3]
        } else {
            reflect(self.vel, hit.norm)
        };
        let e = ex.elasticity;
        if self.first_hit {
            self.vel = if control() == 1 { mul(v, e) } else { mul(v, 0.75f32 * e) };
            self.first_hit = false;
        } else {
            self.vel = mul(v, e);
        }
        let speed = len(self.vel);
        let rested = self.has_rested;
        if speed < 5.0 && self.state != AT_REST {
            if self.k.person_material != mat {
                if down && self.vel[1] > 0.0 {
                    self.vel = [0.0; 3];
                    self.set_state(AT_REST);
                    self.rests += 1;
                }
            } else {
                self.vel = mul(self.vel, 1.0f32 / e);
            }
        }
        if !self.has_rested || !rested {
            let n = normalize(hit.norm);
            *pos = add(hit.pos, mul(n, 0.1f32));
        } else {
            *pos = self.start;
        }
        1
    }

    /// `HandleTimers` (offline): the fuse out -- to be detonated, done (and, the removal time out
    /// too, flag 17) --; done and the removal time out, removed.
    fn handle_timers(&mut self) -> bool {
        if self.time <= 0.0 && self.time != NEVER && !self.done {
            self.state = TO_BE_DETONATED;
            self.done = true;
            if self.removal <= 0.0 && self.removal != NEVER {
                self.b17 = true;
            } else {
                return false;
            }
        } else if self.done && self.removal <= 0.0 && self.removal != NEVER {
            self.state = REMOVED;
            self.done = false;
        }
        false
    }

    /// `HandleDelayedDetonate`: detonated; the ground under the point asked (GetAltitude at 0.5)
    /// unless the weapon plays its default anim (nine of them); with a blast radius
    /// HandleDetonateExplosion (GetAltitude at 10, the index back at the first, the hits reordered
    /// -- the SEALs' nodes alike: no move); a claymore's or 158's node switched off and 158's
    /// removal timer set; the point lifted 1.
    fn handle_delayed_detonate(&mut self, alts: &mut Vec<Alt>) {
        self.state = WAS_DETONATED;
        let id = self.k.id;
        let default_anim = matches!(id, 122 | 127 | 128 | 172 | 173 | 178 | 182 | 125 | 153);
        if !default_anim {
            alts.push(Alt {
                at: self.start,
                reach: 0.5,
            });
        }
        if self.k.explosion_radius > 0.0 {
            alts.push(Alt {
                at: self.start,
                reach: 10.0,
            });
            self.hit_index = 0;
        }
        if id == 158 {
            self.removal = self.k.timers[1];
        }
        self.state = WAS_DETONATED;
        self.start[1] += 1.0f32;
    }
}

/// The negative control 3's launch: the timers run once on the launch frame (as if its PostTick
/// passed the handle's test).
pub fn early_fuse(p: &mut Proj, dt: f32) {
    if control() == 3 {
        p.time -= dt;
        p.removal -= dt;
    }
}

impl ProjK {
    /// ZWepReader over zweapon.rdr for one item: the weapon's ZWEAPON entry (the first of the ID),
    /// its first AMMO_TYPES' ZAMMO entry (by InternalName), the lengths by the world's `scale`
    /// (OVL1 0x3DFE10); `person_material` CZWeapon::Open's. `None`: the item is not listed.
    pub fn read(rdr: &gamez::rdr::Value, id: u8, id_type: u8, scale: f32, person_material: usize) -> Option<ProjK> {
        use gamez::rdr;
        let real = |e: &rdr::Value, tag: &[u8], d: f32| {
            let mut v = [d];
            if !rdr::find_real(e, tag, &mut v) {
                v[0] = d;
            }
            v[0]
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
        // (WorldScaled: the value read, then scaled in place)
        let sc = |f: f32| f * scale;
        let gravity = {
            let mut v = [0f32];
            if rdr::find_real(w, b"Gravity_Acceleration", &mut v) {
                sc(v[0])
            } else {
                sc(9.8)
            }
        };
        let muzzle = {
            let mut v = [0f32];
            // (SetMuzzleVelocity only when present: the constructor's otherwise -- refused below)
            if !rdr::find_real(w, b"Muzzle_Velocity", &mut v) {
                return None;
            }
            sc(v[0])
        };
        Some(ProjK {
            id,
            id_type,
            gravity,
            muzzle,
            max_range: sc(real(w, b"Maximum_Range", 0.0)),
            timers: [real(w, b"Timer1", NEVER), real(w, b"Timer2", NEVER)],
            explosion_radius: sc(real(a, b"Explosion_Radius", 0.0)),
            ignore_explosion_di: rdr::findtag(a, b"IgnoreExplosionDI").is_some(),
            person_material,
        })
    }
}
