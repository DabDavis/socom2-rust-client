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
//! The Push Blend messages (`PushBlendAnimPacketHandler`) push their anims on the body ([`Remote::push_blend`]) -- among
//! them (lane n5) the victim's console's damage anims and death (kinds 15 / 14): the shooter's screen shows its own
//! hit only through them and the six health bytes (`func_005A5790` into the SEAL's health, which the landing reads;
//! UpdateHealth plays no anim for a remote SEAL). The fields the body keeps apart from the object -- the target and the
//! health -- are taken as they arrive ([`Remote::field`]); the round's restart is `RemoteRespawn` ([`Remote::respawn`]:
//! ReCreate, the spawn spore of [`spawn_matrix`]).
//!
//! What the body does not run here, and why (each refused by `sim::play` where a frame would need it): the remote
//! SEAL's shots (`m_224`'s FireCur: the projectile's), the controller word's dead bit (`SetHealth(0)`, `Slot90(8)`:
//! refused, no record sends it), the opacity, the body collision with the local SEALs (ComputeNextPosition's online
//! func_0054F7E0: no record brings the two SEALs near). PickVariant's weighted picks draw from `Player::rand`, a stream
//! of this body's own, unless the caller hands the console's traced stream (`Player::stream`: a record made with
//! PLAT_RAND_TRACE=2 PLAT_RAND_STATE=1, each draw re-seeded to the state before it and checked). The kit is made
//! from the type's weapons with zweapon.rdr's counts (the packed counts are 0 on the wire; a remote kit's ammunition
//! is never read by its movement).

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

/// T0's H-blank ticks a field of the port's virtual clock: `zVid_Swap`'s `frameTime = T0 count * timerScale` (T0 in
/// H-blank mode 0x83, `timerScale = 1 / HBLNK_RATE`) counts 263 a field there.
pub const HBLANK_TICKS_PER_FIELD: u32 = 263;
/// `HBLNK_RATE` (zVid + 0x78) as the port's T0 runs it (hw.c's H-blank clock, 15734 Hz).
pub const HBLANK_RATE: f32 = 15734.0;

/// The frame's dT as the receiving console's own clock makes it (zVid_Swap): the fields since the last swap in T0's
/// H-blank ticks, times `timerScale`. Exact wherever the swap's T0 read lands on the field's own count; the port's
/// virtual clock also advances 1 us per clock read (stubs.c's `vclock_read_ns`), so a frame whose reads (RT's, DME's,
/// the game's) push the swap's read past one more tick counts 264 -- not modelled (the reads are the whole
/// program's): the caller takes the record's dT there.
pub fn frame_time(fields: u32) -> f32 {
    (HBLANK_TICKS_PER_FIELD * fields) as f32 * (1.0 / HBLANK_RATE)
}

