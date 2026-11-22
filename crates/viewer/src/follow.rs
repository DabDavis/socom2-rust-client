//! Lane ai9: the Navy SEALs following the player on `--mission --play`, their bodies ticked as the player's
//! (`sim::play::Player`: the CZSealBody tick is one class for the player and an AI) from their controllers'
//! throttles and stance (`client::mzfree`'s `follow_frame` over `sim::followai`) in place of the pad.

use crate::Scene;

pub(crate) struct Follower {
    /// its place in the walk's census (`Free::seals`)
    pub idx: usize,
    pub name: String,
    pub play: crate::play::Play,
    pub refused: Option<String>,
}

impl Scene {
    /// The followers' tunings (OVL2) handed to the walk's AI and their bodies made (`followers_start`).
    pub(crate) fn followers_setup(&mut self) {
        let k = (|| {
            Some(client::mzfree::Ai9Consts {
                steps: sim::followtick::StepConsts::new(&self.ovl.zsealetc)?,
                plan: sim::aipath::Consts::new(&self.ovl.zsealetc)?,
                ai: sim::ai::Consts::new(&self.ovl.zsealetc)?,
                follow: sim::follow::Consts::new(&self.ovl.zsealetc)?,
                ladder_anims: sim::ai::Brain::ladder_anims(&self.ovl.ftscore)?,
                hide: sim::hide::Consts::new(&self.ovl.zsealetc)?,
                tick: sim::tick::TickConsts::new(&self.ovl.zsealetc)?,
                alert: sim::alert::Consts::new(&self.ovl.zsealetc)?,
            })
        })();
        let Some(k) = k else {
            eprintln!("[ai9] the followers' tunings (OVL2) not read: they stand");
            return;
        };
        let Some(f) = self.mz.as_mut().and_then(|m| m.free.as_mut()) else {
            eprintln!("[ai9] no free walk: the followers stand");
            return;
        };
        f.follow.ai9 = Some(k);
        let db = crate::map_name(&self.maps[self.map]).to_ascii_lowercase();
        self.followers_start(&db);
    }

