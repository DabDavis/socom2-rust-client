//! The remote SEAL's body (lane n4): the SEAL another console drives, made and ticked as the receiving game does --
//! `CZSealBody::CreateRemoteSeal` (OVL2 0x599690) under a `CRemoteCtrl`, then every frame `CZSealBody`'s own
//! PreTick / Tick / PrePostTick / PostTick (`sim::play::Player`, the player's and the AI's body: the blend machine
//! choosing the anims, Tick_0's velocity, ComputeNextPosition, the step against the walls, the ground probe and the
//! altitude) with the controller's part the network's:
//!
//! - `IncrementalUpdateRemoteSeal` (fts_net_seal.cpp, OVL1 0x2BE150) leaves on the body what the object says: the
//!   throttles 0, 2, 1 (`m_7a`, `m_7b`, `m_7c` / 127), `SetWeaponState(m_7e)`, `m_desiredState = m_7f`,
//!   `m_desiredStance = m_80`, the aim's pitch `m_228 = m_7d / 128` (saturated). The six shorts `m_68..m_72` are
//!   the stats' counters (`m_stats2`/`m_stats` +0xc, +0x12, +0x3c: CSealStats), not the body's anims.
//! - `CRemoteCtrl::PreTick` (remote_control.cpp, OVL2 0x5E6400): the ease toward the target and the slerp
//!   ([`crate::remote::pre_tick`]), `TeleportTo(pos, quat)` when far off, the floor reset when a floor away
//!   (`ResetAltitude(0.25 + y)`, `m_last_altitude` at the target, the normal up), then CZSealBody::PreTick's rest.
//!   Its `Tick` is ClearGoal, its `PostTick` nothing.
//!
//! What the body does not run here, and why (each refused by `sim::play` where a frame would need it): the remote
//! SEAL's shots (`m_224`'s FireCur: the projectile's), its aim (`AimWeapon` / `SetAimDirR` from the pitch: the
//! weapon-up's pose only), the opacity. The kit is made from the type's weapons with zweapon.rdr's counts (the
//! packed counts are 0 on the wire; a remote kit's ammunition is never read by its movement).

use crate::remote::{self, Target};
use sim::play::{Input, Player, Setup};

type R<T> = Result<T, String>;

/// `EQUIP_ITEM` and `EQUIP_AMMO` of a packed weapon (`CZWeapon::UnpackItemAndAmmoEnums`: item the high byte).
pub fn unpack_weapons(data: &[u8]) -> Vec<(u8, u8, u16, u16)> {
    let mut out = vec![];
    // CCharacterType::UnPack: eight at most, until the first without an item
    for i in 0..8 {
        let o = 0x34 + 6 * i;
        let w = |k: usize| u16::from_le_bytes([data[o + k], data[o + k + 1]]);
        let item = (w(0) >> 8) as u8;
        if item == 0 {
            break;
        }
        out.push((item, w(0) as u8, w(2), w(4)));
    }
    out
}

/// The character type's name the object carries (`m_14`, CreateRemoteSeal's `charname`).
pub fn char_name(data: &[u8]) -> Vec<u8> {
    data[0x14..0x34].iter().copied().take_while(|&c| c != 0).collect()
}

/// zweapon.rdr's weapons as the kit takes them (ZWepReader: WorldScaled at OVL1 0x3DFE10).
pub fn kit_weapons(ovl: &overlay::Overlays, wl: &ui::equip::Weapons) -> Vec<sim::kit::KitWeapon> {
    let scale = ovl.ftscore.at(0x3DFE10, 4).map_or(1.0, |b| f32::from_le_bytes(b.try_into().unwrap()));
    wl.list
        .iter()
        .map(|w| sim::kit::KitWeapon {
            id: w.id,
            id_type: ui::equip::id_type(w.id),
            reload_time: w.reload_time,
            reload_delay: w.reload_delay,
            reload_delay_after_shot: w.reload_delay_after_shot,
            fire_wait: w.fire_wait,
            reload_after_shot: w.reload_after_shot,
            projectiles: w.default_ammo.as_ref().and_then(|n| wl.ammo.iter().position(|(a, _)| a == n)).map_or(1, |i| wl.ammo_projectiles[i]),
            max_fire_mode: w.max_fire_mode,
            has_fire_modes: w.has_fire_modes,
            known: true,
            recoil_pct: w.recoil_pct,
            max_range: w.max_range * scale,
            ai_range: w.ai_range,
            sound_radius: w.sound_radius * scale,
            zoom_modes: sim::kit::KitWeapon::zoom_from(&w.zoom_modes).map(|z| z.0).unwrap_or_default(),
            num_zoom: sim::kit::KitWeapon::zoom_from(&w.zoom_modes).map(|z| z.1).unwrap_or(0),
        })
        .collect()
}