/// One remote SEAL: its body's constants and the body.
pub struct Remote {
    pub setup: Setup,
    pub player: Player,
    pub vu0: sim::body::Vu0,
    /// The SEAL's health (`m_ffc`, `m_1014`, the armour, `m_health`, `m_isAlive`): the type's HEALTH_PARAMS, then
    /// the six bytes the object sends (`func_005A5790` per location); the landing's HandleFallingDamage reads it.
    pub health: sim::damage::Health,
    /// The body's frames refused (the first refusal stops it).
    pub refused: Option<String>,
    /// (lane n5) CRemoteCtrl's target as IncrementalUpdateRemoteSeal leaves it field by field: `m_1fc` (x, y, z: fields
    /// 0-2) and `m_210` (the heading: field 3). RemoteRespawn puts the place there (the spawn's), not the object.
    pub net_pos: [f32; 3],
    pub net_quat: crate::quat::Quat,
    /// (lane n26) The SEAL as CreateRemoteSeal made it (its node tree, the type's model): posed by its parts where a
    /// walk meets the body (the camera's CheckDIShoot ray, `sim::aipose::char_node`).
    pub made: gamez::chars::Seal,
    /// (lane n29) Unmade by [`Remote::destroy`] (its client left): `m_id` `CEntity::invalidId`, no team, dead, state 8.
    pub destroyed: bool,
    /// (lane n36) `m_fc4`: the killer HandleKiller last credited (the constructor's 255).
    pub fc4: u32,
    /// (lane n36) A kill HandleKiller credited on this console since the caller last took it: the killer's id (field 24's
    /// `func_00547AA0(body, m_76, 0)`). The killer's stats are the caller's (`CSealStats::Kill` counts on the killer's
    /// own console only: StatCounts, `seal == ftsGetPlayer()` online).
    pub credited: Option<u32>,
    /// (lane n37) The frame parked after the body's PreTick ([`Remote::frame_pre`]): the input and PreTick's half, for
    /// [`Remote::frame_rest`] -- the scheduler runs every entity's PreTick (1.0) before the scripts (3.0) and the Ticks
    /// (4.6), and a remote's first PreTick draws (ckl1's joiner, frame 0: SEAL 3's three PickVariants before the walk's
    /// firey_flames WAIT)
    pub parked: Option<(Input, Result<Box<sim::play::PreMid>, sim::play::Frame>)>,
    /// (lane n37) `m_220` (the shot counter as last received: field 32, the object's `m_8b`) and `m_224` (the shots told
    /// and not yet played: IncrementalUpdateRemoteSeal adds the counter's change, kept within 1..10; ReCreate's 0).
    pub m220: i32,
    pub m224: i32,
    /// (lane n37) The shots CRemoteCtrl::PreTick played since the caller last took them (one a PreTick): FireCur's
    /// inputs, the caller's to fire (the projectile, its effects, the fire anim).
    pub shots: Vec<Shot>,
}

/// (lane n37) A remote SEAL's shot as CRemoteCtrl::PreTick hands it to `CZKit::FireCur(fp, aim, &m_velW)`: GetFP's place
/// (`m_curr_firepos + m_posW`), the aim (the node's forward row by the net pitch), the body's m_velW, the kit's
/// current item and its class, and the kit's m_tracercount as Fire leaves it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    pub from: [f32; 3],
    pub dir: [f32; 3],
    pub vel: [f32; 3],
    pub item: u8,
    pub id_type: u8,
    pub tracer: i32,
}

/// (lane n29) `CEntity::invalidId`: the id a destroyed SEAL keeps (the records' 4294967295).
pub const INVALID_ID: u32 = u32::MAX;

/// The six health bytes' locations (IncrementalUpdateRemoteSeal: `m_82` head 0, `m_83` body 3, `m_84` 5, `m_85` 4,
/// `m_86` 2, `m_87` 1).
const HEALTH_LOCS: [usize; 6] = [0, 3, 5, 4, 2, 1];

impl Remote {
    /// `CreateRemoteSeal(index, ...)` on the object as it first stands: the type `netchar<index>` a copy of the
    /// object's character type with its packed weapons (flags 17 and 28 clear), made at the target (Slot3C's
    /// TeleportTo after the first IncrementalUpdateRemoteSeal), the first update's fields applied.
    pub fn make(files: &mut gamez::files::Files, ovl: &overlay::Overlays, assets: &mut gamez::world::Assets, world: &gamez::world::World, db: &str, index: u16, data: &[u8]) -> R<Remote> {
        let tg = Target::of(data);
        let mut r = Self::made_at(files, ovl, assets, world, db, index, data, tg.pos, tg.quat)?;
        r.field(-1, data)?;
        r.update(data)?;
        Ok(r)
    }

