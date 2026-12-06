//! Lane pplayer: `sim::play` -- the player's frame closed on its own state -- run on the records'
//! pads from a seed frame and held to the record frame by frame. SOCOM_PLAY_RECS (colon-separated
//! record directories) overrides the default list; PLAY_FRAMES limits the frames run per record.
//! Prints each comparison's first divergent frame; asserts nothing past the run not refusing
//! before its first ticked frame (the table in the README is this test's output).

mod common;
use sim::play::{Input, Player, Setup, Statics};
use sim::record;

thread_local! {
    /// The jump control: m_action_selection 0x80 (an action offered that bars the jump).
    static NO_JUMP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The aim control: the camera's SetAimPointW calls not fed (the aim left as PreTick leaves it).
    static NO_AIM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The prone control: TickAimPitch's limits not tilted by the ground.
    static NO_TILT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The air control: func_0059B870's root follow skipped.
    static NO_FOLLOW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The dive control (lane pplayer11): func_00584B00 answered false.
    static NO_DIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// PostPreTick's crosswise controls (`Player::ctl_ppt`).
    static CTL_PPT: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    /// The reticle cast here (lane pplayer4): CheckDIShoot from the record's Ac line, not its Ap
    /// lines fed; 1 on, 2 on with the eye's ray cast from the last frame's camera (the control).
    static CAST: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    /// The cast's calls compared with the record's Ap lines (frames, equal), the last run's.
    static CAST_N: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
    /// The frames whose rays were compared as a prone strafe's / a roll's (the last run's).
    static CROSS_N: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
    /// The fire control (lane pplayer5): m_258's bit 0 fed clear at both reads (the shot withheld).
    static NO_FIRE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The ground control (lane pplayer5): m_1344 and m_inside not kept by func_0059B440's stand.
    static NO_GROUND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The pause control (lane pplayer6): the controller's PreTick run on frames the body does not
    /// tick (the game paused: CSealCtrl::PreTick returns at once there).
    static PAUSE_CTRL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// (lane pplayer7) The player as created (`Player::created`): the run starts BEFORE the record's
    /// first frame and ticks it too (PLAY_START=created).
    static CREATED: std::cell::RefCell<Option<sim::play::Created>> = const { std::cell::RefCell::new(None) };
    /// (lane pplayer9) The game camera's setup for a run from the creation: the peek's decay, the views'
    /// presets and two VU0s (the camera's, the world's) -- `sim::camera` run after the player's tick.
    /// (lane pplayer10) SeeFarther's factors (M51's mission.rdr and OVL1's static).
    static SEE: std::cell::Cell<Option<sim::camera::SeeFactors>> = const { std::cell::Cell::new(None) };
    /// (lane pplayer10) The world camera's mid plane as LoadWorld leaves it (`play::world_mid_plane`).
    static MID: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
    /// (lane hud4) The record's `[hd] K` lines by zVid's frame number: (dT, the inputs after ` in`, the
    /// burst count) -- TickReticule's reads (dT >= 0) and each Recoil's line (dT -1).
    static HDK: std::cell::RefCell<std::collections::HashMap<u32, Vec<(f32, sim::play::RetIn, i32)>>> = std::cell::RefCell::new(Default::default());
    /// (lane hud4) The ret comparison's controls' counts (equal frames under each): GetStance(false), m_60 0.
    static HDK_CTL: std::cell::Cell<(usize, usize, usize)> = const { std::cell::Cell::new((0, 0, 0)) };
    /// (lane pplayer16) The death camera's statics and the record's `[cb] Dc` / `[cb] Dp` lines by frame (camera_rec's).
    static DEATHK: std::cell::Cell<Option<sim::deathcam::DeathK>> = const { std::cell::Cell::new(None) };
    static DEADREC: std::cell::RefCell<std::collections::HashMap<usize, (Vec<String>, Option<([f32; 3], [f32; 3], [f32; 16], u8)>)>> = std::cell::RefCell::new(Default::default());
    /// (lane pplayer16) The head-turn control: UpdateDeathCamState's func_00594600 (TickAimPitch on the player) not run.
    static NO_HEADTURN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// (lane pplayer16) The dead-tick control: the dead body ticked as a living one (`Player::ctl_dead_ticks`).
    static DEAD_TICKS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static CAMSET: std::cell::RefCell<Option<(f32, Option<[([f32; 3], [f32; 3]); 5]>, sim::body::Vu0, sim::body::Vu0)>> = const { std::cell::RefCell::new(None) };
}

/// (lane pplayer10) The camera's probes against the live world, each asked compared with the
/// record's next camera `[di]` line (the `c` group): the ends, then every hit's place and flag word.
struct Probes<'a, 'w> {
    w: sim::camera::CollideWorld<'a, 'w>,
    lines: std::collections::VecDeque<sim::collide::DiLine>,
    first: Option<String>,
}

impl Probes<'_, '_> {
    fn check(&mut self, what: &str, from: [f32; 3], to: [f32; 3], mine: &[sim::camera::CamHit]) {
        if self.first.is_some() {
            return;
        }
        let Some(d) = self.lines.pop_front() else {
            self.first = Some(format!("{what} {from:?} -> {to:?}: none in the record"));
            return;
        };
        let b = |p: [f32; 3]| p.map(f32::to_bits);
        if b(d.set.tail) != b(from) || (d.kind != b'A' && b(d.set.tip) != b(to)) {
            self.first = Some(format!("{what} {from:?} -> {to:?}, the record's {} {:?} -> {:?}", d.kind as char, d.set.tail, d.set.tip));
            return;
        }
        let ours: Vec<_> = mine.iter().map(|h| (b(h.pos), h.flags)).collect();
        let theirs: Vec<_> = d.hits.iter().map(|h| (b(h.pos), h.flags)).collect();
        if ours != theirs {
            self.first = Some(format!(
                "{what} {from:?} -> {to:?}: ours {:?} the record's {:?}",
                mine.iter().map(|h| (h.pos, h.flags, h.seal)).collect::<Vec<_>>(),
                d.hits.iter().map(|h| (h.pos, h.flags, String::from_utf8_lossy(&h.node).into_owned(), h.index)).collect::<Vec<_>>()
            ));
        }
    }
}

impl sim::camera::CamWorld for Probes<'_, '_> {
    fn intersects(&mut self, from: [f32; 3], to: [f32; 3], chars: bool, camera_flag: bool) -> Vec<sim::camera::CamHit> {
        let h = self.w.intersects(from, to, chars, camera_flag);
        self.check("chord", from, to, &h);
        h
    }
    fn feelers(&mut self, tail: [f32; 3], tips: [[f32; 3]; 4], mask: u32, chars: bool, camera_flag: bool) -> [Vec<sim::camera::CamHit>; 4] {
        let h = self.w.feelers(tail, tips, mask, chars, camera_flag);
        for k in 0..4 {
            self.check("feeler", tail, tips[k], &h[k]);
        }
        h
    }
    fn altitude(&mut self, p: [f32; 3]) -> Vec<sim::camera::CamHit> {
        self.w.altitude(p)
    }
}

/// The effects matrix the record's camera matrix implies over ours (`rec = eff * ours`, ours rigid),
/// as camera_record.rs: the translation row's rounding zeroed.
fn implied(ours: &[f32; 16], rec: &[f32; 16]) -> [f32; 16] {
    let m = ours;
    let mut o = [0f32; 16];
    for i in 0..3 {
        for j in 0..3 {
            o[4 * i + j] = m[4 * j + i];
        }
    }
    for j in 0..3 {
        o[12 + j] = -(m[12] * o[j] + m[13] * o[4 + j] + m[14] * o[8 + j]);
    }
    o[15] = 1.0;
    let mut e = sim::camera::mul_matrix(&o, rec);
    for k in 12..15 {
        if e[k].abs() < 1e-3 {
            e[k] = 0.0;
        }
    }
    e
}

type Gear = [Option<([f32; 3], [f32; 4])>; 3];

const UNIT: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

fn bits<const N: usize>(a: &[f32; N]) -> [u32; N] {
    a.map(f32::to_bits)
}

#[derive(Default)]
struct Cmp {
    n: usize,
    same: usize,
    first: Option<(usize, String)>,
}

impl Cmp {
    fn check(&mut self, frame: usize, ok: bool, why: impl FnOnce() -> String) {
        self.n += 1;
        if ok {
            self.same += 1;
        } else if self.first.is_none() {
            self.first = Some((frame, why()));
        }
    }
}

/// (lane pplayer7) The player as its creation leaves it: the entry's character type (the custom
/// UiCharType1 for the front end's loadout: items 62 and 16), made and bound at the unit matrix
/// (`gamez::chars::Cast`), its parts `aipose::created_parts` with the kit's first frame; the kit as
/// PostCreateSeal / PostSetupItems leave it (`sim::kit::Kit::created`).
#[allow(clippy::too_many_arguments)]
fn created_player(files: &mut gamez::files::Files, ovl: &overlay::Overlays, eng: &mut gamez::world::Engine, world: &gamez::world::World, st: &Statics, rec: &record::Record, me: &sim::mstart::Placed, gear: Gear, wl: &ui::equip::Weapons) -> sim::play::Created {
    let builtin = gamez::animset::builtin_names(&|a, n| ovl.zsealetc.at(a, n).map(|b| b.to_vec())).expect("names");
    let rdr = gamez::chars::read_rdr(files, b"character.rdr").expect("character.rdr");
    let mut cast = gamez::chars::Cast::open(&rdr);
    cast.motion = gamez::motion::Motion::load(files, "m51");
    cast.animsets = gamez::animset::AnimSets::load(files, &builtin, cast.motion.as_ref().unwrap());
    cast.weapons = wl.list.iter().map(|x| (x.name.clone(), x.id, x.model.clone())).collect();
    let name = |id: u8| wl.list.iter().find(|w| w.id == id).map(|w| w.name.clone()).expect("the item's name");
    let ty = cast.chars.create_custom(b"UiCharType1", &me.character, vec![(name(62), None, 0, 0), (name(16), None, 0, 0)]).expect("the custom type");
    let unit: [f32; 16] = std::array::from_fn(|k| if k % 5 == 0 { 1.0 } else { 0.0 });
    let made = cast.make(&mut eng.assets, world, ty, &me.name, gamez::chars::Control::Player, &unit).expect("made");
    let mut bound = made.clone();
    bound.orient_bind(cast.motion.as_ref().unwrap(), false).expect("the bind");
    let kit: Vec<Option<[f32; 16]>> = made.kit.iter().map(|n| n.as_ref().map(|n| n.matrix())).collect();
    let mut parts = sim::aipose::created_parts(&made, &bound, false);
    sim::aipose::kit_first_frame(&mut parts, &made.items, &kit, gear).expect("the kit's first frame");
    parts.gear = gear;
    // the record's part names against the made SEAL's
    for (id, parent, n) in &rec.parts {
        let mine = parts.parts.get(*id as usize).and_then(|p| p.as_ref()).map(|p| (p.parent, p.name.clone()));
        if mine != Some((*parent, n.clone())) {
            println!("created: part {id} {n} (parent {parent}) is {mine:?} here");
        }
    }
    // the kit (lane pplayer7): `Kit::created` over the loadout's items -- the front end's DEPLOY
    // choice, an input here: the record's first W line's ids (the s8 records trace none: no kit, as
    // their seed has none)
    for k in 0..2 {
        let mine = format!("{:?}", sim::pad::StickType::new_game(k));
        assert_eq!(rec.stick_types[k].map(|t| format!("{t:?}")).as_deref(), Some(mine.as_str()), "stick {k}: the new game's stick type is not the record's P line");
    }
    let kit = match rec.frames.iter().find_map(|f| f.kit[0].as_ref()) {
        Some(l) if !st.kit_weapons.is_empty() => {
            let items: Vec<(sim::kit::KitWeapon, i32, i32)> = l
                .items
                .iter()
                .map(|it| {
                    let w = st.kit_weapons.iter().find(|x| x.id as i32 == it.id).copied().expect("the item in zweapon.rdr");
                    let e = wl.list.iter().find(|x| x.id as i32 == it.id).expect("the item");
                    (w, e.ammo_capacity, e.num_mags)
                })
                .collect();
            sim::kit::Kit::created(&items, st.kit_buttons.expect("the layout's buttons")).expect("Kit::created")
        }
        _ => sim::kit::Kit::default(),
    };
    sim::play::Created { parts, place: me.pos, quat: me.quat, aim_pitch: None, kit, aim_on: rec.frames.iter().any(|f| !f.aim.is_empty()), first_frame: made.items.first().map(|&i| if gamez::chars::fire_class(i) == 1 { 1 } else { 2 }) }
}

