//! Lane combat: `--play`'s shots at the mission's SEALs with no record -- each round the player's kit fires
//! (`Kit::shots`) cast from the fire position (`m_curr_firepos`) through the aim point out to the weapon's
//! `Maximum_Range`, against the world and the AI SEALs' posed bodies (`sim::collide`'s characters: each SEAL's node
//! tree as `aibody` posed it); the nearest hit taken. A SEAL's body part hit goes through `sim::damage::on_weapon_hit`
//! (held to the port's record on cb-shoot-1: damage, armour, the health, the death) with the SEAL's HEALTH_PARAMS
//! (its character type's) and the weapon's ZWEAPON / ZAMMO fields; a death shuts its `<node>_valve_alive` and
//! refreshes the team valves (`client::mzfree::kill_seal`, held on rec22v).
//!
//! STAND-IN, said on the screen: the round's flight. The game fires a CZProjectile that moves a muzzle velocity's
//! step a frame under gravity (`sim::proj`'s pre_tick) and walks each frame's segment (HandleIntersections); here
//! the whole range is one straight ray at the shot's frame -- the same line less the drop and the targets' movement
//! during the flight. Not done here (the AI lanes'): the AI's reaction (the controller's OnWeaponHit, NotifyTargetDown,
//! the dying state's anims -- the body holds its last pose), the event a shot is (the AI's hearing).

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
                let k = WeaponK::read(wr, w.id, self.scale);
                self.weapons.insert(w.id, k);
                k
            }
            (None, None) => None,
        };
        let Some(k) = k else {
            return self.refuse("the weapon's ZWEAPON / ZAMMO entry");
        };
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
        let to = [
            from[0] + d[0] / len * k.max_range,
            from[1] + d[1] / len * k.max_range,
            from[2] + d[2] / len * k.max_range,
        ];
        // the AI SEALs' bodies as the world holds them (aibody's pose), the living and the dead alike
        let mut col = sim::collide::Collide::new(world, assets);
        let (idx, nodes): (Vec<usize>, Vec<gamez::node::Node>) = self
            .victims
            .iter()
            .enumerate()
            .filter_map(|(i, v)| v.as_ref().and_then(|(_, c)| world.tree.children.get(*c)).map(|n| (i, n.clone())))
            .unzip();
        col.set_chars(nodes);
        let vu0 = &mut p.vu0;
        for _ in 0..n * w.projectiles.max(1) as u32 {
            self.rounds += 1;
            let mut s = sim::collide::Set {
                word0: 0x50000,
                tail: from,
                tip: to,
                buf: 256,
                mask: 0xFFFF_FFFF,
                ignore: None,
                hits: vec![],
            };
            col.intersect(vu0, &mut s, std::ptr::null());
            // HandleIntersections for a round (no bounce): the hits nearest first, a material with penetration 1 passed
            // through, each other one an impact (HandleImpact's range cut: `damage::impact_range`) -- on into the
            // next while it goes on (2), done once spent (4)
            let mut hits = std::mem::take(&mut s.hits);
            let d2 = |p: [f32; 3]| (0..3).map(|k| (p[k] - from[k]) * (p[k] - from[k])).sum::<f32>();
            hits.sort_by(|a, b| d2(a.pos).total_cmp(&d2(b.pos)));
            let mut range = k.max_range;
            let mut last = None;
            let mut seq = vec![];
            for h in hits {
                let pen = p.setup.mats.ex(h.material() as usize).penetration;
                if pen == 1.0 {
                    continue;
                }
                let (r, cur) = damage::impact_range(range, d2(h.pos), pen, k.pierce);
                if r == 4 && d2(h.pos) > range * range {
                    break;
                }
                range = cur;
                let owner = col.chars.iter().position(|a| holds(&a.node, h.node_ptr)).map(|k| idx[k]);
                // (HandleImpact's `same`: a SEAL the round hit last takes no second hit)
                if owner.is_none() || owner != last {
                    seq.push((h.clone(), owner));
                }
                last = owner;
                if r == 4 {
                    break;
                }
            }
            if seq.is_empty() {
                eprintln!("[combat] round {}: from {from:?} to {to:?}: no impact", self.rounds);
            }
            self.key += 1;
            for (h, owner) in seq {
                let Some(i) = owner else {
                    eprintln!(
                        "[combat] round {}: the world's {} at {:?}",
                        self.rounds,
                        String::from_utf8_lossy(&h.node),
                        h.pos
                    );
                    continue;
                };
                let (v, _) = self.victims[i].as_mut().unwrap();
                let shot = damage::Shot {
                    shooter: 2,
                    item: w.id,
                    id_type: w.id_type,
                    first_hit: true,
                    inst: from,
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
                        // lane ai11: the SEAL's m_health for the walk's AI commands (ai::PARAM's health test)
                        if let Some(f) = mz.free.as_mut() {
                            f.health.insert(i, v.health.health);
                        }
                        if alive && !v.health.alive {
                            let name = mz
                                .free
                                .as_ref()
                                .map_or(String::new(), |f| String::from_utf8_lossy(&f.seals[i].name).into_owned());
                            eprintln!("[combat] {name} killed (the death anim and the AI's OnDeath beyond the valves: not done here)");
                            self.kills.push(name);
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
            " -- combat: {} rounds, {} hits, kills {:?}; STAND-IN: each round one ray (the flight not stepped)",
            self.rounds, self.hits, self.kills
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