    /// The SEAL `CZSealBody::Create` makes under a `CRemoteCtrl` for the object's type and kit, put at `place` turned by
    /// `quat` (TeleportTo), its health the type's, no field taken up.
    #[allow(clippy::too_many_arguments)]
    fn made_at(files: &mut gamez::files::Files, ovl: &overlay::Overlays, assets: &mut gamez::world::Assets, world: &gamez::world::World, db: &str, index: u16, data: &[u8], place: [f32; 3], quat: crate::quat::Quat) -> R<Remote> {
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
        let c = sim::play::Created { parts, place, quat, aim_pitch: None, kit, aim_on: true, first_frame };
        let cx = setup.ctx();
        let st = setup.statics(&cx);
        let mut player = Player::created(&st, c)?;
        drop(st);
        drop(cx);
        // CRemoteCtrl is not an AI's (IsAi false: SmoothXZThrottles smooths, CanInterrupt takes every anim)
        player.body.ai = sim::machine::AiCtl(false);
        player.remote = true;
        let vu0 = sim::body::Vu0::new(&ovl.ftscore).ok_or("the VU0 microcode")?;
        let p = cast.chars.types[ty].health;
        let health = sim::damage::Health { ffc: p[0], armor: p[1], max: p[2], health: 1.0, alive: true };
        Ok(Remote { setup, player, vu0, health, refused: None, net_pos: place, net_quat: quat, made, destroyed: false, fc4: 255, credited: None, parked: None, m220: 0, m224: 0, shots: vec![] })
    }

    /// (lane n5) `IncrementalUpdateRemoteSeal(field)` for the fields the body keeps apart from the object (`field` -1:
    /// every one): the target's x, y, z and heading (`MakeYRot(m_64 * 2pi / 65536)`), the six health bytes through
    /// `func_005A5790` (health index k by field 17 + k). The plain copies (the throttles, the states, the aim's pitch)
    /// are taken off the object every frame ([`Remote::update`]): nothing but the fields writes them.
    pub fn field(&mut self, field: i32, data: &[u8]) -> R<()> {
        let tg = Target::of(data);
        for k in 0..3 {
            if field == k as i32 || field == -1 {
                self.net_pos[k] = tg.pos[k];
            }
        }
        if field == 3 || field == -1 {
            self.net_quat = tg.quat;
        }
        for (k, &loc) in HEALTH_LOCS.iter().enumerate() {
            if field == 17 + k as i32 || field == -1 {
                self.health_at(loc, data[0x82 + k]);
            }
        }
        // (lane n36) field 24, the last killer (`m_76`): func_00547AA0 -> HandleKiller(killer, false), once per killer
        // (`m_fc4`) and never for 255 -- the credit handed to the caller; the victim's own Death is not counted here
        // (StatCounts: a remote SEAL is not this console's player). func_00547860 (the victim struck down): not written.
        if field == 24 || field == -1 {
            let killer = u16::from_le_bytes([data[0x76], data[0x77]]) as u32;
            if killer != 255 && killer != self.fc4 {
                self.fc4 = killer;
                self.credited = Some(killer);
            }
        }
        // (lane n37) field 32, the shot counter (`m_8b`): the shots not yet played moved by its change, within 1..10
        if field == 32 || field == -1 {
            let c = data[0x8b] as i32;
            if self.m220 != c {
                self.m224 += c - self.m220;
                if self.m224 > 10 {
                    self.m224 = 10;
                } else if self.m224 <= 0 {
                    self.m224 = 1;
                }
                self.m220 = c;
            }
        }
        // SetHealth's OnDeath: m_isAlive cleared
        self.player.body.alive = self.health.alive;
        // field 30, the controller's word (`Slot70(m_10)`): its dead bit (NetCtrlFlags::m_dead, bit 30) on a SEAL with
        // health -- SetHealth(0, DEATH_NONE), Slot90(8), the session master's SyncActionsMP. No record sends the word
        // (the deaths ride the health bytes and the victim's Push Blends): refused until one does.
        if (field == 30 || field == -1) && u32::from_le_bytes(data[0x10..0x14].try_into().unwrap()) & (1 << 30) != 0 && self.health.health > 0.0 {
            return Err("the controller word's dead bit (SetHealth(0, 0), Slot90(8), SyncActionsMP): not written".into());
        }
        Ok(())
    }

