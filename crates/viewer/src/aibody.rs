//! Lane pworld5: the `--mission` AI SEALs' bodies with no record -- each AI SEAL's first frame computed from its
//! creation (`sim::aipose::first_frame`: BindAnimSet's stand, the anim step, the kit's first frame, the pose to
//! OrientParts and the tilt; held bit for bit on pw2a by `tests/aipose_stacks.rs`) and posed onto its node tree;
//! then each frame the body ticked on as far as computed (`sim::aipose::next_frame` / `asleep_frame`), refused per
//! SEAL where not.
//!
//! The AI's inputs are not computed here (lane ai's), said where used: the weapon anim kind func_005605A0 draws
//! (none taken: the navy SEALs' kind 1 not taken, their stand the kind 0's), ScanTick's head look (none: the
//! terrorists' heads not turned), and after the first frame the AI's PreTick answer (awake or asleep: SETMODE's
//! bits) and whether the AI turns or moves the body; UpdateLODFlags' flags (the camera SEAL's: the node's
//! Rendered(2), the distance, the AI's sleep bits) are the world's. With none of them given, a SEAL's body holds its
//! first frame and its refusal is said once.

use crate::Scene;

pub(crate) struct Body {
    pub(crate) child: usize,
    name: String,
    prev: sim::record::Frame,
    parts: sim::pose::Parts,
    refused: Option<String>,
    /// (lane combat3) killed: the body falls on its own (`sim::aipose::dead_frame`), the AI's frame no longer asked.
    dead: bool,
}

impl Bodies {
    /// (lane ai29) the AI bodies whose death's callback crossed (func_005A2680: the parts count it) since the last ask --
    /// their names, the count cleared. Their func_005A0040 is refused by the caller: the AI body keeps no kit here and
    /// the mission's own pickups (ftsFixupAiMap) are not listed (an enemy -- m_team 0x40000020 -- does drop: ai29-die-1).
    /// (lane ai30) the camera's read of the body on world child `child`: PartInSpace(m_root, 0) -- the skeleton root's
    /// place in the SEAL's space -- and whether it is dead (its OnDeath ran: NETLIFE_DOWN, the death camera's pitch hold).
    pub(crate) fn camera_read(&self, child: usize) -> Option<([f32; 3], bool)> {
        let b = self.seals.iter().find(|b| b.child == child)?;
        let root = sim::pose::named(&b.parts, "skel_root").and_then(|i| b.parts.parts[i].as_ref()).map(|p| p.pos)?;
        Some((root, b.dead))
    }

    pub(crate) fn take_kit_drops(&mut self) -> Vec<String> {
        let mut v = vec![];
        for b in &mut self.seals {
            if b.parts.kit_drops.0 > 0 {
                b.parts.kit_drops = Default::default();
                v.push(b.name.clone());
            }
        }
        v
    }
}

pub(crate) struct Bodies {
    sets: gamez::animset::AnimSets,
    types: std::collections::HashMap<String, i32>,
    tables: sim::pose::LookTables,
    vu0: sim::body::Vu0,
    consts: (f32, f32, [f32; 4], [f32; 2], f32),
    pub(crate) seals: Vec<Body>,
    frames: usize,
}

/// What the AI hands a SEAL's body on a frame after the first (the AI's, lane ai's): its PreTick's answer, the
/// flags UpdateLODFlags set, the inputs of [`sim::aipose::AiFirst`]. `Err`: not computed, why (the body refused).
#[derive(Clone, Debug)]
pub(crate) struct AiFrame {
    pub awake: bool,
    pub lod: sim::aipose::Lod,
    pub ai: sim::aipose::AiFirst,
}

fn ctx<'a>(b: &'a Bodies, motion: &'a gamez::motion::Motion, set: usize) -> sim::machine::Ctx<'a> {
    let (slack, slack_t, ease, water, step_height) = b.consts;
    sim::machine::Ctx {
        motion,
        sets: &b.sets,
        set: std::cell::Cell::new(set),
        moves: std::cell::Cell::new(b.sets.move_blends(set, motion, b.types["CrouchStrafeLeft"])),
        types: b.types.clone(),
        slack,
        slack_t,
        ease,
        water,
        step_height,
        picks: Default::default(),
        draws: Default::default(),
    }
}