/// One remote SEAL: its body's constants and the body.
pub struct Remote {
    pub setup: Setup,
    pub player: Player,
    pub vu0: sim::body::Vu0,
    /// The body's frames refused (the first refusal stops it).
    pub refused: Option<String>,
}

impl Remote {
    /// `CreateRemoteSeal(index, ...)` on the object as it first stands: the type `netchar<index>` a copy of the
    /// object's character type with its packed weapons (flags 17 and 28 clear), made at the target (Slot3C's
    /// TeleportTo after the first IncrementalUpdateRemoteSeal), the first update's fields applied.
    pub fn make(files: &mut gamez::files::Files, ovl: &overlay::Overlays, assets: &mut gamez::world::Assets, world: &gamez::world::World, db: &str, index: u16, data: &[u8]) -> R<Remote> {
        let flags = u32::from_le_bytes(data[0xc..0x10].try_into().unwrap());
        if flags & ((1 << 17) | (1 << 28)) != 0 {
            return Err("a remote SEAL of the flags' own type (bits 17/28): not written".into());
        }
        if u16::from_le_bytes([data[0x78], data[0x79]]) != 0 {
            return Err("a custom character type's remote SEAL (m_chartype): not written".into());
        }
        let wz = gamez::zar::Zar::open(&files.disc_file("run/zweapon.zar").ok_or("ZWEAPON.ZAR")?, 0, 1).ok_or("ZWEAPON.ZAR")?;
        let wl = ui::equip::Weapons::read(&gamez::rdr::create(wz.fetch(wz.root.find(b"zweapon.rdr").ok_or("zweapon.rdr")?).ok_or("zweapon.rdr")?).ok_or("zweapon.rdr")?);
        let model = |id: u8| wl.list.iter().find(|w| w.id == id).map(|w| w.model.clone());
        let crdr = gamez::chars::read_rdr(files, b"character.rdr").ok_or("character.rdr")?;
        let gear = sim::pose::gear_of(&gamez::chars::Characters::open(&crdr, &mut gamez::chars::BodyIds::default()));
        let builtin = gamez::animset::builtin_names(&|a, n| ovl.zsealetc.at(a, n).map(|b| b.to_vec())).ok_or("the anim type names")?;
        let mut cast = gamez::chars::Cast::open(&crdr);
        cast.motion = gamez::motion::Motion::load(files, db);
        cast.animsets = gamez::animset::AnimSets::load(files, &builtin, cast.motion.as_ref().ok_or("the motion archives")?);
        cast.weapons = wl.list.iter().map(|x| (x.name.clone(), x.id, x.model.clone())).collect();
        let base = char_name(data);
        // CCharacterType::Create(buf, type, true) then UnPack: the packed weapons by name
        let weapons = unpack_weapons(data)
            .into_iter()
            .map(|(item, _ammo, ac, mc)| {
                let w = wl.list.iter().find(|w| w.id == item).ok_or("a packed item zweapon.rdr lacks")?;
                Ok((w.name.clone(), None, ac as i32, mc as i32))
            })
            .collect::<R<Vec<_>>>()?;
        let tname = format!("netchar{index}").into_bytes();
        let ty = cast.chars.create_custom(&tname, &base, weapons).ok_or_else(|| format!("the character type {:?}", String::from_utf8_lossy(&base)))?;
        let made = cast.make(assets, world, ty, &tname, gamez::chars::Control::Ai, &gamez::chars::IDENTITY).ok_or("the SEAL not made")?;
        let mut bound = made.clone();
        bound.orient_bind(cast.motion.as_ref().unwrap(), false).ok_or("the bind")?;
        let kitm: Vec<Option<[f32; 16]>> = made.kit.iter().map(|n| n.as_ref().map(|n| n.matrix())).collect();
        let mut parts = sim::aipose::created_parts(&made, &bound, false);
        sim::aipose::kit_first_frame(&mut parts, &made.items, &kitm, gear)?;
        parts.gear = gear;
        let kit_ids: Vec<i32> = made.items.iter().map(|&i| i as i32).collect();
        let mut setup = Setup::load_created(files, ovl, world, assets, db, &parts, &kit_ids, &model)?;
        setup.set = setup.sets.find(&cast.chars.types[ty].anim_sets[0]).ok_or("the type's anim set")?;
        setup.kit_weapons = kit_weapons(ovl, &wl);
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
        let tg = Target::of(data);
        let c = sim::play::Created { parts, place: tg.pos, quat: tg.quat, aim_pitch: None, kit, aim_on: true, first_frame };
        let cx = setup.ctx();
        let st = setup.statics(&cx);
        let mut player = Player::created(&st, c)?;
        drop(st);
        drop(cx);
        // CRemoteCtrl is not an AI's (IsAi false: SmoothXZThrottles smooths, CanInterrupt takes every anim)
        player.body.ai = sim::machine::AiCtl(false);
        player.remote = true;
        let vu0 = sim::body::Vu0::new(&ovl.ftscore).ok_or("the VU0 microcode")?;
        let mut r = Remote { setup, player, vu0, refused: None };
        r.update(data)?;
        Ok(r)
    }

