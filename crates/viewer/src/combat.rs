//! Lane combat: `--play`'s shots at the mission's SEALs with no record -- each round the player's kit fires
//! (`Kit::shots`) cast from the fire position (`m_curr_firepos`) through the aim point out to the weapon's
//! `Maximum_Range`, against the world and the AI SEALs' posed bodies (`sim::collide`'s characters: each SEAL's node
//! tree as `aibody` posed it); the nearest hit taken. A SEAL's body part hit goes through `sim::damage::on_weapon_hit`
//! (held to the port's record on cb-shoot-1: damage, armour, the health, the death) with the SEAL's HEALTH_PARAMS
//! (its character type's) and the weapon's ZWEAPON / ZAMMO fields; a death shuts its `<node>_valve_alive` and
//! refreshes the team valves (`client::mzfree::kill_seal`, held on rec22v).
//!
//! Lane combat2: the round is the game's -- a direct-fire weapon's shot is ONE_FRAME (`sim::round`, held to
//! cb-shoot-3/cb-shoot-1's 94 rays): fired in the entities' tick, its ray (1.1 of Maximum_Range along the
//! direction plus the carrier's velocity) registered at the next frame's PreTick and walked in its PostTick
//! (HandleIntersections, HandleImpact's range cut), each impact on a SEAL its OnWeaponHit. There is no flight to
//! step (no gravity: PreTick's NORMAL arm is the grenades'). STAND-IN, said on the screen: the direction is the
//! aim unperturbed (PerturbAimVector's two draws by SetCurAccuracy's factors -- the camera and the reticle -- not
//! written). Not done here (the AI lanes'): the AI's reaction (the controller's OnWeaponHit, NotifyTargetDown), the
//! event a shot is (the AI's hearing).

use sim::damage::{self, Victim, WeaponK};

/// (lane combat2) a SEAL's death as --play computed it: the free-walk index, OnWeaponHit's NotifyTargetDown credit
/// (`killed_by`: the shooter's id -- the AI lanes' hook for OnDeath's squad, cry and abort), the death anim
/// func_005A0950 picked (FindRandomDeathAnim: the stance the body holds -- aibody's first-frame stand) or why not.
#[derive(Clone, Debug)]
pub struct Death {
    pub seal: usize,
    pub killed_by: Option<u32>,
    pub anim: Result<i32, String>,
}

/// (lane combat2) a round fired, cast at the next frame: the round, the item and its class, the weapon's fields, the
/// shooter's entity id and its free-walk index (its own body ignored: RegIgnoreNodeDelayed's owner).
struct Queued {
    round: sim::round::Round,
    item: u8,
    id_type: u8,
    k: WeaponK,
    shooter: u32,
    owner: Option<usize>,
}

/// (lane pplayer13) a round's ray as PreTick registered it: the round, its hits against the bodies as they stood, each
/// hit's SEAL (free-walk index) and node.
struct Landing {
    q: Queued,
    hits: Vec<sim::round::RHit>,
    owners: Vec<Option<usize>>,
    nodes: Vec<(Vec<u8>, [f32; 3])>,
}

/// (lane combat2) a sound the AI hears (CAiEvent, 0.1 s): Fire's (type 7, the weapon's sound radius, at the fire
/// position) and HandleImpact's (type 6, the impact radius by the material's modifier, at the hit) -- the hearing
/// is lane sense3's: `Combat::noises` holds the frame's, read after `Combat::frame`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Noise {
    pub kind: u8,
    pub pos: [f32; 3],
    pub range_sq: f32,
    pub owner: u32,
}

impl Combat {
    /// (lane aibody10) a free-walk SEAL's health and life (the bench's line)
    pub fn health_of(&self, i: usize) -> Option<(f32, bool)> {
        self.victims.get(i)?.as_ref().map(|(v, _)| (v.health.health, v.health.alive))
    }

    /// (lane pplayer11) the player's health (its victim's), for the body's HandleFallingDamage, and back after the tick
    pub fn player_health(&self) -> Option<damage::Health> {
        self.victims.get(self.player?)?.as_ref().map(|(v, _)| v.health)
    }
    pub fn set_player_health(&mut self, h: damage::Health) {
        if let Some(i) = self.player {
            self.set_victim_health(i, h);
        }
    }
    /// (lane pplayer11) a free-walk SEAL's health (a follower's body ticks through `sim::play` too)
    pub fn victim_health(&self, i: usize) -> Option<damage::Health> {
        self.victims.get(i)?.as_ref().map(|(v, _)| v.health)
    }
    pub fn set_victim_health(&mut self, i: usize, h: damage::Health) {
        if let Some(Some((v, _))) = self.victims.get_mut(i) {
            v.health = h;
        }
    }

    /// (lane ai30) a free-walk SEAL's world child as the victims hold it (the made SEAL of its name: FreeSeal's own
    /// `child` is the census's, never filled before the bodies)
    pub fn child_of(&self, i: usize) -> Option<usize> {
        self.victims.get(i)?.as_ref().map(|&(_, c)| c)
    }
}