    /// `func_005A5790(body, byte / 255, loc)`: m_ffc[loc] = m_1014[loc] * f when it changes (floored at 0), then
    /// UpdateHealth(loc, the head's DEATH_HEADSHOT, the body's DEATH_BULLET, else DEATH_NONE) -- which plays no anim
    /// for a remote SEAL (the victim's console sends its flinch and death as Push Blends).
    fn health_at(&mut self, loc: usize, byte: u8) {
        let f = byte as u32 as f32 * (1.0 / 255.0);
        let h = &mut self.health;
        let v = h.max[loc] * f;
        if v != h.ffc[loc] {
            h.ffc[loc] = if v < 0.0 { 0.0 } else { v };
            let ty = match loc {
                3 => sim::damage::DeathType::Bullet,
                0 => sim::damage::DeathType::Headshot,
                _ => sim::damage::DeathType::None,
            };
            sim::damage::update_health(h, loc, ty);
        }
    }

    /// (lane n5) `CZSealBody::RemoteRespawn(false)` (seal_create.cpp, OVL2 0x598B90) at the round's restart (st_mpexit's
    /// major states 5 / 3) for a remote SEAL of no vehicle: `ReCreate` -- the SEAL made over as CreateRemoteSeal made it
    /// (its type, kit, controller; the health the type's) --, then `func_002B8100`'s spawn ([`spawn_matrix`]) as the
    /// place: `TeleportTo(mat)` and `m_1fc` that point; `m_210` (the heading) kept. The stats, the unit's Revive, the
    /// alive valve, the team valves are not the body's. Refused: the spectator's arm (func_002C2FD0's SetHealth(0, 6)) is
    /// not tested here.
    #[allow(clippy::too_many_arguments)]
    pub fn respawn(&mut self, files: &mut gamez::files::Files, ovl: &overlay::Overlays, assets: &mut gamez::world::Assets, world: &gamez::world::World, db: &str, index: u16, data: &[u8], m: &[f32; 16]) -> R<()> {
        let (pos, quat) = sim::play::teleport_place(m);
        let mut r = Self::made_at(files, ovl, assets, world, db, index, data, pos, quat.0)?;
        r.player.teleport_to(m);
        r.net_pos = pos;
        r.net_quat = self.net_quat;
        // (lane n6) ReCreate is `~CZSealBody()` then `new (seal) CZSealBody(...)` on the same memory: what the
        // constructor (seal.cpp 0x553EA0) never writes stays as the dead body left it. Among those the quadrant hold's
        // words m_f60..m_f6c (Tick_0's hold runs while m_f68 is not -99): the old body's (-99 once a hold or SealAnim
        // ran), not a fresh heap's 0 -- with 0 the first frame's hold (quadrant -1) zeroed the anim's x and z (the kill
        // record's first frames after the restart, host 14884 and joiner 14885: velW (2.109, -0.162, -3.245) there)
        let old = &self.player.body;
        let b = &mut r.player.body;
        (b.f60, b.f64, b.f68, b.f6c) = (old.f60, old.f64, old.f68, old.f6c);
        r.player.rand = self.player.rand;
        r.player.stream = self.player.stream.take();
        *self = r;
        Ok(())
    }

    /// `IncrementalUpdateRemoteSeal`'s plain copies from the object as it stands (each a straight copy, or
    /// SetWeaponState, which does nothing for the state it is in): `m_desiredState`, `m_desiredStance`, the weapon state.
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