impl Scene {
    /// Lane ai5: each AI SEAL's frame for [`Scene::ai_bodies_tick`] from the walk's AI (`client::mzfree::Free`): its
    /// PreTick's answer the controller's sleep as the task commands left it (`Free::ai_awake`); a SEAL asleep needs
    /// nothing more (CSealCtrlAi::PreTick false: the body only keeps dT). An awake SEAL is refused: UpdateLODFlags'
    /// flags are the camera SEAL's PreTick over its target list (`m_targets`: its members, their order -- the lean's
    /// and the footsteps' caps -- and `m_distSq`) with each node's `Rendered(2)`, none of them kept here; and the AI's
    /// own tick (its turn, move, stance and look: CSealCtrlAi::Tick) is not run record-free.
    pub(crate) fn ai_frames(&self) -> std::collections::HashMap<String, Result<AiFrame, String>> {
        let mut out = std::collections::HashMap::new();
        let Some(b) = self.ai_bodies.as_ref() else { return out };
        let free = self.mz.as_ref().and_then(|m| m.free.as_ref());
        for s in &b.seals {
            let r = match free {
                None => Err("the mission's walk not started record-free".to_string()),
                Some(f) => match f.ai_awake(s.name.as_bytes()) {
                    None => Err(f.ai_refused(s.name.as_bytes()).unwrap_or_else(|| "no AI controller set up".to_string())),
                    Some(false) => Ok(AiFrame { awake: false, lod: Default::default(), ai: Default::default() }),
                    Some(true) => Err("awake: UpdateLODFlags (the camera SEAL's target list) and CSealCtrlAi::Tick not computed record-free".to_string()),
                },
            };
            out.insert(s.name.clone(), r);
        }
        out
    }