pub struct Combat {
    /// Per free-walk SEAL (its index there): its health, `None` for the player or a SEAL with no body.
    victims: Vec<Option<(Victim, usize)>>,
    /// (lane ai20) the victims a round has hit (by free-walk index): an AI's OnWeaponHit multiplies its m_dicipline
    pub hit: std::collections::BTreeSet<usize>,
    weapons: std::collections::HashMap<u8, Option<WeaponK>>,
    wr: Option<gamez::rdr::Value>,
    scale: f32,
    last_shots: u32,
    key: u64,
    pub hits: u32,
    pub rounds: u32,
    pub kills: Vec<String>,
    /// (lane pplayer17) each hit landed since the caller last drained it: (the victim's census index, the
    /// shooter's id, the victim alive after it) -- `--pad-rec`'s comparison with the record's `[cb] H` / `h`
    pub hit_log: Vec<(u32, u32, bool)>,
    /// (lane combat2) the rounds fired this frame, cast at the next (their PreTick's ray), with the item and class.
    pending: Vec<Queued>,
    /// (lane pplayer13) the rays registered this frame (CZProjectile::PreTick, pass c), their impacts walked by
    /// [`Combat::land`] after the SEALs' Tick (the projectile's PostTick, pass e: round_frame_record)
    landing: Vec<Landing>,
    /// Rounds launched along the unperturbed aim (the STAND-IN's count).
    pub unperturbed: u32,
    /// The deaths so far.
    pub deaths: Vec<Death>,
    /// (lane combat3) the deaths whose body has been given its fall (`Scene::ai_body_die`).
    pub fallen: usize,
    /// (lane combat4) the non-fatal damaging hits not yet given their flinch (`Scene::ai_body_flinch`): the
    /// free-walk index and UpdateHealth's damage location, in the hits' order.
    pub flinches: Vec<(usize, usize)>,
    /// The noises raised since the hearing last drained them.
    pub noises: Vec<Noise>,
    /// (lane aibody5) the frame's rounds as OnWeaponEvent's segments (the shooter's entity id, m_framestartpos the
    /// fire position, m_frameendpos the walk's end -- lane aibody10 --, and `noises.len()` before the round's impacts:
    /// the hearing creates the round's events after its impacts' noises, as HandleIntersections makes them)
    pub passes: Vec<(u32, [f32; 3], [f32; 3], usize)>,
    /// damanim.rdr's tables (ReadDeathAndFlinchAnims), `None` when it or the anim types are not loaded.
    pub death_anims: Option<damage::DeathAnims>,
    /// zwep::personMaterialId's name (OVL1 0x3FD328).
    person_name: Vec<u8>,
    pub refused: std::collections::BTreeMap<String, usize>,
    /// (lane combat4) the player's free-walk index when its body is among the victims (entity id 2).
    pub player: Option<usize>,
    /// (lane loop) CB_PLAYER_WEAK's one application
    pub weak_done: bool,
    /// (lane combat4) the player's non-fatal damaging hits not yet given their flinch (UpdateHealth's location).
    pub player_flinches: Vec<usize>,
    /// (lane combat4) the player killed: OnDeath's valve shut (`Mission::kill`), the rest refused (the death
    /// camera, sim::camera's; CZSealBody::OnDeath's local-player arm; the mission failed is the scripts' on the valve).
    pub player_dead: bool,
    /// (lane combat5) the player's death to fall (UpdateHealth's death location), and its death camera
    pub player_death: Option<usize>,
    /// (lane pplayer12) func_00547A90's kind (`m_fc0`): 253 for a fall's death.
    pub fell_kind: Option<i32>,
    pub killer: Option<u32>,
    /// (lane ai30) the killer's SEAL index (the round's owner) and the SEAL the death camera follows (None: the player).
    pub killer_idx: Option<usize>,
    pub dc_follow: Option<usize>,
    pub death_cam: Option<sim::deathcam::DeathCam>,
    /// (lane ai29) the pickups (CPickup's list) and the death's kit drops done
    pub pickups: sim::pickup::Pickups,
    /// (lane ai31) The SEALs' mission counters (`CSealStats`), in the free walk's order: each fire's Shot, each round's
    /// first hit on a SEAL, each death's credit (HandleKiller) -- the exit screen's numbers (`sim::sealstats`).
    pub stats: sim::sealstats::Stats,
    /// (lane n33) The Hits this console reported on a LAN round's remote SEAL (func_005A5A80's online arm:
    /// ReportWeaponHitDamage -> SendHitMessage), in order -- taken by the caller (the live harness sends them).
    pub net_hits: Vec<net::app::Hit>,
    /// (lane n33) the remote SEAL's id, the shooter's and its place for this frame's casts (`Play::cast_remote`)
    remote: Option<(u16, u16, [f32; 3], bool)>,
    /// (lane n33) the remote SEAL's `m_lastprojectile` on this console (the round's key: a head or body hit sets it)
    remote_last: Option<u64>,
    /// (lane n33) the network's kill of the player: the killer's id and the weapon's item
    pub net_killer: Option<(u32, i32)>,
}

/// (lane n33) A cast's hit on the LAN round's remote SEAL (`Play::cast_chars`), past the free walk's indices.
const REMOTE: usize = usize::MAX;