    /// `PushBlendAnimPacketHandler` (fts_remote.cpp, OVL1 0x2BBA80) on this SEAL, in play (the caller's major state
    /// 3): `func_005880E0(body, anim, slot, on > 0, time)` by the kind (the time's low byte) -- 0 the anim pushed
    /// (func_00588BC0: `sim::machine::Body::push`); 2 the ladder's jump off (anim 8 in state 6, m_1360 0.1,
    /// m_135c 0.4, m_1364 the jump's speed, bits 9 / 10, m_1350 = m_velW); 3 the jump (func_0057E050: anim 9 in
    /// the state, bits 9 / 10, m_1350 = m_velW); 4 the dive (func_0057E540: `Body::dive`). The network tell
    /// (func_00588B40) is for a SEAL this console plays: none here. (lane n5) 15 the damage anim the victim's console
    /// played (func_005A2390: `sim::machine::Body::damage_push`), 14 its death (func_005A2490: `Body::die`) -- the
    /// shooter's own hit shows on its screen only through these and the health bytes (UpdateHealth plays no anim for a
    /// remote SEAL). Refused: 1 (JumpPush), 5 / 6 (the climb, func_005B1C80), 7 (the pops), 8-13, 16-21.
    ///
    /// `stream`: the console's rand() as the record traces it for the handler (its draws: `w0`, no SEAL ticking), the
    /// push's picks drawn from it; None draws from the body's own [`Player::rand`].
    pub fn push_blend(&mut self, m: &net::app::PushBlend, stream: Option<std::rc::Rc<std::cell::RefCell<sim::machine::Stream>>>) -> R<()> {
        let kind = m.m_4 as u8;
        let cx = self.setup.ctx();
        let p = &mut self.player;
        let mut d = sim::machine::Draws::from_stream(p.rand);
        d.stream = stream;
        *cx.draws.borrow_mut() = Some(d);
        let r = Self::push_kind(&cx, p, m, kind);
        if let Some(l) = cx.draws.borrow_mut().take().and_then(|d| d.live) {
            p.rand = l;
        }
        r
    }

    fn push_kind(cx: &sim::machine::Ctx, p: &mut Player, m: &net::app::PushBlend, kind: u8) -> R<()> {
        let vel_w = p.vel_w;
        let b = &mut p.body;
        match kind {
            0 => {
                b.push(&cx, m.m_2 as i16 as i32, m.m_6 as i32, m.m_7 > 0)?;
            }
            2 => {
                b.push(&cx, 8, 6, false)?;
                b.fall.m_1360 = 0.1;
                b.fall.m_135c = 0.4;
                b.fall.m_1364 = b.fall.jump_factor * (-0.4 * b.fall.gravity);
                b.fall.bit9 = true;
                b.fall.bit10 = false;
                b.fall.m_1350 = vel_w;
            }
            3 => {
                let st = b.stack.state;
                b.push(&cx, 9, st, false)?;
                b.fall.bit9 = true;
                b.fall.bit10 = false;
                b.fall.m_1350 = vel_w;
            }
            4 => {
                let root_y = p.ps.parts.id("skel_root").and_then(|i| p.ps.parts.part(i)).map(|x| x.pos[1]).ok_or("the dive's m_fac: no posed root")?;
                let b = &mut p.body;
                b.fall.vel_w = vel_w;
                b.dive(&cx, root_y)?;
            }
            14 => {
                p.body.die(cx, m.m_2 as i16 as i32)?;
            }
            15 => {
                p.body.damage_push(cx, m.m_2 as i16 as i32)?;
            }
            _ => return Err(format!("Push Blend kind {kind} (func_005880E0's JumpPush / climb / pop arms): not written")),
        }
        Ok(())
    }

    /// (lane n29) `CZSealBody::Destroy(seal)` (seal_create.cpp:44, OVL2 0x5998B0) as `RemoteSealDeletionCallback` calls
    /// it when the SEAL's object is freed (its client left: NetClientLeaves): `SetHealth(0, DEATH_NONE)` -- the health 0
    /// and, alive till now, OnDeath's `m_isAlive` cleared -- `SetTeamMask(0)`, `m_id = CEntity::invalidId`,
    /// `BodySetState(8)` (CRemoteCtrl has no OnStateChange of its own: the state stored). The body is not ticked again
    /// (its object is gone: no CRemoteCtrl::PreTick): its place, quaternion, m_velW and top blend stay as its last tick
    /// left them -- the records' `[sim] S 4294967295 ... st 8` lines, frozen to the record's end (ctc4/1 3638-3872), its
    /// `[sn] E` line `2 1 1 0 0`: a target still (in the census and the target lists), dead, team 0.
    /// NOT here, the world's: the node's name dropped, the projectiles cleared, SealDeleteCleanup, m_time_of_death,
    /// OnDeath's other work (the kit, the sounds, SetOccupied), `theMission.RefreshTeamValves()`, its unit told (a
    /// remote SEAL joins none: CreateRemoteSeal's SetJoinedUnit(false)).
    pub fn destroy(&mut self) {
        if self.destroyed {
            return;
        }
        sim::damage::set_health(&mut self.health, 0.0);
        self.player.body.alive = self.health.alive;
        self.player.body.stack.state = 8;
        self.destroyed = true;
    }