    /// Each AI SEAL made at the mission's start (`mission_start` with no record) given its computed first frame.
    pub(crate) fn ai_bodies_start(&mut self, dt: f32) {
        let r: Result<(), String> = (|| {
            let builtin = client::seals::anim_type_names(&self.ovl).ok_or("the anim type names")?;
            let ch = self.chars.as_ref().ok_or("no characters")?;
            let motion = ch.cast.motion.as_ref().ok_or("no motion")?;
            let mut sets = gamez::animset::AnimSets::load(&mut self.files, &builtin, motion).ok_or("animset.rdr")?;
            let types = sim::kit::item_variants(&mut sets, &self.ovl.zsealetc)?;
            let mut vu0 = sim::body::Vu0::new(&self.ovl.ftscore).ok_or("VU0")?;
            let tables = sim::pose::LookTables::from_overlay(&self.ovl.zsealetc, &mut vu0).ok_or("the look tables")?;
            let rd = |a: u32| self.ovl.ftscore.at(a, 4).map_or(0.0, |b| f32::from_le_bytes(b.try_into().unwrap()));
            let (ease, water) = sim::machine::dynamics(&mut self.files).ok_or("dynamics.rdr")?;
            let dy = sim::step::dynamics(&mut self.files).ok_or("dynamics.rdr")?;
            let consts = (rd(0x3F3428), rd(0x3F3420), ease, water, dy.step_height);
            self.ai_bodies = Some(Bodies { sets, types, tables, vu0, consts, seals: vec![], frames: 1 });
            Ok(())
        })();
        if let Err(e) = r {
            eprintln!("[pw] the AI SEALs' first frame not computed: {e}");
            return;
        }
        let (Some(ch), Some(world), Some(b)) = (self.chars.as_mut(), self.world.as_mut(), self.ai_bodies.as_mut()) else { return };
        let motion = ch.cast.motion.clone().unwrap();
        let gear = sim::pose::gear_of(&ch.cast.chars);
        let unit: [f32; 16] = std::array::from_fn(|k| if k % 5 == 0 { 1.0 } else { 0.0 });
        let (mut posed, mut refused) = (0, 0);
        for k in 0..ch.seals.len() {
            let (child, ty, ctl) = {
                let p = &ch.seals[k].0;
                (p.child, p.seal.ty, p.seal.control)
            };
            if ctl != gamez::chars::Control::Ai {
                continue;
            }
            let name = world.tree.children.get(child).map(|n| String::from_utf8_lossy(&n.name).into_owned()).unwrap_or_default();
            let node = world.tree.children[child].matrix();
            let r: Result<(sim::record::Frame, sim::pose::Parts, usize), String> = (|| {
                // the SEAL as made and bound at the unit matrix (the parts' frame), as the creation leaves it
                let made = ch.cast.make(&mut self.engine.assets, world, ty, name.as_bytes(), gamez::chars::Control::Ai, &unit).ok_or("not made")?;
                let mut bound = made.clone();
                bound.orient_bind(&motion, false).ok_or("the bind")?;
                let kit: Vec<Option<[f32; 16]>> = made.kit.iter().map(|n| n.as_ref().map(|n| n.matrix())).collect();
                let mut start = sim::aipose::created_parts(&made, &bound, false);
                sim::aipose::kit_first_frame(&mut start, &made.items, &kit, gear)?;
                let set = b.sets.find(&ch.cast.chars.types[ty].anim_sets[0]).ok_or("the type's anim set")?;
                let cx = ctx(b, &motion, set);
                let quat = sim::body::Quat::from_matrix(&[[node[0], node[1], node[2]], [node[4], node[5], node[6]], [node[8], node[9], node[10]]]).0;
                let pos = [node[12], node[13], node[14]];
                let fr = sim::aipose::first_frame(&cx, dt, pos, quat, &sim::aipose::AiFirst::default())?;
                let inp = sim::aipose::Inputs { motion: &motion, tables: &b.tables, prone: sim::aipose::prone_script(&b.sets, &motion) };
                let rep = sim::aipose::run_first_free(&fr, &b.types, &inp, &mut b.vu0, &start);
                let pd = rep.parts_d.get(&fr.n).cloned().ok_or_else(|| format!("not posed: refused {:?}", rep.refused))?;
                let p = &mut ch.seals[k].0;
                let n = sim::aipose::pose_seal(&mut p.seal, &pd);
                Ok((fr, pd, n))
            })();
            match r {
                Ok((prev, parts, n)) => {
                    let p = &ch.seals[k].0;
                    let mut nd = p.seal.node.clone();
                    nd.set_matrix(&node);
                    world.tree.children[child] = nd;
                    for (i, m) in p.seal.palette().into_iter().enumerate() {
                        self.pipe.chars.palettes.insert((child, i as u32), m);
                    }
                    posed += 1;
                    eprintln!("[pw] {name}: its first frame computed and posed ({n} part nodes)");
                    b.seals.push(Body { child, name, prev, parts, refused: None, dead: false });
                }
                Err(e) => {
                    refused += 1;
                    eprintln!("[pw] {name}: its first frame refused: {e} (the creation pose kept)");
                }
            }
        }
        eprintln!(
            "[pw] the AI SEALs' first frame: {posed} posed, {refused} refused -- the AI's draws not taken (the navy SEALs' weapon kind 1 and its weighted script, the terrorists' head look: lane ai's): their stand the kind 0's, heads ahead"
        );
    }