impl Combat {
    /// `types`: each free SEAL's character type's HEALTH_PARAMS (`None`: none known -- that SEAL takes no hit).
    pub fn new(
        seals: &[client::mzfree::FreeSeal],
        health: &[Option<([[f32; 6]; 3], usize)>],
        files: &mut gamez::files::Files,
        ovl: &overlay::Overlays,
        animsets: Option<&gamez::animset::AnimSets>,
        player: Option<([[f32; 6]; 3], usize)>,
    ) -> Combat {
        let victims: Vec<Option<(Victim, usize)>> = seals
            .iter()
            .zip(health)
            .enumerate()
            .map(|(i, (s, h))| {
                // (lane combat4) the player too, its health its type's and its body the play's world child
                let h = if s.player { player.as_ref() } else { h.as_ref() };
                let Some((h, child)) = h else {
                    return None;
                };
                let child = *child;
                let health = damage::Health {
                    ffc: h[0],
                    max: h[2],
                    armor: h[1],
                    health: 1.0,
                    alive: true,
                };
                Some((
                    Victim {
                        id: if s.player { 2 } else { i as u32 + 3 },
                        pos: s.pos,
                        health,
                        active: true,
                        last_projectile: None,
                        last_shooter: 0,
                    },
                    child,
                ))
            })
            .collect();
        eprintln!(
            "[combat] {} SEALs: {} with a body and a type's health ({} with a world child, {} types known)",
            seals.len(),
            victims.iter().filter(|v: &&Option<(Victim, usize)>| v.is_some()).count(),
            seals.iter().filter(|s| s.child.is_some()).count(),
            health.iter().filter(|h| h.is_some()).count()
        );
        let scale = ovl
            .ftscore
            .at(0x3DFE10, 4)
            .map_or(0.0, |b| f32::from_le_bytes(b.try_into().unwrap()));
        let wr = files
            .disc_file("run/zweapon.zar")
            .and_then(|f| gamez::zar::Zar::open(&f, 0, 1))
            .and_then(|z| z.root.find(b"zweapon.rdr").and_then(|k| z.fetch(k)).map(|b| b.to_vec()))
            .and_then(|b| gamez::rdr::create(&b));
        let player_idx = seals.iter().position(|s| s.player).filter(|&i| victims[i].is_some());
        eprintln!("[combat] the player as a target: {player_idx:?}");
        Combat {
            weak_done: false,
            victims,
            hit: Default::default(),
            weapons: Default::default(),
            wr,
            scale,
            last_shots: 0,
            key: 0,
            hits: 0,
            rounds: 0,
            kills: vec![],
            hit_log: vec![],
            pending: vec![],
            landing: vec![],
            unperturbed: 0,
            deaths: vec![],
            flinches: vec![],
            player: player_idx,
            player_flinches: vec![],
            player_dead: false,
            player_death: None,
            fell_kind: None,
            killer: None,
            death_cam: None,
            killer_idx: None,
            dc_follow: None,
            fallen: 0,
            noises: vec![],
            passes: vec![],
            death_anims: animsets.and_then(|a| {
                let r = gamez::chars::read_rdr(files, b"damanim.rdr")?;
                Some(damage::DeathAnims::read(&r, &|n| a.type_named(n).unwrap_or(-1)))
            }),
            person_name: ovl
                .ftscore
                .at(0x3FD328, 32)
                .map_or(vec![], |b| b.iter().take_while(|&&c| c != 0).copied().collect()),
            refused: Default::default(),
            pickups: Default::default(),
            stats: sim::sealstats::Stats {
                seals: seals
                    .iter()
                    .enumerate()
                    .map(|(i, s)| sim::sealstats::StatSeal {
                        id: if s.player { 2 } else { i as u32 + 3 },
                        team: s.team,
                        alive: true,
                        health: 1.0,
                        ..Default::default()
                    })
                    .collect(),
                player: seals.iter().position(|s| s.player),
                kill_valve_steps: 0,
            },
            net_hits: vec![],
            remote: None,
            remote_last: None,
            net_killer: None,
        }
    }

    fn refuse(&mut self, why: &str) {
        let n = self.refused.entry(why.to_string()).or_insert(0);
        if *n == 0 {
            eprintln!("[combat] refused: {why}");
        }
        *n += 1;
    }