#[test]
fn play_records() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_PLAY_RECS").unwrap_or_else(|_| {
        ["s8-walk-1", "s8-turn-1", "s8-stance-1", "s8-move-1", "s8-slope-1", "s8-wall2-1", "s8-wall2-2", "s20-weapon-4", "s8-jump-1", "p6-pstrafe-1"]
            .map(|r| format!("{home}/.cache/socom-sim/{r}"))
            .join(":")
    });
    let limit: usize = std::env::var("PLAY_FRAMES").ok().and_then(|v| v.parse().ok()).unwrap_or(usize::MAX);
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with("/m51.zdb"))
        .expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut eng = gamez::world::Engine::new();
    let world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    // the kit's weapon models (func_0054E8F0's ray, UpdateAimParams): the rifle and the pistol of
    // M51's loadout as the front end's pad leaves it -- items 62 and 16 (the weapon records' W lines
    // on the same pad; the s8 records trace no kit)
    let wz = gamez::zar::Zar::open(&files.disc_file("run/zweapon.zar").expect("ZWEAPON.ZAR"), 0, 1).expect("ZWEAPON.ZAR");
    let wl = ui::equip::Weapons::read(&gamez::rdr::create(wz.fetch(wz.root.find(b"zweapon.rdr").expect("zweapon.rdr")).unwrap()).unwrap());
    let model = |id: u8| wl.list.iter().find(|w| w.id == id).map(|w| w.model.clone());
    common::require_records("play_record", &recs);
    // lane pplayer2: the rifle's and the pistol's gear poses (SetPartAsGear: character.rdr's), the swap's end
    let crdr = gamez::chars::read_rdr(&mut files, b"character.rdr").expect("character.rdr");
    let gear = sim::pose::gear_of(&gamez::chars::Characters::open(&crdr, &mut gamez::chars::BodyIds::default()));
    // lane pplayer2: the kit's weapon list (zweapon.rdr, ZWepReader::ReadWeapon; weapon_record's),
    // the max range by ZWepReader's WorldScaled (OVL1 0x3DFE10)
    let scale = f32::from_le_bytes(ovl.ftscore.at(0x3DFE10, 4).expect("OVL1").try_into().unwrap());
    let kit_weapons: Vec<sim::kit::KitWeapon> = if std::env::var("PLAY_KIT").is_ok_and(|v| v == "0") {
        vec![]
    } else {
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
    };
    // lane pplayer2: the player's place as LoadVehicles makes it (sim::mstart: vehicles.rdr, the AI
    // map's start cell, GetDirQuat), on several seeds -- the player's entry has one start, so the
    // place is the seed's for none of them; SOCOM_PLAY_FROM=record seeds from the record's frame instead
    let maps = sim::aimap::AiMaps::load(&mut files, "m51", &ovl.zsealetc).expect("aimaps.mps");
    let z = files.open("run/sp/m51/readerm.zar").and_then(|f| gamez::zar::Zar::open(&f, 0, 1)).expect("readerm.zar");
    let v = z.root.find(b"vehicles.rdr").and_then(|k| z.fetch(k)).and_then(gamez::rdr::create).expect("vehicles.rdr");
    let entries = sim::mstart::read_vehicles(&v);
    let placed = |seed: u32| -> Vec<sim::mstart::Placed> {
        let mut l = sim::ai::Lcg::srand(seed);
        let s2 = l.rand() as u32;
        let mut l = sim::ai::Lcg::srand(s2);
        sim::mstart::load_vehicles(&entries, &maps, 0, &mut l, &|_| true)
            .into_iter()
            .filter_map(|o| if let sim::mstart::Outcome::Placed(p) = o { Some(p) } else { None })
            .collect()
    };
    let at37 = placed(37);
    let me = at37.iter().find(|p| p.player).expect("the player's entry placed");
    for seed in [0u32, 1, 12345, 0xdead_beef] {
        let o = placed(seed);
        let m = o.iter().find(|p| p.player).expect("the player's entry placed");
        assert_eq!((bits(&m.pos), bits(&m.quat)), (bits(&me.pos), bits(&me.quat)), "the player's start drawn by the seed ({seed})");
    }
    let from_record = std::env::var("SOCOM_PLAY_FROM").is_ok_and(|v| v == "record");
    let place = (!from_record).then_some((me.pos, me.quat));
    // the negative control: the start put at another SEAL's place (its cell and turn): the run must differ
    let other = at37.iter().find(|p| !p.player && bits(&p.pos) != bits(&me.pos)).expect("another SEAL");
    let ctl_place = (other.pos, other.quat);
    let ctl = place.is_some();
    let ctl_dir = recs.split(':').next().unwrap_or_default().to_string();
    let mut ctl_ok = None;
    println!("LoadVehicles' player: {:?} {:?} (seeds 37, 0, 1, 12345, 0xdeadbeef alike); the control at {}'s {:?}", me.pos, me.quat, String::from_utf8_lossy(&other.name), other.pos);
    let mut all_ok = true;
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let mut rec = record::parse_with_di(&String::from_utf8_lossy(&log));
        // (lane pplayer15) a record with no PN line (p13-lift-1, p14-lift-1, p14-lift-2: traced without the
        // parts) left Setup::load's motion bound to the kit's slots alone -- the skeleton never posed, the root
        // part held at its creation's place, so Tick_0's func_0059B870 never followed the fall anim's root (the
        // port's 5.09 drop the frame after the lift). From the creation the names are the made SEAL's, as
        // Setup::load_created's (the viewer's); PLAY_PN=0 leaves them out (the control)
        if rec.parts.is_empty() && std::env::var("PLAY_START").is_ok_and(|v| v == "created") && !std::env::var("PLAY_PN").is_ok_and(|v| v == "0") {
            let tmp = Setup::load(&mut files, &ovl, &world, &eng.assets, "m51", &rec, &[62, 16], &model).expect("the setup");
            let tcx = tmp.ctx();
            let tst = tmp.statics(&tcx);
            let c = created_player(&mut files, &ovl, &mut eng, &world, &tst, &rec, me, gear, &wl);
            rec.parts = c.parts.parts.iter().flatten().map(|p| (p.id, if p.parent == -2 { -1 } else { p.parent }, p.name.clone())).collect();
            println!("{dir}: no PN line -- the parts named from the creation ({})", rec.parts.len());
        }
        HDK.with(|h| *h.borrow_mut() = hd_k(&String::from_utf8_lossy(&log)));
        // (lane pplayer16) the death camera's lines (UpdateDeathCamState before / after, GetDeadCamPoints' outputs)
        DEADREC.with(|d| {
            let text = String::from_utf8_lossy(&log);
            let kept: String = text.lines().filter(|l| l.starts_with("[sim] F ") || l.starts_with("[cb] D")).flat_map(|l| [l, "\n"]).collect();
            *d.borrow_mut() = sim::camera_rec::frames(&kept).into_iter().filter(|f| !f.dc.is_empty() || f.dp.is_some()).map(|f| (f.n, (f.dc, f.dp))).collect();
        });
        drop(log);
        let mut setup = Setup::load(&mut files, &ovl, &world, &eng.assets, "m51", &rec, &[62, 16], &model).expect("the setup");
        setup.kit_weapons = kit_weapons.clone();
        let cx = setup.ctx();
        let st = setup.statics(&cx);
        if std::env::var("PLAY_START").is_ok_and(|v| v == "created") {
            let c = created_player(&mut files, &ovl, &mut eng, &world, &st, &rec, me, gear, &wl);
            // (lane pplayer7) the setup with no record: its anim types and layout the record's
            let s2 = Setup::load_created(&mut files, &ovl, &world, &eng.assets, "m51", &c.parts, &[62, 16], &model).expect("the record-free setup");
            for (k, v) in &rec.types {
                assert_eq!(s2.types.get(k), Some(v), "the anim type {k}: InitializeAnimNames' is not the record's T line's");
            }
            assert_eq!(Some(s2.layout.bytes()), rec.layout.as_ref().map(|k| k[..19].to_vec()), "controller.rdr's Default is not the record's K line");
            assert_eq!(s2.kit_buttons, setup.kit_buttons);
            println!("record-free setup: {} anim types the record's, the layout Default", rec.types.len());
            CREATED.with(|x| *x.borrow_mut() = Some(c));
            let peek = sim::camera::Camera::peek_decay_rate(&mut files).expect("cam_peek_decay_rate");
            let presets = if std::env::var("PLAY_PRESETS").is_ok_and(|v| v == "0") { None } else { sim::camera::Camera::view_presets(&mut files) };
            let v = || sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
            CAMSET.with(|x| *x.borrow_mut() = Some((peek, presets, v(), v())));
            SEE.with(|x| x.set(sim::camera::SeeFactors::load(&mut files, &ovl, "m51")));
            DEATHK.with(|x| x.set(sim::deathcam::DeathK::read(&|a| ovl.ftscore.at(a, 4).map(|b| f32::from_le_bytes(b.try_into().unwrap())))));
            MID.with(|x| x.set(sim::play::world_mid_plane(&world)));
        }
        let mats = &setup.mats;
        let mut col = sim::collide::Collide::new(&world, &eng.assets);
        col.materials = Some(mats);
        let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
        // (lane pplayer10) PLAY_CAST=1 with PLAY_START=created: the reticle cast here from the record's
        // camera (its Ac line, the scope's mid plane included) in place of the Ap lines' feed
        let cast_created = CREATED.with(|c| c.borrow().is_some()) && std::env::var("PLAY_CAST").is_ok_and(|v| v == "1");
        if cast_created {
            CAST.with(|c| c.set(1));
        }
        all_ok &= run_one(dir, &rec, &st, &mut col, &mut vu0, limit, place, gear);
        if cast_created {
            let (cn, cs) = CAST_N.with(|c| c.get());
            println!("the reticle cast here (created) on {dir}: {cs} of {cn} frames' SetAimPointW calls equal");
            CAST.with(|c| c.set(0));
        }
        // lane pplayer11's dive control: func_00584B00 answered false on a record that dives (the hard press
        // running goes prone as a still SEAL's) -- the run must differ
        if dir.contains("p11-dive") {
            NO_DIVE.with(|c| c.set(true));
            let ok = run_one(dir, &rec, &st, &mut col, &mut vu0, limit, place, gear);
            NO_DIVE.with(|c| c.set(false));
            println!("dive control (func_00584B00 false) on {dir}: the run {}", if ok { "AGREES" } else { "differs, as it must" });
            assert!(!ok, "the dive control's run agreed with the record");
        }
        // (lane pplayer16) the after-death controls on a record whose player dies (its death camera's lines): the death
        // camera's head turn not run (func_00594600), the dead body ticked as a living one -- each run must differ
        if rec.frames.iter().any(|f| f.hp.is_some_and(|h| !h.alive)) && CREATED.with(|c| c.borrow().is_some()) {
            for (cell, what) in [(&NO_HEADTURN, "the death camera's head turn not run"), (&DEAD_TICKS, "the dead body ticked as a living one")] {
                cell.with(|c| c.set(true));
                let ok = run_one(dir, &rec, &st, &mut col, &mut vu0, limit, place, gear);
                cell.with(|c| c.set(false));
                println!("after-death control ({what}) on {dir}: the run {}", if ok { "AGREES" } else { "differs, as it must" });
                assert!(!ok, "the after-death control's run agreed with the record: {what}");
            }
        }
        // (lane pplayer7) from the creation: the negative control -- CZKit::FirstFrame's take-over not
        // run (the first PreTick's three weighted picks become two): the run must differ; the other
        // controls are the seeded run's (PLAY_START unset)
        if CREATED.with(|c| c.borrow().is_some()) {
            CREATED.with(|c| c.borrow_mut().as_mut().unwrap().first_frame = None);
            let ok = run_one(dir, &rec, &st, &mut col, &mut vu0, limit.min(60), place, gear);
            println!("created control (FirstFrame's take-over not run) on {dir}: the run {}", if ok { "AGREES" } else { "differs, as it must" });
            assert!(!ok, "the created control's run agreed with the record");
            CREATED.with(|c| *c.borrow_mut() = None);
            continue;
        }
        let cross = CROSS_N.with(|c| c.get());
        // lane pplayer2's kit control: the record's reload (frame 974) and swaps with the kit held
        // from the seed (no weapon list: the kit off) -- the run must differ
        if !kit_weapons.is_empty() && {
            // (lane pplayer5) where the kit's line changes (a record that never reloads or swaps
            // cannot tell the kit run from the kit held)
            let mut ks = rec.frames.iter().filter_map(|f| f.kit[3].as_ref());
            let k0 = ks.next().cloned();
            // (lane pplayer6) a round fired or an item changed: p6-pstrafe-1's line changes only in its
            // pause (the weapon state, the delays) and no compared value reads that
            ks.any(|k| k0.as_ref().is_some_and(|k0| k.items != k0.items || k.selected != k0.selected || k.shot != k0.shot))
        } {
            let cx = setup.ctx();
            let mut st = setup.statics(&cx);
            st.kit_weapons = &[];
            let ok = run_one(dir, &rec, &st, &mut col, &mut vu0, limit, place, gear);
            println!("kit control (the kit not run) on {dir}: the run {}", if ok { "AGREES" } else { "differs, as it must" });
            assert!(!ok, "the kit control's run agreed with the record");
        }
        // lane pplayer5's ground control: m_1344 not kept on a record whose ground normal changes
        {
            let mut ns = rec.frames.iter().filter_map(|f| f.phases[4].as_ref().and_then(|e| e.pq.as_ref()).map(|q| q.m_1344.map(f32::to_bits)));
            let first = ns.next();
            if ns.any(|x| Some(x) != first) {
                NO_GROUND.with(|c| c.set(true));
                let ok = run_one(dir, &rec, &st, &mut col, &mut vu0, limit, place, gear);
                NO_GROUND.with(|c| c.set(false));
                println!("ground control (m_1344 held from the seed) on {dir}: the run {}", if ok { "AGREES" } else { "differs, as it must" });
                assert!(!ok, "the ground control's run agreed with the record");
            }
        }
        // (lane pplayer6) the pause control: the controller run while the body does not tick, on a
        // record whose pause opens with a throttle up (the a line before an untick frame) -- the run
        // must differ
        if rec.frames.windows(2).any(|w| {
            let (a0, a1) = (w[0].phases[0].as_ref(), w[1].phases[0].as_ref());
            a0.is_some_and(|a| a.do_post_tick == Some(true) && a.thr.is_some_and(|t| t.iter().any(|x| *x != 0.0))) && a1.is_some_and(|a| a.do_post_tick == Some(false))
        }) {
            PAUSE_CTRL.with(|c| c.set(true));
            let ok = run_one(dir, &rec, &st, &mut col, &mut vu0, limit, place, gear);
            PAUSE_CTRL.with(|c| c.set(false));
            println!("pause control (the controller run while paused) on {dir}: the run {}", if ok { "AGREES" } else { "differs, as it must" });
            assert!(!ok, "the pause control's run agreed with the record");
        }
        // lane pplayer5's fire control: m_258's bit 0 fed clear on a record that pulls the trigger
        // (the shot withheld: its round, its kick) -- the run must differ
        if !kit_weapons.is_empty() && rec.frames.iter().any(|f| f.kit[3].as_ref().and_then(|k| k.trigger.as_ref()).is_some_and(|t| t.trigger == 2)) {
            NO_FIRE.with(|c| c.set(true));
            let ok = run_one(dir, &rec, &st, &mut col, &mut vu0, limit, place, gear);
            NO_FIRE.with(|c| c.set(false));
            println!("fire control (m_258's bit 0 clear: the shot withheld) on {dir}: the run {}", if ok { "AGREES" } else { "differs, as it must" });
            assert!(!ok, "the fire control's run agreed with the record");
        }
        // lane pplayer3's aim control: the camera's SetAimPointW calls not fed on a record that
        // traces the aim -- the run must differ
        if rec.frames.iter().any(|f| !f.aim.is_empty()) {
            NO_AIM.with(|c| c.set(true));
            let ok = run_one(dir, &rec, &st, &mut col, &mut vu0, limit, place, gear);
            NO_AIM.with(|c| c.set(false));
            println!("aim control (the reticle's SetAimPointW not fed) on {dir}: the run {}", if ok { "AGREES" } else { "differs, as it must" });
            assert!(!ok, "the aim control's run agreed with the record");
            // lane pplayer4: the reticle cast here -- CheckDIShoot from the record's camera (its Ac
            // line), the SetAimPointW calls computed and held to its Ap lines; the control casts
            // from the last frame's camera
            // the far plane the viewer hands the cast: the world's CAMERA_PARAMS (LoadWorld's), every
            // Ac line's on M51 (the mission's ZAnim and SeeFarther leave it on these records)
            let wmid = sim::play::world_mid_plane(&world).expect("the world's camera key");
            let mids: std::collections::BTreeSet<u32> = rec.frames.iter().flat_map(|f| f.shoot.iter()).filter_map(|l| if let record::ShootLine::Enter { mid, .. } = l { Some(mid.to_bits()) } else { None }).collect();
            println!("the world's m_mid_plane {wmid}; the record's Ac lines' {:?}", mids.iter().map(|b| f32::from_bits(*b)).collect::<Vec<_>>());
            assert!(mids.len() == 1 && mids.contains(&wmid.to_bits()), "the world's mid plane is not the record's");
            CAST.with(|c| c.set(1));
            let ok = run_one(dir, &rec, &st, &mut col, &mut vu0, limit, place, gear);
            let (cn, cs) = CAST_N.with(|c| c.get());
            println!("the reticle cast here on {dir}: {cs} of {cn} frames' SetAimPointW calls equal; the run {}", if ok { "agrees" } else { "DIFFERS" });
            assert!(ok && cn > 0 && cs == cn, "the cast reticle differs from the record's");
            CAST.with(|c| c.set(2));
            let ok = run_one(dir, &rec, &st, &mut col, &mut vu0, limit, place, gear);
            CAST.with(|c| c.set(0));
            println!("cast control (the last frame's camera) on {dir}: the run {}", if ok { "AGREES" } else { "differs, as it must" });
            assert!(!ok, "the cast control's run agreed with the record");
        }
        // lane pplayer3's prone control: the prone aim's limits not tilted by the ground on a record
        // that goes prone
        if dir.ends_with("s8-move-1") || dir.ends_with("s8-stance-1") {
            NO_TILT.with(|c| c.set(true));
            let ok = run_one(dir, &rec, &st, &mut col, &mut vu0, limit, place, gear);
            NO_TILT.with(|c| c.set(false));
            println!("prone control (the limits not tilted) on {dir}: the run {}", if ok { "AGREES (the tilt unexercised)" } else { "differs" });
            // (measured: it agrees on both -- the aim pitch never leaves the prone limits on these
            // records, tilted or not: the tilt unexercised, reported, not asserted)
            let _ = ok;
        }
        // lane pplayer4's PostPreTick controls on the records that strafe and roll prone: the roll's
        // probes not turned by m_260, the strafe's put on the other side -- each run must differ
        if dir.contains("s8-wall2") {
            let (sn, rn) = cross;
            println!("PostPreTick crosswise on {dir}: {sn} strafing frames, {rn} rolling (rays compared)");
            for (bit, what, n) in [(1u8, "the roll not turned (m_260 the unit)", rn), (2, "the strafe's other side", sn)] {
                if n == 0 {
                    continue;
                }
                CTL_PPT.with(|c| c.set(bit));
                let ok = run_one(dir, &rec, &st, &mut col, &mut vu0, limit, place, gear);
                CTL_PPT.with(|c| c.set(0));
                println!("PostPreTick control ({what}) on {dir}: the run {}", if ok { "AGREES" } else { "differs, as it must" });
                assert!(!ok, "the PostPreTick control's run agreed with the record: {what}");
            }
        }
        // lane pplayer2's jump control: the controller's jump barred (m_action_selection 0x80) on a
        // record that jumps -- the run must differ
        if dir.ends_with("s8-jump-1") {
            NO_JUMP.with(|c| c.set(true));
            let ok = run_one(dir, &rec, &st, &mut col, &mut vu0, limit, place, gear);
            NO_JUMP.with(|c| c.set(false));
            println!("jump control (the jump barred) on {dir}: the run {}", if ok { "AGREES" } else { "differs, as it must" });
            assert!(!ok, "the jump control's run agreed with the record");
            // lane pplayer3's air control: func_0059B870's root follow skipped (m_alt not moved by
            // the root's drop under bit 9) -- the run must differ
            NO_FOLLOW.with(|c| c.set(true));
            let ok = run_one(dir, &rec, &st, &mut col, &mut vu0, limit, place, gear);
            NO_FOLLOW.with(|c| c.set(false));
            println!("air control (no root follow) on {dir}: the run {}", if ok { "AGREES" } else { "differs, as it must" });
            assert!(!ok, "the air control's run agreed with the record");
        }
        if ctl && dir == ctl_dir {
            ctl_ok = Some(run_one(dir, &rec, &st, &mut col, &mut vu0, limit.min(200), Some(ctl_place), gear));
        }
    }
    assert!(all_ok, "a record's run differs from the port's (see above)");
    // (the place control is the seeded run's: PLAY_START=created runs its own control per record)
    if ctl && !std::env::var("PLAY_START").is_ok_and(|v| v == "created") {
        println!("negative control (the start at another SEAL's place): the run {}", if ctl_ok == Some(false) { "differs, as it must" } else { "AGREES" });
        assert_eq!(ctl_ok, Some(false), "the negative control's run agreed with the record");
    }
}

