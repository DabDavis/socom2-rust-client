//! Lane pworld3: the mission's ZAnim run with no record in the viewer's `--mission` (`client::mzfree`): the core,
//! IRIS/PARTICLE/WIND/INREGION/LIGHT and the mission cameras computed, OnMissionStart's `<name>_start` /
//! `<name>_ambient` activations made, every command a record fed refused (counted; the anim holds there), camera_jiggle's
//! effects node handed to `sim::camera`. The SEALs stand where the mission's start put them (the AI does not run).
//! Not modelled, said: the front end's valves (none: a record-free run has no front end before it).

use crate::Scene;

impl Scene {
    /// The mission's ZAnim with no record (CMission::ZAnimLoad / Start as `mz_start` does, no front-end valves), the
    /// SEALs from the computed start (`teams`: each SEAL's team mask and whether it is the player), the stream's state
    /// after the start's draws (`rand`). Whether it started.
    /// noise50.tif's pixel count (`CWorld::GetTexHandle("noise50.tif")`): RandomizeOverlay's and BitmapReticule::Init's
    /// draws (one a pixel).
    pub(crate) fn noise_pixels(&self) -> Option<u64> {
        let a = &self.engine.assets;
        let h = a.find_texture(b"noise50.tif")?;
        let t = a.libs.get((h >> 16) as usize)?.texdata.get((h & 0xFFFF) as usize)?;
        Some(t.width as u64 * t.height as u64)
    }