    /// The SEAL's id: its object's index (the records' S lines), [`INVALID_ID`] once destroyed.
    pub fn id(&self, index: u16) -> u32 {
        if self.destroyed { INVALID_ID } else { index as u32 }
    }

    /// One frame of the receiving game: the object's fields, CRemoteCtrl::PreTick's ease (`ease`: the factor of
    /// the frame's net time, [`remote::Ease`]), then the body's tick.
    pub fn frame(&mut self, world: &gamez::world::World, assets: &gamez::world::Assets, data: &[u8], ease: f32, dt: f32) -> R<sim::play::Frame> {
        self.frame_pre(world, assets, data, ease, dt)?;
        self.frame_rest(world, assets)
    }

    /// (lane n37) [`Remote::frame`] up to the end of the body's PreTick (the object's fields, CRemoteCtrl::PreTick's ease
    /// and aim, the body's PreTick): parked for [`Remote::frame_rest`]. PreTick's draws are kept on `player.rand` (the
    /// Tick half runs on a new context, as the local player's `resume_pre`).
    pub fn frame_pre(&mut self, world: &gamez::world::World, assets: &gamez::world::Assets, data: &[u8], ease: f32, dt: f32) -> R<()> {
        self.parked = None;
        self.update(data)?;
        let mut tg = Target::of(data);
        tg.pos = self.net_pos;
        tg.quat = self.net_quat;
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
            // (lane n37) the shots told: one played a PreTick -- FireCur from GetFP (m_curr_firept's place: the last
            // UpdateAimParams' offset at m_posW as this PreTick left it) along the node's forward row (its turn as the
            // last tick left it: SetPosition moved only the place) scaled by the pitch's cosine, y the pitch
            if self.m224 > 0 {
                self.m224 -= 1;
                if !p.aim.firept {
                    return Err("a remote shot with no m_curr_firept (GetFirepointPos(\"firepoint\")): not written".into());
                }
                let m = match p.node_m {
                    Some(m) => m,
                    None => {
                        let mut m = gamez::chars::IDENTITY;
                        gamez::chars::quat_to_matrix(&p.node_quat.unwrap_or(p.quat).0, &mut m);
                        m
                    }
                };
                let dir = [-m[8] * c, pitch, -m[10] * c];
                let from = [p.aim.firepos[0] + p.pos[0], p.aim.firepos[1] + p.pos[1], p.aim.firepos[2] + p.pos[2]];
                let k = &mut p.body.kit;
                let w = usize::try_from(k.selected).ok().and_then(|i| k.weapons.get(i).copied().flatten()).ok_or("a remote shot with no current item")?;
                // CZKit::Fire's tracer count: an unsilenced automatic
                if matches!(w.id_type, 31 | 51 | 91 | 141 | 205) && !matches!(w.id, 67 | 33 | 105 | 62 | 16 | 255) {
                    k.tracer_count += 1;
                }
                self.shots.push(Shot { from, dir, vel: p.vel_w, item: w.id, id_type: w.id_type, tracer: k.tracer_count });
            }
        }
        let mut col = sim::collide::Collide::new(world, assets);
        col.materials = Some(&self.setup.mats);
        let mut inp = Input::live([0x80; 4], vec![0; 16], 0.0, dt);
        inp.options = None;
        inp.ai = Some(([tg.throttle[0], tg.throttle[1], tg.throttle[2], 0.0], Some(data[0x7f] as i32), [0.0; 3], [0.0; 3]));
        p.body.fall_health = Some(self.health);
        let r = p.tick_first_pre(&st, &mut col, &mut self.vu0, &inp);
        if let Some(d) = st.cx.draws.borrow_mut().take() {
            match d.live {
                Some(l) => p.rand = l,
                None => {
                    for _ in 0..d.taken {
                        p.rand.rand();
                    }
                }
            }
        }
        let half = match r {
            Ok(sim::play::PreHalf::Pre(pm)) => Ok(pm),
            Ok(sim::play::PreHalf::Done(o)) => Err(o),
            Err(e) => {
                if let Some(h) = p.body.fall_health.take() {
                    self.health = h;
                }
                return Err(e.to_string());
            }
        };
        self.parked = Some((inp, half));
        Ok(())
    }

    /// (lane n37) The rest of the frame [`Remote::frame_pre`] parked: the body's Tick, CollidePlayers (its online
    /// targets as `player.online` holds them now) and the post ticks.
    pub fn frame_rest(&mut self, world: &gamez::world::World, assets: &gamez::world::Assets) -> R<sim::play::Frame> {
        let (inp, half) = self.parked.take().ok_or("the remote SEAL's Tick with no PreTick parked")?;
        let cx = self.setup.ctx();
        let st = self.setup.statics(&cx);
        let mut col = sim::collide::Collide::new(world, assets);
        col.materials = Some(&self.setup.mats);
        let p = &mut self.player;
        let r = match half {
            Err(o) => Ok(o),
            Ok(pm) => match p.tick_first_rest(&st, &mut col, &mut self.vu0, &inp, *pm) {
                Ok(sim::play::Half::Done(o)) => Ok(o),
                Ok(sim::play::Half::Mid(m)) => p.tick_second(&st, &mut col, &mut self.vu0, &inp, *m),
                Err(e) => Err(e),
            },
        };
        if let Some(h) = p.body.fall_health.take() {
            self.health = h;
        }
        r.map_err(|e| e.to_string())
    }
}