    /// (lane combat3) the SEAL `name` killed with its death anim `anim`: func_005A2490 on its body's last stack
    /// (`sim::machine::Body::die`, held by `sim/tests/fall_record.rs`); from the next frame the body falls on its own
    /// (a body refused before -- the AI's frame not computed -- falls from where it was held). The ClearToBase pops'
    /// weighted script picks draw the mission's stream (`mz`). (lane n50) The count is taken on a copy of the stream at its
    /// state (`Lcg(mz.ps.rand.state)`), not on a stream of its own: a pop's GetScript draws only when PickVariant's draw
    /// changed the variant, so the count depends on the values (cb-shoot-5 1530: Lcg(0) counted 2, the game's 1).
    pub(crate) fn ai_body_die(&mut self, name: &[u8], anim: i32, mz: &mut client::mzanim::Mission) -> Result<(), String> {
        // (lane aibody15) a driven body (a follower: an enemy or a Navy AI on `--play`) falls on its own machine
        if let Some(x) = self.followers.iter_mut().find(|x| x.name.as_bytes() == name) {
            let cx = x.play.setup.ctx();
            let b = &mut x.play.player.body;
            // (lane n50) SetHealth's OnDeath clears m_isAlive (CEntity::OnDeath) before UpdateHealth's WeaponHitAnim pushes
            // the death: the pops read it (a climb's blend made dead), and the camera's CheckDIShoot later in the frame
            // finds the SEAL dead (cb-shoot-5 1530: no PerturbAim on SEAL 7)
            // N50_ALIVE_LATE=1: lane n50's control switch (the old flag, alive through the death) -- delete at merge
            if !std::env::var("N50_ALIVE_LATE").is_ok_and(|v| v == "1") {
                b.alive = false;
            }
            *cx.draws.borrow_mut() = Some(sim::machine::Draws::from_stream(sim::ai::Lcg(mz.ps.rand.state)));
            let dry = b.clone().die(&cx, anim);
            let n = cx.draws.borrow().as_ref().map_or(0, |d| d.taken);
            let r = dry.and_then(|_| {
                let v: Vec<i32> = (0..n).map(|_| mz.draw()).collect();
                *cx.draws.borrow_mut() = Some(sim::machine::Draws::values(b.weapon_id, &v));
                b.die(&cx, anim)
            });
            *cx.draws.borrow_mut() = None;
            return r.map_err(|e| e.to_string());
        }
        let (Some(ch), Some(b)) = (self.chars.as_ref(), self.ai_bodies.as_mut()) else { return Err("no AI bodies".into()) };
        let motion = ch.cast.motion.clone().ok_or("no motion")?;
        let i = b.seals.iter().position(|s| s.name.as_bytes() == name).ok_or("no body of that name")?;
        let child = b.seals[i].child;
        let k = ch.seals.iter().position(|(p, _, _)| p.child == child).ok_or("its SEAL gone")?;
        let ty = ch.seals[k].0.seal.ty;
        let set = b.sets.find(&ch.cast.chars.types[ty].anim_sets[0]).ok_or("the type's anim set")?;
        let mut m = b.seals[i].prev.machine[3].clone().ok_or("the body's last stack not computed")?;
        {
            let cx = ctx(b, &motion, set);
            // the picks' count first (a dry run on any stream: the pops do not depend on the draws), then the
            // mission's draws for them
            *cx.draws.borrow_mut() = Some(sim::machine::Draws::from_stream(sim::ai::Lcg(mz.ps.rand.state)));
            m.clone().die(&cx, anim)?;
            let n = cx.draws.borrow().as_ref().map_or(0, |d| d.taken);
            let v: Vec<i32> = (0..n).map(|_| mz.draw()).collect();
            *cx.draws.borrow_mut() = Some(sim::machine::Draws::values(m.weapon_id, &v));
            m.die(&cx, anim)?;
            *cx.draws.borrow_mut() = None;
        }
        let s = &mut b.seals[i];
        s.prev.machine[3] = Some(m);
        s.dead = true;
        s.refused = None;
        Ok(())
    }

    /// (lane n50) WeaponHitAnim's corpse arm past its first pick on the driven body `name` (`Body::corpse_twitch`): where
    /// it twitches, func_005A0950(3, prone) with the root part below 5, FindRandomDeathAnim(3) at the dead stance `st`
    /// when that is none (the picks on the mission's stream), then func_005A2490's push as `ai_body_die`'s and m_14d0++.
    /// `BodyAns::None`: not a driven body; `Anim(None)` no twitch, `Anim(Some(a))` the anim pushed.
    pub(crate) fn ai_body_twitch(&mut self, name: &[u8], da: &sim::damage::DeathAnims, mate: bool, st: usize, mz: &mut client::mzanim::Mission) -> Result<crate::combat::BodyAns, String> {
        use crate::combat::BodyAns;
        let Some(x) = self.followers.iter().find(|x| x.name.as_bytes() == name) else { return Ok(BodyAns::None) };
        let low = match x.play.player.body.corpse_twitch(&x.play.setup.ctx()).map_err(str::to_string)? {
            None => return Ok(BodyAns::Anim(None)),
            Some(low) => low,
        };
        let mut anim = -1;
        if low {
            anim = da.pick_death(3, 2, mate, &mut || mz.draw())?;
        }
        if anim == -1 {
            anim = da.pick_death(3, st, mate, &mut || mz.draw())?;
        }
        self.ai_body_die(name, anim, mz)?;
        let x = self.followers.iter_mut().find(|x| x.name.as_bytes() == name).ok_or("the twitching body gone")?;
        x.play.player.body.twitches += 1;
        Ok(BodyAns::Anim(Some(anim)))
    }