    pub(crate) fn world_start(&mut self, db: &str, seals: &[crate::mission::Seal], teams: &[(u32, bool)], rand: u64) -> bool {
        // (lane n24) an MP map's script is RUN/MP/<MAP>/MZANIM.ZAR (in its package): `/run/sp/` left every MP map's free
        // loop -- the target lists, the sightings, the script -- unstarted
        let (Some(mz), Some(cz)) = (
            ui::zanim::load(&mut self.files, &format!("/run/{}/{db}/mzanim.zar", crate::run_dir(db))),
            ui::zanim::load(&mut self.files, "/run/czanim.zar"),
        ) else {
            eprintln!("[pw] no mzanim.zar / czanim.zar: the mission's ZAnim not run");
            return false;
        };
        let Some(maps) = self.aimaps.clone() else {
            eprintln!("[pw] no AI maps: the mission's ZAnim not run");
            return false;
        };
        let Some(world) = self.world.as_mut() else { return false };
        // (lane loop2) a replay's valves (CMission::ReOpen_Load's: `Scene::replay_state`), else none
        // (lane n29) a LAN round's: the online game's (`lanremote::online_valves`)
        let carried = self.replay.as_ref().map_or_else(|| self.lan_valves.clone(), |r| r.valves.clone());
        let mut m = client::mzanim::Mission::new_typed(&mz, &cz, &carried, &mut world.tree, &mut self.engine.assets);
        m.set_image(&self.ovl.ftscore);
        m.set_aimaps(maps.clone());
        // lane pworld5: the world's altitude probe (CGrid::GetAltitude over a second LoadWorld): CAMERA_INDOORS from the
        // world camera's place (PLAYER_INDOORS waits for the player's own tick: `Free::player_inside`)
        // (lane n37) the same world's walls for OBJECT_MOTION (the shots' shells) and its materials
        if let Some((walls, alt, mats)) = client::mzanim::disc_collision(&mut self.files, db, &self.ovl.ftscore) {
            m.altitude = Some(alt);
            m.set_walls(walls);
            m.set_materials(mats);
        }
        if let Ok(p) = client::jukebox::load(&mut self.files, db) {
            m.set_playlists(p);
        }
        match client::mzanim::mission_cams(&mut self.files, db) {
            Ok(c) => m.missioncams = c,
            Err(e) => eprintln!("[pw] missioncams.rdr: {e}"),
        }
        // lane pworld6: CAMERA_PARAMS on the world's camera (CSaveLoad::Load's parameters): init_lens_fx's far plane is
        // the particle sources' m_distance
        if let Some(Ok(p)) = &world.camera {
            m.campar = Some(client::camparams::CamPar::new(p));
        }
        // lane pworld6: PlayMPEG (objectives' films) computed -- the player alive at the start; the film itself not
        // played (the port's ends at once: the next walk is the next call)
        m.mpeg = Some(client::mzfree::Mpeg { player_alive: Some(true), ..Default::default() });
        // lane pworld7: TRUE_COLOR_SCALE (the lens colours) and MESSAGE (the message queue) computed
        m.lens = Some(client::mzfree::Lens::default());
        // lane pworld8: the camera's switches and the mission's films (PlayCamera, HudTick) computed; the world's night
        // flag the films' lens swap reads
        m.film = Some(client::mzfree::Film { night: Some(world.night_mission), ..Default::default() });
        // lane aistate: each SEAL's m_aiParams (its vehicles.rdr entry's ai_params over its type's)
        // (lane n48) each entry's character type's sound names (m_arrSoundNames), for the voice queue
        let mut snd_names: std::collections::HashMap<Vec<u8>, Vec<Option<Vec<u8>>>> = Default::default();
        let rates: std::collections::HashMap<Vec<u8>, (gamez::chars::AiParams, bool, bool)> = {
            let dir = if db.starts_with("mp") { "run/mp" } else { "run/sp" };
            let v = self.files.open(&format!("{dir}/{db}/readerm.zar")).and_then(|f| gamez::zar::Zar::open(&f, 0, 1)).and_then(|z| {
                z.root.find(b"vehicles.rdr").and_then(|k| z.fetch(k)).and_then(gamez::rdr::create)
            });
            // (lane ai31) each entry's display name (the dead HUD's killer line)
            if let Some(v) = v.as_ref() {
                self.displays = sim::mstart::read_vehicles(v).into_iter().map(|e| (e.name, e.display)).collect();
            }
            let c = gamez::chars::read_rdr(&mut self.files, b"character.rdr")
                .map(|r| gamez::chars::Characters::open(&r, &mut gamez::chars::BodyIds::default()));
            if let (Some(v), Some(c)) = (v.as_ref(), c.as_ref()) {
                for e in sim::mstart::read_vehicles(v) {
                    if let Some(t) = c.find(&e.character) {
                        snd_names.insert(e.name.clone(), c.types[t].sounds.clone());
                    }
                }
            }
            match (v, c) {
                (Some(v), Some(c)) => sim::mstart::read_vehicles(&v)
                    .iter()
                    .filter_map(|e| Some((e.name.clone(), (sim::aware::params(e, &c)?, e.nosnooze, e.nofade))))
                    .collect(),
                _ => Default::default(),
            }
        };
        let ch = self.chars.as_ref();
        let free: Vec<client::mzfree::FreeSeal> = seals
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let child = ch.and_then(|ch| {
                    ch.seals.iter().map(|(p, _, _)| p.child).find(|&c| world.tree.children.get(c).is_some_and(|n| n.name == s.name.as_bytes()))
                });
                let (team, player) = teams.get(i).copied().unwrap_or((0, false));
                let ai_params = rates.get(s.name.as_bytes()).map(|x| x.0);
                let nosnooze = rates.get(s.name.as_bytes()).map(|x| x.1);
                let nofade = rates.get(s.name.as_bytes()).map(|x| x.2);
                client::mzfree::FreeSeal { name: s.name.as_bytes().to_vec(), team, player, pos: [s.matrix[12], s.matrix[13], s.matrix[14]], child, ai_params, alive: true, nosnooze, nofade }
            })
            .collect();
        let n = free.len();
        // (lane rand1) CCoreState::Init after LoadVehicles: CHUD::Init's BitmapReticule::Init fills noise50.tif's pixels
        // with rand() (one draw a pixel; HUD on: gopt[0]), OnMissionStart draws none, then SetOverlayTexture(noise50.tif)
        // runs RandomizeOverlay over the same texture -- the frame-0 stream starts 2 x 64 x 64 draws on (cb-die-1:
        // BitmapReticule 4,096 then RandomizeOverlay 4,096 between LoadVehicles' last draw and the first frame's)
        let noise = self.noise_pixels();
        let rand = match noise {
            Some(px) => client::tick::lcg_jump(rand, 2 * px),
            None => {
                eprintln!("[rand1] noise50.tif not loaded: CCoreState::Init's draws not taken (the stream parts)");
                rand
            }
        };
        // (lane n37) the record's last [ms] Zr before the mission (a LAN record's): the stream at the first frame is the
        // Zr's after its RandomizeOverlay -- the lobby's and the load's draws after LoadVehicles are wall-clock paced
        let rand = match self.pre_zr {
            Some((d, st, px)) => {
                let at = client::tick::lcg_jump(st, px);
                let mut s = rand;
                let n = (0..50_000_000u64).find(|_| {
                    let hit = s == at;
                    s = s.wrapping_mul(client::tick::LCG_A).wrapping_add(1);
                    hit
                });
                match n {
                    Some(n) => eprintln!("[n37] the stream at the mission's first frame from the record's [ms] Zr ({d} draws, {px} pixels): {n} draws on from the seed's walk (LoadVehicles' and the fills')"),
                    None => eprintln!("[n37] the record's [ms] Zr is not ahead of the seed's walk within 50 M draws: taken anyway"),
                }
                at
            }
            None => rand,
        };
        // (lane n37) the scheduler in two bands: the walk below entity_tick, the rest after the camera (`tick_late`)
        m.late_band = true;
        let types: Vec<Option<Vec<Option<Vec<u8>>>>> = free.iter().map(|s| snd_names.get(&s.name).cloned()).collect();
        m.start_free(free, maps, rand);
        let mission_rdr = gamez::chars::read_rdr(&mut self.files, b"mission.rdr");
        m.vocal = Some(client::vocal::Vocal::open(&mut self.files, db, mission_rdr.as_ref(), &types));
        m.noise_pixels = noise;
        // lane pworld12: CMission::LoadVehicles' CTurret::LoadTurrets and CVehicle::LoadVehicles (ai_turrets.rdr's and
        // ai_vehicles.rdr's definitions hooked up over the landmarks and the world), so RefreshTeamValves counts them
        let t = gamez::chars::read_rdr(&mut self.files, b"ai_turrets.rdr");
        let v = gamez::chars::read_rdr(&mut self.files, b"ai_vehicles.rdr");
        match (t, v, self.world.as_ref()) {
            (Some(t), Some(v), Some(w)) => {
                let (td, vd) = (sim::hookups::defs(&t, b"TURRET"), sim::hookups::defs(&v, b"VEHICLE"));
                let h: Vec<client::mzfree::Hookup> = sim::hookups::load(&w.landmarks, &w.tree, &td, &vd)
                    .into_iter()
                    .map(|(name, team, turret)| client::mzfree::Hookup { name, team, turret, alive: true })
                    .collect();
                eprintln!(
                    "[pw] the load's turrets and vehicles: {}",
                    h.iter().map(|h| format!("{} {:08x}{}", String::from_utf8_lossy(&h.name), h.team, if h.turret { " turret" } else { "" })).collect::<Vec<_>>().join(", ")
                );
                if self.lan_client {
                    m.set_lan_client();
                }
                m.set_hookups(h);
                // lane sense4: the turrets as the target lists read them (m_list's first entities)
                self.tlive = Some(crate::tlist::Live::new(sim::hookups::turret_ents(&w.landmarks, &w.tree, &td)));
            }
            _ => eprintln!("[pw] ai_turrets.rdr / ai_vehicles.rdr / the world not read: the team valves stay unknown"),
        }
        // lane pworld11: the load's valves (InitalizeTeamValves, each AI SEAL's Initalize, RefreshTeamValves)
        eprintln!(
            "[pw] the load's valves: {}",
            m.z.valves.iter().filter(|v| v.value != 0 || v.name.starts_with(b"aiteam")).map(|v| format!("{}={}", String::from_utf8_lossy(&v.name), v.value)).collect::<Vec<_>>().join(" ")
        );
        // lane ai4: the AI's task commands through sim::aitask (the constants from OVL2)
        // lane aistate2: InitAi's difficulty -- the `ai_difficulty` valve (the front end's rank: ProceedAsLieutenant sets
        // 1), or 1 with none (this start runs no front end and opens no global_valves.rdr: none)
        let diff = m.z.valve_by_name(b"ai_difficulty").map(|i| m.z.valves[i].value as i16 as i32);
        if let (Some(f), Some(c)) = (m.free.as_mut(), sim::aitask::Consts::new(&self.ovl.zsealetc)) {
            // lane aistate3: data_0066AD00 (InitAi's FindAnimKind of the bored/suspicious/ready/conversation kinds)
            let c = match self.chars.as_ref().and_then(|ch| ch.cast.animsets.as_ref()) {
                Some(sets) => c.with_kinds(sets),
                None => {
                    eprintln!("[as] the anim sets not read: data_0066AD00 unknown (func_005605A0 refuses)");
                    c
                }
            };
            // (lane aibody16) the CQB anim types (AnimTypes' CQB, PistolCQB and the victim's falls: the kit's type table,
            // registered at run time) -- ai::ANIMATE's test of the played anim's kind
            let types = (|| {
                let builtin = client::seals::anim_type_names(&self.ovl)?;
                let motion = self.chars.as_ref()?.cast.motion.as_ref()?;
                let mut sets = gamez::animset::AnimSets::load(&mut self.files, &builtin, motion)?;
                sim::kit::item_variants(&mut sets, &self.ovl.zsealetc).ok()
            })();
            let c = match &types {
                Some(t) => c.with_types(t),
                None => {
                    eprintln!("[as] the anim type table not read: the CQB anim types unknown (ai::ANIMATE refuses)");
                    c
                }
            };
            f.set_ai(c.with_difficulty(diff));
            // (lane aibody15) the shot-at state's data (data_0064FDE8, data_0064FF60)
            f.shotat_k = sim::shotat::Consts::new(&self.ovl.zsealetc);
            // (lane ai28) the AIs' looks carried from InitAiBrain's ClearLook (`mstart::made`'s brain look: the words the
            // constructors leave to the heap -- the pad and m_look_data_mdir -- taken as 0; ClearLook writes the flags)
            f.scan = sim::scan::Consts::new(&self.ovl.zsealetc);
            // (lane aibody16) the look's constants for the walk's ai::LOOKAT (its look and its End's ClearLook(3))
            if let (Some(c), Some(sc)) = (f.ai_consts.as_mut(), f.scan) {
                c.look = Some(sc.look);
            }
            f.scan_side = self.ovl.zsealetc.at(0x0065_0DD0, 4).map_or(f32::NAN, |b| f32::from_le_bytes(b.try_into().unwrap()));
            for (i, s) in f.seals.iter().enumerate() {
                // (lane aibody18) a Navy SEAL's too: InitAiBrain runs for team 2 as for any AI (its follow's SetHideLook,
                // PreTick's target look, EventTick's look and ScanTick write the same words)
                if let (Some(Some(k)), Some(Ok(l))) = (f.ctls.get_mut(i), self.ai_brain.get(&s.name)) {
                    k.look = Some(*l);
                    k.look_mode = Some(l.mode as u8);
                }
            }
            // lane sense4: InitAiBrain's view (the camera's reach: LoadWorld's m_mid_plane)
            match (sim::sense::ViewConsts::new(&self.ovl.zsealetc), self.world.as_ref()) {
                (Some(vc), Some(w)) => f.set_view(&vc, sim::play::world_mid_plane(w)),
                _ => eprintln!("[sn] the AI's view not set up (no view constants or world)"),
            }
            // lane ai8: the follow's tunings
            f.follow.consts = sim::followtick::Consts::new(&self.ovl.zsealetc);
        }
        self.mz = Some(m);
        eprintln!("[pw] the mission's ZAnim started with no record: {n} SEALs in its census");
        true
    }

    /// (lane ai3) Whether AI `i`'s sensing is computed this frame (its sightings and its hearing), as its StateTick asks.
    fn sense_of(&self, i: usize) -> Result<(), String> {
        let sight = match self.tlive.as_ref().map(|l| (l.seeded, &l.sight_lost)) {
            Some((true, lost)) => match lost.get(&i) {
                Some(e) => Err(format!("the sightings: {e}")),
                None => Ok(()),
            },
            _ => Err("the sightings (the target lists not live)".to_string()),
        };
        match (sight, self.hear.of(i)) {
            (Ok(()), Ok(())) => Ok(()),
            (Err(a), Ok(())) => Err(format!("{a} (hearing computed: nothing)")),
            (Ok(()), Err(b)) => Err(format!("{b} (the sightings computed: none)")),
            (Err(a), Err(b)) => Err(format!("{a}; {b}")),
        }
    }

    /// (lane ai22) What the target state reads of AI `i`: its own target (the lists'), StayPut (its kit's sniper rifle;
    /// not a Navy SEAL in a region of kind 6 at its cell), m_718 (the constructor's 0 until a round hits it); `clock`
    /// theMission's as its Tick reads it.
    fn target_view(&self, f: &client::mzfree::Free, aimaps: Option<&sim::aimap::AiMaps>, clock: f32, i: usize) -> Result<client::mzfree::TargetView, String> {
        let l = self.tlive.as_ref().ok_or("the target lists not live")?;
        let tg = l.own_tg(i);
        let navy = client::mzfree::loaded_team(&f.seals[i]) & 2 != 0;
        let body = self.followers.iter().find(|x| x.idx == i && x.refused.is_none()).ok_or("the AI's body (its kit)")?;
        let kit = &body.play.player.body.kit;
        let sniper = kit.cur().is_some_and(|w| sim::zoom::id_type(w.id) == 101) && kit.cur_item_has_ammo();
        let pos = f.follow.bodies.get(&i).map(|b| b.pos).ok_or("the AI's place (no body)")?;
        let region6 = if navy {
            false
        } else {
            let maps = aimaps.ok_or("the AI maps")?;
            let c = maps.location(pos).ok_or("the AI's cell (m_mapLocValid) off the maps: its last not carried")?;
            maps.maps().any(|mp| mp.regions.iter().any(|r| r.kind == 6 && r.contains(c)))
        };
        let hit = self.combat.as_ref().map(|c| c.hit.contains(&i));
        Ok(client::mzfree::TargetView {
            valid: tg.valid,
            held: tg.held(),
            since: sim::target::time_since_last_sighting(clock, tg.time_lost_sight),
            pos: (tg.ent != 0).then_some(tg.pos),
            stay_put: sniper || region6,
            // (lane aibody11) m_underfire's value, func_00572240's takes carried (Ctl::underfire); a hit's
            // (HandleEvent's AIE_WEPHIT take) is not
            m718: (hit == Some(false)).then(|| f.ctls.get(i).and_then(|k| k.as_ref()).map_or(0.0, |k| k.underfire.value)),
            full_auto: kit.cur().map(|w| w.max_fire_mode >= 3),
            last_pos: (tg.ent != 0).then_some(tg.last_pos),
            seal: if tg.ent != 0 { l.census_of(tg.ent) } else { None },
        })
    }

    /// A frame of the walk at `dt` from the camera `cam` (the last frame's); the anims' instances put on the grid.
    /// (lane aibody7) the snoozer's inputs: the player's view as its last frame left it, the census places, the limits
    pub(crate) fn snooze_in_now(&mut self) {
        let si = (|| -> Result<client::mzfree::SnoozeIn, String> {
            let l = self.tlive.as_ref().ok_or("the target lists not set up")?;
            if let Some(r) = &l.player.lost {
                return Err(format!("the player's sightings: {r}"));
            }
            let (cone, targets) = l.player.snap.clone().ok_or("the player's view cone not yet set (its first PreTick)")?;
            let limits = self.snooze_limits.ok_or("theMission's AI limits (mission.rdr) not read")?;
            Ok(client::mzfree::SnoozeIn { cone, targets, places: l.ins.iter().map(|x| x.pos).collect(), limits })
        })();
        if let Some(f) = self.mz.as_mut().and_then(|m| m.free.as_mut()) {
            f.snooze_in = Some(si);
        }
    }

    pub(crate) fn world_tick(&mut self, dt: f32, cam: [f32; 16]) {
        // lane pworld5: the AI SEALs' bodies ticked on as far as computed; lane ai5: each SEAL's frame from the walk's
        // AI (asleep: ticked on; awake or its controller refused: refused once, holding its last frame)
        // lane ai7: each awake AI's state frame (CSealCtrlAi::Tick's StateTick: the script's on its anim) before its
        // body; the alertness is lane sense's (not computed: a script's band refuses its controller)
        {
            // lane aistate: the alertness's run-down is ours; its inputs -- the sightings (SensorTick's RequestRay from
            // the AI's head to the target's neck, answered by the DI pool frames later: the free loop's AIs are unposed
            // and the pool's batching unmodelled) and hearing (EventTick over the event pool, unwritten) -- are not
            // lane sense4: the sightings computed (none asked) while no enemy came within the AI's sight range
            // (`tlist.rs`: Live::ai_sight); hearing still record-only
            // lane sense5: hearing computed (`hear.rs`: the event pool and each AI's EventTick walks) while it meets nothing
            // lane aibody3: the sightings computed through the sensor ray's frame (`tlist.rs`: ai_sight, rays_pre_tick,
            // ai_sense_tick) while they ask no reaction of the AI
        }
        // (lane aibody14) the hearing runs in the sensing pass now (`collide_seen`: hear_pool, then each AI's EventTick
        // inside its SensorPreTick)
        // (lane aibody7) the snoozer's inputs: the player's view as its last frame left it, the census places, the limits
        self.snooze_in_now();
        if let Some(mut mz) = self.mz.take() {
            // (lane aibody3) the sightings are computed through the ray's frame; (lane aibody4) OnSetTargetVisible's reactions
            // that write the alertness, the CTargets and the own target are applied (`Live::react`): an AI is lost to the
            // alertness only where its sightings are refused (`Live::sight_lost`)
            // (lane ai3) each AI's whole PreTick in turn, as entity_pre_tick runs them: its sensing (`sense_pass`'s
            // `SensePart::Ai`) at its turn in the walk's ai_tick, then its StateTick -- what its state reads of its sensing
            // (whether computed, its own target) taken after its own sensing; then the rest of the sensing frame. The
            // stream's place at each AI's end kept (`Mission::ai_slots`: the bodies' picks)
            let clock0 = mz.free.as_ref().map_or(0.0, |f| f.follow.clock);
            let n = mz.free.as_ref().map_or(0, |f| f.seals.len());
            let views: std::cell::RefCell<Vec<Result<client::mzfree::TargetView, String>>> = std::cell::RefCell::new(match mz.free.as_ref() {
                Some(f) => (0..n).map(|i| self.target_view(f, mz.aimaps.as_ref(), f.follow.clock + dt, i)).collect(),
                None => vec![],
            });
            let senses: std::cell::RefCell<Vec<Result<(), String>>> = std::cell::RefCell::new((0..n).map(|i| self.sense_of(i)).collect());
            // (the stream's state at the first AI's turn, each AI's end past it, the AI running and the draws then)
            let mut s0: Option<(u64, u64)> = None;
            let mut ends: Vec<u64> = vec![0; n];
            let mut cur: Option<(usize, u64)> = None;
            {
                let me = &mut *self;
                let mut pre_ai = |seat: client::mzfree::Seat, f: &mut client::mzfree::Free, maps: Option<&sim::aimap::AiMaps>, r: &mut client::particles::Rand| {
                    use client::mzfree::Seat;
                    let (_, d0) = *s0.get_or_insert((r.state, r.draws));
                    // (lane n49) the sensing at its place inside AI i's PreTick (after the target look)
                    let i = match seat {
                        Seat::Sense(i) => i,
                        Seat::Turn(_) | Seat::End => {
                            if let Some((p, _)) = cur.take() {
                                // (lane ai5) AI p's body's PreTick half, its picks before the next AI's sensing
                                me.body_turn(p, f, maps, r);
                                if let Some(e) = ends.get_mut(p) {
                                    *e = r.draws - d0;
                                }
                            }
                            if let Seat::Turn(i) = seat {
                                cur = Some((i, 0));
                            }
                            return;
                        }
                    };
                    // (lane n50) the sensing reads theMission's clock past CMission::Tick's += dT, as the views beside it do:
                    // OnSetTargetVisible's m_unk20 at a fresh sighting is that clock (cb-shoot-5: SEAL 6 sees the player at
                    // 1515, unk20 35.510765 -- the frame start's was 35.493984, a frame old, and 0x800 came a frame early).
                    // N50_CLOCK0=1: the lane's control (the frame start's), deleted at merge
                    let ck = if std::env::var("N50_CLOCK0").is_ok() { clock0 } else { f.follow.clock };
                    me.sense_pass(crate::follow::SensePart::Ai(i), f, maps, r, ck);
                    // the view and the sensing's answer its StateTick reads (the clock as the Tick reads it: past += dT)
                    if let Some(v) = views.borrow_mut().get_mut(i) {
                        *v = me.target_view(f, maps, f.follow.clock, i);
                    }
                    if let Some(v) = f.views.get_mut(i) {
                        *v = views.borrow()[i].clone();
                    }
                    if let Some(v) = senses.borrow_mut().get_mut(i) {
                        *v = me.sense_of(i);
                    }
                };
                mz.ai_tick(
                    dt,
                    &|i| senses.borrow().get(i).cloned().unwrap_or_else(|| Err("the sightings (the target lists not live)".to_string())),
                    &|i| views.borrow().get(i).cloned().unwrap_or_else(|| Err("the target lists not live".into())),
                    &mut pre_ai,
                );
            }
            mz.ai_slots = s0.map(|(s, _)| (s, ends));
            // (lane ai3) the rest of the sensing frame, after every AI's PreTick
            if let Some(f) = mz.free.as_mut() {
                let mut r = mz.ps.rand;
                let ck = if std::env::var("N50_CLOCK0").is_ok() { clock0 } else { f.follow.clock };
                self.sense_pass(crate::follow::SensePart::Rest, f, mz.aimaps.as_ref(), &mut r, ck);
                mz.ps.rand = r;
            }
            // (lane ai28) the pursuits' func_0060A5B0 on the own targets
            if let Some(f) = mz.free.as_mut() {
                let ups = std::mem::take(&mut f.last_pos_updates);
                if let Some(l) = self.tlive.as_mut() {
                    for i in ups {
                        l.update_last_pos(i);
                    }
                }
            }
            self.mz = Some(mz);
        }
        let frames = self.ai_frames();
        self.ai_bodies_tick(dt, &|n| frames.get(n).cloned().unwrap_or_else(|| Err("not in the walk's census".into())));
        // (lane aiframe1) the controllers' outs as their PreTicks left them (before the walk)
        let pre_outs = self.mz.as_ref().and_then(|m| m.free.as_ref()).map(|f| f.follow.outs.clone()).unwrap_or_default();
        self.walk_stopped.clear();
        let Some(m) = self.mz.as_mut() else { return };
        let Some(world) = self.world.as_mut() else { return };
        if let Err(e) = m.tick_free(&mut world.tree, &mut self.engine.assets, dt, Some(cam)) {
            eprintln!("[pw] the walk: {e}");
        }
        // (lane aifirst) the film's SetAiEnabled in the walk's frame (its pops' teleports this frame's bodies take)
        m.film_ai_enabled();
        // (lane aiframe1) an out the walk dropped (StopThrottles after the controller's PreTick): the body's PreTick took it
        // before the walk ran -- cb-shoot-3 frame 1: the woken enemies' mode-1 turn (thr[2] 1/15 from thg 2) stepped and
        // turned their bodies (anim 16) though the film's SetAiEnabled(false) zeroed m_throttle in the same frame's walk
        if let Some(f) = m.free.as_ref() {
            for (i, o) in pre_outs {
                if !f.follow.outs.contains_key(&i) {
                    self.walk_stopped.insert(i, o);
                }
            }
        }
        // lane pworld6: the camera's parameters as the walk's CAMERA_PARAMS left them, for the frame's RenderWorld
        if let Some(c) = &m.campar {
            world.camera = Some(Ok(c.params()));
        }
        // the anims' instances on the grid (as zanim_compute)
        for i in 0..world.tree.children.len() {
            let c = &world.tree.children[i];
            if !c.name.ends_with(b":zanim_instance") {
                continue;
            }
            if m.nodes.detached.contains(&i) {
                world.cells.remove(i);
                continue;
            }
            let (mm, bb) = (c.matrix(), if c.ty() == 3 { c.children.first().map(|x| x.bbox()).unwrap_or([0.0; 6]) } else { c.bbox() });
            world.cells.remove(i);
            world.cells.insert(i, &mm, &bb);
        }
        if let Some(f) = m.free.as_ref() {
            for (fr, n) in f.events.iter().filter(|(fr, _)| *fr == f.walks) {
                eprintln!("[pw] walk {fr}: {n} runs");
            }
        }
        // lane pworld7: the walk's particles to the frame (the record's path does this from `rec_frame`, which a
        // record-free run never has): the particles' texture list (m_dyntexlist, the alpha buffer's) and the buffer
        // Particle::Render filled, each texture by its name in the manager's table
        if self.rec_frame.is_none()
            && std::env::var_os("PW_NOPARTICLES").is_none()
            && let Some(m) = self.mz.as_ref()
            && let Some(tm) = self.pipe.textures.texmgr()
        {
            tm.particles = m.ps.dyn_tex.iter().filter_map(|n| tm.handle(n)).collect();
            let mut missing = 0;
            let elems: Vec<pkt::frame::PElem> = m
                .drawn
                .as_ref()
                .map(|(_, d)| {
                    d.iter()
                        .map(|e| pkt::frame::PElem {
                            draw_type: e.draw_type,
                            tint: e.tint,
                            tex: e.tex.as_deref().and_then(|n| {
                                let id = tm.handle(n).and_then(|h| tm.tex[h].lib).map(|(l, i)| (l as u32) << 16 | i as u32);
                                missing += id.is_none() as usize;
                                id
                            }),
                            color: e.color,
                            scale: e.scale,
                            depth: e.depth,
                            m10: e.m10,
                            pos: e.pos,
                            streak: Some(e.streak),
                        })
                        .collect()
                })
                .unwrap_or_default();
            if missing > 0 {
                eprintln!("[pw] {missing} particles' textures not in the manager's table");
            }
            if std::env::var_os("PW_PARTICLES_DBG").is_some() {
                eprintln!(
                    "[pw] walk {}: {} particles to the frame, {} textures in the list; {:?}",
                    m.drawn.as_ref().map_or(0, |d| d.0),
                    elems.len(),
                    tm.particles.len(),
                    elems.iter().map(|e| (e.draw_type, e.tex, e.pos, e.scale, e.color[3])).collect::<Vec<_>>()
                );
            }
            self.pipe.particles = elems;
        }
    }

    /// The walk's counts so far: the commands computed, the activations, the refusals by kind.
    pub(crate) fn world_report(&self) {
        let Some(m) = self.mz.as_ref() else { return };
        let Some(f) = m.free.as_ref() else { return };
        eprintln!("[pw] {} walks, {} commands computed; activations {:?}", f.walks, m.stats.computed, m.stats.activated);
        let carried = f.ctls.iter().filter(|k| k.as_ref().is_some_and(|k| k.look.is_some())).count();
        eprintln!("[ai28] looks carried at the end {carried}; {:?}; side {}", f.look_counts, f.scan_side);
        if let Some(c) = &m.campar {
            let p = &c.cam.p;
            use pkt::camera::p as w;
            eprintln!("[pw] CAMERA_PARAMS: {} begins, {} ticks; the camera's planes {} / {} / {}, fog {} - {}", c.begins, c.ticks, p[w::NEAR], p[w::MID], p[w::FAR], p[w::FOG_NEAR], p[w::FOG_FAR]);
        }
        let live = (0..m.ps.sources.len()).filter(|&s| m.ps.live_source(s)).count();
        eprintln!(
            "[pw] particles: {} sources made, {} live; Particle::Render's buffer at walk {}: {} elements",
            m.ps.sources.len(),
            live,
            m.drawn.as_ref().map_or(0, |d| d.0),
            m.drawn.as_ref().map_or(0, |d| d.1.len())
        );
        if let Some(p) = &m.mpeg {
            eprintln!("[pw] PlayMPEG: {} pushed, {} done; films {:?} (not played: the port's end at once)", p.calls.0, p.calls.1, p.films);
        }
        if let Some(l) = &m.lens {
            eprintln!("[pw] TRUE_COLOR_SCALE: {} ticks, the lens colours {:?}; MESSAGE: {:?} (queued: the HUD's drawing not written)", l.ticks, l.color, l.messages);
        }
        if let Some(fl) = &m.film {
            eprintln!(
                "[pw] films: played {:?}, {} skips, {} clean-ups, {} refused by the game's rule; the camera's dynamics {} (switch commands {:?}), the region test {}, the controllers {}, the AI {}, the menu state {}",
                fl.played, fl.skips, fl.cleanups, fl.refused_by_game, if fl.dynamics { "held" } else { "RELEASED" }, fl.ticks, fl.region_test, fl.ctrl_switch, fl.ai_enabled, fl.menu
            );
        }
        if let Some(l) = &m.lens {
            eprintln!("[pw] SCALE_COLOR: {} commands; the light tints {:?} (target {:?}, time {})", l.scale_ticks, l.tint[0], l.tint_target[0], l.tint_time);
        }
        eprintln!("[pw] refused (frames x anims holding there): {:?}", f.refused);
        // lane ai6: each AI SEAL's controller at the end -- asleep, awake (its tick not run record-free), or refused
        // (the first thing asked of it this side does not compute), counted by reason
        let mut ai: std::collections::BTreeMap<String, usize> = Default::default();
        for s in f.seals.iter().filter(|s| !s.player) {
            let k = match (f.ai_awake(&s.name), f.ai_refused(&s.name)) {
                (Some(false), _) => "asleep".to_string(),
                // (lane aibody25) the label said "tick not run record-free" since lane ai6: every awake controller's frame
                // is run (`Free::ai_tick`); one whose frame gives no throttles is counted idle by name (`[ab25]`)
                (Some(true), _) => "awake (its frame run)".to_string(),
                (None, Some(r)) => format!("refused: {r}"),
                (None, None) => "no controller".to_string(),
            };
            *ai.entry(k).or_default() += 1;
        }
        eprintln!("[pw] the AI controllers: {ai:?}");
        // lane ai8: the follow's state per follower (CAiSFollow::Tick up to its steps) and the player's snake path
        for (i, fr) in &f.follow.fronts {
            let st = &f.follow.states[i];
            eprintln!(
                "[pw] follow {}: {fr:?} m_76 {} goal {:?} m_114 {} off {:?}",
                String::from_utf8_lossy(&f.seals[*i].name),
                st.m76,
                st.goal,
                st.dist_goal,
                st.off
            );
        }
        let sn = &f.follow.snake;
        eprintln!("[pw] the player's snake path: {} points, m_length {}, the player's cell {:?}", sn.points.len(), sn.length, f.follow.valid);
    }
}