    /// Each awake Navy AI SEAL of the census (team bit 2) made a body to drive: its type's SEAL made and bound as
    /// the player's is, its kit as made, `Player::created` at its node's place, no aim (no camera casts for it).
    pub(crate) fn followers_start(&mut self, db: &str) {
        let Some(free) = self.mz.as_ref().and_then(|m| m.free.as_ref()) else { return };
        // each Navy AI SEAL's world child: its own, else the made SEAL of that name
        let named = |n: &[u8]| -> Option<usize> {
            let ch = self.chars.as_ref()?;
            let w = self.world.as_ref()?;
            ch.seals.iter().map(|s| s.0.child).find(|&c| w.tree.children.get(c).is_some_and(|x| x.name == n))
        };
        let cands: Vec<(usize, Vec<u8>, usize)> = free
            .seals
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.player && s.team & 2 != 0)
            .filter_map(|(i, s)| Some((i, s.name.clone(), s.child.or_else(|| named(&s.name))?)))
            .collect();
        eprintln!("[ai9] {} Navy AI SEALs with a body to follow", cands.len());
        for (idx, name, child) in cands {
            let r = self.follower_make(db, child);
            let nm = String::from_utf8_lossy(&name).into_owned();
            match r {
                Ok(play) => {
                    eprintln!("[ai9] {nm}: its body made to follow (census {idx}, child {child})");
                    if let Some(b) = self.ai_bodies.as_mut() {
                        b.seals.retain(|s| s.child != child);
                    }
                    self.followers.push(Follower { idx, name: nm, play, refused: None });
                }
                Err(e) => eprintln!("[ai9] {nm}: its follower body refused: {e}"),
            }
        }
    }

    fn follower_make(&mut self, db: &str, child: usize) -> Result<crate::play::Play, String> {
        let wz = gamez::zar::Zar::open(&self.files.disc_file("run/zweapon.zar").ok_or("ZWEAPON.ZAR")?, 0, 1).ok_or("ZWEAPON.ZAR")?;
        let wl = ui::equip::Weapons::read(&gamez::rdr::create(wz.fetch(wz.root.find(b"zweapon.rdr").ok_or("zweapon.rdr")?).ok_or("zweapon.rdr")?).ok_or("zweapon.rdr")?);
        let model = |id: u8| wl.list.iter().find(|w| w.id == id).map(|w| w.model.clone());
        let gear = gamez::chars::read_rdr(&mut self.files, b"character.rdr")
            .map(|r| sim::pose::gear_of(&gamez::chars::Characters::open(&r, &mut gamez::chars::BodyIds::default())))
            .unwrap_or([None; 3]);
        let ch = self.chars.as_mut().ok_or("no characters")?;
        let k = ch.seals.iter().position(|(p, _, _)| p.child == child).ok_or("its SEAL not made")?;
        let ty = ch.seals[k].0.seal.ty;
        let world = self.world.as_mut().ok_or("no world")?;
        let node = world.tree.children[child].matrix();
        let name = world.tree.children[child].name.clone();
        let made = ch.cast.make(&mut self.engine.assets, world, ty, &name, gamez::chars::Control::Ai, &gamez::chars::IDENTITY).ok_or("not made")?;
        let mut bound = made.clone();
        bound.orient_bind(ch.cast.motion.as_ref().ok_or("no motion")?, false).ok_or("the bind")?;
        let kitm: Vec<Option<[f32; 16]>> = made.kit.iter().map(|n| n.as_ref().map(|n| n.matrix())).collect();
        let mut parts = sim::aipose::created_parts(&made, &bound, false);
        sim::aipose::kit_first_frame(&mut parts, &made.items, &kitm, gear)?;
        parts.gear = gear;
        let world = self.world.as_ref().unwrap();
        let kit_ids: Vec<i32> = made.items.iter().map(|&i| i as i32).collect();
        let mut setup = sim::play::Setup::load_created(&mut self.files, &self.ovl, world, &self.engine.assets, db, &parts, &kit_ids, &model)?;
        // the SEAL's own type's first anim set (the player's is UiCharType1's)
        let ch = self.chars.as_ref().unwrap();
        setup.set = setup.sets.find(&ch.cast.chars.types[ty].anim_sets[0]).ok_or("the type's anim set")?;
        setup.kit_weapons = crate::kit_weapons(&self.ovl, &wl);
        let items: Vec<(sim::kit::KitWeapon, i32, i32)> = made
            .items
            .iter()
            .map(|&id| {
                let w = setup.kit_weapons.iter().find(|x| x.id == id).copied().ok_or("an item the kit's list lacks")?;
                let e = wl.list.iter().find(|x| x.id == id).ok_or("an item zweapon.rdr lacks")?;
                Ok((w, e.ammo_capacity, e.num_mags))
            })
            .collect::<Result<_, &str>>()?;
        let kit = sim::kit::Kit::created(&items, setup.kit_buttons.ok_or("the layout's buttons")?)?;
        let first_frame = made.items.first().map(|&i| if gamez::chars::fire_class(i) == 1 { 1 } else { 2 });
        let quat = sim::body::Quat::from_matrix(&[[node[0], node[1], node[2]], [node[4], node[5], node[6]], [node[8], node[9], node[10]]]).0;
        let pos = [node[12], node[13], node[14]];
        let c = sim::play::Created { parts, place: pos, quat, aim_pitch: None, kit, aim_on: false, first_frame };
        let vu0 = sim::body::Vu0::new(&self.ovl.ftscore).ok_or("the VU0 microcode")?;
        crate::play::Play::created(setup, c, child, vu0, None)
    }

    /// Before the AI's frame: each follower's body as the walk's AI reads it (its place, row 2, its states), the
    /// player's state, and the SEALs' cells (the occupied cells).
    pub(crate) fn followers_pre(&mut self, play: &crate::play::Play, prow2: [f32; 3]) {
        let player = &play.player;
        let Some(m) = self.mz.as_mut() else { return };
        let (Some(maps), Some(f)) = (m.aimaps.as_ref(), m.free.as_mut()) else { return };
        f.follow.bodies.clear();
        let mut occ: Vec<sim::aimap::Loc> = f.seals.iter().filter(|s| !s.player).filter_map(|s| maps.location(s.pos)).collect();
        occ.extend(maps.location(player.pos));
        for fl in self.followers.iter().filter(|x| x.refused.is_none()) {
            let p = &fl.play.player;
            let m = p.node_matrix();
            let top = p.body.stack.top().map_or((0, -1), |t| (t.state as i32, t.anim_type as i32));
            f.follow.bodies.insert(
                fl.idx,
                sim::followai::Body { pos: p.pos, vel: p.vel_w, row2: [m[8], m[9], m[10]], state: p.body.stack.state as i32, top_state: top.0, top_anim: top.1 },
            );
            occ.extend(maps.location(p.pos));
        }
        f.follow.occupied = occ;
        // GetMaxZMotion for the player's state (the move blends' fastest second speed: AnimSet::SetMaxMotion);
        // prone and the rest are the body's (not read: None)
        let st = player.body.stack.state as i32;
        let su = &play.setup;
        let mb = su.sets.move_blends(su.set, &su.motion, su.csl);
        // AnimSet::SetMaxMotion's MaxTrans1: the blend's fastest second speed over its slots up to the first unused
        let max1 = |b: usize| mb[b].iter().take_while(|a| a.ty != -1).fold(0.0f32, |m, a| if a.t1 > m { a.t1 } else { m });
        // lane ai11: prone, CZSealBody::SetMaxMotion's m_prone_max_fwd -- GetScript(27)'s DistanceScale() * m_1c (0
        // for a set without it; a weighted variant refused)
        let prone = || -> Option<f32> {
            match su.sets.get_script(su.set, 27, 0).ok()? {
                None => Some(0.0),
                Some((arch, rdr)) => {
                    let c = sim::blend::ScriptRef { arch: arch as u8, rdr: rdr as u16 }.get(&su.motion)?;
                    Some(c.distance_scale() * c.tune.scale)
                }
            }
        };
        let max_fwd = match st {
            0 => Some(max1(0)),
            1 => Some(max1(4)),
            2 => prone(),
            _ => None,
        };
        f.follow.master_body = Some((st, player.body.kit.wep.as_ref().map_or(2, |w| w.state as i32), max_fwd));
        let _ = prow2;
    }

    /// After the AI's frame: each follower's body ticked on its controller's throttles and stance, then posed.
    pub(crate) fn followers_tick(&mut self) {
        let outs = self.mz.as_ref().and_then(|m| m.free.as_ref()).map(|f| (f.follow.outs.clone(), f.ctls.iter().map(|c| c.as_ref().and_then(|c| c.refused.clone())).collect::<Vec<_>>()));
        let Some((outs, refused)) = outs else { return };
        let Some(w) = self.world.as_ref() else { return };
        let pad = crate::play::Pad { down: [false; 16], raw: [0x80; 4], pressure: 0.0 };
        let mut fl = std::mem::take(&mut self.followers);
        if let Some(b) = self.ai_bodies.as_mut() {
            b.seals.retain(|s| !fl.iter().any(|x| x.play.child == s.child));
        }
        for x in fl.iter_mut().filter(|x| x.refused.is_none()) {
            let Some(o) = outs.get(&x.idx) else {
                if let Some(Some(e)) = refused.get(x.idx) {
                    eprintln!("[ai9] {}: its controller refused: {e} (the body held)", x.name);
                    x.refused = Some(e.clone());
                }
                continue;
            };
            x.play.ai_drive = Some((o.thr, o.stance, o.fudge_m, o.fudge_w));
            if x.play.player.frames % 60 == 0 {
                eprintln!("[ai9] {} frame {}: pos {:?} step {} thr {:?} stance {:?} state {}", x.name, x.play.player.frames, x.play.player.pos, o.step, o.thr, o.stance, x.play.player.body.stack.state);
            }
            x.play.step(&pad, 1.0 / 60.0, w, &self.engine.assets, None);
            if let Some(e) = x.play.refused {
                eprintln!("[ai9] {}: its body refused: {e}", x.name);
                x.refused = Some(e.to_string());
            }
        }
        for x in fl.iter().filter(|x| x.refused.is_none()) {
            if let Some(ch) = self.chars.as_mut()
                && let Some(s) = ch.seals.iter_mut().find(|s| s.0.child == x.play.child)
            {
                self.pipe.settle();
                x.play.pose(&mut s.0.seal);
                if let Some(w) = self.world.as_mut() {
                    w.tree.children[x.play.child] = s.0.seal.node.clone();
                }
                for (k, m) in s.0.seal.palette().into_iter().enumerate() {
                    self.pipe.chars.palettes.insert((x.play.child, k as u32), m);
                }
            }
        }
        self.followers = fl;
    }
}