/// The frame's batch (the `[di]` B lines after phase line `seen`) of sets of type `ty`, without
/// the player's own, and the place of the player's first among them.
/// (lane hud4) The `[hd] K` lines (socom-port lane hud3's format: `... in <velM> <velR> <m_60> <airborne>
/// <m_1350> <stance> <burst> <eb8>`), by frame.
fn hd_k(log: &str) -> std::collections::HashMap<u32, Vec<(f32, sim::play::RetIn, i32)>> {
    let mut out: std::collections::HashMap<u32, Vec<_>> = Default::default();
    let h = |x: &str| record::hexf(x).unwrap_or(f32::NAN);
    for l in log.lines() {
        let Some(r) = l.strip_prefix("[hd] K ") else { continue };
        let t: Vec<&str> = r.split_ascii_whitespace().collect();
        let Some(i) = t.iter().position(|x| *x == "in") else { continue };
        if t.len() < i + 15 || t[i + 14] != "0" {
            continue;
        }
        let g = |k: usize| h(t[i + k]);
        let ri = sim::play::RetIn {
            vel_m: [g(1), g(2), g(3)],
            vel_r: [g(4), g(5), g(6)],
            m_60: g(7),
            airborne: t[i + 8] == "1",
            m_1350: [g(9), g(10), g(11)],
            stance: t[i + 12].parse().unwrap_or(-9),
        };
        out.entry(t[0].parse().unwrap_or(0)).or_default().push((h(t[1]), ri, t[i + 13].parse().unwrap_or(-9)));
    }
    out
}