    /// After the player's ticks of a frame: each new round cast; the deaths handed to the walk.
    pub fn frame(
        &mut self,
        p: &mut crate::play::Play,
        world: &gamez::world::World,
        assets: &gamez::world::Assets,
        mz: &mut client::mzanim::Mission,
        acc: Option<sim::accuracy::AccIn>,
    ) {
        // (the noises last 0.1 s, CAiEvent's duration: the hearing takes them -- `hear_pool` -- the AIs' Fire noises queued
        // in their tick and the impacts' after it heard on the next frame; lane pplayer13: no longer cleared here, which
        // dropped the AI's Fire noises queued after the last hearing)
        self.cast(p, world, assets);
        let kit = &p.player.body.kit;
        let n = kit.shots.saturating_sub(self.last_shots);
        self.last_shots = kit.shots;
        if n == 0 {
            return;
        }
        let Some(w) = usize::try_from(kit.selected)
            .ok()
            .and_then(|i| kit.weapons.get(i).copied().flatten())
        else {
            return self.refuse("the shot's weapon (no current item)");
        };
        let k = match (self.weapons.get(&w.id), &self.wr) {
            (Some(k), _) => *k,
            (None, Some(wr)) => {
                let k = WeaponK::read(wr, w.id, self.scale).map(|k| k.with_class(w.id_type));
                self.weapons.insert(w.id, k);
                k
            }
            (None, None) => None,
        };
        let Some(k) = k else {
            return self.refuse("the weapon's ZWEAPON / ZAMMO entry");
        };
        if k.direct() != Some(true) {
            return self.refuse("an indirect-fire item's shot (a grenade, a launcher: sim::proj's flight)");
        }
        let aim = &p.player.aim;
        if !aim.point_valid {
            return self.refuse("the aim point not valid");
        }
        // (m_curr_firepos is the body's offset, turned but not placed: UpdateAimParams' TransformVectors -- the
        // SEAL's place added, as GetFirepointPos' caller does)
        let m = p.player.node_matrix();
        let from = [aim.firepos[0] + m[12], aim.firepos[1] + m[13], aim.firepos[2] + m[14]];
        let d = [aim.point[0] - from[0], aim.point[1] - from[1], aim.point[2] - from[2]];
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if len <= 0.0 {
            return self.refuse("the aim point at the fire position");
        }
        // (lane combat4) the body's accuracy: SetCurAccuracy on the camera and the HUD's spread (sim::accuracy, held by
        // accuracy_record); without its inputs the round goes unperturbed (counted, the STAND-IN)
        let acc = match acc.map(|i| sim::accuracy::set_cur_accuracy(&i)) {
            Some(Ok(o)) => Some(o.acc),
            Some(Err(e)) => {
                self.refuse(e);
                None
            }
            None => {
                self.refuse("SetCurAccuracy's inputs (the world camera, the HUD's spread): the round unperturbed");
                None
            }
        };
        // (lane ai31) CZKit's fire: CSealStats::Shot once per direct-fire shot, ahead of its projectiles
        if let Some(pi) = self.stats.player {
            for _ in 0..n {
                self.stats.shot(pi);
            }
        }
        let quat = p.player.quat;
        let rk = sim::round::RoundK {
            muzzle: k.muzzle,
            max_range: k.max_range,
            pierce: k.pierce,
            arming_distance: k.arming_distance,
            explosion_radius: k.radius,
            launcher: k.launcher(),
        };
        // Fire's noise (direct fire: type 7 out to the sound radius, past a unit), one per projectile
        for _ in 0..n * w.projectiles.max(1) as u32 {
            if k.sound_radius > 1.0 {
                self.noises.push(Noise { kind: 7, pos: from, range_sq: k.sound_radius * k.sound_radius, owner: 2 });
            }
            // CZKit's direction: the aim point less the fire position, normalised, turned into the body's frame,
            // PerturbAimVector's two draws (the mission's stream), turned back -- one per projectile
            let dir = match acc {
                Some(a) => match sim::accuracy::fire_dir(&mut p.vu0, &quat, aim.point, from, &a, &mut || mz.draw()) {
                    Ok(d) => d,
                    Err(e) => return self.refuse(e),
                },
                None => {
                    self.unperturbed += 1;
                    [d[0] / len, d[1] / len, d[2] / len]
                }
            };
            // (lane n34) SaveFireMessage (a local SEAL's shot online): the direction's y kept in m_228 for the next
            // UpdateLocalSeal (ckl1's field 31 after each shot)
            p.fire_y = dir[1];
            if let Some(pi) = self.stats.player {
                self.stats.seals[pi].stats.round_fired(ui::equip::is_primary(w.id), ui::equip::is_secondary(w.id), w.id_type);
            }
            match sim::round::Round::launch(&rk, from, dir, p.player.vel_w) {
                Ok(round) => self.pending.push(Queued { round, item: w.id, id_type: w.id_type, k, shooter: 2, owner: self.player }),
                Err(e) => self.refuse(e),
            }
        }
    }

    /// (lane combat2) an AI SEAL's round through the same path (CZKit::Fire's direction already perturbed by the
    /// caller -- CSealCtrlAi::PerturbAimVector's, the AI lanes'): `shooter` its entity id, `owner` its free-walk
    /// index. Which AI fires and when is the AI's (its sightings, lane sense3; its shoot state, lane ai): no caller in
    /// --play yet. The player is a target (lane combat4, `Combat::player`: its body among the cast's characters, its
    /// damage, its flinch, its death's valve; the death camera refused).
    #[allow(dead_code)]
    pub fn queue_round(&mut self, shooter: u32, owner: usize, item: u8, id_type: u8, from: [f32; 3], dir: [f32; 3], carrier: [f32; 3]) {
        let k = match (self.weapons.get(&item), &self.wr) {
            (Some(k), _) => *k,
            (None, Some(wr)) => {
                let k = WeaponK::read(wr, item, self.scale).map(|k| k.with_class(id_type));
                self.weapons.insert(item, k);
                k
            }
            (None, None) => None,
        };
        let Some(k) = k.filter(|k| k.direct() == Some(true)) else {
            return self.refuse("an AI round's weapon (no ZWEAPON entry, or not direct fire)");
        };
        if k.sound_radius > 1.0 {
            self.noises.push(Noise { kind: 7, pos: from, range_sq: k.sound_radius * k.sound_radius, owner: shooter });
        }
        let rk = sim::round::RoundK {
            muzzle: k.muzzle,
            max_range: k.max_range,
            pierce: k.pierce,
            arming_distance: k.arming_distance,
            explosion_radius: k.radius,
            launcher: k.launcher(),
        };
        // (lane ai31) the AI's fire: one Shot (a round here is one fire: the AI's weapons fire one projectile)
        self.stats.shot(owner);
        self.stats.seals[owner].stats.round_fired(ui::equip::is_primary(item), ui::equip::is_secondary(item), id_type);
        match sim::round::Round::launch(&rk, from, dir, carrier) {
            Ok(round) => self.pending.push(Queued { round, item, id_type, k, shooter, owner: Some(owner) }),
            Err(e) => self.refuse(e),
        }
    }