    /// `IncrementalUpdateRemoteSeal(-1)`'s body fields from the object as it stands (each a straight copy, or
    /// SetWeaponState, which does nothing for the state it is in).
    pub fn update(&mut self, data: &[u8]) -> R<()> {
        let b = &mut self.player.body;
        b.desired_state = data[0x7f] as i32;
        b.desired_stance = data[0x80] as i32;
        let ws = data[0x7e] as u32;
        if self.player.weapon_state().map(|s| s & !0x10) != Some(ws) {
            self.player.ai_set_weapon_state(ws)?;
        }
        Ok(())
    }

    /// One frame of the receiving game: the object's fields, CRemoteCtrl::PreTick's ease (`ease`: the factor of
    /// the frame's net time, [`remote::Ease`]), then the body's tick.
    pub fn frame(&mut self, world: &gamez::world::World, assets: &gamez::world::Assets, data: &[u8], ease: f32, dt: f32) -> R<sim::play::Frame> {
        self.update(data)?;
        let tg = Target::of(data);
        let p = &mut self.player;
        let dead = p.body.stack.state == 8;
        if !dead {
            let ladder = p.body.stack.top().is_some_and(|t| t.anim_type == 8 || t.anim_type == 9);
            let mut b = remote::Body { pos: p.pos, quat: p.quat.0 };
            match remote::pre_tick(&mut b, &tg, ease, ladder) {
                remote::Move::Teleport => {
                    // CZSealBody::TeleportTo(pos, quat)
                    p.teleport_pos(tg.pos);
                }
                remote::Move::Ease { floor: true, .. } => {
                    // ResetAltitude(0.25 + y); m_last_altitude the target, the normal up, no polygon
                    p.body.fall.m_alt = 0.25 + tg.pos[1];
                    p.alt = sim::play::Ground { pos: tg.pos, norm: [0.0, 1.0, 0.0], flags: 0, region: u32::MAX };
                    if p.body.fall.m_alt < b.pos[1] {
                        p.body.fall.m_alt = b.pos[1];
                    }
                }
                _ => {}
            }
            p.pos = b.pos;
            // the node keeps its rotation (SetPosition only): m_quat alone is slerped
            p.node_quat = Some(p.quat);
            p.quat = sim::body::Quat(b.quat);
            p.ps.quat = Some(p.quat);
        }
        let cx = self.setup.ctx();
        let st = self.setup.statics(&cx);
        if !dead {
            // PreTick's aim: m_228 (IncrementalUpdateRemoteSeal's m_7d / 128, saturated) as the pitch, AimWeapon, then
            // SetAimDirR((0, pitch, -sqrt(1 - pitch^2)), false)
            let pitch = (data[0x7d] as i8 as f32 * (1.0 / 128.0)).clamp(-1.0, 1.0);
            let c = (1.0 - pitch * pitch).sqrt();
            let item = p.body.item as u8;
            p.aim.aim_weapon(&mut self.vu0, &p.ps.parts, item)?;
            p.ai_aim_dir_r(&st, &mut self.vu0, [0.0, pitch, -c], false)?;
        }
        let mut col = sim::collide::Collide::new(world, assets);
        col.materials = Some(&self.setup.mats);
        let mut inp = Input::live([0x80; 4], vec![0; 16], 0.0, dt);
        inp.options = None;
        inp.ai = Some(([tg.throttle[0], tg.throttle[1], tg.throttle[2], 0.0], Some(data[0x7f] as i32), [0.0; 3], [0.0; 3]));
        let r = p.tick(&st, &mut col, &mut self.vu0, &inp);
        r.map_err(|e| e.to_string())
    }
}