fn ret_bits(r: &sim::play::RetIn) -> ([u32; 10], bool, i32) {
    let v = [r.vel_m[0], r.vel_m[1], r.vel_m[2], r.vel_r[0], r.vel_r[1], r.vel_r[2], r.m_60, r.m_1350[0], r.m_1350[1], r.m_1350[2]];
    (v.map(f32::to_bits), r.airborne, r.stance)
}

fn companions(f: &record::Frame, seen: usize, ty: u32) -> (Vec<sim::collide::Set>, usize) {
    let mut out = vec![];
    let mut at = None;
    for (s, l) in &f.di {
        if *s != seen {
            continue;
        }
        let Some(x) = sim::collide::parse_di(l, false) else { continue };
        if x.kind != b'B' || x.set.ty() != ty {
            continue;
        }
        if x.set.ignore.as_deref() == Some(b"player".as_slice()) {
            at.get_or_insert(out.len());
        } else {
            out.push(x.set);
        }
    }
    let at = at.unwrap_or(out.len());
    (out, at)
}

/// (lane pplayer16) The death camera's fields a `[cb] Dc` line prints that are written by the time they are read (the
/// flash's three once a flash set them): state, time, timer, flash counter, the rumble's eight, allow / auto, killed,
/// killer -- as bits.
fn dc_fields(c: &sim::deathcam::DeathCam) -> Vec<u32> {
    let mut v = vec![c.state as u32, c.time.to_bits(), c.timer.to_bits(), c.flashcounter as u32];
    if c.flashcounter > 0 || c.state > 2 {
        v.extend([c.fade_out, c.faded, c.fade_in].map(f32::to_bits));
    }
    v.extend([c.next_rumble_time, c.next_rumble_time_scaler].map(f32::to_bits));
    v.push(c.rumble_counter as u32);
    v.extend([c.rumble_timer, c.rumble_time, c.rumble_time_scaler, c.rumble_power, c.rumble_power_scaler].map(f32::to_bits));
    v.extend([c.allow_control as u32, c.auto as u32, c.killed.map_or(u32::MAX, |x| x), c.killer.map_or(u32::MAX, |x| x)]);
    v
}

/// The same fields off the record's line (deathview_record's parse).
fn dc_line(l: &str) -> Vec<u32> {
    let t: Vec<&str> = l.split_whitespace().collect();
    let at = |tag: &str| t.iter().position(|x| *x == tag).unwrap() + 1;
    let h = |i: usize| sim::record::hexf(t[i]).unwrap().to_bits();
    let i = |i: usize| t[i].parse::<i32>().unwrap() as u32;
    let (fd, rb) = (at("fd"), at("rb"));
    let st = i(at("st"));
    let fc = i(at("fc"));
    let mut v = vec![st, h(at("t")), h(at("tm")), fc];
    if fc > 0 || st > 2 {
        v.extend([h(fd), h(fd + 1), h(fd + 2)]);
    }
    v.extend([h(rb), h(rb + 1), i(rb + 2), h(rb + 3), h(rb + 4), h(rb + 5), h(rb + 6), h(rb + 7)]);
    v.extend([i(at("al")), i(at("au")), i(at("kd")), i(at("kr"))]);
    v
}