    /// The rounds fired last frame (SetProjectile in the entities' tick): this frame's PreTick registers each one's
    /// ray -- 1.1 of the range along it, the shooter ignored -- against the bodies as they stand now, and PostTick
    /// walks its hits (`sim::round`: HandleIntersections, HandleImpact), each impact on a SEAL its OnWeaponHit.
    fn cast(&mut self, p: &mut crate::play::Play, world: &gamez::world::World, assets: &gamez::world::Assets) {
        let pending = std::mem::take(&mut self.pending);
        if pending.is_empty() {
            return;
        }
        // the AI SEALs' bodies as the world holds them (aibody's pose), the living and the dead alike
        let mut col = sim::collide::Collide::new(world, assets);
        let (mut idx, mut nodes): (Vec<usize>, Vec<gamez::node::Node>) = self
            .victims
            .iter()
            .enumerate()
            .filter_map(|(i, v)| v.as_ref().and_then(|(_, c)| world.tree.children.get(*c)).map(|n| (i, n.clone())))
            .unzip();
        // (lane n33) a LAN round's remote SEAL's body as its tick left it (the reticle cast's): a target too
        self.remote = p.cast_remote;
        if self.remote.is_some() {
            for n in &p.cast_chars {
                idx.push(REMOTE);
                nodes.push(n.clone());
            }
        }
        col.set_chars(nodes);
        for q in pending {
            let (round, own) = (&q.round, q.owner);
            let mut s = sim::collide::Set {
                word0: 0x50002,
                tail: round.tail,
                tip: round.tip,
                buf: 40,
                mask: 0xFFFF_FFFF,
                ignore: None,
                hits: vec![],
            };
            col.intersect(&mut p.vu0, &mut s, std::ptr::null());
            let owners: Vec<Option<usize>> = s
                .hits
                .iter()
                .map(|h| col.chars.iter().position(|a| holds(&a.node, h.node_ptr)).map(|k| idx[k]))
                .collect();
            // (RegIgnoreNodeDelayed's owner: the shooter's own body is not hit)
            let hits: Vec<sim::round::RHit> = s
                .hits
                .iter()
                .zip(&owners)
                .map(|(h, o)| sim::round::RHit {
                    pos: h.pos,
                    norm: h.norm,
                    material: if h.index == usize::MAX {
                        0
                    } else {
                        p.setup.mats.of_poly(h.material())
                    },
                    seal: o.map(|i| i as u32),
                    owned: own.is_some() && *o == own,
                })
                .collect();
            let nodes = s.hits.iter().map(|h| (h.node.clone(), h.pos)).collect();
            self.landing.push(Landing { q, hits, owners, nodes });
        }
    }