    /// (lane combat4) a non-fatal damaging hit at `where_` on the living SEAL `name`: FindRandomDamageAnim offline
    /// (`Body::damage_stance`, `DeathAnims::pick_damage` -- its `rand() % n` on the mission's stream) and WeaponHitAnim's
    /// push (`Body::flinch`, its ClearToBase picks drawn as `ai_body_die`'s) on the body's last stack. Held by
    /// `sim/tests/fall_record.rs` (the player's flinches in cb-shoot-3/1). Ok(the anim pushed, or none).
    pub(crate) fn ai_body_flinch(&mut self, name: &[u8], where_: usize, da: &sim::damage::DeathAnims, mz: &mut client::mzanim::Mission) -> Result<Option<i32>, String> {
        // (lane aibody15) a driven body (a follower) flinches on its own machine, as the player's
        if let Some(x) = self.followers.iter_mut().find(|x| x.name.as_bytes() == name) {
            let cx = x.play.setup.ctx();
            let b = &mut x.play.player.body;
            if !b.alive {
                return Err("a flinch on a body already fallen".into());
            }
            let st = b.damage_stance(&cx).map_err(|e| e.to_string())?;
            let anim = da.pick_damage(where_, st, &mut || mz.draw());
            if anim == -1 {
                return Ok(None);
            }
            *cx.draws.borrow_mut() = Some(sim::machine::Draws::from_stream(sim::ai::Lcg(mz.ps.rand.state)));
            let dry = b.clone().flinch(&cx, anim);
            let n = cx.draws.borrow().as_ref().map_or(0, |d| d.taken);
            let r = dry.and_then(|_| {
                let v: Vec<i32> = (0..n).map(|_| mz.draw()).collect();
                *cx.draws.borrow_mut() = Some(sim::machine::Draws::values(b.weapon_id, &v));
                b.flinch(&cx, anim)
            });
            *cx.draws.borrow_mut() = None;
            return r.map(|p| p.then_some(anim)).map_err(|e| e.to_string());
        }
        let (Some(ch), Some(b)) = (self.chars.as_ref(), self.ai_bodies.as_mut()) else { return Err("no AI bodies".into()) };
        let motion = ch.cast.motion.clone().ok_or("no motion")?;
        let i = b.seals.iter().position(|s| s.name.as_bytes() == name).ok_or("no body of that name")?;
        if b.seals[i].dead {
            return Err("a flinch on a body already fallen".into());
        }
        let child = b.seals[i].child;
        let k = ch.seals.iter().position(|(p, _, _)| p.child == child).ok_or("its SEAL gone")?;
        let ty = ch.seals[k].0.seal.ty;
        let set = b.sets.find(&ch.cast.chars.types[ty].anim_sets[0]).ok_or("the type's anim set")?;
        let mut m = b.seals[i].prev.machine[3].clone().ok_or("the body's last stack not computed")?;
        let anim;
        {
            let cx = ctx(b, &motion, set);
            let st = m.damage_stance(&cx)?;
            anim = da.pick_damage(where_, st, &mut || mz.draw());
            if anim == -1 {
                return Ok(None);
            }
            *cx.draws.borrow_mut() = Some(sim::machine::Draws::from_stream(sim::ai::Lcg(mz.ps.rand.state)));
            m.clone().flinch(&cx, anim)?;
            let n = cx.draws.borrow().as_ref().map_or(0, |d| d.taken);
            let v: Vec<i32> = (0..n).map(|_| mz.draw()).collect();
            *cx.draws.borrow_mut() = Some(sim::machine::Draws::values(m.weapon_id, &v));
            let pushed = m.flinch(&cx, anim);
            *cx.draws.borrow_mut() = None;
            if !pushed? {
                return Ok(None);
            }
        }
        b.seals[i].prev.machine[3] = Some(m);
        Ok(Some(anim))
    }