fn run_one(dir: &str, rec: &record::Record, st: &Statics, col: &mut sim::collide::Collide, vu0: &mut sim::body::Vu0, limit: usize, place: Option<([f32; 3], [f32; 4])>, gear: Gear) -> bool {
    // the seed: the mission's start (sim::play::mission_start, the first frame the machine ticks),
    // placed where LoadVehicles puts the player (sim::mstart) -- or the record's own frame
    let Some(at) = sim::play::mission_start(rec).filter(|&i| i + 1 < rec.frames.len()) else {
        println!("{dir}: no frame to seed from");
        return false;
    };
    let created = CREATED.with(|c| c.borrow().clone());
    let from_created = created.is_some();
    let first = if from_created { at } else { at + 1 };
    let mut p = match (place, created) {
        (_, Some(c)) => {
            println!("{dir}: started from the creation (Player::created), the record's frame {} ticked", rec.frames[at].n);
            Player::created(st, c).unwrap_or_else(|e| panic!("{dir}: Player::created: {e}"))
        }
        (Some((pos, quat)), None) => {
            // (the moved start's first_y sets three heights: the template's first tick leaves them equal)
            if let Some(e) = rec.frames[at].phases[4].as_ref() {
                let alt = e.pp.as_ref().map(|pp| pp.alt.to_bits());
                assert!(e.pos[1].to_bits() == e.alt_pos[1].to_bits() && alt == Some(e.pos[1].to_bits()), "{dir}: the first tick's heights differ: {:?} {:?} {alt:?}", e.pos, e.alt_pos);
            }
            let s = Player::start(rec, st, gear, pos, quat, None).unwrap_or_else(|| panic!("{dir}: the start frame lacks a group"));
            println!("{dir}: started at the mission's start, LoadVehicles' place {pos:?} {quat:?}: {}", if s.moved { "MOVED from the record's (a stand-in)" } else { "the record's place bit for bit" });
            s.player
        }
        (None, None) => Player::seed(rec, at, st, gear).unwrap_or_else(|| panic!("{dir}: the seed frame {} lacks a group", rec.frames[at].n)),
    };
    p.ctl_no_root_follow = NO_FOLLOW.with(|c| c.get());
    p.ctl_no_dive = NO_DIVE.with(|c| c.get());
    p.ctl_no_tilt = NO_TILT.with(|c| c.get());
    p.ctl_no_ground_keep = NO_GROUND.with(|c| c.get());
    p.ctl_ppt = CTL_PPT.with(|c| c.get());
    p.ctl_pause_ctrl = PAUSE_CTRL.with(|c| c.get());
    p.ctl_dead_ticks = DEAD_TICKS.with(|c| c.get());
    CROSS_N.with(|c| c.set((0, 0)));
    // (lane pplayer9) the game camera from the creation (CAppCamera's constructor, AttachTo's third view)
    let mut camset = CAMSET.with(|c| c.borrow_mut().take());
    let mut cam = camset.as_ref().map(|(peek, presets, _, _)| {
        let mut c = sim::camera::Camera::new(*peek, sim::camera::KindRule::Port).with_presets(*presets);
        c.attach_to(&p.node_matrix());
        // PLAY_SEE=0: the scope's factor not given (the control: the plane unknown from the zoom)
        c.see_factors = SEE.with(|x| x.get()).filter(|_| !std::env::var("PLAY_SEE").is_ok_and(|v| v == "0"));
        c
    });
    let mut cam_refused: Option<(usize, &'static str)> = None;
    // (lane pplayer16) the death camera (SetDeathState(1) inside GetTetherCamPoints once the player is down)
    let mut death_cam: Option<sim::deathcam::DeathCam> = None;
    // (lane pplayer16) CMission's fade to the mission's end (the death camera's FadeToEndMission; its task's tick at the
    // frame's start, ahead of the entities): EndMission's OnMissionEnd (the controller's input off) and ResetDeathCam
    let mut end_fade = sim::endfade::EndFade::default();
    let mut cam_after: Option<sim::camera::Camera> = None;
    let mut cam_prev_mat: Option<[f32; 16]> = None;
    let names = ["thr", "a.sthr", "b.velM", "b.nextQuat", "b.nextVelW", "b.f44", "c.f44", "d.gunner", "d.quat", "e.pos", "e.quat", "e.velW", "e.st", "e.alt", "draws", "e.altPos", "e.altNorm", "e.altFlags", "e.h1100", "down", "rays", "e.firepos", "pose.d", "look", "down.chars", "e.fall", "aim", "cast", "fire", "assist", "e.m1344", "gate", "cut", "ws", "zs", "cz", "cam.fp", "cam.tether", "cam.probes", "cam.mid", "hd.ret", "hd.recoil", "hp", "cam.dc", "cam.dp"];
    let mut cmp: Vec<Cmp> = names.iter().map(|_| Cmp::default()).collect();
    let mut ran = 0;
    let mut ticked = 0;
    let mut refused = None;
    let cast = (CAST.with(|c| c.get()) != 0).then_some(());
    CAST_N.with(|c| c.set((0, 0)));
    let mut prev_ac: Option<([f32; 3], [f32; 16], f32, bool, bool, i32)> = None;
    let (mut prev_scoped, mut next_scoped): (Option<bool>, Option<bool>) = (None, None);
    // (lane pplayer12) the record's health going into the frame and at its end
    let mut hp_in: Option<sim::record::Hp> = rec.frames[..=first].iter().rev().find_map(|f| f.hp);
    let mut hp_out = hp_in;
    for f in &rec.frames[first..] {
        let n0 = f.n;
        prev_scoped = next_scoped.take().or(prev_scoped);
        if ran >= limit {
            break;
        }
        let Some(pad) = &f.pad else { break };
        if let Some(sim::endfade::Ev::EndMission) = end_fade.tick(f.dt) {
            println!("frame {n0}: EndMission (the end fade's task): OnMissionEnd, ResetDeathCam");
            p.gate.input_enabled = false;
            if let Some(d) = death_cam.as_mut() {
                d.reset_death_cam();
            }
            if let Some(c) = cam.as_mut() {
                c.reset_death_cam();
            }
        }
        let ac = f.shoot.iter().find_map(|l| match l {
            record::ShootLine::Enter { from, mat, mid, net, auto_aim, reticule, .. } => Some((*from, *mat, *mid, *net, *auto_aim, *reticule)),
            _ => None,
        });
        let Some(a) = &f.phases[0] else {
            p.pad.tick(pad.raw, f.dt);
            continue;
        };
        let inp = Input {
            // (lane pplayer9) the record's O line (none before port pplayer9's trace)
            options: f.options,
            raw: pad.raw,
            state: pad.state.clone(),
            held: a.stance.as_ref().map_or(0.0, |s| s.held),
            dt: f.dt,
            ticks: a.do_post_tick == Some(true),
            switch: f.phases[1].as_ref().is_some_and(|b| b.switch == Some(true)),
            draws: Some([sim::machine::Draws::of(&f.variants, 0), {
                // (lane pplayer12) HandleLanding's plain rand() draws, the record's
                let mut d = sim::machine::Draws::of(&f.variants, 1);
                // (lane pplayer14) control PLAY_LAND_RAW=0: the draws withheld, the pick from the live stream
                if !std::env::var("PLAY_LAND_RAW").is_ok_and(|v| v == "0") {
                    d.raw = f.landing_rand.iter().copied().collect();
                }
                d
            }]),
            probes: companions(f, 3, 2),
            down: companions(f, 4, 1),
            // the HUD's and the pause menu's state the controller is handed (SetMenuState): the a
            // line's (the pad's `ms` lags it: s8-move-1 1404)
            menu: a.gate.as_ref().map(|g| g.menustate),
            // m_action_selection: none offered on M51's records' paths (the actions.rdr's not run)
            action_selection: if NO_JUMP.with(|c| c.get()) { 0x80 } else { 0 },
            // lane pplayer3: the camera's CheckDIShoot (after the e line): its SetAimPointW calls
            shoot: cast.and_then(|_| {
                let use_prev = CAST.with(|c| c.get()) == 2;
                let src = if use_prev { prev_ac.as_ref() } else { None }.or(ac.as_ref());
                src.map(|&(from, mat, mid, net, auto_aim, reticule)| sim::play::ShootCam {
                    from,
                    mat,
                    mid_plane: mid,
                    net,
                    auto_aim,
                    reticule,
                    assist: f.shoot.iter().find_map(|l| match l {
                        record::ShootLine::Assist { ret, out, .. } => Some(if *ret == -1 { None } else { Some(*out) }),
                        _ => None,
                    }),
                })
            }),
            aim_cam_z: ac.as_ref().map(|a| [a.1[8], a.1[9], a.1[10]]),
            aim_points: (!NO_AIM.with(|c| c.get()) && cast.is_none()).then(|| f.aim.iter().filter(|l| l.kind == 'p' && l.phase == 5).map(|l| (l.pt, l.norm, l.keep)).collect()),
            // lane pplayer2: the kit's inputs from the world, the record's W lines (PreTick's a, the
            // kit's Tick's d) -- mrun's feed
            fire: f.kit[0].as_ref().map(|k| {
                let (t0, t3) = (k.trigger.as_ref(), f.kit[3].as_ref().and_then(|k| k.trigger.as_ref()));
                let binocs = a.gate.as_ref().is_some_and(|g| g.binocs);
                // (lane pplayer5) m_258's bit 0, the aim's validity and func_005DEE90 computed (compared
                // below as `fire`); PLAY_FIRE=record feeds the record's (the earlier lanes' feed)
                let fed = std::env::var("PLAY_FIRE").is_ok_and(|v| v == "record");
                let off = NO_FIRE.with(|c| c.get());
                sim::play::FireFeed {
                    may_fire: if off { Some(false) } else { fed.then(|| t0.is_some_and(|t| t.may_fire)) },
                    tick_may_fire: if off { Some(false) } else { fed.then(|| t3.is_some_and(|t| t.may_fire)) },
                    target_sum: Some(k.wep.as_ref().map_or(0, |w| w.target_sum)),
                    // (lane pplayer9) IsZoomed && !IsUsingBinocs as the controller reads it -- BEFORE its
                    // zoom buttons (seal_control.cpp's ws, PreTick's start): the last frame's kit line,
                    // not this frame's W line (printed after PreTick: p9-zoom-2 390's press)
                    scoped: Some(prev_scoped.unwrap_or(k.wep.as_ref().is_some_and(|w| w.zoomed) && !binocs)),
                    aim_valid: if fed { t3.map(|t| t.aim_valid) } else { None },
                    aim_dot: if fed { t3.and_then(|t| t.aim_dot) } else { None },
                    infinite: t3.and_then(|t| t.infinite).unwrap_or(false),
                }
            }),
            ai: None,
            ai_look: None,
            ai_pitch: None,
            ai_stopped: false,
            ai_repel: None,
        };
        if ac.is_some() {
            prev_ac = ac;
        }
        // the kit's zoom as this frame leaves it (its last W line; the last gate's binoculars)
        if let Some(k) = f.kit.iter().rev().find_map(|k| k.as_ref()) {
            let binocs = f.phases.iter().rev().find_map(|ph| ph.as_ref().and_then(|x| x.gate.as_ref())).is_some_and(|g| g.binocs);
            next_scoped = Some(k.wep.as_ref().is_some_and(|w| w.zoomed) && !binocs);
        }
        ran += 1;
        if from_created && n0 != rec.frames[at].n && !p.look.lean {
            p.first_tick_done();
        }
        // (lane pplayer10) m_aim_point as the camera's tick finds it: the last CheckDIShoot's (the
        // feed's SetAimPointW calls run inside `tick` here, after the camera in the game);
        // FirstToThirdPersonTransition reads it (PLAY_CAM_AIMNOW=1: this frame's, the control)
        let aim_before = p.aim.point;
        // (lane pplayer12) the harness's lift (the port's PLAT_SIM_LIFT, NOT the game: TeleportTo(pos + H up, NULL) at
        // the frame's start); the health going in the record's (`Hp`: as it last changed), HandleFallingDamage's
        // reads (PLAY_HP=0: none -- a hurting landing refused, the control)
        if let Some(h) = f.lift {
            let mut q = p.pos;
            q[1] += h;
            p.teleport_pos(q);
            println!("frame {n0}: the harness's lift by {h} to {q:?}");
        }
        let hp_rec = |x: &sim::record::Hp| sim::damage::Health { ffc: x.ffc, max: x.max, armor: [0.0; 6], health: x.health, alive: x.alive };
        if !std::env::var("PLAY_HP").is_ok_and(|v| v == "0") {
            p.body.fall_health = hp_in.as_ref().map(hp_rec);
        }
        if let Some(x) = &f.hp {
            hp_out = Some(*x);
        }
        let o = match p.tick(st, col, vu0, &inp) {
            Ok(o) => o,
            Err(why) => {
                refused = Some((f.n, why));
                if std::env::var("PLAY_DUMP").is_ok() {
                    eprintln!("top at the refusal: {:#?}", p.body.stack.top());
                }
                break;
            }
        };
        let n = f.n;
        if from_created && n == rec.frames[at].n && std::env::var("PLAY_DBG").is_ok() {
            let st_of = |m: &sim::machine::Body| format!("state {} interp {} {} {:?}", m.stack.state, m.stack.interp1, m.stack.interp2, m.stack.blends.iter().map(|b| (b.anim_type, b.anims.iter().map(|a| (a.id, a.wt, a.frame)).collect::<Vec<_>>())).collect::<Vec<_>>());
            eprintln!("mine end: {}", st_of(&p.body));
            for k in 0..5 { if let Some(m) = &f.machine[k] { eprintln!("rec k{k}: {}", st_of(m)); } }
            eprintln!("rec variants {:?}", f.variants);
        }
        if std::env::var("PLAY_AT").is_ok_and(|v| v.parse() == Ok(n)) {
            eprintln!("record frame {n} is the player's tick {}", p.frames);
        }
        // (lane hud4) TickReticule's reads and the Recoils' burst counts against the record's [hd] K lines
        if let Some(ks) = HDK.with(|h| h.borrow().get(&f.frame_number).cloned()) {
            if let Some((_, theirs, _)) = ks.iter().find(|k| k.0 >= 0.0) {
                match &o.ret_in {
                    Some(mine) => {
                        cmp[40].check(n, ret_bits(mine) == ret_bits(theirs), || format!("{mine:?} the port's {theirs:?}"));
                        let mut c = HDK_CTL.with(|c| c.get());
                        c.0 += 1;
                        let st = sim::play::RetIn { stance: p.body.stack.state, ..*mine };
                        c.1 += (ret_bits(&st) == ret_bits(theirs)) as usize;
                        let m0 = sim::play::RetIn { m_60: 0.0, ..*mine };
                        c.2 += (ret_bits(&m0) == ret_bits(theirs)) as usize;
                        HDK_CTL.with(|x| x.set(c));
                    }
                    None => cmp[40].check(n, false, || format!("the kit's Tick not run here; the port's {theirs:?}")),
                }
            }
            let theirs: Vec<i32> = ks.iter().filter(|k| k.0 < 0.0).map(|k| k.2).collect();
            if !theirs.is_empty() || !o.recoils.is_empty() {
                cmp[41].check(n, theirs == o.recoils, || format!("{:?} the port's {theirs:?}", o.recoils));
            }
        }
        // (lane pplayer6) the gate computed at the mission's start (`sim::play::constructed_gate`, the
        // menu's state fed) against the a line's
        if let (true, Some(g)) = (p.gate_computed, f.phases[0].as_ref().and_then(|a| a.gate.as_ref())) {
            let mine = &p.gate;
            let same = mine.menustate == g.menustate && mine.input_enabled == g.input_enabled && mine.eb8 == g.eb8 && mine.zoom.to_bits() == g.zoom.to_bits() && mine.binocs == g.binocs && mine.scope == g.scope && mine.zoomval.to_bits() == g.zoomval.to_bits() && p.ctrl.look_latch as i32 == g.look_latch;
            cmp[31].check(n, same, || format!("{mine:?} (latch {}) the port's {g:?}", p.ctrl.look_latch));
        }
        // (lane pplayer6) the cut's fields computed at the mission's start (`sim::play::constructed_cut`)
        if let (true, Some(c)) = (p.gate_computed, f.phases[0].as_ref().and_then(|a| a.cut.as_ref())) {
            let m = &p.cut;
            let mine = (m.m_1368.to_bits(), m.m_f7c.to_bits(), m.stunned, m.carry, m.ladder);
            let theirs = (c.m_1368.to_bits(), c.m_f7c.to_bits(), c.stunned, c.carry, c.ladder);
            cmp[32].check(n, mine == theirs, || format!("{mine:?} the port's {theirs:?}"));
        }
        // (lane pplayer6) the ws fields computed from a mission start (m_interp1 the body's, the SEAL's
        // m_animate_footsteps, m_is_turning, m_weapon_id) against the b line's (after Tick)
        if let (true, Some(_), Some(w)) = (p.gate_computed, o.b.as_ref(), f.phases[1].as_ref().and_then(|b| b.ws.as_ref())) {
            let b = &p.body;
            let mine = (o.interp1_cnp.to_bits(), true, b.is_turning, b.weapon_id);
            let theirs = (w.interp1.to_bits(), w.animate_footsteps, w.is_turning, w.weapon_id);
            cmp[33].check(n, mine == theirs, || format!("{mine:?} the port's {theirs:?}"));
        }
        // (lane pplayer5) func_005AB1C0 on the record's target lists (`Aa`): no target there is flagged
        // 0x200 (seen), so the answer is none by the flag test alone -- the screen, the fog and the
        // range are not reached (the camera a unit stand-in, unread)
        for l in &f.shoot {
            if let record::ShootLine::Assist { targets, ret, .. } = l {
                let ts: Vec<sim::shoot::AssistTarget> = targets
                    .iter()
                    .map(|&(_, fl)| sim::shoot::AssistTarget { is_seal: true, flags: fl, ai: true, alive: true, team: 0, awake: true, pos: Some([0.0; 3]) })
                    .collect();
                let reached = ts.iter().any(|t| t.flags & 0x200 != 0);
                let cam = sim::shoot::AssistCam { w2screen: [0.0; 16], mat: [0.0; 16], fog_near: 0.0, fog_far: 0.0 };
                // a list with a seen target needs the targets' places, teams and the camera's
                // projection (not traced): not compared
                if !reached {
                    let got = matches!(sim::shoot::assist(&cam, &ts, 1, false, None, None), Ok(None));
                    cmp[29].check(n, got == (*ret == -1), || format!("func_005AB1C0 none {got} the port's {ret}"));
                }
            }
        }
        // (lane pplayer5) the fire inputs computed against the record's `tr` groups (a: PreTick's
        // m_258 read; d: the kit's Tick's m_258, m_aim_point_valid and func_005DEE90)
        if let Some(t) = f.kit[0].as_ref().and_then(|k| k.trigger.as_ref()) {
            if let Some(m) = o.may_fire[0] {
                cmp[28].check(n, m == t.may_fire, || format!("PreTick's m_258 {m} the port's {}", t.may_fire));
            }
        }
        if let Some(t) = f.kit[3].as_ref().and_then(|k| k.trigger.as_ref()) {
            if let Some(m) = o.may_fire[1] {
                cmp[28].check(n, m == t.may_fire, || format!("the kit's m_258 {m} the port's {}", t.may_fire));
            }
            if let Some(v) = o.aim_valid {
                cmp[28].check(n, v == t.aim_valid, || format!("m_aim_point_valid {v} the port's {}", t.aim_valid));
            }
            if let (Some(a), Some(b)) = (o.aim_dot, t.aim_dot) {
                cmp[28].check(n, a.to_bits() == b.to_bits(), || format!("func_005DEE90 {a:e} the port's {b:e}"));
            }
        }
        cmp[14].check(n, o.draws_diff.is_none(), || o.draws_diff.clone().unwrap_or_default());
        // (lane pplayer12) the health the tick leaves (HandleFallingDamage) against the record's at the frame's end
        if let (Some(mine), Some(t)) = (p.body.fall_health.take(), hp_out) {
            let same = mine.ffc.map(f32::to_bits) == t.ffc.map(f32::to_bits) && mine.health.to_bits() == t.health.to_bits() && mine.alive == t.alive;
            cmp[42].check(n, same, || format!("{:?} {} {} the port's {:?} {} {}", mine.ffc, mine.health, mine.alive, t.ffc, t.health, t.alive));
            if std::mem::take(&mut p.body.fall_death) {
                let ok = !t.alive && t.killer == 2 && t.kind == 253;
                println!("frame {n0}: the player killed by its landing (the port's killer {} kind {})", t.killer, t.kind);
                cmp[42].check(n, ok, || format!("a fall's death here, the port's killer {} kind {} alive {}", t.killer, t.kind, t.alive));
            }
        }
        hp_in = hp_out;
        if let Some(t) = a.thr {
            cmp[0].check(n, bits(&o.thr) == bits(&t), || format!("{:?} the port's {:?}", o.thr, t));
        }
        if let Some(s) = &o.a {
            cmp[1].check(n, bits(&s.sthr) == bits(&a.sthr), || format!("{:?} the port's {:?}", s.sthr, a.sthr));
        }
        if let (Some(s), Some(b)) = (&o.b, &f.phases[1]) {
            ticked += 1;
            cmp[2].check(n, bits(&s.vel_m) == bits(&b.vel_m), || format!("{:?} the port's {:?}", s.vel_m, b.vel_m));
            if let Some(mv) = &b.mv {
                cmp[3].check(n, bits(&o.next_quat) == bits(&mv.next_quat), || format!("{:?} the port's {:?}", o.next_quat, mv.next_quat));
                cmp[4].check(n, bits(&o.next_velw) == bits(&mv.next_velw), || format!("{:?} the port's {:?}", o.next_velw, mv.next_velw));
                cmp[5].check(n, bits(&o.f44) == bits(&mv.f44), || format!("{:?} the port's {:?}", o.f44, mv.f44));
            }
            if let Some(cmv) = f.phases[2].as_ref().and_then(|c| c.mv.as_ref()) {
                cmp[6].check(n, bits(&o.f44) == bits(&cmv.f44), || format!("{:?} the port's {:?}", o.f44, cmv.f44));
            }
            if let (Some(sd), Some(d)) = (&o.d, &f.phases[3]) {
                if let Some(pp) = &d.pp {
                    cmp[7].check(n, bits(&o.gunner) == bits(&pp.gunner_pos), || format!("{:?} the port's {:?}", o.gunner, pp.gunner_pos));
                }
                cmp[8].check(n, bits(&sd.quat) == bits(&d.quat), || format!("{:?} the port's {:?}", sd.quat, d.quat));
            }
        }
        if o.b.is_some() {
            let want: Vec<([u32; 3], [u32; 3])> = f
                .di
                .iter()
                .filter(|(s, _)| *s == 3)
                .filter_map(|(_, l)| sim::collide::parse_di(l, false))
                .filter(|x| x.kind == b'B' && x.set.ty() == 2 && x.set.ignore.as_deref() == Some(b"player".as_slice()))
                // (lane pplayer2) PostPreTick's probes are the 16-hit sets; a 32-hit set in the batch is
                // the kit's reticle ray (the weapon up: not cast here -- the aim's validity is the world's feed)
                .filter(|x| x.set.buf == 16)
                .map(|x| (bits(&x.set.tail), bits(&x.set.tip)))
                .collect();
            let mine: Vec<([u32; 3], [u32; 3])> = o.rays.iter().map(|(a, b)| (bits(a), bits(b))).collect();
            if o.ppt_strafe || o.ppt_roll {
                CROSS_N.with(|c| {
                    let (a, b) = c.get();
                    c.set((a + o.ppt_strafe as usize, b + o.ppt_roll as usize))
                });
            }
            cmp[20].check(n, mine == want, || format!("{:?}, the port's {:?}", o.rays, want.iter().map(|(a, b)| (a.map(f32::from_bits), b.map(f32::from_bits))).collect::<Vec<_>>()));
        }
        if let Some((tail, mask)) = o.down {
            let want = f
                .di
                .iter()
                .filter_map(|(_, l)| sim::collide::parse_di(l, false))
                .find(|x| x.kind == b'B' && x.set.ty() == 1 && x.set.ignore.as_deref() == Some(b"player".as_slice()));
            if let Some(w) = want {
                if std::env::var("PLAY_AT").is_ok_and(|v| v.parse() == Ok(n)) {
                    let mut alone = vec![w.set.clone()];
                    col.batch(vu0, &mut alone, &[std::ptr::null()]);
                    let mut all: Vec<sim::collide::Set> = f
                        .di
                        .iter()
                        .filter_map(|(_, l)| sim::collide::parse_di(l, false))
                        .filter(|x| x.kind == b'B' && x.set.ty() == 1)
                        .map(|x| x.set)
                        .collect();
                    let ign: Vec<_> = all.iter().map(|_| std::ptr::null()).collect();
                    col.batch(vu0, &mut all, &ign);
                    eprintln!("the record's set alone: {} hits; in its batch of {}: {:?}", alone[0].hits.len(), all.len(), all.iter().map(|s| s.hits.len()).collect::<Vec<_>>());
                }
                // the word's bit 17 (m_altitude_characters): func_0054F7E0 sets it by the other SEALs
                // near (prone or dead) -- the SEALs' collision tick is not run here
                cmp[24].check(n, w.set.word0 == 0x50001, || format!("the port's word {:x}", w.set.word0));
                cmp[19].check(n, bits(&tail) == bits(&w.set.tail) && mask == w.set.mask, || {
                    format!("{tail:?} {mask:x}, the port's {:?} {:x} word {:x} ({} hits)", w.set.tail, w.set.mask, w.set.word0, w.hits.len())
                });
            }
        }
        if let Some(q) = f.pose('q') {
            let l = &p.look;
            let theirs = (q.animate_me, q.interpolate, q.lean, q.recoil_on, bits(&q.look_dir), q.looks[0].done);
            let mine = (l.animate_me, l.interpolate, l.lean, l.recoil_on, bits(&l.look_dir), l.look_done);
            cmp[23].check(n, mine == theirs, || format!("{mine:?}, the port's {theirs:?} ({:?})", q.looks[0]));
        }
        if o.d.is_some()
            && let Some(d) = f.pose('d')
        {
            if std::env::var("PLAY_PARTS").is_ok_and(|v| v.parse() == Ok(n)) {
                for q in &d.parts {
                    let m = p.ps.parts.parts.get(q.id as usize).and_then(|x| x.as_ref());
                    if m.is_none_or(|m| bits(&m.pos) != bits(&q.pos) || bits(&m.rot) != bits(&q.rot)) {
                        eprintln!("part {} {:?} {:?}, the port's {:?} {:?}", q.id, m.map(|m| m.name.clone()), m.map(|m| m.rot), q.pos, q.rot);
                    }
                }
            }
            let bad = d.parts.iter().find(|q| {
                let mine = p.ps.parts.parts.get(q.id as usize).and_then(|x| x.as_ref());
                mine.is_none_or(|m| bits(&m.pos) != bits(&q.pos) || bits(&m.rot) != bits(&q.rot))
            });
            cmp[22].check(n, bad.is_none(), || {
                let q = bad.unwrap();
                let m = p.ps.parts.parts.get(q.id as usize).and_then(|x| x.as_ref());
                format!("part {} {:?}, the port's {:?} {:?}", q.id, m.map(|m| (m.name.clone(), m.pos, m.rot)), q.pos, q.rot)
            });
        }
        if let Some(pq) = f.phases[4].as_ref().and_then(|e| e.pq.as_ref()) {
            cmp[21].check(n, bits(&p.body.firepos) == bits(&pq.firepos), || format!("{:?} the port's {:?}", p.body.firepos, pq.firepos));
            // (lane pplayer5) m_1344, func_0059B440's stand's (was held from the seed)
            cmp[30].check(n, bits(&p.m_1344) == bits(&pq.m_1344), || format!("{:?} the port's {:?}", p.m_1344, pq.m_1344));
        }
        if let (true, Some(l)) = (p.aim_on, f.aim.last()) {
            // (lane pplayer3) the aim as the frame's last aim call leaves it
            // (lane pplayer7) from the creation, the first frame's prev copies are the heap's (the
            // constructor writes no m_aim_point / reticle: the port's 0xAFAFAFAF fill, copied by the first
            // PrePostTicks' KeepPrev until SetAimPointW writes them) -- not compared while they are the fill
            let mut theirs = l.after.aim.clone();
            if from_created && theirs.prev_reticle[0].to_bits() == 0xAFAF_AFAF {
                theirs.prev_point = p.aim.prev_point;
                theirs.prev_reticle = p.aim.prev_reticle;
            }
            // (lane n37) the fire anims' node, rotation and local point: no trace line carries them (held by the walk's
            // fire anims, the viewer's walk check)
            (theirs.fire_node, theirs.fire_rot, theirs.fire_local) = (p.aim.fire_node, p.aim.fire_rot, p.aim.fire_local);
            cmp[26].check(n, p.aim == theirs, || format!("{:?} the port's {:?}", p.aim, l.after.aim));
        }
        // lane pplayer4: the reticle cast here against the record's SetAimPointW lines (phase 5)
        if let Some(sh) = &o.shoot {
            let theirs: Vec<_> = f.aim.iter().filter(|l| l.kind == 'p' && l.phase == 5).map(|l| (l.pt.map(|p| bits(&p)), l.norm.map(|p| bits(&p)), l.keep)).collect();
            let mine: Vec<_> = sh.calls.iter().map(|c| (c.pt.map(|p| bits(&p)), c.norm.map(|p| bits(&p)), c.keep)).collect();
            let same = mine == theirs;
            CAST_N.with(|c| {
                let (a, b) = c.get();
                c.set((a + 1, b + same as usize))
            });
            cmp[27].check(n, same, || format!("{:?} the port's {:?}", sh.calls, theirs));
        }
        if let Some(e) = &f.phases[4] {
            cmp[9].check(n, bits(&o.e.pos) == bits(&e.pos), || format!("{:?} the port's {:?}", o.e.pos, e.pos));
            cmp[10].check(n, bits(&o.e.quat) == bits(&e.quat), || format!("{:?} the port's {:?}", o.e.quat, e.quat));
            cmp[11].check(n, bits(&o.e.vel_w) == bits(&e.vel_w), || format!("{:?} the port's {:?}", o.e.vel_w, e.vel_w));
            cmp[12].check(n, o.e.st == e.st, || format!("{} the port's {}", o.e.st, e.st));
            cmp[15].check(n, bits(&p.alt.pos) == bits(&e.alt_pos), || format!("{:?} the port's {:?}", p.alt.pos, e.alt_pos));
            cmp[16].check(n, bits(&p.alt.norm) == bits(&e.alt_norm), || format!("{:?} the port's {:?}", p.alt.norm, e.alt_norm));
            if let (Some(pq), Some(pp)) = (&e.pq, &e.pp) {
                cmp[17].check(n, p.alt.flags == pq.alt_flags, || format!("{:x} the port's {:x}", p.alt.flags, pq.alt_flags));
                let theirs = pp.held[0].then_some((pq.m_1100_pos, pq.m_1100_norm));
                let mine = p.h1100;
                cmp[18].check(n, mine.map(|(a, b)| (bits(&a), bits(&b))) == theirs.map(|(a, b)| (bits(&a), bits(&b))), || format!("{mine:?} the port's {theirs:?}"));
            }
            if let (Some(fl), Some(pq)) = (&e.fl, &e.pq) {
                // (lane pplayer3) the fall's fields as PostTick leaves them
                let b = &p.body;
                let mine = (b.fall.m_133c.to_bits(), b.fall.m_135c.to_bits(), b.fall.m_1360.to_bits(), b.fall.m_1364.to_bits(), b.fall.m_fac.to_bits(), b.fall.bit9, b.fall.bit10, b.fall.jumped, b.fall.used_vel_y, b.airborne);
                let theirs = (fl.m_133c.to_bits(), fl.m_135c.to_bits(), fl.m_1360.to_bits(), fl.m_1364.to_bits(), fl.m_fac.to_bits(), fl.bit9, fl.bit10, fl.jumped, fl.used_vel_y, pq.airborne);
                cmp[25].check(n, mine == theirs, || format!("{mine:?} the port's {theirs:?}"));
            }
            if let Some(pp) = &e.pp {
                cmp[13].check(n, o.m_alt.to_bits() == pp.alt.to_bits(), || format!("{} the port's {}", o.m_alt, pp.alt));
            }
        }
        // (lane pplayer9) the zoom state as the player's tick leaves it (the e line's zs: before
        // CameraZoom's tick clears m_iszooming)
        if let Some(z) = f.phases[4].as_ref().and_then(|e| e.zs) {
            let m = &p.zoom;
            let mine = (m.state as i32, m.prev as i32, m.echo as i32, m.range.to_bits(), m.iszooming as i32);
            let theirs = (z.state, z.prev, z.echo, z.range.to_bits(), z.iszooming);
            cmp[34].check(n, mine == theirs, || format!("{mine:?} the port's {theirs:?}"));
        }
        // (lane pplayer9) the camera as the last frame's tick left it, against this frame's e line's cz
        // (the camera ticks after the entities): the mode, views, CameraZoom and the aspect; m_45 0 and
        // m_46 1 (the ease never started offline: m_easeT unread, not compared -- the port's host word
        // before decomp b198f0de9) and peekCur not compared (p9 records' trace read a text symbol)
        if let (Some(c), Some(z)) = (cam_after.as_ref(), f.phases[4].as_ref().and_then(|e| e.cz)) {
            let zm = &c.zoom;
            let mine = (c.mode as i32, c.last_mode as i32, c.ctrl_view as i32, c.save_view as i32, zm.current.to_bits(), zm.goal.to_bits(), zm.increment.to_bits(), zm.iszoom as i32, zm.goal_hit as i32, zm.oldview as i32, (zm.aspect.to_bits(), 0, 1));
            let theirs = (z.mode, z.last_mode, z.view, z.save_view, z.cur.to_bits(), z.goal.to_bits(), z.inc.to_bits(), z.iszoom, z.goal_hit, z.old_view, (z.aspect.to_bits(), z.m_45, z.m_46));
            cmp[35].check(n, mine == theirs, || format!("{mine:?} the port's {theirs:?}"));
        }
        // (lane pplayer9) the camera's tick (FTSTick's view change, Tick, CameraZoom::Tick), as the
        // viewer runs it; its matrix against the frame's Ac (CheckDIShoot's: the camera's SetMatrix):
        // the eye bit for bit and the effects matrix it implies a rotation within 1e-3 of the unit (the
        // camera_jiggle ZAnim is not a sim record's, as camera_record.rs)
        // (lane pplayer10) the camera ticks only while the dynamics hold it (CAppCamera::Tick's
        // func_00299C00: CCamera::m_dynamics_controlled, which the mission ZAnim's
        // DYNAMICS_RELEASE_CAMERA / DYNAMICS_ACQUIRE_CAMERA switch -- a mission camera's film, M51's at
        // p9-zoom-2 113-142, the menu state 5 there): a sim record does not run the mission's walk, so
        // the switch is the record's -- the frame has the tick's CheckDIShoot (its Ac line).
        // PLAY_CAM_HELD=0 ticks it every frame (the control: the short tether eased through the film,
        // the eye ~0.05 off from 143)
        let held = ac.is_some() || std::env::var("PLAY_CAM_HELD").is_ok_and(|v| v == "0");
        if let (Some(c), Some((_, _, va, vb))) = (cam.as_mut(), camset.as_mut())
            && cam_refused.is_none()
            && held
        {
            let root = sim::pose::named(&p.ps.parts, "skel_root").and_then(|i| p.ps.parts.parts[i].as_ref()).map(|x| x.pos);
            let fl = root.map(|root| sim::camera::Followed {
                node: p.node_matrix(),
                pos_w: p.pos,
                root,
                aim_pitch: p.ctrl.aim_pitch,
                head_pitch: None,
                state: p.body.stack.state,
                top_state: p.body.stack.top().map_or(0, |t| t.state as i32),
                desired_peek: p.body.desired_stance,
                is_player: true,
                alive: p.body.alive,
                inwater: p.body.inwater,
                // (lane pplayer10) func_0054F6E0 || CanClimbLadder (no ladder met on M51's records)
                mounted_or_ladder: match p.mounted_or_ladder(st.cx) {
                    Ok(b) => b,
                    Err(e) => {
                        cam_refused = Some((n, e));
                        false
                    }
                },
                m_1344: p.m_1344,
                aim_point: if std::env::var("PLAY_CAM_AIMNOW").is_ok_and(|v| v == "1") { p.aim.point } else { aim_before },
                fp_no_pullback: p.fp_no_pullback(st.cx),
            });
            if std::env::var("PP19_TOP").is_ok_and(|v| v == "1") {
                println!("[pp19] top {n0} {:?}", p.body.stack.top().map(|t| (t.anim_type, t.tfrac)));
            }
            if let (Some(k), Some(fl)) = (std::env::var("PP19_FL").ok().and_then(|v| v.parse::<usize>().ok()), fl.as_ref())
                && k == n0 as usize
            {
                println!("[pp19] fl {fl:?} cam {:?}", (c.mode, c.matrix));
            }
            match fl {
                None => cam_refused = Some((n, "no skeleton root")),
                Some(fl) => {
                    // the camera's matrix as the game left it last frame (the last Ac): what prone
                    // first person's lift reads ([2][1]) -- the camera_jiggle's effects in it, which
                    // a sim record does not run (PLAY_CAM_FEED=0: ours, the control)
                    if let Some(m) = cam_prev_mat.filter(|_| !std::env::var("PLAY_CAM_FEED").is_ok_and(|v| v == "0")) {
                        c.matrix = m;
                    }
                    c.fts_tick(&fl.node);
                    let was_fp = c.mode == sim::camera::MODE_FP;
                    let lines: std::collections::VecDeque<sim::collide::DiLine> = f
                        .di
                        .iter()
                        .filter(|(_, l)| {
                            let t: Vec<&str> = l.split(' ').collect();
                            t.iter().rposition(|x| *x == "cam").is_some_and(|c| t.get(c + 4) == Some(&"c"))
                        })
                        .filter_map(|(_, l)| sim::collide::parse_di(l, false))
                        .collect();
                    let mut w = Probes { w: sim::camera::CollideWorld { col: &mut *col, vu0: vb }, lines, first: None };
                    let mut tr = sim::camera::Trace::default();
                    // (lane pplayer16) GetDeadCamPoints' part: UpdateDeathCamState on the player (the camera's m_bc, id 2;
                    // its m_lastHitBy the landing's own credit, func_00547AA0: 2), its head turn (func_00594600:
                    // TickAimPitch on the player's controller, RotateHead -- before the look reads m_fwdlook), then the
                    // look's turns; the SEAL followed is the player throughout (Follow(killer 2), Follow(2, spinelo))
                    let got = {
                        let (dc, dk, fl0, dt, ef) = (&mut death_cam, DEATHK.with(|x| x.get()), fl.clone(), f.dt, &mut end_fade);
                        let pl = &mut p;
                        let mut step = || -> Result<sim::camera::DeadLook, &'static str> {
                            let k = dk.ok_or("the death camera's statics (OVL1)")?;
                            let c = dc.get_or_insert_with(|| {
                                let mut d = sim::deathcam::DeathCam::reset();
                                d.start();
                                d
                            });
                            // GetTetherCamPoints' SetDeathState(1) after a ResetDeathCam (EndMission's)
                            if c.state == 0 {
                                if !(fl0.top_state == 8 || fl0.state == 8) {
                                    return Err("the death camera reset with the player not in state 8");
                                }
                                c.start();
                            }
                            let i = sim::deathcam::DcIn {
                                bc: Some(2),
                                bc_state: pl.body.stack.state,
                                last_hit_by: Some(2),
                                controller: true,
                                stick: [pl.ctrl.throttle[2], pl.ctrl.throttle[3]],
                                fwdlook_x: pl.fwdlook_x(),
                                online: false,
                                bc_is_player: true,
                            };
                            let mut refollowed = false;
                            for e in c.update(&k, &i, dt)? {
                                match e {
                                    sim::deathcam::Ev::Follow { id: 2, .. } => refollowed = true,
                                    sim::deathcam::Ev::Follow { .. } => return Err("the death camera: Follow of another SEAL"),
                                    sim::deathcam::Ev::FadeToEndMission(t) => ef.start(t, 0),
                                    sim::deathcam::Ev::HeadTurn(r) if !NO_HEADTURN.with(|x| x.get()) => pl.dead_head_turn(&st.aim, dt, r)?,
                                    _ => {}
                                }
                            }
                            let euler = c.look(dt, !pl.body.alive, [pl.ctrl.throttle[2], pl.ctrl.throttle[3]])?;
                            let mut followed = fl0.clone();
                            followed.aim_pitch = pl.ctrl.aim_pitch;
                            Ok(sim::camera::DeadLook { followed, refollowed, euler, watch: None })
                        };
                        c.tick_dead(va, &fl, &mut w, None, f.dt, f.dt, &mut tr, Some(&mut step))
                    };
                    // (lane pplayer16) the death camera against the record's UpdateDeathCamState (`[cb] Dc a`) and
                    // GetDeadCamPoints' outputs (`[cb] Dp`: the turned point and the rotation)
                    let rec_dead = DEADREC.with(|d| d.borrow().get(&n0).cloned());
                    if let (Ok(_), Some((dcl, dp))) = (&got, rec_dead.as_ref()) {
                        if let (Some(a), Some(c)) = (dcl.iter().find(|l| l.starts_with("[cb] Dc a ")), death_cam.as_ref()) {
                            let mine = dc_fields(c);
                            let theirs = dc_line(a);
                            cmp[43].check(n, mine == theirs, || format!("{theirs:?} the port's {mine:?}"));
                        }
                        if let Some((rp, _, rrot, _)) = dp {
                            let ok = tr.dead.as_ref().is_some_and(|(pt, rot)| bits(pt) == bits(rp) && (0..16).all(|i| rot[i].to_bits() == rrot[i].to_bits() || (rot[i] == 0.0 && rrot[i] == 0.0)));
                            cmp[44].check(n, ok, || format!("{:?} the port's {rp:?} {rrot:?}", tr.dead));
                        }
                    }
                    let d = w.first.clone().or_else(|| (!w.lines.is_empty()).then(|| format!("{} probes the record's not asked", w.lines.len())));
                    if ac.is_some() {
                        cmp[38].check(n, d.is_none(), || d.unwrap_or_default());
                    }
                    match got {
                        Err(e) => cam_refused = Some((n, e)),
                        Ok(m) => {
                            if let Some(pitch) = tr.aim_pitch {
                                p.ctrl.aim_pitch = pitch;
                            }
                            // (lane pplayer10) the plane CheckDIShoot was handed (the Ac line's mid):
                            // the world's mid plane and what SeeFarther last added (the zoom's tick
                            // after the camera's: the last frame's)
                            if let Some((_, _, mid, ..)) = ac {
                                let mine = c.see_farther.zip(MID.with(|x| x.get())).map(|(a, b)| b + a);
                                cmp[39].check(n, mine.map(f32::to_bits) == Some(mid.to_bits()), || format!("{mine:?} the port's {mid}"));
                            }
                            c.zoom_tick(&mut p.zoom, p.body.alive, f.dt);
                            if let Some((_, mat, ..)) = ac {
                                let e = implied(&m, &mat);
                                let ok = (0..16).all(|k| (e[k] - UNIT[k]).abs() < 1e-3) && e[12] == 0.0 && e[13] == 0.0 && e[14] == 0.0 && bits(&[m[12], m[13], m[14]]) == bits(&[mat[12], mat[13], mat[14]]);
                                cmp[if was_fp { 36 } else { 37 }].check(n, ok, || format!("mode {} eye {:?} the port's {:?}; implied {:?}", c.mode, &m[12..15], &mat[12..15], e.map(|x| (x * 1e5).round() / 1e5)));
                            }
                            cam_after = Some(c.clone());
                            cam_prev_mat = ac.map(|a| a.1);
                        }
                    }
                }
            }
        }
    }
    println!("{dir}: seeded at frame {}, ran {ran} ({ticked} ticked); refused {refused:?}", rec.frames[at].n);
    if cam.is_some() {
        println!("{dir}: the camera refused {cam_refused:?}");
    }
    CAMSET.with(|c| *c.borrow_mut() = camset);
    for (k, c) in cmp.iter().enumerate() {
        println!("  {:<11} {:>5} of {:>5}  first diff {:?}", names[k], c.same, c.n, c.first);
    }
    let (hn, hs, hm) = HDK_CTL.with(|c| c.replace((0, 0, 0)));
    if hn > 0 {
        println!("  hd.ret controls: GetStance(false) {hs} of {hn} equal, m_60 0 {hm} of {hn} equal");
    }
    // every compared value equal on every frame run, the SEALs' collision bit aside (not run here),
    // and the record run past its first ticked frames
    ticked > 0 && cmp.iter().enumerate().all(|(k, c)| names[k] == "down.chars" || c.first.is_none())
}