/// (lane n5) `func_002C30B0(seal)` (OVL1 0x2C30B0, not in the decomp's source: read from its MIPS) for a SEAL another
/// console plays: its client's persona team word (`0x4414C4 + 8 * m_ClientIndex`) equal to the opposing side's
/// mask -- `0x80000100` (teams 8 and 31: the terrorists), or `0x40000001` while the side byte at 0x4412D8 is set (not
/// kept here: the caller's `swapped`). The persona's team is taken as the SEAL object's `m_c` (field 29, the team mask
/// SetTeamMask takes): the same word the owner sets.
pub fn opposing_side(team: u32, swapped: bool) -> bool {
    team == if swapped { 0x4000_0001 } else { 0x8000_0100 }
}

/// (lane n5) `func_002B8100(body, &pos, &mat, kind)` (fts_remote.cpp, OVL1 0x2B8100) outside a respawning game and
/// for no spectator: the spore of the kind at the client's index (`GetSporeLocation(kind, m_ClientIndex)`), lifted a
/// unit, the matrix's rows the side (`up x facing` through VU0's outer product and sceVu0Normalize), up, the facing and
/// the point. None: no such spore (the game leaves the matrix and the point as they were). The respawning game's
/// arms (a random spore of the client's 24th share, or the one farthest from the enemy) are the caller's to refuse.
pub fn spawn_matrix(maps: &sim::aimap::AiMaps, kind: u32, client: u32) -> Option<[f32; 16]> {
    let (mut pos, dir) = maps.spore_location(kind, client)?;
    pos[1] += 1.0;
    let up = [0.0f32, 1.0, 0.0];
    // sceVu0OuterProduct(r, up, dir) (w 1 both: the result's w unused), then sceVu0Normalize
    let c = [up[1] * dir[2] - dir[1] * up[2], up[2] * dir[0] - dir[2] * up[0], up[0] * dir[1] - dir[0] * up[1]];
    let mut x = c[0] * c[0];
    x += c[1] * c[1];
    x += c[2] * c[2];
    let q = 1.0 / (0.0 + x.sqrt());
    let side = [c[0] * q, c[1] * q, c[2] * q];
    Some([side[0], side[1], side[2], 0.0, up[0], up[1], up[2], 0.0, dir[0], dir[1], dir[2], 0.0, pos[0], pos[1], pos[2], 1.0])
}