    /// A frame of the AI SEALs' bodies at `dt`: each ticked on from its last frame when the AI's frame is known
    /// (`ai`: by the SEAL's name; `None` -- the AI not run -- refuses the SEAL, its body holding where it is).
    pub(crate) fn ai_bodies_tick(&mut self, dt: f32, ai: &dyn Fn(&str) -> Result<AiFrame, String>) {
        let (Some(ch), Some(world), Some(b)) = (self.chars.as_mut(), self.world.as_mut(), self.ai_bodies.as_mut()) else { return };
        b.frames += 1;
        // (lane vujit2) taken out for the frame and put back: a clone (and its drop) each frame was ~8% of --play's
        // main thread
        let motion = ch.cast.motion.take().unwrap();
        let mut seals = std::mem::take(&mut b.seals);
        for s in seals.iter_mut().filter(|s| s.refused.is_none()) {
            let r: Result<bool, String> = (|| {
                let k = ch.seals.iter().position(|(p, _, _)| p.child == s.child).ok_or("its SEAL gone")?;
                let ty = ch.seals[k].0.seal.ty;
                let set = b.sets.find(&ch.cast.chars.types[ty].anim_sets[0]).ok_or("the type's anim set")?;
                let cx = ctx(b, &motion, set);
                let nf = if s.dead {
                    // (lane combat3) the dead body's tick: its death anim run to the end and held there (the flags
                    // UpdateLODFlags leaves: the last frame's)
                    let lod = s.prev.pose('d').map_or(Default::default(), |p| sim::aipose::Lod {
                        blink: p.blink_eyes,
                        interpolate: p.interpolate,
                        lean: p.lean,
                        recoil: p.recoil_on,
                    });
                    sim::aipose::dead_frame(&cx, &s.prev, dt, lod)?
                } else {
                    let f = ai(&s.name).map_err(|e| format!("the AI's frame not computed ({e}): the body held at its last frame"))?;
                    if !f.awake {
                        s.prev = sim::aipose::asleep_frame(&s.prev, dt)?;
                        return Ok(false);
                    }
                    let ph = s.prev.phases[0].as_ref().ok_or("no place")?;
                    sim::aipose::next_frame(&cx, &s.prev, dt, ph.pos, ph.quat, &f.ai, f.lod)?
                };
                let inp = sim::aipose::Inputs { motion: &motion, tables: &b.tables, prone: sim::aipose::prone_script(&b.sets, &motion) };
                let rep = sim::aipose::run_next_free(&s.prev, std::slice::from_ref(&nf), &b.types, &inp, &mut b.vu0, &s.parts);
                let pd = rep.parts_d.get(&nf.n).cloned().ok_or_else(|| format!("not posed: refused {:?}", rep.refused))?;
                sim::aipose::pose_seal(&mut ch.seals[k].0.seal, &pd);
                let node = world.tree.children[s.child].matrix();
                let mut nd = ch.seals[k].0.seal.node.clone();
                nd.set_matrix(&node);
                world.tree.children[s.child] = nd;
                for (i, m) in ch.seals[k].0.seal.palette().into_iter().enumerate() {
                    self.pipe.chars.palettes.insert((s.child, i as u32), m);
                }
                s.parts = pd;
                s.prev = nf;
                Ok(true)
            })();
            if let Err(e) = r {
                eprintln!("[pw] {} frame {}: the body refused: {e}", s.name, b.frames);
                s.refused = Some(e);
            }
        }
        b.seals = seals;
        ch.cast.motion = Some(motion);
    }
}

impl Bodies {
    /// (lane ai13) An AI SEAL body's m_state as its last frame left it (its last phase's), by its world child; None
    /// with no body or no phase.
    pub(crate) fn state_of(&self, child: usize) -> Option<i32> {
        let b = self.seals.iter().find(|s| s.child == child)?;
        b.prev.phases.iter().rev().flatten().next().map(|p| p.st)
    }
}
