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

/// (lane n50) What a hit asks of an AI body as it lands (`Combat::land`'s `bodies`, the viewer's: the followers' and the
/// posed bodies' machines), by the SEAL's name, in the hit's place -- each answered with the mission's stream for its draws.
pub enum BodyEv<'a> {
    /// FindRandomDeathAnim's stance (func_0057DBB0) of a living body: `BodyAns::Stance`, or `BodyAns::None` where the body is
    /// not modelled (the stand-in stand)
    Stance(Vec<u8>),
    /// the same for a dead body (OnWeaponHit's dead arm: the blends from the top, the first of stand, crouch, prone)
    DeadStance(Vec<u8>),
    /// m_posW (PlayAt's PlaySound3D point): `BodyAns::Pos`, or `None`
    Pos(Vec<u8>),
    /// UpdateHealth's living arm: FindRandomDamageAnim(where) and WeaponHitAnim's push -- `BodyAns::Anim`
    Flinch(Vec<u8>, usize, &'a damage::DeathAnims),
    /// WeaponHitAnim(anim, stateDead)'s push (func_005A2490)
    Die(Vec<u8>, i32),
    /// (lane n50) WeaponHitAnim's corpse arm past its pick (`sim::machine::Body::corpse_twitch`): the twitch's re-pick and
    /// push on a dead body -- the death tables, a teammate's, the dead stance the first pick took. `BodyAns::None` where
    /// the body is not a driven one
    Twitch(Vec<u8>, &'a damage::DeathAnims, bool, usize),
}

#[derive(Debug)]
pub enum BodyAns {
    None,
    Stance(usize),
    Pos([f32; 3]),
    Anim(Option<i32>),
}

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
/// (lane n37) One active `CFlyout` (zwep_flyout.cpp): its node's place, the end it flies to (`m_vel`), its speed (`m_20`),
/// the way flown (`m_24`), `m_maxdist`, `m_done`, and its node's name.
struct Flyout {
    pos: [f32; 3],
    end: [f32; 3],
    speed: f32,
    flown: f32,
    max: f32,
    done: bool,
    node: Vec<u8>,
    rot: [[f32; 3]; 3],
    /// (lane n50) its place in the machine's pool (CFlyout's node is the pool's: `Combat::flyout_free`)
    slot: usize,
}

struct Queued {
    round: sim::round::Round,
    item: u8,
    id_type: u8,
    k: WeaponK,
    shooter: u32,
    owner: Option<usize>,
    /// (lane n37) `m_tracer_count` (CZKit::Fire's copy of the kit's m_tracercount; 0 for a round the kit did not count)
    tracer: i32,
    /// (lane n37) a LAN round's remote SEAL's round (CRemoteCtrl::PreTick's FireCur): its hits are its own console's
    /// (the Hit message), so its impacts here damage nothing -- the noise, the marks, the hit anims and the tracer only
    net: bool,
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
    /// (lane n50) the world children whose SEAL wears the MP satchel (CZKit::PostSetupItems' EnableMPBombGear(true): the
    /// `Satchel` aux node active, its own DI polygons -- material 30, penetration 0.85 -- in every ray's way), the caller's
    /// (`follow::CollideState::satchel`, taken at each SEAL's first frame)
    pub satchels: std::collections::HashSet<usize>,
    /// (lane ai20) the victims a round has hit (by free-walk index): an AI's OnWeaponHit multiplies its m_dicipline
    pub hit: std::collections::BTreeSet<usize>,
    /// (lane n50) each AI's own target (CAiTarget's entity id, 0 none) as the frame's AIs left it -- the caller's, set
    /// before `land`: CSealCtrlAi::OnWeaponHit noises the shooter's place unless the shooter is it
    pub own_targets: std::collections::HashMap<usize, u32>,
    /// (lane n50) CSealCtrlAi::OnWeaponHit's m_40c: the frame (`Play::ticks`) each AI was last hit -- nothing done twice
    /// in a frame
    owh_frame: std::collections::HashMap<usize, u64>,
    /// (lane n50) CSealCtrlAi::OnWeaponHit's enemy arm, taken by the caller after `land` (it needs the target lists and
    /// the shooter's posed body): (the victim's census, the shooter's entity id, its census) in the hits' order
    pub owh_enemy: Vec<(usize, u32, Option<usize>)>,
    /// (lane n50) m_40c: theMission's clock at each AI's last OnWeaponHit (func_00572190's busy test)
    pub owh_clock: std::collections::HashMap<usize, f32>,
    weapons: std::collections::HashMap<u8, Option<WeaponK>>,
    wr: Option<gamez::rdr::Value>,
    /// (lane n37) ZWEAPON read as the game lists it (the TargetMods' screen shake)
    equip: Option<ui::equip::Weapons>,
    /// (lane n37) decals.rdr as the mark list reads it: the DECAL_SETS' names (OpenDecals' sets, by SETNAME) and the
    /// BLOOD_DECALS entries with a TEXTURENAME (ReadBloodDecals' list) -- AddNewMark's draws. `None`: no decals.rdr.
    marks: Option<(Vec<Vec<u8>>, usize)>,
    /// (lane n37) CZWeapon::m_flyout_machine's active flyouts ([`Flyout`]) and how many were acquired (their nodes' names:
    /// a ring of the machine's 100), the tracer models there (`tracer_ally`, `tracer_enemy`: HookupReset's GetModel) and
    /// `data_003E1570`, the speed SetModelOrientation hands AcquireFlyout.
    flyouts: Vec<Flyout>,
    flyouts_made: usize,
    /// (lane n50) CFlyoutMachine::m_free: the pool's free flyouts (Init pushes 0..100; AcquireFlyout takes the BACK,
    /// ReleaseFlyout pushes back): a flyout's node is its slot's, reused LIFO -- a particle source an earlier flyout's
    /// anim left on that node follows the new flyout (cb-die-1 1625). `None` until the first acquire
    flyout_free: Option<Vec<usize>>,
    /// (lane n50) each AI SEAL's kit's `m_tracercount` (seal_kit.cpp: zero at the kit's making, one more at each Fire of a
    /// tracer kind -- [`tracer_kind`] -- and handed to every round it fires, `p->m_tracer_count`), by its free-walk index
    ai_tracers: std::collections::HashMap<usize, i32>,
    tracer_models: (bool, bool),
    flyout_speed: f32,
    /// (lane n37) the app camera's shake (`sim::shake`): begun by the player's fire, ticked at the camera's place
    /// ([`Combat::camera_tick`])
    pub shake: sim::shake::Shake,
    /// (lane n37) theNetwork's m_bNetwork as the marks read it (func_005ACA10): set once a LAN round is seen
    online: bool,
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
    /// (lane n50) data_00650018: CSealCtrlAi::OnDeath's dying-burst chance for a SEAL at alert band 2 or more (None:
    /// not read -- the death's Chance refused)
    death_chance: Option<f32>,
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
    /// (lane n50) the AIs whose CSealCtrlAi::OnDeath ran this frame, in order: its last call, CleanupDiPool (the dying
    /// SEAL's requests released, every target's request at it dropped), is the target lists' -- taken by the caller
    /// (`tlist::Live::cleanup_di_pool`)
    pub di_cleanups: Vec<usize>,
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
            satchels: Default::default(),
            hit: Default::default(),
            own_targets: Default::default(),
            owh_frame: Default::default(),
            owh_enemy: Vec::new(),
            owh_clock: Default::default(),
            weapons: Default::default(),
            equip: wr.as_ref().map(ui::equip::Weapons::read),
            marks: gamez::chars::read_rdr(files, b"decals.rdr").map(|d| {
                use gamez::rdr;
                let mut sets = vec![];
                if let Some(l) = rdr::findtag(&d, b"DECAL_SETS").and_then(|f| f.value()) {
                    for set in l.items() {
                        // (ReadDecalEntry: the set's name its SETNAME entry's; a set without one stays unnamed: "")
                        let name = set.items().iter().find_map(|e| rdr::find_string(e, b"SETNAME").flatten()).map_or(vec![], <[u8]>::to_vec);
                        sets.push(name);
                    }
                }
                let blood = rdr::findtag(&d, b"BLOOD_DECALS")
                    .and_then(|f| f.value())
                    .map_or(0, |l| l.items().iter().filter(|e| rdr::find_string(e, b"TEXTURENAME").flatten().is_some()).count());
                (sets, blood)
            }),
            // (StopShake ran before the mission's first frame -- CAppCamera's constructor, CHUD's ReInit: its angles are
            // the screen offsets', not modelled)
            shake: sim::shake::Shake::stopped([90.0, 0.0]),
            online: false,
            flyouts: vec![],
            flyouts_made: 0,
            flyout_free: None,
            ai_tracers: std::collections::HashMap::new(),
            tracer_models: (false, false),
            flyout_speed: ovl.ftscore.at(0x3E1570, 4).map_or(0.0, |b| f32::from_le_bytes(b.try_into().unwrap())),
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
            death_chance: ovl.zsealetc.at(0x0065_0018, 4).map(|b| f32::from_le_bytes(b.try_into().unwrap())),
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
            di_cleanups: vec![],
            remote: None,
            remote_last: None,
            net_killer: None,
        }
    }

    pub(crate) fn refuse(&mut self, why: &str) {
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
        self.fire(p, mz, acc);
    }

    /// (lane n50) The rounds' registration alone (`cast`: the PreTick's, against the bodies as they stand): the
    /// player's shots wait for its PrePostTick (`fire`).
    pub fn cast_only(&mut self, p: &mut crate::play::Play, world: &gamez::world::World, assets: &gamez::world::Assets) {
        self.cast(p, world, assets);
    }

    /// (lane n50) The player's shots this frame: CZSealBody::PrePostTick's m_kit.Tick (HandleFireWeapon: the
    /// projectiles, PerturbAimVector's draws, the shake, the fire anim) -- after every body's Tick (TickAll: each AI's
    /// ScanTick draw comes first; cb-shoot-3 1588, SEAL 9's ScanTick Rfloat before the player's two PerturbAim draws).
    pub fn fire(&mut self, p: &mut crate::play::Play, mz: &mut client::mzanim::Mission, acc: Option<sim::accuracy::AccIn>) {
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
        let per = w.projectiles.max(1) as u32;
        let tc = kit.tracer_count;
        for shot_i in 0..n * per {
            // (lane n37) the shot's m_tracercount as its Fire left it: the frame's later shots counted after it
            let tracer = tc - (n - 1 - shot_i / per) as i32;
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
                Ok(round) => self.pending.push(Queued { round, item: w.id, id_type: w.id_type, k, shooter: 2, owner: self.player, tracer, net: false }),
                Err(e) => self.refuse(e),
            }
        }
        // (lane n37) CZKit::Fire, the player's primary or secondary (not item 11): its TargetMods for GetStance(true)
        // (past 2 the standing mods) begin the app camera's shake when both rates are set -- after the projectiles'
        // PerturbAimVector draws (ckl1 1123: 844179b twice, then BeginShake's 8140ac3 / 8140b3f), once a shot
        if (ui::equip::is_primary(w.id) || ui::equip::is_secondary(w.id)) && w.id != 11 {
            let st = usize::try_from(p.kit_stance).ok().filter(|s| *s <= 2).unwrap_or(0);
            match self.equip.as_ref().and_then(|e| e.get(w.id)) {
                Some(we) => {
                    let m = we.target_mods[st].shake;
                    if m[3] != 0.0 && m[7] != 0.0 {
                        for _ in 0..n {
                            self.shake.begin(m, &mut || mz.draw());
                        }
                    }
                }
                None => self.refuse("the shot's weapon not in ZWEAPON's list: the camera's shake not begun"),
            }
        }
        // (lane n37) the shot's fire anim (CZKit::Fire after the projectile, gated by m_allowFireAnimations: on), on the
        // firepoint's node (the body's turn at the fire position) -- the remote's are lanremote's
        if let Some(we) = self.equip.as_ref().and_then(|e| e.get(w.id)) {
            // GetFirepointNode(0)'s world matrix -- the weapon's gear node: the body's turn on the part's, at the part's
            // place; the point argument m_curr_firept's m_matrix[3], the firepoint's LOCAL translation, which the anims
            // turn through that node (flash_fire_hider's translate: the muzzle; shell_eject starts at the node itself)
            let q = p.player.quat.mul(&sim::body::Quat(aim.fire_rot)).normalize().0;
            let mut fm = gamez::chars::IDENTITY;
            gamez::chars::quat_to_matrix(&q, &mut fm);
            fm[12] = aim.fire_node[0] + m[12];
            fm[13] = aim.fire_node[1] + m[13];
            fm[14] = aim.fire_node[2] + m[14];
            for _ in 0..n {
                mz.fire_anim(self.player.unwrap_or(0), &we.fire_anim, p.player.zoom.state > 0, fm, Some(aim.fire_local), p.player.vel_w);
            }
        }
    }

    /// (lane n37) The world's tracer models (HookupReset's GetModel of `tracer_ally` / `tracer_enemy`): which anim a
    /// flyout runs ([`Combat::acquire_flyout`]).
    pub fn set_tracer_models(&mut self, ally: bool, enemy: bool) {
        self.tracer_models = (ally, enemy);
    }

    /// (lane n37) `CFlyoutMachine::AcquireFlyout(start, end, 0, weapon, data_003E1570, &scale, &box)` from a tracer round's
    /// SetModelOrientation (the machine's 100 taken as never all active): under 70 units nothing; else with
    /// `m_tracer_anims` (on) the anim of the registered tracer model (SetTracerModel: the ally's or the enemy's;
    /// `tracer_enemy_anim` when the registered model IS the enemy's -- two absent models compare equal too) activated
    /// on the flyout's node (`ActivateArg(1, 3, node)`: queued for the next walk), then its place `1 + rand() % 990`
    /// tenths along the line, the node turned along it (the stretch matrix's 7.5 scale) at that place.
    fn acquire_flyout(&mut self, start: [f32; 3], end: [f32; 3], k: &WeaponK, ally: bool, mz: &mut client::mzanim::Mission) {
        let d = [end[0] - start[0], end[1] - start[1], end[2] - start[2]];
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if len < 70.0 {
            return;
        }
        let (a, e) = self.tracer_models;
        let enemy_anim = !ally || (!a && !e);
        // (lane n50) the pool's top free flyout (none free: nothing). Control N50_FLYOUT_RING=1 (a ring of names, WIP 53)
        let slot = if std::env::var_os("N50_FLYOUT_RING").is_some() {
            self.flyouts_made % 100
        } else {
            match self.flyout_free.get_or_insert_with(|| (0..100).collect()).pop() {
                Some(s) => s,
                None => return,
            }
        };
        let name = format!("#flyout{slot}").into_bytes();
        self.flyouts_made += 1;
        let dir = if len != 0.0 { d.map(|x| x / len) } else { d };
        let rot = sim::mrun::to_matrix(sim::pose::align([1.0, 0.0, 0.0], dir));
        let node = mz.host_node(&name, flyout_matrix(&rot, start));
        mz.queue_anim(if enemy_anim { "tracer_enemy_anim" } else { "tracer_ally_anim" }, Some(vec![ui::exec::Arg::Node(3, node)]));
        let r = (1 + mz.draw() % 990) as f32 / 10.0;
        let pos = [start[0] + dir[0] * r, start[1] + dir[1] * r, start[2] + dir[2] * r];
        mz.host_node(&name, flyout_matrix(&rot, pos));
        self.flyouts.push(Flyout { pos, end, speed: self.flyout_speed, flown: 0.0, max: k.max_range, done: false, node: name, rot, slot });
    }

    /// (lane n37) `CFlyoutMachine::Tick(dT)` (CZProjectileList::PreTick's first step: weapon_pre_tick, 3.0, before the
    /// walk's anims): the done ones released, then each moved `1 + flown` along toward its end (done there, or past
    /// `m_maxdist` flown).
    pub fn flyout_tick(&mut self, dt: f32, mz: &mut client::mzanim::Mission) {
        // (lane n50) ReleaseFlyout: the done one swapped with the last active and popped, its slot pushed on the free list
        let mut i = 0;
        while i < self.flyouts.len() {
            if self.flyouts[i].done {
                let f = self.flyouts.swap_remove(i);
                if let Some(free) = self.flyout_free.as_mut() {
                    free.push(f.slot);
                }
            } else {
                i += 1;
            }
        }
        for f in &mut self.flyouts {
            f.flown += dt * f.speed;
            if f.flown > f.max {
                f.done = true;
                continue;
            }
            let d = [f.end[0] - f.pos[0], f.end[1] - f.pos[1], f.end[2] - f.pos[2]];
            let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            let step = if l != 0.0 { d.map(|x| x / l * (1.0 + f.flown)) } else { [0.0; 3] };
            if step[0] * step[0] + step[1] * step[1] + step[2] * step[2] > d[0] * d[0] + d[1] * d[1] + d[2] * d[2] {
                f.pos = f.end;
                f.done = true;
            } else {
                f.pos = [f.pos[0] + step[0], f.pos[1] + step[1], f.pos[2] + step[2]];
            }
            mz.host_node(&f.node, flyout_matrix(&f.rot, f.pos));
        }
    }

    /// (lane n37) `CZMarkList::AddNewMark(hit, proj, 1.0)`'s draws on the game's one stream (the decal itself is not
    /// drawn here): an echoed round (past its first person) marks only where func_005ACA10 lets it (online, not a dead
    /// SEAL's part); echoed off a person, a blood decal within 100 units of the last person hit (RandomDecal's draw,
    /// none for an empty list) -- the far list is never filled (ReadBloodDecals fills only the near one); else the
    /// weapon's decal set's entry for the material (none past the material list, none without a set). A decal found
    /// draws its size (RandRange). The hit node is taken to have a visual up its parents (GetVisualNode).
    #[allow(clippy::too_many_arguments)]
    fn add_new_mark(&mut self, item: u8, mat: usize, person: usize, echo: bool, last_person: [f32; 3], pos: [f32; 3], dead_online: bool, nmat: usize, mz: &mut client::mzanim::Mission) {
        let Some((sets, blood)) = self.marks.as_ref() else {
            return self.refuse("decals.rdr not read: the marks' draws not taken");
        };
        if echo && dead_online {
            return;
        }
        let def = if echo && mat != person {
            let d = [last_person[0] - pos[0], last_person[1] - pos[1], last_person[2] - pos[2]];
            let dist = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
            if dist < 10000.0 && *blood > 0 {
                let _ = mz.draw() % *blood as i32;
                true
            } else {
                false
            }
        } else {
            if mat >= nmat {
                return;
            }
            let set = self.equip.as_ref().and_then(|e| e.get(item)).map(|w| w.decal_set.clone());
            set.is_some_and(|n| sets.contains(&n))
        };
        if def {
            let _ = mz.draw();
        }
    }

    /// (lane n40) Online, the next round's OnMissionStart re-inits the HUD: CHUD::ReInit_Init's StopShake first (its two
    /// draws, after every SEAL's RemoteRespawn: ckl1's host 2121, after the two CBlink draws).
    pub fn hud_reinit(&mut self, mz: &mut client::mzanim::Mission) {
        self.shake.stop(&mut || mz.draw());
    }

    /// (lane n37) CAppCamera::Tick's TickCameraWiggle (appCamera_tick, 12.0) while the shake echoes: its decay, and
    /// StopShake's two draws when it ends.
    pub fn camera_tick(&mut self, mz: &mut client::mzanim::Mission, dt: f32) {
        self.shake.tick(dt, &mut || mz.draw());
    }

    /// (lane n48) An AI's shot's fire anim (CZKit::Fire after the projectile, the kit being the same class for an AI): on
    /// its GetFirepointNode(0) -- the gear node's world matrix, the body's turn on the part's at the part's place --, the
    /// point argument the firepoint's local translation, the carrier velocity the body's; once per pull, as the
    /// player's. Unzoomed (an AI's m_200 is 0). cb-shoot-3 1473: SEAL 6's spray; its fire anim's three draws in 1474's
    /// walk (the record's `824ac9f`, ahead of CWind::Tick's)
    pub fn ai_fire_anim(&self, seal: usize, item: u8, p: &sim::play::Player, n: u32, mz: &mut client::mzanim::Mission) {
        let Some(we) = self.equip.as_ref().and_then(|e| e.get(item)) else { return };
        let aim = &p.aim;
        let m = p.node_matrix();
        let q = p.quat.mul(&sim::body::Quat(aim.fire_rot)).normalize().0;
        let mut fm = gamez::chars::IDENTITY;
        gamez::chars::quat_to_matrix(&q, &mut fm);
        fm[12] = aim.fire_node[0] + m[12];
        fm[13] = aim.fire_node[1] + m[13];
        fm[14] = aim.fire_node[2] + m[14];
        for _ in 0..n {
            mz.fire_anim(seal, &we.fire_anim, false, fm, Some(aim.fire_local), p.vel_w);
        }
    }

    /// (lane n37) A LAN round's remote SEAL's shot (`lan::seal::Shot`: CRemoteCtrl::PreTick's FireCur, before the walk):
    /// CZKit::Fire's projectile from the shot's place along its aim with the body's m_velW -- the remote its owner (its
    /// own body not hit), no damage where it lands (`Queued::net`) -- Fire's noise, and the fire anim on the remote's
    /// GetFirepointNode(0) (`fire`: the gear node's world matrix; `local` the firepoint's translation), carrier
    /// velocity the shot's. Not here: the threat arrows, the stats (the remote's are its console's), the kick.
    pub fn remote_shot(&mut self, s: &lan::seal::Shot, shooter: u32, fire: [f32; 16], local: [f32; 3], mz: &mut client::mzanim::Mission) {
        let k = match (self.weapons.get(&s.item), &self.wr) {
            (Some(k), _) => *k,
            (None, Some(wr)) => {
                let k = WeaponK::read(wr, s.item, self.scale).map(|k| k.with_class(s.id_type));
                self.weapons.insert(s.item, k);
                k
            }
            (None, None) => None,
        };
        let Some(k) = k.filter(|k| k.direct() == Some(true)) else {
            return self.refuse("the remote SEAL's round's weapon (no ZWEAPON entry, or not direct fire)");
        };
        if k.sound_radius > 1.0 {
            self.noises.push(Noise { kind: 7, pos: s.from, range_sq: k.sound_radius * k.sound_radius, owner: shooter });
        }
        let rk = sim::round::RoundK {
            muzzle: k.muzzle,
            max_range: k.max_range,
            pierce: k.pierce,
            arming_distance: k.arming_distance,
            explosion_radius: k.radius,
            launcher: k.launcher(),
        };
        match sim::round::Round::launch(&rk, s.from, s.dir, s.vel) {
            Ok(round) => self.pending.push(Queued { round, item: s.item, id_type: s.id_type, k, shooter, owner: Some(REMOTE), tracer: s.tracer, net: true }),
            Err(e) => return self.refuse(e),
        }
        // the fire anim (GetFireAnim(m_200 > 0): a remote's zoom not kept -- unzoomed)
        if let Some(we) = self.equip.as_ref().and_then(|e| e.get(s.item)) {
            mz.fire_anim(usize::MAX, &we.fire_anim, false, fire, Some(local), s.vel);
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
        // (lane n50) CZKit::Fire counts the tracers of EVERY kit, an AI's too (decomp seal_kit.cpp: m_tracercount++ before the
        // projectile is taken) and hands the round the count: an AI's every 4th tracer round acquires a flyout in its
        // PostTick as the player's does (corpseC 1473: Road1's 4th round, the flyout's draw; its tracer_enemy_anim's
        // particles at 1476). Control N50_NO_AI_TRACER=1: no count (the old 0).
        let tracer = if std::env::var_os("N50_NO_AI_TRACER").is_some() {
            0
        } else {
            let c = self.ai_tracers.entry(owner).or_insert(0);
            if tracer_kind(item, id_type) {
                *c += 1;
            }
            *c
        };
        match sim::round::Round::launch(&rk, from, dir, carrier) {
            Ok(round) => self.pending.push(Queued { round, item, id_type, k, shooter, owner: Some(owner), tracer, net: false }),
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
        // (lane n40) each body's bones the PERSON material (AddDIPolys): the world's trees are the render's, without it
        let person = p.setup.mats.resolve(&self.person_name);
        // (lane n50) AddDIPolys' PERSON is the bones' -- the satchel keeps its own polygons' material (the record's mat 30)
        fn person_but_satchel(n: &mut gamez::node::Node, person: usize, keep: bool) {
            if keep && n.name == b"Satchel" {
                return;
            }
            let kids = std::mem::take(&mut n.children);
            sim::aipose::set_person(n, person);
            n.children = kids;
            for c in n.children.iter_mut() {
                person_but_satchel(c, person, keep);
            }
        }
        let keep = std::env::var("N50_NO_SATCHEL_HIT").map_or(true, |v| v != "1");
        for n in nodes.iter_mut() {
            person_but_satchel(n, person, keep);
        }
        // (lane n50) a worn satchel shown on the body the round meets (corpseC 1511: Road1's round 19 passes through the
        // player's, `[cb] I .. mat 30 .. seal 2 part -1 di`, before the ground -- its hit anim's sources the 1514 particle
        // draws). The world's tree keeps it hidden from the making (gamez::chars' EnableMPBombGear(false)). Control
        // `N50_NO_SATCHEL_HIT=1`
        if keep {
            for (k, n) in nodes.iter_mut().enumerate() {
                let worn = self.victims[idx[k]].as_ref().is_some_and(|(_, c)| self.satchels.contains(c));
                if worn {
                    n.walk_mut(&mut |x| {
                        if x.name == b"Satchel" {
                            x.set_flags(x.flags() | gamez::node::F_ACTIVE);
                        }
                    });
                    // every node over a DI marked (bit 12, AddChild's UpdateHasDI: `sim::aipose::char_node`'s mark)
                    fn mark(n: &mut gamez::node::Node) -> bool {
                        let mut any = !n.dis.is_empty();
                        for c in n.children.iter_mut() {
                            any |= mark(c);
                        }
                        if any {
                            n.set_flags(n.flags() | (1 << 12));
                        }
                        any
                    }
                    mark(n);
                }
            }
        }
        // (lane n33) a LAN round's remote SEAL's body as its tick left it (the reticle cast's): a target too
        self.remote = p.cast_remote;
        if self.remote.is_some() {
            for n in &p.cast_chars {
                idx.push(REMOTE);
                nodes.push(n.clone());
            }
        }
        col.set_chars(nodes);
        // (lane n50) each body's own world child is the character above, not a second (material-less) atom. Control
        // N50_BODY_TWICE=1: walked twice (equals WIP 51)
        if std::env::var_os("N50_BODY_TWICE").is_none() {
            col.stand_ins = idx.iter().filter_map(|&i| self.victims.get(i)?.as_ref().map(|(_, c)| *c)).collect();
        }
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
    pub fn land(&mut self, p: &mut crate::play::Play, mz: &mut client::mzanim::Mission, bodies: &mut dyn FnMut(BodyEv, &mut client::mzanim::Mission) -> Result<BodyAns, String>) {
        let person = p.setup.mats.resolve(&self.person_name);
        let death_anims = self.death_anims.take();
        self.land_with(p, mz, bodies, death_anims.as_ref(), person);
        self.death_anims = death_anims;
    }

    fn land_with(
        &mut self,
        p: &mut crate::play::Play,
        mz: &mut client::mzanim::Mission,
        bodies: &mut dyn FnMut(BodyEv, &mut client::mzanim::Mission) -> Result<BodyAns, String>,
        death_anims: Option<&sim::damage::DeathAnims>,
        person: usize,
    ) {
        for Landing { q, hits, owners, nodes } in std::mem::take(&mut self.landing) {
            let Queued { mut round, item, id_type, k, shooter, owner: own, tracer, net } = q;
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
            // (lane n37) m_lastPlayerHitPos: the last new person the round met
            let mut last_person = [0.0f32; 3];
            // (lane ai31) the projectile's m_isfirsthit: its first SEAL hit counts (Hit / WasHit)
            let mut first = true;
            for imp in imps {
                // (lane n37) HandleImpact past the range test: the mark and the hit anims follow OnWeaponHit (the damage, a
                // death anim's draws) -- a spent round (out of range before the cut) leaves neither
                let spent = imp.dist > imp.range_before * imp.range_before;
                let rh = &hits[imp.hit];
                if rh.material == person && !imp.same {
                    last_person = rh.pos;
                }
                'body: {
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
                    // (lane n50) HandleImpact climbs a hit to the SEAL's node (and its CZSealBody's OnWeaponHit) only for the
                    // PERSON material: the worn satchel's `di` (material 30) has no extension -- a mark and the hit anim,
                    // no OnWeaponHit (corpseC 1511: the record's `[cb] I .. seal 2 part -1 di` with no `[cb] H`)
                    let owner = if rh.material == person || std::env::var("N50_NO_SATCHEL_HIT").is_ok_and(|v| v == "1") { owners[imp.hit] } else { None };
                    let Some(i) = owner else {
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
                        break 'body;
                    };
                    // (lane n37) the remote's round: OnWeaponHit's damage is its own console's (the Hit it sends)
                    // (lane n40) -- but a dead body that is not remote (this side's own corpse) is thrown by a death anim
                    // there: FindRandomDeathAnim(3) at func_0057DBB0's stance (the blends from the top, the first in
                    // 0..2), a pick on the stream; WeaponHitAnim then returns (m_state already 8). ckl1's joiner 1225:
                    // the record's 844d421 draw at the host's round meeting the corpse.
                    if net {
                        if Some(i) == self.player
                            && self.victims[i].as_ref().is_some_and(|(v, _)| !v.health.alive)
                        {
                            let st = p.player.body.stack.blends.iter().rev().map(|b| b.state).find(|s| (0..=2).contains(s)).unwrap_or(0);
                            match death_anims {
                                Some(da) => {
                                    if let Err(e) = da.pick_death(3, st as usize, false, &mut || mz.draw()) {
                                        self.refuse(e);
                                    }
                                }
                                None => self.refuse("damanim.rdr or the anim types not loaded"),
                            }
                        }
                        break 'body;
                    }
                    if i == REMOTE {
                        self.remote_hit(&round, item, id_type, &k, shooter, &h.0, &mut first, p.ticks);
                        break 'body;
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
                    let old_health = v.health.health;
                    // (lane n50) CZSealBody::OnWeaponHit's first call on a living body: the controller's. An AI's
                    // (CSealCtrlAi::OnWeaponHit, OVL2 0x572330) does nothing twice in a frame (m_40c); a shot from an enemy
                    // (func_00572D30: m_26c 4, or no team in common) whose shooter is not its own target noises the
                    // shooter's place -- ai::AddNoise(data_0064FDB0 (5, 30)): MakeNoise's sign and size an axis, six
                    // draws, the point then unread. cb-shoot-5's bravo1 into Road1 at 1577 (Road1's target the player).
                    // Its enemy arm's other effects -- func_0055FEE0's AIE_VOICE, the target entry's 0x400, m_dicipline,
                    // func_00572240's alert -- go to `owh_enemy` for the caller (Scene::combat_land); m_40c to
                    // `owh_clock`. Controls N50_NO_OWH=1, N50_NO_OWH_ALERT=1 (delete at merge)
                    if alive && Some(i) != self.player && std::env::var_os("N50_NO_OWH").is_none() {
                        let tick = p.ticks as u64;
                        if self.owh_frame.insert(i, tick) != Some(tick) {
                            let team = |c: usize| mz.free.as_ref().and_then(|f| f.seals.get(c)).map(client::mzfree::loaded_team);
                            let mine = team(i).unwrap_or(0);
                            let navy = mine & 2 != 0;
                            let m26c4 = !navy && (mine & 0x4000000 != 0 || mine & 0x20000 != 0);
                            let enemy = m26c4 || own.and_then(team).is_some_and(|t| t & mine == 0);
                            if enemy && self.own_targets.get(&i).copied().unwrap_or(0) != shooter {
                                for _ in 0..6 {
                                    mz.draw();
                                }
                            }
                            if enemy && std::env::var_os("N50_NO_OWH_ALERT").is_none() {
                                self.owh_enemy.push((i, shooter, own));
                            }
                            if let Some(f) = mz.free.as_ref() {
                                self.owh_clock.insert(i, f.follow.clock);
                            }
                        }
                    }
                    let (v, _) = self.victims[i].as_mut().unwrap();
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
                            let (now_alive, now_health) = (v.health.alive, v.health.health);
                            let ai = Some(i) != self.player;
                            let name = mz.free.as_ref().map_or(vec![], |f| f.seals[i].name.clone());
                            // (lane n50) a hit runs whole, in the game's order: UpdateHealth's SetHealth tells the controller
                            // (CSealCtrlAi::OnSetHealth's pain cry, or OnDeath's cry and dying burst's chance), then the anim's
                            // pick (FindRandomDamageAnim / FindRandomDeathAnim) and WeaponHitAnim's push -- before the next
                            // part's hit and the impact's mark
                            if ai && alive {
                                let died = o.update.as_ref().and_then(|u| u.died);
                                let r = if !now_alive {
                                    // then CZSealBody::OnDeath's own: func_003428A0(m_id) (`Vocal::body_death`)
                                    self.ai_on_death(i, died, &name, mz, bodies).map(|()| {
                                        if std::env::var_os("N50_NO_BODY_DEATH_SND").is_none()
                                            && let Some(v) = mz.vocal.as_mut()
                                        {
                                            v.body_death(i);
                                        }
                                    })
                                } else if now_health < old_health {
                                    self.ai_on_set_health(i, &name, mz, bodies)
                                } else {
                                    Ok(())
                                };
                                if let Err(e) = r {
                                    self.refuse(&e);
                                }
                            }
                            // (lane n50) the player's own controller told too: CSealCtrl::OnSetHealth (seal_control.cpp) --
                            // PlayAiSound(59 DAMAGE, 1.0, AIE_NONE): no gap, a chance of 1 draws nothing -- so PlayAt's pain
                            // arm at its m_posW, one PickSound draw while its m_painWait is 0 (and the pad's rumble)
                            // -- or, killed, CSealCtrl::OnDeath's PlayAiSound: 61 for a knife, CQB or head shot, none for a
                            // ghost, 60 for any other
                            let cry = if now_alive && now_health != old_health {
                                Some(59)
                            } else if !now_alive {
                                match o.update.as_ref().and_then(|u| u.died) {
                                    Some(damage::DeathType::KnifeKill | damage::DeathType::Cqb | damage::DeathType::Headshot) => Some(61),
                                    Some(damage::DeathType::Ghost) => None,
                                    _ => Some(60),
                                }
                            } else {
                                None
                            };
                            if let (false, true, Some(kind)) = (ai, alive, cry)
                                && std::env::var_os("N50_NO_PLAYER_PAIN").is_none()
                            {
                                let r = self.body_pos(i, &name, mz, bodies).and_then(|pos| {
                                    let client::mzanim::Mission { vocal, ps, .. } = &mut *mz;
                                    let v = vocal.as_mut().ok_or("the voices not loaded: the player's OnSetHealth / OnDeath cry (PickSound) not taken")?;
                                    let state = ps.rand.state;
                                    v.pain(i, kind, Some(pos), state, &mut || ps.rand.next() as u32).map(|_| ())
                                });
                                if let Err(e) = r {
                                    self.refuse(&e);
                                }
                            }
                            // (lane combat4) UpdateHealth's damage anim on a living SEAL: WeaponHitAnim(FindRandomDamageAnim)
                            if let (true, Some(damage::Anim::Damage(w))) = (now_alive, o.update.and_then(|u| u.anim)) {
                                if Some(i) == self.player {
                                    // (lane n50) WeaponHitAnim runs inside OnWeaponHit, at the impact: its PopBlend's PickVariant
                                    // draws come before the round's flyout and the later parts' marks (corpseC 1514: round 20's
                                    // lbicep -- 83c3e32 twice, the pick differing from the current script -- then 8520603). Control
                                    // N50_LATE_PLAYER_FLINCH=1: queued for after the cast (the old place).
                                    match death_anims {
                                        Some(da) if std::env::var_os("N50_LATE_PLAYER_FLINCH").is_none() => player_flinch(p, mz, da, w),
                                        _ => self.player_flinches.push(w),
                                    }
                                } else {
                                    match death_anims {
                                        Some(da) => {
                                            let n = String::from_utf8_lossy(&name).into_owned();
                                            match bodies(BodyEv::Flinch(name.clone(), w, da), mz) {
                                                Ok(BodyAns::Anim(a)) => eprintln!("[combat] {n}: flinch {a:?} (where {w})"),
                                                Ok(a) => eprintln!("[combat] {n}: the flinch answered {a:?}"),
                                                Err(e) => eprintln!("[combat] {n}: the flinch refused: {e}"),
                                            }
                                        }
                                        None => self.refuse("damanim.rdr or the anim types not loaded: the flinch's draws not taken"),
                                    }
                                }
                            }
                            // (lane n50) OnWeaponHit's dead arm on a body that is not remote: WeaponHitAnim(FindRandomDeathAnim(3),
                            // stateDead) -- the pick on the stream at the body's stance (func_0057DBB0: the first of stand,
                            // crouch, prone from the blends' top), the push none (m_state already 8). cb-shoot-5 1530: one
                            // 844d421 draw for each part the round meets past SEAL 7's death
                            // (lane n50) the player's corpse too (cb-die-1 1631: one 84461c1 draw for each of the four parts
                            // past the kill): its stance from its own blends, as the remote's round's arm above. Control
                            // N50_NO_PLAYER_DEAD_ARM=1
                            let player_arm = !ai && std::env::var_os("N50_NO_PLAYER_DEAD_ARM").is_none();
                            if (ai || player_arm) && !alive && o.dead_hit_anim {
                                let teammate = mz.free.as_ref().is_some_and(|f| {
                                    let pt = f.seals.iter().find(|x| x.player).map_or(0, |x| x.team);
                                    !f.seals[i].player && pt & f.seals[i].team != 0
                                });
                                let st = if ai {
                                    match bodies(BodyEv::DeadStance(name.clone()), mz) {
                                        Ok(BodyAns::Stance(s)) => Ok(s),
                                        Ok(_) => Ok(0),
                                        Err(e) => Err(e),
                                    }
                                } else {
                                    Ok(p.player.body.stack.blends.iter().rev().map(|b| b.state).find(|s| (0..=2).contains(s)).unwrap_or(0) as usize)
                                };
                                let r = match (death_anims, st) {
                                    (Some(da), Ok(st)) => da.pick_death(3, st, teammate, &mut || mz.draw()).map(|_| st).map_err(str::to_string),
                                    (None, _) => Err("damanim.rdr or the anim types not loaded".to_string()),
                                    (_, Err(e)) => Err(format!("the dead body's stance: {e}")),
                                };
                                match r {
                                    Err(e) => self.refuse(&format!("OnWeaponHit's dead arm (FindRandomDeathAnim(3)): {e}")),
                                    // (lane n50) past the pick, the corpse's twitch (cb-shoot-3 1589: SEAL 6, 29 frames dead,
                                    // its death anim at t 0.27 -- the record re-picks and pushes 148). Control N62_NO_TWITCH=1
                                    Ok(st) if std::env::var_os("N62_NO_TWITCH").is_none() => {
                                        let da = death_anims.expect("the pick had the tables");
                                        if ai {
                                            match bodies(BodyEv::Twitch(name.clone(), da, teammate, st), mz) {
                                                Ok(BodyAns::None) => self.refuse("the corpse's twitch on a body not driven: not written"),
                                                Ok(_) => {}
                                                Err(e) => self.refuse(&format!("the corpse's twitch: {e}")),
                                            }
                                        } else {
                                            let cx = p.setup.ctx();
                                            match p.player.body.corpse_twitch(&cx) {
                                                Ok(None) => {}
                                                Ok(Some(_)) => self.refuse("the player's corpse twitch (its push on the player's machine): not written"),
                                                Err(e) => self.refuse(&format!("the player's corpse twitch: {e}")),
                                            }
                                        }
                                    }
                                    Ok(_) => {}
                                }
                            }
                            if alive && !now_alive && Some(i) == self.player {
                                // (lane combat4) the player's death: its valve shut (player_valve_alive, the scripts' mission
                                // failed), the rest refused
                                eprintln!("[combat] the player killed by {:?}", o.killed_by);
                                self.player_dead = true;
                                mz.kill(i);
                                // (lane combat5) the fall and the death camera's state machine (held by fall_record and
                                // deathcam_record on cb-die-1; the view: main.rs's GetDeadCamPoints, lane ai30); OnDeath's local-player arm refused
                                // (lane n50) SetHealth's OnDeath, then WeaponHitAnim's death push, here at the impact -- before
                                // the impact's mark and the round's later parts (cb-die-1 1631: the record's two PickVariant
                                // draws right after the kill, then the mark's RandRange, then a dead-body pick a later part).
                                // Control N50_LATE_PLAYER_FALL=1: after every landing (main.rs's player_hit_effects, the old place)
                                let late = std::env::var_os("N50_LATE_PLAYER_FALL").is_some();
                                match (o.update.and_then(|u| u.anim), death_anims) {
                                    (Some(damage::Anim::Death(w)), Some(da)) if !late => {
                                        if p.player.body.alive {
                                            player_on_death(p, mz, self.net_killer.is_some());
                                        }
                                        player_fall(p, mz, da, w);
                                    }
                                    (Some(damage::Anim::Death(w)), _) => self.player_death = Some(w),
                                    (a, _) => self.refuse(&format!("the player's death: UpdateHealth's anim {a:?}")),
                                }
                                let mut dc = sim::deathcam::DeathCam::reset();
                                dc.start();
                                self.death_cam = Some(dc);
                                self.killer = o.killed_by;
                                self.killer_idx = own;
                                self.refuse("the player's death: OnDeath's local-player arm past main.rs's (the lens effects, heartbeats, rumble, headset, unit message, cry): not written");
                                break 'body;
                            }
                            if alive && !now_alive {
                                let raw = name.clone();
                                let name = String::from_utf8_lossy(&name).into_owned();
                                eprintln!("[combat] {name} killed");
                                self.kills.push(name.clone());
                                // UpdateHealth's death anim: FindRandomDeathAnim(where) -- the stance the body holds (a follower's
                                // `ai_stances`; another AI's STAND-IN stand, as before: its body not modelled here), the
                                // teammates' table for the player's team
                                let teammate = mz.free.as_ref().is_some_and(|f| {
                                    let pt = f.seals.iter().find(|x| x.player).map_or(0, |x| x.team);
                                    !f.seals[i].player && pt & f.seals[i].team != 0
                                });
                                let st = match bodies(BodyEv::Stance(raw.clone()), mz) {
                                    Ok(BodyAns::Stance(s)) => Ok(s),
                                    Ok(_) => Ok(0),
                                    Err(e) => Err(e),
                                };
                                let anim = match (death_anims, o.update.and_then(|u| u.anim)) {
                                    (Some(da), Some(damage::Anim::Death(w))) => match st {
                                        Ok(st) => da.pick_death(w, st, teammate, &mut || mz.draw()).map_err(str::to_string),
                                        Err(e) => Err(format!("FindRandomDeathAnim's stance: {e}")),
                                    },
                                    (None, _) => Err("damanim.rdr or the anim types not loaded".to_string()),
                                    (_, a) => Err(format!("UpdateHealth's anim {a:?}: no death anim")),
                                };
                                eprintln!(
                                    "[combat] {name}: death anim {anim:?}, killed by {:?}",
                                    o.killed_by
                                );
                                // (lane n50) WeaponHitAnim(anim, stateDead)'s push in its place: func_005A2490 on the body (its
                                // ClearToBase picks on the stream), before the next part's hit
                                if let Ok(a) = &anim {
                                    match bodies(BodyEv::Die(raw.clone(), *a), mz) {
                                        Ok(_) => eprintln!("[combat] {name}: falls"),
                                        Err(e) => eprintln!("[combat] {name}: the fall refused: {e}"),
                                    }
                                }
                                self.deaths.push(Death { seal: i, killed_by: o.killed_by, anim });
                                mz.kill(i);
                                // (lane n50) the kill's NotifyTargetDown on the killer's controller (seal_env.cpp 3989): an
                                // AI's is PlayAiSound(14 TANGO_DOWN, 1.0, AIE_NONE) -- no gap, no Chance draw, the killer
                                // alive -- PlayAt queued: a Navy SEAL's from no point, another's at its m_posW (the voice
                                // queue's PostTick PickSound). The player's (the base CSealCtrl's) plays nothing (1530: the
                                // player's kill of SEAL 7 drew none). cb-shoot-5 1583: bravo1's on Road1, `B 14 .. ra
                                // NotifyTargetDown`. Control N50_NO_TANGO=1 (delete at merge)
                                if let Some(k) = own.filter(|&k| Some(k) != self.player && k != REMOTE)
                                    && std::env::var_os("N50_NO_TANGO").is_none()
                                    && self.victims.get(k).and_then(|v| v.as_ref()).is_none_or(|(v, _)| v.health.alive)
                                {
                                    let kname = mz.free.as_ref().map_or(vec![], |f| f.seals[k].name.clone());
                                    let navy = mz.free.as_ref().is_some_and(|f| f.seals[k].team & 2 != 0);
                                    let pos = if navy { Ok(None) } else { self.body_pos(k, &kname, mz, bodies).map(Some) };
                                    match pos {
                                        Ok(pos) => client::vocal::play_at(k, 14, pos),
                                        Err(e) => self.refuse(&format!("NotifyTargetDown: the killer's m_posW: {e}")),
                                    }
                                }
                            }
                        }
                        Err(e) => self.refuse(e),
                    }
                }
                if !spent && !imp.same {
                    let dead = match owners[imp.hit] {
                        Some(REMOTE) => self.remote.is_some_and(|r| !r.3),
                        Some(i) => self.victims[i].as_ref().is_some_and(|(v, _)| !v.health.alive),
                        None => false,
                    };
                    // theNetwork's m_bNetwork: a LAN round's for good (the remote's death clears `lan_remote`, not the network)
                    self.online |= self.remote.is_some() || mz.free.as_ref().is_some_and(|f| f.lan_remote.is_some() || f.lan_client);
                    let online = self.online;
                    self.add_new_mark(item, rh.material, person, imp.echo, last_person, rh.pos, online && dead, p.setup.mats.list.len(), mz);
                    // the weapon's hit anim for the material (GetHitAnim: `<HitAnimName>_<GetWeaponAnimMaterialEx's name>`),
                    // ActivateArg(1, 5 the hit, 7 its normal, 6 the round's velocity, 3 the node): queued for the next walk
                    if let Some(we) = self.equip.as_ref().and_then(|e| e.get(item)) {
                        let name = [&we.hit_anim[..], b"_", &p.setup.mats.weapon_anim(rh.material).name[..]].concat();
                        eprintln!("[n63a] round {} mat {} anim {} at {:?}", self.rounds, rh.material, String::from_utf8_lossy(&name), rh.pos);
                        mz.impact_anim(&name, rh.pos, rh.norm, round.vel);
                    }
                }
            }
            // (lane n37) PostTick's SetModelOrientation(true) after HandleIntersections: a tracer round (SetProjectile's
            // m_lastHitWasVolumetric: an unsilenced SMG, rifle, MG or heavy weapon) whose m_tracer_count is a nonzero
            // multiple of 4 acquires a flyout over m_framestartpos..m_frameendpos (70 units or more, a free flyout of the
            // machine's: taken as there) -- its place on the line `1 + rand() % 990` tenths along. ckl1: every 4th shot's
            // round, the frame after the shot (1161 -> 1162). The same call in SetProjectile at the fire draws nothing in
            // the record (why it does not reach AcquireFlyout there is not settled)
            if tracer_kind(item, id_type) && tracer != 0 && tracer % 4 == 0 {
                // m_flyout_idx: 0 (the ally's model) for a shooter on the player's team, else 1
                let ally = match (own, self.player, mz.free.as_ref()) {
                    (Some(o), Some(me), Some(f)) => o == me || f.seals.get(o).zip(f.seals.get(me)).is_some_and(|(a, b)| a.team & b.team != 0),
                    _ => true,
                };
                self.acquire_flyout(round.tail, end, &k, ally, mz);
            }
        }
    }

    /// (lane n50) CSealCtrlAi::OnSetHealth (hurt: `old > health`), inside SetHealth: CSndInstance::Remove(m_id, true, true,
    /// false), then PlayAiSound(59 DAMAGE, 2.0, AIE_NONE) -- the gap 1.25 s shared by every AI (`client::vocal::ai_sound_gap`), the chance 2 draws
    /// nothing, the SEAL alive -- so PlayAt's pain arm: a Navy SEAL's from no point, another's at its m_posW (one PickSound
    /// draw when its m_painWait is 0). cb-shoot-5 1530: SEAL 7's first hit's `B 59 .. nd 1` (849307e), its second's nd 0.
    fn ai_on_set_health(&mut self, i: usize, name: &[u8], mz: &mut client::mzanim::Mission, bodies: &mut dyn FnMut(BodyEv, &mut client::mzanim::Mission) -> Result<BodyAns, String>) -> Result<(), String> {
        let navy = mz.free.as_ref().is_some_and(|f| f.seals[i].team & 2 != 0);
        let pos = if navy { None } else { Some(self.body_pos(i, name, mz, bodies)?) };
        let clock = mz.free.as_ref().map_or(0.0, |f| f.follow.clock);
        mz.vocal.as_mut().ok_or("the voices not loaded: OnSetHealth's pain cry (PickSound) not taken")?.remove(i, false);
        // (lane n50) PlayAiSound's gap (shared by every AI: SEAL 7's 59 at 1530 refuses Road1's at 1577)
        if !client::vocal::ai_sound_gap(59, clock) {
            return Ok(());
        }
        client::vocal::ai_sound_stamp(59, clock);
        let client::mzanim::Mission { vocal, ps, .. } = mz;
        let v = vocal.as_mut().ok_or("the voices not loaded: OnSetHealth's pain cry (PickSound) not taken")?;
        let state = ps.rand.state;
        v.pain(i, 59, pos, state, &mut || ps.rand.next() as u32).map(|_| ())
    }

    /// (lane n50) CSealCtrlAi::OnDeath's draws, inside SetHealth before UpdateHealth's death anim: CSndInstance::Remove(m_id,
    /// true, true, true); the cry by the death's type (knife or CQB 61, a head shot 61, a ghost none, a fall none, any other
    /// 60 -- and then, at alert band 2 or more of m_aware, data_00650018 the dying burst's chance) through PlayAt's pain arm;
    /// a player's kill of a team-mate (the anger, sound 81) refused; then `Chance(chance)` -- one Rfloat(0, 1) when the
    /// chance is above 0 -- and on success SetSprayTimer's Rfloat(1.5, 1.5), a second. Before the Chance, ClearAiState(true)'s
    /// pops (`client::mzfree::Free::death_pops`: a shot-at state's OnSignal(1) and the uncovered states' stance draws, n50
    /// WIP 40). The rest of OnDeath (the valves, the throttles, SetTarget(0), the satchel, the event queue) draws nothing
    /// and is the AI's own.
    /// cb-shoot-5 1530: SEAL 7's `B 60 .. nd 0` (its m_painWait 3 from the first hit), then 83fd8f4's Rfloat.
    fn ai_on_death(&mut self, i: usize, died: Option<damage::DeathType>, name: &[u8], mz: &mut client::mzanim::Mission, bodies: &mut dyn FnMut(BodyEv, &mut client::mzanim::Mission) -> Result<BodyAns, String>) -> Result<(), String> {
        use damage::DeathType as D;
        let died = died.ok_or("OnDeath: SetHealth's death type not known")?;
        let navy = mz.free.as_ref().is_some_and(|f| f.seals[i].team & 2 != 0);
        let kind = match died {
            D::KnifeKill | D::Cqb | D::Headshot => Some(61),
            D::Ghost | D::Falling => None,
            _ => Some(60),
        };
        let band = mz.free.as_ref().and_then(|f| f.ctls.get(i).and_then(|c| c.as_ref())).map(|c| c.aware.band());
        let pos = if navy || kind.is_none() { None } else { Some(self.body_pos(i, name, mz, bodies)?) };
        {
            let clock = mz.free.as_ref().map_or(0.0, |f| f.follow.clock);
            let client::mzanim::Mission { vocal, ps, .. } = &mut *mz;
            let v = vocal.as_mut().ok_or("the voices not loaded: OnDeath's cry (PickSound) not taken")?;
            v.remove(i, true);
            // (lane n50) PlayAiSound's gap (`client::vocal::ai_sound_gap`): a dying cry is let through dead
            if let Some(k) = kind.filter(|&k| client::vocal::ai_sound_gap(k, clock)) {
                client::vocal::ai_sound_stamp(k, clock);
                let state = ps.rand.state;
                v.pain(i, k, pos, state, &mut || ps.rand.next() as u32)?;
            }
        }
        let chance = if kind == Some(60) {
            match band {
                Some(b) if b >= 2 => self.death_chance.ok_or("OnDeath: data_00650018 (the dying burst's chance) not read")?,
                Some(_) => 0.0,
                None => return Err("OnDeath: the AI's m_aware (its controller) not made -- the dying burst's chance not taken".into()),
            }
        } else {
            0.0
        };
        let killer_mate = mz.free.as_ref().is_some_and(|f| {
            let pt = f.seals.iter().find(|x| x.player).map_or(0, |x| x.team);
            self.victims[i].as_ref().is_some_and(|(v, _)| v.last_shooter == 2) && pt & f.seals[i].team != 0
        });
        if killer_mate {
            self.refuse("OnDeath: the player's kill of a team-mate (the anger, PlayAiSound(81)): not written");
        }
        // ClearAiState(true): the stack's pops (their OnSignal(1) and the uncovered states' stance draws), before SetTarget(0)
        // and the Chance
        {
            let client::mzanim::Mission { free, ps, .. } = &mut *mz;
            if let Some(f) = free.as_mut() {
                f.death_pops(i, &mut || ps.rand.next())?;
            }
        }
        if !(chance <= 0.0) {
            let x = 4.656_613e-10f32 * mz.draw() as f32;
            if 0.0f32 + 1.0f32 * x <= chance {
                // SetSprayTimer(s_burst): Rfloat(1.5, 1.5) on a dead SEAL (its timer not read again)
                let _ = mz.draw();
            }
        }
        // the rest of OnDeath draws nothing; its last call, CleanupDiPool, is the pool's (the caller's)
        self.di_cleanups.push(i);
        Ok(())
    }

    /// (lane n50) the AI's m_posW for PlaySound3D: the body's (`BodyEv::Pos`), else where the census put it.
    fn body_pos(&self, i: usize, name: &[u8], mz: &mut client::mzanim::Mission, bodies: &mut dyn FnMut(BodyEv, &mut client::mzanim::Mission) -> Result<BodyAns, String>) -> Result<[f32; 3], String> {
        match bodies(BodyEv::Pos(name.to_vec()), mz)? {
            BodyAns::Pos(p) => Ok(p),
            _ => self.victims[i].as_ref().map(|(v, _)| v.pos).ok_or_else(|| "the victim's m_posW not known".to_string()),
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
    /// (lane n37) Another console's pickup made here (WeaponPUPacketHandler -> CreateNetWeaponPickup, AmmoPUPacketHandler
    /// -> CreateNetAmmoPickup, seal_env.cpp): with the pickups open, the weapon's model at the point turned by the packed
    /// angles (MakeYXZRot of each 10 bits, 0.0061419215 a step from -pi), or the ammunition box (`fiftycal_box`) unturned,
    /// a network pickup of the message's id (kind 8 / 9), and ZAnim's `drop_item` (`data_0044D508`) run on its node,
    /// `ActivateArg(1, 3, node)` -- queued for the frame's walk (the update runs before the scripts: ckl1's host 1217,
    /// 1219). Not modelled: the dying SEAL's kit losing the dropped items (CreateNetAmmoPickup's RemoveItemAndAmmo /
    /// RemoveAmmo), the instance's world node (its drawing, its polygons -- the motion's ground is the world's), the stash's
    /// item / ammunition unpacking (kept as the packet's words), and CreateNetWeaponPickup's IsPlayer test (the sender's
    /// SEAL is never this console's player).
    pub fn net_pickup(&mut self, m: &net::app::Msg, mz: &mut client::mzanim::Mission, model_box: &dyn Fn(Option<u8>) -> Option<[f32; 6]>) {
        if !self.pickups.open {
            return;
        }
        let f = |x: i32| f32::from_bits(x as u32);
        let (id, kind, item, pos, quat, stash) = match m {
            net::app::Msg::WepPu(p) => {
                let a = p.m_4 as u32;
                let ang = |sh: u32| 0.0061419215f32 * ((a >> sh) & 0x3ff) as f32 - std::f32::consts::PI;
                (p.m_0, sim::pickup::PU_WEAPON, p.m_14 as i32, [f(p.m_8), f(p.m_c), f(p.m_10)], make_yxz_rot(ang(10), ang(20), ang(0)), vec![])
            }
            net::app::Msg::WepAmmoPu(p) => {
                let n = (p.m_30 as usize).min(8);
                let stash = (0..n).map(|i| (p.m_4[i] as i32, p.m_14[i] as i32)).collect();
                (p.m_0, sim::pickup::PU_AMMO, -1, [f(p.m_24), f(p.m_28), f(p.m_2c)], make_yxz_rot(0.0, 0.0, 0.0), stash)
            }
            _ => return,
        };
        let secondary = kind == sim::pickup::PU_WEAPON && gamez::chars::fire_class(item as u8) == 2;
        let p = sim::pickup::Pickup { owner: (id as u32) >> 16, kind, id: id as u16, item, pos, quat, secondary, stash };
        pickup_anim(&p, mz, model_box);
        self.pickups.list.push(p);
        eprintln!("[combat] a network pickup made: id {:#x} kind {kind} item {item} at {pos:?}", id as u32);
    }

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

/// (lane n37) A flyout's node matrix: the turn along the shot scaled 7.5 (SetModelOrientation's `scale`), at `pos`.
fn flyout_matrix(rot: &[[f32; 3]; 3], pos: [f32; 3]) -> [f32; 16] {
    let mut m = [0.0f32; 16];
    for (r, row) in rot.iter().enumerate() {
        for (c, v) in row.iter().enumerate() {
            m[r * 4 + c] = v * 7.5;
        }
    }
    m[12] = pos[0];
    m[13] = pos[1];
    m[14] = pos[2];
    m[15] = 1.0;
    m
}

/// `CQuat::MakeYXZRot(ry, rx, rz)` (zmath_main.cpp), the quaternion as [x, y, z, w].
fn make_yxz_rot(ry: f32, rx: f32, rz: f32) -> [f32; 4] {
    let h = 0.5f32 * ry;
    let (sy, cy) = (h.sin(), h.cos());
    let h = 0.5f32 * rx;
    let (sx, cx) = (h.sin(), h.cos());
    let (cysx, cycx, sycx, sysx) = (cy * sx, cy * cx, sy * cx, sy * sx);
    let h = 0.5f32 * rz;
    let (sz, cz) = (h.sin(), h.cos());
    let w = cycx * cz + sysx * sz;
    let x = cysx * cz + sycx * sz;
    let y = sycx * cz - cysx * sz;
    let z = -sysx * cz + cycx * sz;
    [x, y, z, w]
}

/// A pickup's node made (its model's box: the weapon's, CZWeapon::GetModelName, or the ammunition box's) and ZAnim's
/// `drop_item` (`data_0044D508`) run on it, `ActivateArg(1, 3, node)` -- queued for the next walk. The network's pickups
/// (CreateNetWeaponPickup, CreateNetAmmoPickup: lane n37) and (lane n40) the player's own death's drop (func_005A0040's
/// DropAmmo(-1), then DropItem(primary / pistol, quiet false): ckl1's joiner sends them at 1212, drop_item's draws in
/// the next walk, 1213). Not modelled: the instance's world node (its drawing, its polygons).
pub fn pickup_anim(p: &sim::pickup::Pickup, mz: &mut client::mzanim::Mission, model_box: &dyn Fn(Option<u8>) -> Option<[f32; 6]>) {
    let mut mtx = gamez::chars::IDENTITY;
    gamez::chars::quat_to_matrix(&p.quat, &mut mtx);
    mtx[12] = p.pos[0];
    mtx[13] = p.pos[1];
    mtx[14] = p.pos[2];
    let bb = model_box((p.kind == sim::pickup::PU_WEAPON).then_some(p.item as u8));
    let node = mz.game_node(format!("#pickup{:08x}", (p.owner << 16) | p.id as u32).as_bytes(), mtx, bb);
    if !mz.queue_anim("drop_item", Some(vec![ui::exec::Arg::Node(3, node)])) {
        eprintln!("[combat] a pickup's drop_item not run: no such anim or no free walk");
    }
}

/// (lane n37) A tracer round's weapon: an unsilenced SMG, rifle, MG or heavy weapon (ID types 31, 51, 91, 141, 205, not
/// func_003C5AC0's items nor EQUIP_NONE) -- SetProjectile's m_lastHitWasVolumetric and CZKit::Fire's m_tracercount test.
fn tracer_kind(item: u8, id_type: u8) -> bool {
    matches!(id_type, 31 | 51 | 91 | 141 | 205) && !matches!(item, 67 | 33 | 105 | 62 | 16 | 255)
}

/// (lane loop) SetHealth's OnDeath on the player (its local arm: the zoom put back, m_isAlive cleared); `net_kill` the
/// network's kill counted (HandleKiller). Moved out of main.rs's player_hit_effects by lane n50 (called at the killing
/// impact, `Combat::land_with`).
pub(crate) fn player_on_death(p: &mut crate::play::Play, mz: &mut client::mzanim::Mission, net_kill: bool) {
    p.on_death();
    // (lane n50) CZSealBody::OnDeath's func_003428A0(m_id) after CEntity::OnDeath: the player's headset entries and
    // vocal-queue entries dropped (`Vocal::body_death`). Control N50_NO_BODY_DEATH_SND=1
    if std::env::var_os("N50_NO_BODY_DEATH_SND").is_none()
        && let Some(c) = mz.free.as_ref().and_then(|f| f.seals.iter().position(|x| x.player))
        && let Some(v) = mz.vocal.as_mut()
    {
        v.body_death(c);
    }
    // (lane n38) OnDeath's lens effects: SetLensFx(1) and ResetLensColors, at the next walk
    if let Some(f) = mz.free.as_mut() {
        f.lensfx.died = true;
    }
    // (lane n40) OnDeath's CSnd::OnListenerDeath: the jukebox's FadeOut
    mz.listener_death();
    // (lane n50) OnDeath's headset: offline Headset::Interrupt -- the radio voice the headset holds stops at its next
    // tick, so the voice queue plays its next entry (cb-die-1 1632: SEAL 4's TANGO_DOWN's PickSound right after the
    // round, the record's 848be1e; ours held the 1631 voice and the flash anim took its draw). Online it is
    // func_0030E6E0 (the unit message: not written). Control N50_NO_HEADSET_INT=1
    let online = mz.free.as_ref().is_some_and(|f| f.lan_remote.is_some() || f.lan_client);
    if !online && std::env::var_os("N50_NO_HEADSET_INT").is_none() {
        if let Some(v) = mz.vocal.as_mut() {
            v.headset_interrupt();
        }
    }
    // (lane n36) OnDeath's local arm: m_netlife NETLIFE_DOWN; the network's kill (func_00547AA0 -> HandleKiller) counts
    // the victim's Death on its own console (StatCounts: the player)
    p.net_life.life = 2;
    p.net_life.pending = true;
    if net_kill {
        p.net_life.deaths += 1;
    }
    eprintln!("[combat] the player's OnDeath: m_isAlive cleared, the zoom state 0, SetZoom(1), SetLensFx(1) (the kit's lens effects, heartbeats, rumble, unit message, cry: not modelled)");
}

/// The player's fall: UpdateHealth's WeaponHitAnim(FindRandomDeathAnim(where), stateDead) -- the pick at the damage
/// stance and the death anim's push (`Body::die`, its ClearToBase picks) on the mission's stream.
pub(crate) fn player_fall(p: &mut crate::play::Play, mz: &mut client::mzanim::Mission, da: &sim::damage::DeathAnims, w: usize) {
    let cx = p.setup.ctx();
    let b = &mut p.player.body;
    let r: Result<i32, String> = (|| {
        let st = b.clone().damage_stance(&cx)?;
        let anim = da.pick_death(w, st, false, &mut || mz.draw())?;
        *cx.draws.borrow_mut() = Some(sim::machine::Draws::from_stream(sim::ai::Lcg(mz.ps.rand.state)));
        b.clone().die(&cx, anim)?;
        let n = cx.draws.borrow().as_ref().map_or(0, |d| d.taken);
        let v: Vec<i32> = (0..n).map(|_| mz.draw()).collect();
        *cx.draws.borrow_mut() = Some(sim::machine::Draws::values(b.weapon_id, &v));
        let r = b.die(&cx, anim);
        *cx.draws.borrow_mut() = None;
        r?;
        Ok(anim)
    })();
    match r {
        Ok(a) => eprintln!("[combat] the player falls: death anim {a} (where {w})"),
        Err(e) => eprintln!("[combat] the player: the fall refused: {e}"),
    }
}

/// The player's flinch (lane combat4): FindRandomDamageAnim and WeaponHitAnim's push on its own machine, the picks on the
/// mission's stream as the AI bodies'. The machine's own draws (ClearToBase's PopBlend: PickVariant, and GetScript's second
/// when the pick differs) are counted on a copy run from the stream's state, then drawn and handed in.
pub fn player_flinch(p: &mut crate::play::Play, mz: &mut client::mzanim::Mission, da: &sim::damage::DeathAnims, w: usize) {
    let cx = p.setup.ctx();
    let b = &mut p.player.body;
    let r: Result<Option<i32>, String> = (|| {
        let st = b.damage_stance(&cx)?;
        let anim = da.pick_damage(w, st, &mut || mz.draw());
        if anim == -1 {
            return Ok(None);
        }
        *cx.draws.borrow_mut() = Some(sim::machine::Draws::from_stream(sim::ai::Lcg(mz.ps.rand.state)));
        b.clone().flinch(&cx, anim)?;
        let n = cx.draws.borrow().as_ref().map_or(0, |d| d.taken);
        let v: Vec<i32> = (0..n).map(|_| mz.draw()).collect();
        *cx.draws.borrow_mut() = Some(sim::machine::Draws::values(b.weapon_id, &v));
        let pushed = b.flinch(&cx, anim);
        *cx.draws.borrow_mut() = None;
        Ok(pushed?.then_some(anim))
    })();
    match r {
        Ok(a) => eprintln!("[combat] the player: flinch {a:?} (where {w})"),
        Err(e) => eprintln!("[combat] the player: the flinch refused: {e}"),
    }
}