    /// (lane pplayer13) The rays registered this frame walked after the SEALs' Tick (CZProjectile::PostTick, the
    /// scheduler's pass e -- held by round_frame_record: an AI's fire in frame N's Tick, its ray in N + 1's PreTick, its
    /// impacts after every SEAL's Tick of N + 1): HandleIntersections, HandleImpact, each impact on a SEAL its
    /// OnWeaponHit -- the deaths and flinches for the caller to apply before the next frame's ticks.
    pub fn land(&mut self, p: &mut crate::play::Play, mz: &mut client::mzanim::Mission) {
        let person = p.setup.mats.resolve(&self.person_name);
        for Landing { q, hits, owners, nodes } in std::mem::take(&mut self.landing) {
            let Queued { mut round, item, id_type, k, shooter, owner: own } = q;
            self.rounds += 1;
            let imps = round.walk(&hits, &p.setup.mats, person, k.pierce);
            // (lane aibody10) HandleIntersections' end: MakeWeaponEventCallbacks(1) with m_framestartpos the fire position
            // and m_frameendpos the walk's last `pos` -- the hit HandleImpact stopped at (spent, 4), else DoMiss's (the
            // frame's end, 1.1 of the range out: a bullet never rests) -- CSealCtrlAi::OnWeaponEvent's segment
            let end = match imps.last() {
                Some(l) if l.result != 2 => hits[l.hit].pos,
                _ => round.tip,
            };
            self.passes.push((shooter, round.tail, end, self.noises.len()));
            if imps.is_empty() {
                eprintln!("[combat] round {}: from {:?}: no impact", self.rounds, round.tail);
            }
            self.key += 1;
            let mut echo = false;
            // (lane ai31) the projectile's m_isfirsthit: its first SEAL hit counts (Hit / WasHit)
            let mut first = true;
            for imp in imps {
                let h = &nodes[imp.hit];
                // HandleImpact's noise (type 6) before the round echoes -- the echo as it stood before this impact
                match k.impact_radius {
                    Some(r) => {
                        if let Some((pos, range_sq)) = sim::round::impact_noise(&imp, &hits[imp.hit], r, &p.setup.mats, echo) {
                            self.noises.push(Noise { kind: 6, pos, range_sq, owner: shooter });
                        }
                    }
                    None => self.refuse("the impact's noise: the weapon's ImpactRadius absent (the constructor's)"),
                }
                echo = imp.echo;
                let Some(i) = owners[imp.hit] else {
                    // (lane n37) the node's extension: CZAnimEx::OnWeaponHit (a breakable's damage, its anim's copy run
                    // through its damage sequence and activated) is not modelled
                    if let Some(x) = mz.z.weapon_hit_on(&h.0) {
                        let why = format!("CZAnimEx::OnWeaponHit on {} (anim {}): a breakable's damage not modelled", String::from_utf8_lossy(&h.0), x.anim);
                        self.refuse(&why);
                    }
                    eprintln!(
                        "[combat] round {}: the world's {} at {:?} -> {}",
                        self.rounds,
                        String::from_utf8_lossy(&h.0),
                        h.1,
                        imp.result
                    );
                    continue;
                };
                if i == REMOTE {
                    self.remote_hit(&round, item, id_type, &k, shooter, &h.0, &mut first, p.ticks);
                    continue;
                }
                self.hit.insert(i);
                let (v, _) = self.victims[i].as_mut().unwrap();
                let shot = damage::Shot {
                    shooter,
                    item,
                    id_type,
                    first_hit: true,
                    inst: round.tail,
                    impact: k.impact,
                    explosion: k.explosion,
                    radius: k.radius,
                    pierce: k.pierce,
                    bonus: k.bonus,
                    effective: k.effective,
                    max_range: k.max_range,
                    detonated: false,
                };
                // (lane loop) CB_PLAYER_WEAK=1 -- a harness switch, NOT the game (the port's PLAT_CB_PLAYER_WEAK, record
                // cb-die-1's): at the player's first hit, before it, its armour zeroed and its six values halved
                if Some(i) == self.player && std::env::var("CB_PLAYER_WEAK").is_ok_and(|v| v == "1") && !self.weak_done {
                    self.weak_done = true;
                    v.health.armor = [0.0; 6];
                    for x in v.health.ffc.iter_mut() {
                        *x *= 0.5;
                    }
                    eprintln!("[combat] CB_PLAYER_WEAK (NOT the game): the player's armour zeroed, its values halved {:?}", v.health.ffc);
                }
                let alive = v.health.alive;
                match damage::on_weapon_hit(v, &shot, Some(&h.0), self.key) {
                    Ok(o) => {
                        self.hits += 1;
                        if o.first_hit_counted && std::mem::take(&mut first) {
                            self.stats.first_hit(own, i);
                        }
                        self.stats.seals[i].health = v.health.health;
                        self.hit_log.push((i as u32, shooter, v.health.alive));
                        self.stats.seals[i].alive = v.health.alive;
                        if alive && !v.health.alive {
                            // HandleKiller(killer): the credit; the victim's anim set taken as not data_0044D400's
                            // (the skipped set: not known here -- said), the head shot by the death's location,
                            // an AI victim's tallies refused (func_00564CF0's mark, m_5c4: not kept) -- the stealth
                            // counters stay as the record-free run leaves them
                            let head = o.update.as_ref().is_some_and(|u| u.died == Some(damage::DeathType::Headshot));
                            self.stats.killed(i, own, false, head, sim::sealstats::Tally::None);
                            if Some(i) != self.player {
                                *self
                                    .refused
                                    .entry("HandleKiller's AI tallies (func_00564CF0's mark, m_5c4) and the skipped anim set: not kept".into())
                                    .or_default() += 1;
                            }
                        }
                        eprintln!(
                            "[combat] round {}: hit SEAL {} part {} -> loc {} damage {:?} health {} alive {}",
                            self.rounds,
                            i,
                            String::from_utf8_lossy(&h.0),
                            o.where_,
                            o.damage,
                            v.health.health,
                            v.health.alive
                        );
                        // lane ai11: the SEAL's m_health for the walk's AI commands (ai::PARAM's health test)
                        if let Some(f) = mz.free.as_mut() {
                            f.health.insert(i, v.health.health);
                        }
                        // (lane combat4) UpdateHealth's damage anim on a living SEAL: WeaponHitAnim(FindRandomDamageAnim)
                        if let (true, Some(damage::Anim::Damage(w))) = (v.health.alive, o.update.and_then(|u| u.anim)) {
                            if Some(i) == self.player {
                                self.player_flinches.push(w);
                            } else {
                                self.flinches.push((i, w));
                            }
                        }
                        if alive && !v.health.alive && Some(i) == self.player {
                            // (lane combat4) the player's death: its valve shut (player_valve_alive, the scripts' mission
                            // failed), the rest refused
                            eprintln!("[combat] the player killed by {:?}", o.killed_by);
                            self.player_dead = true;
                            mz.kill(i);
                            // (lane combat5) the fall and the death camera's state machine (held by fall_record and
                            // deathcam_record on cb-die-1; the view: main.rs's GetDeadCamPoints, lane ai30); OnDeath's local-player arm refused
                            match o.update.and_then(|u| u.anim) {
                                Some(damage::Anim::Death(w)) => self.player_death = Some(w),
                                a => self.refuse(&format!("the player's death: UpdateHealth's anim {a:?}")),
                            }
                            let mut dc = sim::deathcam::DeathCam::reset();
                            dc.start();
                            self.death_cam = Some(dc);
                            self.killer = o.killed_by;
                            self.killer_idx = own;
                            self.refuse("the player's death: OnDeath's local-player arm past main.rs's (the lens effects, heartbeats, rumble, headset, unit message, cry): not written");
                            continue;
                        }
                        if alive && !v.health.alive {
                            let name = mz
                                .free
                                .as_ref()
                                .map_or(String::new(), |f| String::from_utf8_lossy(&f.seals[i].name).into_owned());
                            eprintln!("[combat] {name} killed");
                            self.kills.push(name.clone());
                            // UpdateHealth's death anim: FindRandomDeathAnim(where) -- the stance the body holds
                            // (aibody's stand), the teammates' table for the player's team
                            let teammate = mz.free.as_ref().is_some_and(|f| {
                                let pt = f.seals.iter().find(|x| x.player).map_or(0, |x| x.team);
                                !f.seals[i].player && pt & f.seals[i].team != 0
                            });
                            let anim = match (&self.death_anims, o.update.and_then(|u| u.anim)) {
                                (Some(da), Some(damage::Anim::Death(w))) => {
                                    da.pick_death(w, 0, teammate, &mut || mz.draw()).map_err(str::to_string)
                                }
                                (None, _) => Err("damanim.rdr or the anim types not loaded".to_string()),
                                (_, a) => Err(format!("UpdateHealth's anim {a:?}: no death anim")),
                            };
                            eprintln!(
                                "[combat] {name}: death anim {anim:?}, killed by {:?}",
                                o.killed_by
                            );
                            self.deaths.push(Death { seal: i, killed_by: o.killed_by, anim });
                            mz.kill(i);
                        }
                    }
                    Err(e) => self.refuse(e),
                }
            }
        }
    }

