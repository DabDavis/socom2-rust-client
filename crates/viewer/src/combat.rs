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

pub struct Combat {
    /// Per free-walk SEAL (its index there): its health, `None` for the player or a SEAL with no body.
    victims: Vec<Option<(Victim, usize)>>,
    weapons: std::collections::HashMap<u8, Option<WeaponK>>,
    wr: Option<gamez::rdr::Value>,
    scale: f32,
    last_shots: u32,
    key: u64,
    pub hits: u32,
    pub rounds: u32,
    pub kills: Vec<String>,
    /// (lane combat2) the rounds fired this frame, cast at the next (their PreTick's ray), with the item and class.
    pending: Vec<(sim::round::Round, u8, u8, WeaponK)>,
    /// Rounds launched along the unperturbed aim (the STAND-IN's count).
    pub unperturbed: u32,
    /// The deaths so far (free-walk index, OnWeaponHit's answer): the anims' and OnDeath's input.
    pub deaths: Vec<(usize, damage::Out)>,
    /// zwep::personMaterialId's name (OVL1 0x3FD328).
    person_name: Vec<u8>,
    pub refused: std::collections::BTreeMap<String, usize>,
}

impl Combat {
    /// `types`: each free SEAL's character type's HEALTH_PARAMS (`None`: none known -- that SEAL takes no hit).
    pub fn new(
        seals: &[client::mzfree::FreeSeal],
        health: &[Option<([[f32; 6]; 3], usize)>],
        files: &mut gamez::files::Files,
        ovl: &overlay::Overlays,
    ) -> Combat {
        let victims: Vec<Option<(Victim, usize)>> = seals
            .iter()
            .zip(health)
            .enumerate()
            .map(|(i, (s, h))| {
                let (Some((h, child)), false) = (h, s.player) else {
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
                        id: i as u32 + 3,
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
        Combat {
            victims,
            weapons: Default::default(),
            wr,
            scale,
            last_shots: 0,
            key: 0,
            hits: 0,
            rounds: 0,
            kills: vec![],
            pending: vec![],
            unperturbed: 0,
            deaths: vec![],
            person_name: ovl
                .ftscore
                .at(0x3FD328, 32)
                .map_or(vec![], |b| b.iter().take_while(|&&c| c != 0).copied().collect()),
            refused: Default::default(),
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
    ) {
        self.cast(p, world, assets, mz);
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
        // CZKit's direction: the aim point less the fire position, normalised (PerturbAimVector's two draws by the
        // body's accuracy -- SetCurAccuracy's factors from the camera and the reticle -- not written: unperturbed)
        let dir = [d[0] / len, d[1] / len, d[2] / len];
        let rk = sim::round::RoundK {
            muzzle: k.muzzle,
            max_range: k.max_range,
            pierce: k.pierce,
            arming_distance: k.arming_distance,
            explosion_radius: k.radius,
            launcher: k.launcher(),
        };
        for _ in 0..n * w.projectiles.max(1) as u32 {
            self.unperturbed += 1;
            match sim::round::Round::launch(&rk, from, dir, p.player.vel_w) {
                Ok(r) => self.pending.push((r, w.id, w.id_type, k)),
                Err(e) => self.refuse(e),
            }
        }
    }

    /// The rounds fired last frame (SetProjectile in the entities' tick): this frame's PreTick registers each one's
    /// ray -- 1.1 of the range along it, the shooter ignored -- against the bodies as they stand now, and PostTick
    /// walks its hits (`sim::round`: HandleIntersections, HandleImpact), each impact on a SEAL its OnWeaponHit.
    fn cast(
        &mut self,
        p: &mut crate::play::Play,
        world: &gamez::world::World,
        assets: &gamez::world::Assets,
        mz: &mut client::mzanim::Mission,
    ) {
        let pending = std::mem::take(&mut self.pending);
        if pending.is_empty() {
            return;
        }
        // the AI SEALs' bodies as the world holds them (aibody's pose), the living and the dead alike
        let mut col = sim::collide::Collide::new(world, assets);
        let (idx, nodes): (Vec<usize>, Vec<gamez::node::Node>) = self
            .victims
            .iter()
            .enumerate()
            .filter_map(|(i, v)| v.as_ref().and_then(|(_, c)| world.tree.children.get(*c)).map(|n| (i, n.clone())))
            .unzip();
        col.set_chars(nodes);
        let person = p.setup.mats.resolve(&self.person_name);
        for (mut round, item, id_type, k) in pending {
            self.rounds += 1;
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
                    owned: false,
                })
                .collect();
            let imps = round.walk(&hits, &p.setup.mats, person, k.pierce);
            if imps.is_empty() {
                eprintln!("[combat] round {}: from {:?}: no impact", self.rounds, round.tail);
            }
            self.key += 1;
            for imp in imps {
                let h = &s.hits[imp.hit];
                let Some(i) = owners[imp.hit] else {
                    eprintln!(
                        "[combat] round {}: the world's {} at {:?} -> {}",
                        self.rounds,
                        String::from_utf8_lossy(&h.node),
                        h.pos,
                        imp.result
                    );
                    continue;
                };
                let (v, _) = self.victims[i].as_mut().unwrap();
                let shot = damage::Shot {
                    shooter: 2,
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
                let alive = v.health.alive;
                match damage::on_weapon_hit(v, &shot, Some(&h.node), self.key) {
                    Ok(o) => {
                        self.hits += 1;
                        eprintln!(
                            "[combat] round {}: hit SEAL {} part {} -> loc {} damage {:?} health {} alive {}",
                            self.rounds,
                            i,
                            String::from_utf8_lossy(&h.node),
                            o.where_,
                            o.damage,
                            v.health.health,
                            v.health.alive
                        );
                        if alive && !v.health.alive {
                            let name = mz
                                .free
                                .as_ref()
                                .map_or(String::new(), |f| String::from_utf8_lossy(&f.seals[i].name).into_owned());
                            eprintln!("[combat] {name} killed");
                            self.kills.push(name);
                            self.deaths.push((i, o));
                            mz.kill(i);
                        }
                    }
                    Err(e) => self.refuse(e),
                }
            }
        }
    }

    pub fn status(&self) -> String {
        format!(
            " -- combat: {} rounds, {} hits, kills {:?}; STAND-IN: the aim unperturbed ({} rounds: PerturbAimVector's draws)",
            self.rounds, self.hits, self.kills, self.unperturbed
        )
    }

    /// The living AI SEALs' places (the pad's aim), by free-walk index.
    pub fn alive(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.victims
            .iter()
            .enumerate()
            .filter_map(|(i, v)| v.as_ref().filter(|(v, _)| v.health.alive).map(|(_, c)| (i, *c)))
    }
}

/// Whether `n`'s tree holds the node `p`.
fn holds(n: &gamez::node::Node, p: *const gamez::node::Node) -> bool {
    std::ptr::eq(n, p) || n.children.iter().any(|c| holds(c, p))
}