    /// (lane n33) A round's impact on the LAN round's remote SEAL, the shooter this console's player: func_005A5A80's
    /// online arm (seal_env.cpp) -- the part's location (HandleDamageNonExplosive: a part with none takes nothing,
    /// reports nothing), ReportWeaponHitDamage(GetDamage at the victim's m_posW, the ammunition's armour pierce, the
    /// projectile's first-hit bit, cleared by the report) -> SendHitMessage's 8 bytes; no damage here (the victim's
    /// console takes it: its health comes back in its SealState). OnWeaponHit's guards as for any SEAL: a dead or the
    /// same projectile's second head or body hit (HandleDamage's m_lastprojectile) reports nothing. The stats' Hit /
    /// WasHit / HeadShot are not kept for it.
    #[allow(clippy::too_many_arguments)]
    fn remote_hit(&mut self, round: &sim::round::Round, item: u8, id_type: u8, k: &WeaponK, shooter: u32, part: &[u8], first: &mut bool, tick: u64) {
        let Some((victim, me, pos, alive)) = self.remote else { return };
        if shooter != 2 {
            return self.refuse("a remote SEAL hit by an AI's round");
        }
        if !alive || self.remote_last == Some(self.key) {
            return;
        }
        let Some(loc) = damage::part_location(part) else {
            return;
        };
        if loc == damage::HEAD || loc == damage::BODY {
            self.remote_last = Some(self.key);
        }
        let first = std::mem::take(first);
        let shot = damage::Shot {
            shooter,
            item,
            id_type,
            first_hit: first,
            inst: round.tail,
            impact: k.impact,
            explosion: k.explosion,
            radius: k.radius,
            pierce: k.pierce,
            bonus: k.bonus,
            effective: k.effective,
            max_range: k.max_range,
            detonated: false,
        };
        let d = match damage::get_damage(&shot, pos, 0.0) {
            Ok(d) => d,
            Err(e) => return self.refuse(e),
        };
        // SendHitMessage: each number saturated into its byte (the damage truncated, the pierce times 20)
        let sat = |x: f32| (x as i32).clamp(0, 255) as u8;
        let hit = net::app::Hit { shooter: me, victim, item, damage: sat(d), pierce: sat(k.pierce * 20.0), part: loc.min(15) as u8, hit: first, junk: 0 };
        eprintln!(
            "[n33] tick {tick} round {}: the remote SEAL {victim}'s {} -> loc {loc} damage {d}: Hit {:?}",
            self.rounds,
            String::from_utf8_lossy(part),
            hit
        );
        self.hits += 1;
        self.net_hits.push(hit);
    }

    /// (lane n33) A Hit the network handed HitPacketHandler (`lan::hit`): on this console's player (`me` its id) its
    /// RemoteWeaponDamageVictim -- the damage at the part, UpdateHealth's flinch or death, the killer and the weapon kept
    /// (`net_killer`, UpdateLocalSeal's `m_76` / `m_89`); a hit on another SEAL (RemoteWeaponDamageNonVictim: the hit's
    /// effects only) is not drawn. HitPacketHandler's guard (the abort valve, major state 3) is the caller's.
    pub fn net_hit(&mut self, hit: &net::app::Hit, me: u16, mz: &mut client::mzanim::Mission) {
        if hit.victim != me {
            return self.refuse("a Hit on a SEAL not this console's (RemoteWeaponDamageNonVictim's effects)");
        }
        let Some(i) = self.player else {
            return self.refuse("a Hit on the player with no player victim");
        };
        let Some((v, _)) = self.victims[i].as_mut() else { return };
        let t = match lan::hit::victim(&mut v.health, hit, hit.shooter) {
            Ok(t) => t,
            Err(e) => return self.refuse(e),
        };
        self.hits += 1;
        self.stats.seals[i].health = v.health.health;
        self.stats.seals[i].alive = v.health.alive;
        eprintln!("[n33] the network's Hit {hit:?}: the player's health {} alive {} ({:?})", v.health.health, v.health.alive, t.update);
        if let Some((killer, item)) = t.death {
            eprintln!("[combat] the player killed by {killer} (the network's Hit, item {item})");
            self.net_killer = Some((killer as u32, item as i32));
            self.player_dead = true;
            mz.kill(i);
            match t.update.anim {
                Some(damage::Anim::Death(w)) => self.player_death = Some(w),
                a => self.refuse(&format!("the player's death: UpdateHealth's anim {a:?}")),
            }
            let mut dc = sim::deathcam::DeathCam::reset();
            dc.start();
            self.death_cam = Some(dc);
            self.killer = Some(killer as u32);
        } else if let Some(damage::Anim::Damage(w)) = t.update.anim
            && v.health.alive
        {
            self.player_flinches.push(w);
        }
    }

    /// (lane n33) The player's health as UpdateLocalSeal sends it (`m_ffc`, `m_1014`), its last killer and its death's
    /// weapon (255 and -1 until killed); None: no player victim.
    /// (lane n35) RemoteRespawn's ReCreate on the player: full health (each part's value its maximum, `m_health` 1, alive),
    /// no death, no killer, no death camera.
    pub fn player_respawned(&mut self) {
        if let Some(mut h) = self.player_health() {
            h.ffc = h.max;
            h.health = 1.0;
            h.alive = true;
            self.set_player_health(h);
        }
        self.player_dead = false;
        self.player_death = None;
        self.player_flinches.clear();
        self.fell_kind = None;
        self.killer = None;
        self.killer_idx = None;
        self.dc_follow = None;
        self.death_cam = None;
        self.net_killer = None;
    }

    pub fn player_net(&self) -> Option<([f32; 6], [f32; 6], u32, i32)> {
        let h = self.player_health()?;
        Some(match self.net_killer {
            Some((k, w)) => (h.ffc, h.max, k, w),
            None => (h.ffc, h.max, 255, -1),
        })
    }

    /// (lane pplayer12) The player killed by a landing (`Body::fall_death`, HandleFallingDamage's death): func_00547AA0's
    /// credit to the player itself (m_lastkiller_id the player's id 2; HandleKiller: `this == k`, the suicide's
    /// func_00545C90 -- `SealStats::killed`'s own arm), func_00547A90's kind 253 (offline func_00547860 tells nothing);
    /// then as a shot's death: the player's valve shut (`Mission::kill`), the death camera started. No death anim:
    /// UpdateHealth plays none for a fall, HandleLanding pushed 0x3DEEE8 itself.
    pub fn player_fell_dead(&mut self, mz: &mut client::mzanim::Mission) {
        let Some(i) = self.player else {
            self.refuse("a fatal landing with no player victim");
            return;
        };
        if self.player_dead {
            return;
        }
        if let Some(Some((v, _))) = self.victims.get(i) {
            self.stats.seals[i].health = v.health.health;
            self.stats.seals[i].alive = v.health.alive;
        }
        self.stats.killed(i, Some(i), false, false, sim::sealstats::Tally::None);
        eprintln!("[combat] the player killed by its landing (func_00547AA0: its own credit, func_00547A90: kind 253)");
        self.player_dead = true;
        mz.kill(i);
        let mut dc = sim::deathcam::DeathCam::reset();
        dc.start();
        self.death_cam = Some(dc);
        self.killer = Some(2);
        self.killer_idx = Some(i);
        self.fell_kind = Some(253);
    }

    pub fn status(&self) -> String {
        format!(
            " -- combat: {} rounds, {} hits, kills {:?}; the aim unperturbed for {} rounds (SetCurAccuracy's inputs missing)",
            self.rounds, self.hits, self.kills, self.unperturbed
        )
    }

    /// (lane ai20) An item's muzzle velocity as the rounds take it (ZWEAPON's, through the same reader as
    /// [`Combat::queue_round`]); None: no entry.
    pub fn muzzle(&self, item: u8) -> Option<f32> {
        match self.weapons.get(&item) {
            Some(k) => k.map(|k| k.muzzle),
            None => WeaponK::read(self.wr.as_ref()?, item, self.scale).map(|k| k.muzzle),
        }
    }

    /// The living AI SEALs' places (the pad's aim), by free-walk index.
    /// (lane ai16) each living AI's decision to fire at the player, `sim::aifire` (AttackTick's firing path: the spray,
    /// func_0055F3B0/func_0055F0A0, FireWhenReady, CZKit's AI fire frame with ModifyAimDir -- held by aifire_record)
    /// into [`Combat::queue_round`]. Gated on the AI's own sighting of the player (`seen`: its target held and seen --
    /// lane aibody2's live ray frame and the AIs' seen flags): until that is computed every living AI's attack is
    /// REFUSED here (counted once a frame), never guessed -- an AI that does not see the player does not shoot, and one
    /// whose sighting is not known is not made to. With a sighting the attack's other inputs (the AI's target list
    /// entry, its trigger times, its kit's fire timing and the body's aim) are not wired either: refused by name.
    pub fn ai_attack(&mut self, seen: &dyn Fn(usize) -> Option<bool>) {
        let alive: Vec<usize> = self.alive().map(|(i, _)| i).collect();
        let mut unknown = 0;
        for i in alive {
            match seen(i) {
                None => unknown += 1,
                Some(false) => {}
                // (lane ai21) the attack runs in the AI's SensorPreTick (`tlist::Live::attack_tick`), its pulls into
                // `queue_round` (`Scene::followers_rounds`): nothing more here
                Some(true) => {}
            }
        }
        if unknown > 0 {
            // (lane aibody24) the sightings are computed (lane aibody3's ray frame: pplayer16's window run has Road3 see the
            // player at frame 26 and fire from 36); None is an AI whose sightings stopped -- `Live::sight_lost`, its
            // controller or a sighting input refused (said once by [ab5]/[sn4]) -- and only that AI's attack is not run
            self.refuse("an AI's sightings of the player stopped (Live::sight_lost: its controller or a sighting input refused, [ab5]/[sn4]): its attack not run");
        }
    }

    pub fn alive(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.victims
            .iter()
            .enumerate()
            .filter(|(i, _)| Some(*i) != self.player)
            .filter_map(|(i, v)| v.as_ref().filter(|(v, _)| v.health.alive).map(|(_, c)| (i, *c)))
    }
}

/// Whether `n`'s tree holds the node `p`.
fn holds(n: &gamez::node::Node, p: *const gamez::node::Node) -> bool {
    std::ptr::eq(n, p) || n.children.iter().any(|c| holds(c, p))
}
