//! The mission's ZAnim against the port's record (lane M9): `client::mzanim` run walk by walk over
//! socom-port's `tools/mstart_record.sh` run (PLAT_ZANIM_TRACE=4 with PLAT_ZANIM_REC=1: `[fe] C/R/T/v`,
//! `[ms] Ep`, `[ms] I`), every walk's lines equal per anim and in the walk's order, the drop arrow's
//! instance equal to `[ms] I`, the post effect's words equal to `[ms] Ep` -- and two negative
//! controls: each walk given the next walk's dT diverges; the ring a frame late leaves the post
//! effect unequal. Lane M11 (records with `[ms] Rg`/`Hw`/`Zp`/`Jb`/`Zn`): ai::INREGION computed (each
//! entity's m_mapLoc held to the game's), the ripple node from HandleWater's, the rand stream held
//! at every particle tick and overlay, the jukebox's draws -- and four more negative controls. MZ_RECS
//! (colon-separated) names the records, default ~/.cache/socom-mstart/rec20v (lane M11's rec19v was
//! made by `PAD=test/mstart_walk.pad RUN_TIMEOUT=12000 tools/mstart_record.sh ... <fields 8000-11902
//! every 300>`, ~3 h; superseded and deleted).
//! Lane M12 (records with `[ms] Js/Ji/Jw/Jp`): the jukebox whole (picks, sequences, the music cue),
//! INREGION true on real ticks (rec20v's walk into Wake2 and Rendezvous), the particles, rand stream,
//! jukebox and instances held up to the record's first shot (`first_shot`) -- the firefight's weapon
//! sources are not modelled -- and two more negative controls (jbplace, jbzero). The default record
//! is rec20v (`PAD=test/mstart_region.pad RUN_TIMEOUT=16000 PLAT_RAND_TRACE=2 tools/mstart_record.sh
//! ~/.cache/socom-mstart/rec20v <rec19v's fields, then 12500-14300 every 600>`, ~3.3 h, ~3.9 GB).
//! Lane M13 (records with `[ms] Aa`, `[fe] Ta`, `[pt] N`: rec21v on): the game's activations given
//! their arguments, the firefight's sources, instances and draws held to the record's end
//! (`hold_from`), the walk's order whole (the game's acts mid-walk), the mission's sound list
//! (`jukebox::sound_list`), the sound-group picks split by caller -- and the negative controls
//! actfirst, sndall, pickall, noargs. The default record is rec21v (`PAD=test/mstart_region.pad
//! RUN_TIMEOUT=16000 PLAT_RAND_TRACE=2 FRAME_EVERY=100000 tools/mstart_record.sh
//! ~/.cache/socom-mstart/rec21v <rec20v's ranges>`; rec20v superseded and deleted).
//! Lane M15: the default record is rec22v (rec21v's command at socom-port 520bc14 over decomp
//! bc1defaf7: `[ms] Ab` and `[fe] Tc` on -- drop_item's OBJECT_MOTION computed, the chains from the
//! tasks' own Tc, no rotated angle fed; ~80 min, 3.4 GB; rec21v superseded and deleted).
//! Lane M16: RANDOM_WEIGHT and RANGE_TEST computed, the walk's draws before the stream from the seed
//! (zsys_init's, from the pinned RTC), and on a record with the AI's trace (rec24a: rec22v's command
//! with `PLAT_AI_TRACE=1 PLAT_SIM_TRACE=1`, socom-port e839d52 over decomp bc1defaf7) the AI's
//! AttackTick draws computed in every window (`client::aidraws`: the stream rebuilt, then
//! `sim::airand::frame_draws`); controls seedclock, rangenode, ainorundown, aigap.
//! Missing records FAIL the test (SIM_ALLOW_SKIP=1: a skip).

struct Run {
    walks: usize,
    agreed: usize,
    lines: usize,
    in_order: usize,
    deferred: usize,
    aa_used: usize,
    inst_eq: usize,
    inst_bad: usize,
    post_eq: usize,
    post_bad: usize,
    err: Option<String>,
    p: client::mzanim::PStats,
    r: client::mzanim::RStats,
    z: client::mzanim::ZStats,
    hw_unbound: usize,
    census: bool,
    hold: Option<u32>,
    unheld: usize,
    st: client::mzanim::Stats,
    motion_on: bool,
    ai: Option<client::aidraws::AiDraws>,
    i: client::mzanim::IStats,
    fx: Option<[f32; 16]>,
    /// Lane pworld6: the world camera's tag_CAMERA_PARAMS after each walk against the walk's `[ms] W` (frames equal,
    /// differing, the words that differed by index with their first frame), CAMERA_PARAMS' begins and ticks.
    cp: (usize, usize, std::collections::BTreeMap<usize, (u32, u32, u32)>, usize, usize),
    /// Lane pworld6: the far plane at each particle source's making against the frame's `[ms] W` (equal, differing).
    cp_far: (usize, usize),
    /// Lane pworld6: PlayMPEG's calls (waiting, done) and the films pushed.
    mpeg: Option<client::mzfree::Mpeg>,
    /// Lane pworld7: TRUE_COLOR_SCALE's lens colours and MESSAGE's lines.
    lens: Option<client::mzfree::Lens>,
    /// Lane pworld7: the particles' texture list (`ps.dyn_tex`) against each frame's `[ms] P`: equal, ours a strict
    /// prefix of the record's (the weapons' effects' textures, not modelled), otherwise differing (the first such frame).
    ptex: (usize, usize, usize, Option<(u32, Vec<String>, Vec<String>)>),
    /// Lane pworld8: `CCamera::m_dynamics_controlled` after each walk against whether the frame ticked the app camera
    /// (`[sim] Ac`): equal, differing, the first differing frame, walks with no `[sim] F`; the switches at the end.
    film: (usize, usize, Option<u32>, usize),
    film_state: Option<client::mzfree::Film>,
    /// lane pworld10: the pop-ups after the run, and each open's (record frame, frames with no walk after it, the
    /// opening walk's dT -- a paused frame records none)
    popups: Option<client::popup::Popups>,
    popup_pause: Vec<(u32, usize, f32)>,
    /// lane pworld10: the camera_effects node's matrix after each walk, by the record frame the walk preceded
    effects: std::collections::HashMap<u32, [f32; 16]>,
    /// Lane pworld9: while the dynamics are released, the walk's camera node after the walk against the frame's
    /// `[ms] W` camera: words all equal, differing (the first such frame and the largest difference).
    film_cam: (usize, usize, Option<u32>, f32),
}

/// Lane M16: the AI's AttackTick draws of a record (`client::aidraws`: the stream rebuilt, then
/// `sim::airand::frame_draws` with the gate), once per record and control: two passes over a
/// multi-GB log. MZ_NC=ainorundown: the model's timer not run down on the firing path
/// (`Neg::no_rundown`); MZ_NC=aigap: the restored particle draws one short per tick.
fn ai_draws(log: &std::path::Path, files: &mut gamez::files::Files, zsealetc: &overlay::Overlay) -> Option<client::aidraws::AiDraws> {
    type Cache = std::collections::HashMap<(std::path::PathBuf, String), Option<client::aidraws::AiDraws>>;
    static CACHE: std::sync::Mutex<Option<Cache>> = std::sync::Mutex::new(None);
    let nc = std::env::var("MZ_NC").unwrap_or_default();
    let nc = if nc.starts_with("ai") { nc } else { String::new() };
    let key = (log.to_path_buf(), nc.clone());
    if let Some(a) = CACHE.lock().unwrap().get_or_insert_with(Default::default).get(&key) {
        return a.clone();
    }
    let neg = (nc == "ainorundown").then(|| sim::airand::Neg {
        no_rundown: true,
        ..Default::default()
    });
    let a = client::aidraws::load_m51(log, files, zsealetc, neg);
    CACHE.lock().unwrap().get_or_insert_with(Default::default).insert(key, a.clone());
    a
}

fn run(dir: &std::path::Path, shift: bool, stale: bool) -> Option<Run> {
    let disc = oracle::disc()?;
    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with("/m51.zdb"))?;
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game))?;
    let mz = ui::zanim::load(&mut files, "/run/sp/m51/mzanim.zar")?;
    let cz = ui::zanim::load(&mut files, "/run/czanim.zar")?;
    let mut eng = gamez::world::Engine::new();
    let mut world = eng.load_world(&mut files, "m51").flatten()?;
    let log = dir.join("run.log");
    let valves = client::mzanim::read_fe_valves(&log).ok()?;
    let mut m = client::mzanim::Mission::new(&mz, &cz, &valves, &mut world.tree, &mut eng.assets);
    {
        let mut d2 = oracle::disc()?;
        let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).ok()?;
        m.set_image(&ovl.ftscore);
        m.set_aimaps(sim::aimap::AiMaps::load(&mut files, "m51", &ovl.zsealetc).ok()?);
        m.set_playlists(client::jukebox::load(&mut files, "m51").ok()?);
        // lane M16: the AI's AttackTick draws computed (a record with the AI's trace)
        m.ai = ai_draws(&log, &mut files, &ovl.zsealetc);
        // lane M17: PLAYER_INDOORS's ground probe (computed on a record with the player's altitude lines)
        m.altitude = client::mzanim::disc_altitude(&mut files, "m51", &ovl.ftscore);
        // lane M17: the mission's cameras (HUD_TRIGGER_MISSION_CAM computed)
        m.missioncams = client::mzanim::mission_cams(&mut files, "m51").ok()?;
    }
    // lane pworld6: CAMERA_PARAMS computed on the world's camera (CSaveLoad::Load's parameters)
    if let Some(Ok(p)) = &world.camera {
        m.campar = Some(client::camparams::CamPar::new(p));
    }
    // lane pworld6: PlayMPEG computed (the player alive: the record's run, an input)
    m.mpeg = Some(client::mzfree::Mpeg {
        player_alive: Some(true),
        ..Default::default()
    });
    // lane pworld7: TRUE_COLOR_SCALE and MESSAGE computed (MZ_NC=nolens: fed, the control)
    if !std::env::var("MZ_NC").is_ok_and(|v| v == "nolens") {
        m.lens = Some(client::mzfree::Lens::default());
    }
    // lane pworld8: the camera's switch commands computed (MZ_NC=nofilm: fed, the control's other arm)
    if !std::env::var("MZ_NC").is_ok_and(|v| v == "nofilm") {
        m.film = Some(client::mzfree::Film::default());
    }
    // lane pworld10: HUD_TRIGGER_POPUP computed (hud.rdr's pop-ups; the player alive, the menu state the film's;
    // MZ_NC=nopopup: fed, the control's other arm)
    if !std::env::var("MZ_NC").is_ok_and(|v| v == "nopopup")
        && let Ok(mut p) = client::popup::Popups::load(&mut files)
    {
        p.gate = Some(client::popup::Gate {
            menu: 0,
            owner_alive: true,
            help: None,
            abort: None,
        });
        m.popups = Some(p);
    }
    // lane M14: the materials (OBJECT_MOTION's ground: a liquid stops it)
    if let Some(mats) = sim::material::Materials::load(&mut files, "m51", world.default_material.as_deref()) {
        m.set_materials(mats);
    }
    let rec = client::mzanim::read_record(&log, &m.names).ok()?;
    // lane M14: what the record allows computed (drop_item's motion, the fresh angle)
    m.prepare(&rec);
    // lane M15: the world's collision (OBJECT_MOTION's walls) on a record with the rays' [di] lines
    if rec.iter().any(|f| !f.di.is_empty()) {
        let mut d2 = oracle::disc()?;
        let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).ok()?;
        if let Some(w) = client::mzanim::disc_walls(&mut files, "m51", &ovl.ftscore) {
            m.set_walls(w);
        }
    }
    // lane M12: the particles, the rand stream, the jukebox and the instances held up to the record's
    // first shot (rec20v's firefight: the weapons' sources are not modelled); the walks, INREGION and
    // the post effect to the end
    m.hold_until = client::mzanim::hold_from(&rec);
    let census = rec.iter().any(|f| !f.census.is_empty());
    let mut r = Run {
        walks: rec.len(),
        agreed: 0,
        lines: 0,
        in_order: 0,
        deferred: 0,
        aa_used: 0,
        inst_eq: 0,
        inst_bad: 0,
        post_eq: 0,
        post_bad: 0,
        err: None,
        p: Default::default(),
        r: Default::default(),
        z: Default::default(),
        hw_unbound: 0,
        census,
        hold: m.hold_until,
        unheld: 0,
        st: Default::default(),
        motion_on: false,
        ai: None,
        i: Default::default(),
        fx: None,
        cp: Default::default(),
        cp_far: (0, 0),
        mpeg: None,
        lens: None,
        ptex: (0, 0, 0, None),
        film: (0, 0, None, 0),
        film_state: None,
        popups: None,
        popup_pause: vec![],
        effects: Default::default(),
        film_cam: (0, 0, None, 0.0),
    };
    // lane pworld7: each frame's `[ms] P` list (one a RenderWorld, in the frames' order)
    let plists: Vec<Vec<String>> = gamez::runlog::read(&log)
        .map(|b| {
            String::from_utf8_lossy(&b)
                .lines()
                .filter_map(|l| l.strip_prefix("[ms] P "))
                .map(|r| r.split(' ').skip(1).map(String::from).collect())
                .collect()
        })
        .unwrap_or_default();
    let plists_ok = plists.len() == rec.len();
    for (k, f) in rec.iter().enumerate() {
        let mut f = f.clone();
        if shift && let Some(n) = rec.get(k + 1) {
            f.dt = n.dt;
        }
        let opened = m.popups.as_ref().map_or(0, |p| p.opened.len());
        if let Err(e) = m.tick(&mut world.tree, &mut eng.assets, &f) {
            r.err = Some(format!("walk {k} (frame {}): {e}", f.frame));
            break;
        }
        if let Some(e) = m.camera_effects() {
            r.effects.insert(f.frame, e);
        }
        // lane pworld10: a pop-up opened by this walk -- the frames after it with no walk (PauseGame) and their dT
        if m.popups.as_ref().is_some_and(|p| p.opened.len() > opened) {
            let quiet: Vec<&client::mzanim::RecFrame> = rec[k + 1..].iter().take_while(|n| !n.walked).collect();
            r.popup_pause.push((f.frame, quiet.len(), f.dt));
        }
        r.agreed += 1;
        r.lines += f.lines.len();
        // (a frame with no walk -- the scheduler stopped: a pop-up's or the pause's -- ticks no camera either)
        match (&m.film, f.cam_ticked.filter(|_| f.walked)) {
            (Some(fl), Some(t)) if fl.dynamics == t => r.film.0 += 1,
            (Some(_), Some(_)) => {
                r.film.1 += 1;
                r.film.2.get_or_insert(f.frame);
                if std::env::var_os("MZ_FILM_DBG").is_some() {
                    println!(
                        "[film] frame {} walk {k}: dynamics {} cam_ticked {:?}",
                        f.frame,
                        m.film.as_ref().unwrap().dynamics,
                        f.cam_ticked
                    );
                }
            }
            (Some(_), None) => r.film.3 += 1,
            // (walks with no [sim] F, and frames with no walk)
            _ => {}
        }
        if f.walked
            && m.film.as_ref().is_some_and(|fl| !fl.dynamics)
            && let (Some(ours), Some(theirs)) = (m.walk_cam, f.cam)
        {
            if ours.iter().zip(&theirs).all(|(a, b)| a.to_bits() == b.to_bits()) {
                r.film_cam.0 += 1;
            } else {
                r.film_cam.1 += 1;
                r.film_cam.2.get_or_insert(f.frame);
                let d = ours.iter().zip(&theirs).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
                r.film_cam.3 = r.film_cam.3.max(d);
                if std::env::var_os("MZ_FILM_DBG").is_some() {
                    println!("[filmcam] frame {} walk {k}: ours {ours:?} theirs {theirs:?}", f.frame);
                }
            }
        }
        if plists_ok {
            let ours: Vec<String> = m.ps.dyn_tex.iter().map(|t| String::from_utf8_lossy(t).into_owned()).collect();
            let theirs = &plists[k];
            if &ours == theirs {
                r.ptex.0 += 1;
            } else if ours.len() < theirs.len() && theirs[..ours.len()] == ours[..] {
                r.ptex.1 += 1;
            } else {
                r.ptex.2 += 1;
                r.ptex.3.get_or_insert((f.frame, ours, theirs.clone()));
            }
        }
        if let (Some(c), Some(w)) = (&m.campar, &f.cam_params) {
            // RenderWorld's CCamera::Update between the walk and the line: the fog's A and B from its range; the
            // quaternion (words 0-3) not this command's (not compared)
            let mut q = c.cam.p;
            use pkt::camera::p;
            q[p::FOG_B] = -255.0 / (q[p::FOG_FAR] - q[p::FOG_NEAR]);
            q[p::FOG_A] = 255.0 - q[p::FOG_NEAR] * q[p::FOG_B];
            let bad: Vec<usize> = (4..36).filter(|&i| q[i].to_bits() != w[i]).collect();
            if bad.is_empty() {
                r.cp.0 += 1;
            } else {
                r.cp.1 += 1;
            }
            for i in bad {
                r.cp.2.entry(i).or_insert((f.frame, q[i].to_bits(), w[i]));
            }
        }
        if (!f.zinst.is_empty() || !m.nodes.added.is_empty()) && m.hold_until.is_none_or(|h| f.frame < h) {
            let (e, b) = client::mzanim::compare_instances_in(&world.tree, &m.nodes.detached, &f);
            r.inst_eq += e;
            r.inst_bad += b.len();
        }
        if let Some(ep) = &f.ep {
            let ring = if stale {
                rec.get(k.wrapping_sub(1)).and_then(|p| p.ep.as_ref()).map_or(ep.ring, |p| p.ring)
            } else {
                ep.ring
            };
            m.effect
                .tick_with(&ring, ep.ring_index, ep.frame_time, None, Some(f32::from_bits(ep.after[13])));
            if m.effect.differs(&ep.after).is_empty() {
                r.post_eq += 1;
            } else {
                r.post_bad += 1;
            }
        }
    }
    r.in_order = m.stats.in_order;
    r.deferred = m.stats.deferred;
    r.aa_used = m.stats.aa_used;
    r.p = m.pstats.clone();
    r.r = m.rstats.clone();
    r.z = m.zstats.clone();
    r.hw_unbound = m.hw_unbound;
    r.unheld = m.unheld;
    r.st = m.stats.clone();
    r.motion_on = m.motion_on;
    r.ai = m.ai.take();
    r.i = m.istats.clone();
    r.fx = m.camera_effects();
    if let Some(c) = &m.campar {
        r.cp.3 = c.begins;
        r.cp.4 = c.ticks;
        r.cp_far = c.far_at_make;
    }
    r.mpeg = m.mpeg.take();
    r.lens = m.lens.take();
    r.film_state = m.film.clone();
    r.popups = m.popups.take();
    Some(r)
}

/// The negative controls set MZ_NC, which every run in the process reads: the tests take turns.
static NC: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn mzanim_record() {
    let _turn = NC.lock().unwrap_or_else(|e| e.into_inner());
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("MZ_RECS").unwrap_or(format!("{home}/.cache/socom-mstart/rec22v"));
    let present: Vec<&str> = recs.split(':').filter(|d| gamez::runlog::exists(format!("{d}/run.log"))).collect();
    if present.is_empty() {
        if std::env::var("SIM_ALLOW_SKIP").as_deref() == Ok("1") {
            println!("SKIP: mzanim_record: none of its records ({recs}) exist (SIM_ALLOW_SKIP=1)");
            return;
        }
        panic!("mzanim_record: none of its records exist ({recs}); make one (see the test's header) or set SIM_ALLOW_SKIP=1");
    }
    for d in present {
        let dir = std::path::Path::new(d);
        let Some(r) = run(dir, false, false) else {
            println!("SKIP: no disc");
            return;
        };
        println!(
            "{d}: {} of {} walks agree ({} lines), instances {} nodes equal / {} differ, post effect {} equal / {} differ; {:?}",
            r.agreed, r.walks, r.lines, r.inst_eq, r.inst_bad, r.post_eq, r.post_bad, r.err
        );
        assert_eq!(r.agreed, r.walks, "{d}: {:?}", r.err);
        // lane M13: the game's acts (an activation, a stop) made where the record's walk has them,
        // the activations in the record's task order -- every line in the walk's order
        println!(
            "{d}: {} of {} lines in the walk's order, {} acts of the game made mid-walk",
            r.in_order, r.lines, r.deferred
        );
        assert_eq!(r.in_order, r.lines, "{d}: the walk's order");
        if r.deferred > 0 {
            unsafe { std::env::set_var("MZ_NC", "actfirst") };
            let n = run(dir, false, false).unwrap();
            unsafe { std::env::remove_var("MZ_NC") };
            println!(
                "{d}: negative control actfirst: {} of {} lines in the walk's order",
                n.in_order, n.lines
            );
            assert!(n.in_order < n.lines, "{d}: the actfirst control should differ");
        }
        assert!(r.inst_eq > 0 && r.inst_bad == 0, "{d}: the instances");
        assert!(r.post_eq > 0 && r.post_bad == 0, "{d}: the post effect");
        println!(
            "{d}: held to {:?} ({} frames past it not held); {} game activations given [ms] Aa's arguments",
            r.hold, r.unheld, r.aa_used
        );
        if r.aa_used > 0 {
            // lane M13: the game's activations without their arguments (lane M12's): the firefight's
            // sources diverge
            unsafe { std::env::set_var("MZ_NC", "noargs") };
            let n = run(dir, false, false).unwrap();
            unsafe { std::env::remove_var("MZ_NC") };
            println!(
                "{d}: negative control noargs: {:?}; source ticks before {} differ, after {}; buffer elements {} differ; instances {} differ",
                n.err, n.p.before.1, n.p.after.1, n.p.elems.1, n.inst_bad
            );
            assert!(
                n.err.is_some() || n.p.before.1 + n.p.after.1 + n.p.elems.1 + n.inst_bad > 0,
                "{d}: the noargs control should differ"
            );
            // a rotated particle's first angle 0 (not the heap's); a done anim's going source not
            // keeping it running (GetAvailable reusing it); the node arguments through their world
            // matrices (not TransformToWorld's chain)
            // (lane M16: srcidle moved to the shells test -- with RANGE_TEST computed rather than fed by
            // the anim's next record line, the two GetAvailable passes a live source decides on this
            // walk are copies whose shell test then FAILs far from the camera: reused or not, the same
            // output; rec23s's ejects near the camera tell them apart)
            for nc in ["angle0", "nochain"] {
                if nc == "angle0" && r.p.angle_fed == 0 {
                    // lane M14: no angle fed (a port whose fresh slots start at 0: angle1 below)
                    println!("{d}: negative control angle0: no rotated angle fed");
                    continue;
                }
                unsafe { std::env::set_var("MZ_NC", nc) };
                let n = run(dir, false, false).unwrap();
                unsafe { std::env::remove_var("MZ_NC") };
                println!(
                    "{d}: negative control {nc}: buffer elements {} differ, instances {} differ",
                    n.p.elems.1, n.inst_bad
                );
                assert!(n.p.elems.1 + n.inst_bad > 0, "{d}: the {nc} control should differ");
            }
        }
        // lane M14 (records with [ms] Ab / [fe] Tc: rec22v on): drop_item's OBJECT_MOTION computed --
        // gravity, the drag, the ground under it from the AI maps (ftsGetAltitudeApprox), the bounce
        // -- each node at its next task and the command's velocity after each tick held to the
        // record's; the node chains from the tasks' own [fe] Tc; a rotated particle's first angle
        // the port's 0 (no angle fed)
        let st = &r.st;
        println!(
            "{d}: OBJECT_MOTION computed {}: nodes at their next task {}/{}, velocity after each tick {}/{}, ground tests (AI map, none, liquid) {:?}; chains from [fe] Tc {}, [ms] T {} / not {}; rotated angles fed {}; {:?}",
            r.motion_on,
            st.motion_nodes.0,
            st.motion_nodes.0 + st.motion_nodes.1,
            st.motion_r.0,
            st.motion_r.0 + st.motion_r.1,
            st.ground,
            st.chains_tc,
            st.chains.0,
            st.chains.1,
            r.p.angle_fed,
            st.motion_first
        );
        if r.motion_on {
            assert!(
                st.motion_nodes.0 > 0 && st.motion_nodes.1 == 0 && st.motion_r.0 > 0 && st.motion_r.1 == 0,
                "{d}: OBJECT_MOTION"
            );
            assert!(st.chains_tc > 0, "{d}: the [fe] Tc chains");
            assert_eq!(r.p.angle_fed, 0, "{d}: no rotated angle fed");
            // negative controls: the ground answering none (the node falls on); the fresh angle 1.0
            for nc in ["noground", "angle1"] {
                unsafe { std::env::set_var("MZ_NC", nc) };
                let n = run(dir, false, false).unwrap();
                unsafe { std::env::remove_var("MZ_NC") };
                println!(
                    "{d}: negative control {nc}: {:?}; nodes {} differ, velocities {} differ, buffer elements {} differ",
                    n.err, n.st.motion_nodes.1, n.st.motion_r.1, n.p.elems.1
                );
                assert!(
                    n.err.is_some() || n.st.motion_nodes.1 + n.st.motion_r.1 + n.p.elems.1 > 0,
                    "{d}: the {nc} control should differ"
                );
            }
        }
        // lane M16: RANDOM_WEIGHT's draw (zAnimRandomWeightTick: the walk's stream at the record's place)
        // and RANGE_TEST (zAnimRangeTestTick: the ends through their nodes) computed, none fed; the
        // walk draws fed only before the stream runs. Negative controls: the draws one place early
        // (randplace), RANGE_TEST's ends without their nodes (rangenode)
        let fed_of = |st: &client::mzanim::Stats, t: &str| {
            st.fed_by_anim
                .iter()
                .filter(|(k, _)| k.starts_with(&format!("{t} ")))
                .map(|x| *x.1)
                .sum::<usize>()
        };
        println!(
            "{d}: walk draws computed {}/{} ({} fed: {:?}); RANDOM_WEIGHT fed {}, RANGE_TEST fed {}",
            st.motion_rand.0,
            st.motion_rand.0 + st.motion_rand.1,
            st.motion_rand.2,
            st.walk_rand_fed,
            fed_of(st, "RANDOM_WEIGHT"),
            fed_of(st, "RANGE_TEST")
        );
        assert!(st.motion_rand.0 > 0 && st.motion_rand.1 == 0, "{d}: the walk's draws");
        // lane M16: the draws before the stream runs from the seed (zsys_init's, computed from the
        // pinned RTC): none fed, the stream at the first overlay computed (not set from the record)
        println!(
            "{d}: walk draws from the seed {}; the seed equal {}/{}; the first overlay's stream from the seed {}, set from the record {}",
            st.walk_rand_seed,
            st.seed_eq.0,
            st.seed_eq.0 + st.seed_eq.1,
            r.p.rand_seeded,
            r.p.rand_fed
        );
        assert!(st.walk_rand_fed.is_empty() && st.motion_rand.2 == 0, "{d}: walk draws fed");
        assert!(
            st.seed_eq.0 > 0 && st.seed_eq.1 == 0 && r.p.rand_seeded == 1 && r.p.rand_fed == 0,
            "{d}: the stream from the seed"
        );
        assert!(
            fed_of(st, "RANDOM_WEIGHT") == 0 && fed_of(st, "RANGE_TEST") == 0,
            "{d}: RANDOM_WEIGHT / RANGE_TEST fed"
        );
        // (seedclock: the RTC a second late -- the seed and every draw from it differ)
        for nc in ["randplace", "rangenode", "seedclock"] {
            unsafe { std::env::set_var("MZ_NC", nc) };
            let n = run(dir, false, false).unwrap();
            unsafe { std::env::remove_var("MZ_NC") };
            println!(
                "{d}: negative control {nc}: {} of {} walks, walk draws {} differ, seed {} differ, stream set from the record {}, buffer elements {} differ",
                n.agreed, n.walks, n.st.motion_rand.1, n.st.seed_eq.1, n.p.rand_fed, n.p.elems.1
            );
            assert!(
                n.agreed < n.walks || n.st.motion_rand.1 + n.p.elems.1 + n.p.rand_fed > 0,
                "{d}: the {nc} control should differ"
            );
        }
        // lane M14: SetDynamicLOD's level where the frame's zVid_Swap set it (before its particle
        // tick: rec21v's dropped frame 8896, the level 100 for frame 8897's tick); MZ_NC=lodlate: the
        // valve as the walk's lines left it, a frame late (lane M13's: the dragonflies from 8898)
        println!("{d}: lodLevel set by the frame's swap {} times (fed)", r.p.lod_fed);
        if r.p.lod_fed > 0 && r.hold.is_none() {
            unsafe { std::env::set_var("MZ_NC", "lodlate") };
            let n = run(dir, false, false).unwrap();
            unsafe { std::env::remove_var("MZ_NC") };
            println!(
                "{d}: negative control lodlate: buffer elements {} differ, source ticks after {} differ",
                n.p.elems.1, n.p.after.1
            );
            assert!(n.p.elems.1 > 0, "{d}: the lodlate control should differ");
        }
        // the particles (lane M10): every source tick's words and draws, every frame's buffer, the
        // rand stream's census at every overlay
        let p = &r.p;
        println!(
            "{d}: particles: source ticks before {}/{} after {}/{} draws {}/{}; buffer {} frames equal / {} differ, {} elements equal / {} differ; overlay's place {}/{} (others fed {}); {:?}",
            p.before.0,
            p.before.0 + p.before.1,
            p.after.0,
            p.after.0 + p.after.1,
            p.draws.0,
            p.draws.0 + p.draws.1,
            p.frames.0,
            p.frames.1,
            p.elems.0,
            p.elems.1,
            p.zr.0,
            p.zr.0 + p.zr.1,
            p.others_fed,
            &p.first[..p.first.len().min(5)]
        );
        assert!(
            p.before.0 > 0 && p.before.1 == 0 && p.after.1 == 0 && p.draws.1 == 0 && p.refused == 0,
            "{d}: the sources' ticks"
        );
        assert!(
            p.frames.0 > 0 && p.frames.1 == 0 && p.elems.1 == 0 && p.elems_unknown == 0,
            "{d}: the particle buffer"
        );
        assert!(p.zr.0 > 0 && p.zr.1 == 0, "{d}: the rand census");
        // negative controls: the instance list appended at its tail; the perturbations drawn out of
        // order; a distance-interval source's phase by time (each set alone, in turn)
        for nc in ["tail", "order", "dist"] {
            unsafe { std::env::set_var("MZ_NC", nc) };
            let n = run(dir, false, false).unwrap();
            unsafe { std::env::remove_var("MZ_NC") };
            println!(
                "{d}: negative control {nc}: buffer elements {} equal / {} differ, source ticks after {} differ",
                n.p.elems.0, n.p.elems.1, n.p.after.1
            );
            assert!(n.p.elems.1 > 0, "{d}: the {nc} control should differ");
        }
        if r.census {
            // lane M11: ai::INREGION computed, every entity's m_mapLoc (CAiMaps::GetLocation of
            // m_posW over the nine maps) equal to the game's; the ripple nodes from HandleWater's;
            // the rand stream at every particle tick and overlay from this side's census, the
            // record's place taken once; the jukebox's draws
            let (rs, z) = (&r.r, &r.z);
            println!(
                "{d}: INREGION ticks {:?} ({} true), m_mapLoc {}/{} ({} from the census); ripple places {} ({} unbound); rand at the particle tick {}/{}, at the overlay {}/{}, fed {} + {} others' draws, {} splits negative, set from the record {}; jukebox ticks {}/{} ({} refused), windows {}/{}, state {}/{}",
                rs.ticks,
                rs.true_ticks,
                rs.locs.0,
                rs.locs.0 + rs.locs.1,
                rs.locs_fed,
                p.seals_bound,
                r.hw_unbound,
                z.zp.0,
                z.zp.0 + z.zp.1,
                z.zr.0,
                z.zr.0 + z.zr.1,
                z.fed_a,
                z.fed_b,
                z.split_bad,
                p.rand_fed,
                z.jb.0,
                z.jb.0 + z.jb.1,
                z.jb_refused,
                z.jb_window.0,
                z.jb_window.0 + z.jb_window.1,
                z.jb_state.0,
                z.jb_state.0 + z.jb_state.1
            );
            assert!(rs.ticks.len() == 3 && rs.locs.0 > 0 && rs.locs.1 == 0, "{d}: INREGION / m_mapLoc");
            assert!(p.seals_bound > 0 && r.hw_unbound == 0, "{d}: the ripple nodes");
            assert!(
                z.zp.0 > 0 && z.zp.1 == 0 && z.zr.1 == 0 && z.split_bad == 0 && p.rand_fed == 0,
                "{d}: the rand stream by frame"
            );
            assert!(
                z.jb.0 > 0 && z.jb.1 == 0 && z.jb_window.1 == 0 && z.jb_refused == 0,
                "{d}: the jukebox's draws"
            );
            // lane M12: the whole jukebox -- its state before and after each tick, the weights after
            // each pick, the first draw's place, the walk's music cues
            println!(
                "{d}: jukebox (M12): state before {}/{}, after {}/{}, weights {}/{}, place {}/{} computed ({} from the record), {} picks, cues {}/{} ({} without Jp), dT the walk's {} / the line's {}",
                z.jb_state.0,
                z.jb_state.0 + z.jb_state.1,
                z.jb_after.0,
                z.jb_after.0 + z.jb_after.1,
                z.jb_weights.0,
                z.jb_weights.0 + z.jb_weights.1,
                z.jb_place.0,
                z.jb_place.0 + z.jb_place.1,
                z.jb_place_fed,
                z.jb_picks,
                z.jb_cues.0,
                z.jb_cues.0 + z.jb_cues.1,
                z.jb_cues_unheld,
                z.jb_dt.0,
                z.jb_dt.1
            );
            assert!(
                z.jb_state.1 == 0 && z.jb_after.1 == 0 && z.jb_weights.1 == 0 && z.jb_place.1 == 0 && z.jb_cues.1 == 0,
                "{d}: the jukebox's state"
            );
            let m12 = z.jb_after.0 > 0;
            if m12 {
                // lane M12's walk enters the regions: INREGION answers true on real ticks
                println!("{d}: INREGION true on {} ticks; asked {:?}", rs.true_ticks, rs.asked_true);
                assert!(rs.true_ticks > 0, "{d}: the walk should enter a region");
                unsafe { std::env::set_var("MZ_NC", "infalse") };
                let n = run(dir, false, false).unwrap();
                unsafe { std::env::remove_var("MZ_NC") };
                println!("{d}: negative control infalse: {} of {} walks ({:?})", n.agreed, n.walks, n.err);
                assert!(n.agreed < n.walks, "{d}: the infalse control should diverge");
                assert!(z.jb_picks > 0 && z.jb_weights.0 > 0 && z.jb_place.0 > 0, "{d}: the jukebox's picks");
                // lane M13: the mission's sound list computed (no sound fed), the sound-group picks
                // split by caller (the vocal queue's after the jukebox)
                println!(
                    "{d}: jukebox (M13): {} sounds fed, {} entries without a sound played, {} pick windows split ({} vocal picks, {} jukebox places computed in them), {} walk draws after the jukebox",
                    z.jb_sounds_fed, z.jb_sounds_none, z.jb_picks_split, z.jb_vocal, z.jb_place_picks, z.jb_walk_after
                );
                assert!(z.jb_sounds_fed == 0 && z.jb_sounds_none > 0, "{d}: the sound list");
                assert!(z.jb_picks_split > 0 && z.jb_vocal > 0, "{d}: the picks' split");
                // negative controls: each pick's draw one place early; the weights zero (lane M11's
                // port); every jukebox name a sound (lane M12's); every pick before the jukebox
                for nc in ["jbplace", "jbzero", "sndall", "pickall", "jbwalk"] {
                    if nc == "pickall" && z.jb_place_picks == 0 {
                        // no jukebox draw in a window with the vocal queue's picks (rec20v to its first shot)
                        println!("{d}: negative control pickall: no jukebox draw in a split window");
                        continue;
                    }
                    if nc == "jbwalk" && z.jb_walk_after == 0 {
                        // no walk draw after the jukebox (no anim of priority past CSnd::PostTick's drew)
                        println!("{d}: negative control jbwalk: no walk draw after the jukebox");
                        continue;
                    }
                    unsafe { std::env::set_var("MZ_NC", nc) };
                    let n = run(dir, false, false).unwrap();
                    let bad = n.z.jb.1 + n.z.jb_after.1 + n.z.jb_weights.1 + n.z.jb_state.1 + n.z.jb_place.1;
                    println!(
                        "{d}: negative control {nc}: jukebox ticks {} draws differ, {} states after, {} weights, {} before",
                        n.z.jb.1, n.z.jb_after.1, n.z.jb_weights.1, n.z.jb_state.1
                    );
                    assert!(bad > 0, "{d}: the {nc} control should differ");
                }
                unsafe { std::env::remove_var("MZ_NC") };
            }
            // negative controls: a team's test passing any live entity (the enemies stand in the
            // SEALs' regions); GetLocation over the first map alone; the others' draws all after
            // the overlay; the ripple node a frame early
            unsafe { std::env::set_var("MZ_NC", "team") };
            let n = run(dir, false, false).unwrap();
            println!("{d}: negative control team: {} of {} walks ({:?})", n.agreed, n.walks, n.err);
            assert!(n.agreed < n.walks, "{d}: the team control should diverge");
            unsafe { std::env::set_var("MZ_NC", "map0") };
            let n = run(dir, false, false).unwrap();
            println!(
                "{d}: negative control map0: m_mapLoc {} of {} differ",
                n.r.locs.1,
                n.r.locs.0 + n.r.locs.1
            );
            assert!(n.r.locs.1 > 0, "{d}: the map0 control should differ");
            for nc in ["zporder", "hwearly"] {
                unsafe { std::env::set_var("MZ_NC", nc) };
                let n = run(dir, false, false).unwrap();
                println!(
                    "{d}: negative control {nc}: buffer elements {} differ, rand at the particle tick {} differ",
                    n.p.elems.1, n.z.zp.1
                );
                assert!(n.p.elems.1 > 0, "{d}: the {nc} control should differ");
            }
            unsafe { std::env::remove_var("MZ_NC") };
        }
        let n = run(dir, true, false).unwrap();
        println!(
            "{d}: negative control, each walk the next walk's dT: {} of {} walks ({:?})",
            n.agreed, n.walks, n.err
        );
        assert!(n.agreed < n.walks, "{d}: the dT control should diverge");
        let n = run(dir, false, true).unwrap();
        println!(
            "{d}: negative control, the ring a frame late: {} of {} post ticks differ",
            n.post_bad,
            n.post_bad + n.post_eq
        );
        assert!(n.post_bad > 0, "{d}: the stale ring should differ");
    }
}

/// Lane M15: the shell ejects -- common's shell_eject (a muzzle's CALL_ANIMATION, run within 10 m of
/// the camera: rec21v's firefight never passed its RANGE_TEST) on a record of the player firing
/// (socom-port `test/mstart_shells.pad`, made with PLAT_SIM_TRACE=1 PLAT_DI_TRACE=1 so the walls'
/// rays carry `[di] I` lines): OBJECT_MOTION's heading (0x10: four draws through the fire node), the
/// fire direction's push (0x800), the roll (0x400), the ground and the walls (0x40, 0x80: the world's
/// collision, `client::mzanim::disc_walls`) computed -- each tick's whole record equal to `[fe] R`,
/// each draw computed from this side's stream at the record's `[rand]` place, each wall ray's ends
/// equal to its `[di] I` line and its answer computed equal to the line's nearest hit (the record's
/// where its hits are the world's and more: the mission's own nodes). Negative
/// controls: the draws one place early (randplace), the world answering nothing (nowalls), a SEAL's
/// ripple bound by the old `[ms] Hw` owner rather than its `[ms] Aa` node (hwowner). MZ_SHELL_RECS
/// (colon-separated), default ~/.cache/socom-mstart/rec23s (`PLAT_SIM_TRACE=1 PLAT_DI_TRACE=1
/// PAD=test/mstart_shells.pad RUN_TIMEOUT=9000 PLAT_RAND_TRACE=2 FRAME_EVERY=100000
/// tools/mstart_record.sh ~/.cache/socom-mstart/rec23s 5400:1`). Missing records FAIL (SIM_ALLOW_SKIP=1:
/// a skip).
#[test]
fn mzanim_shells() {
    let _turn = NC.lock().unwrap_or_else(|e| e.into_inner());
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("MZ_SHELL_RECS").unwrap_or(format!("{home}/.cache/socom-mstart/rec23s"));
    let present: Vec<&str> = recs.split(':').filter(|d| gamez::runlog::exists(format!("{d}/run.log"))).collect();
    if present.is_empty() {
        if std::env::var("SIM_ALLOW_SKIP").as_deref() == Ok("1") {
            println!("SKIP: mzanim_shells: none of its records ({recs}) exist (SIM_ALLOW_SKIP=1)");
            return;
        }
        panic!("mzanim_shells: none of its records exist ({recs}); make one (see the test's doc) or set SIM_ALLOW_SKIP=1");
    }
    for d in present {
        let dir = std::path::Path::new(d);
        let Some(r) = run(dir, false, false) else {
            println!("SKIP: no disc");
            return;
        };
        let st = &r.st;
        let p = &r.p;
        println!(
            "{d}: {} of {} walks agree ({} lines, {} in order); OBJECT_MOTION whole records {}/{}; walk draws computed {}/{} ({} fed); wall rays' ends {}/{} ({} without a line); walls computed {}/{} ({} fed, {} hits); bounce sounds {}; instances {} equal / {} differ; particle buffer {} frames / {} differ, {} elements differ; {:?}; {:?}",
            r.agreed,
            r.walks,
            r.lines,
            r.in_order,
            st.motion_whole.0,
            st.motion_whole.0 + st.motion_whole.1,
            st.motion_rand.0,
            st.motion_rand.0 + st.motion_rand.1,
            st.motion_rand.2,
            st.motion_rays.0,
            st.motion_rays.0 + st.motion_rays.1,
            st.motion_rays.2,
            st.motion_walls.0,
            st.motion_walls.0 + st.motion_walls.1,
            st.motion_walls.2,
            st.motion_wall_hits,
            st.motion_sounds,
            r.inst_eq,
            r.inst_bad,
            p.frames.0,
            p.frames.1,
            p.elems.1,
            r.err,
            st.motion_first
        );
        assert_eq!(r.agreed, r.walks, "{d}: {:?}", r.err);
        assert_eq!(r.in_order, r.lines, "{d}: the walk's order");
        assert!(st.motion_whole.0 > 0 && st.motion_whole.1 == 0, "{d}: OBJECT_MOTION's records");
        assert!(
            st.motion_rand.0 > 0 && st.motion_rand.1 == 0 && st.motion_rand.2 == 0,
            "{d}: the walk's draws (lane M16: none fed -- before the stream, from the seed)"
        );
        assert!(
            st.motion_rays.0 > 0 && st.motion_rays.1 == 0 && st.motion_rays.2 == 0,
            "{d}: the walls' rays"
        );
        // fed only where the record's hits are this world's and more (the mission's own nodes: a
        // vehicle's DI, a character's box -- not in LoadWorld's world)
        println!(
            "{d}: wall answers on the mission's own nodes (the record's) {}: {:?}",
            st.motion_walls_mission, st.motion_walls_nodes
        );
        assert!(
            st.motion_walls.0 > 0 && st.motion_walls.1 == 0 && st.motion_walls.2 == st.motion_walls_mission && st.motion_wall_hits > 0,
            "{d}: the walls' answers"
        );
        assert!(r.inst_eq > 0 && r.inst_bad == 0, "{d}: the instances");
        assert!(p.elems.1 == 0 && p.after.1 == 0, "{d}: the particles");
        // (hwowner, lane M15: a SEAL's ripple bound by the old [ms] Hw owner, not its [ms] Aa node)
        // (rangenode, lane M16: RANGE_TEST's ends without their nodes -- the shell eject's camera test)
        // (srcidle, lane M13's: a done anim's going source not keeping it running -- moved here by lane M16)
        // (mcamnoskip, lane M17: HudTick's cross skip not holding the mission camera three frames --
        // rec23s's front end skips m51bs)
        println!(
            "{d}: lane M17: HUD_TRIGGER_MISSION_CAM (started, one playing, not found, ticks) {:?}, cleared {}, cross skips {}",
            r.i.mcam, r.i.mcam_cleared, r.i.mcam_skips
        );
        assert!(r.i.mcam.0 > 0 && r.i.mcam.3 > 0 && r.i.mcam_skips > 0, "{d}: the mission camera");
        for nc in ["randplace", "nowalls", "hwowner", "rangenode", "srcidle", "mcamnoskip"] {
            unsafe { std::env::set_var("MZ_NC", nc) };
            let n = run(dir, false, false).unwrap();
            unsafe { std::env::remove_var("MZ_NC") };
            let bad = n.st.motion_whole.1 + n.st.motion_rand.1 + n.st.motion_rays.1 + n.st.motion_walls.1 + n.inst_bad + n.p.elems.1;
            println!(
                "{d}: negative control {nc}: {} of {} walks; records {} differ, draws {} differ, rays {} differ, walls {} differ, instances {} differ, buffer elements {} differ; answers taken as the mission's {} (was {})",
                n.agreed,
                n.walks,
                n.st.motion_whole.1,
                n.st.motion_rand.1,
                n.st.motion_rays.1,
                n.st.motion_walls.1,
                n.inst_bad,
                n.p.elems.1,
                n.st.motion_walls_mission,
                st.motion_walls_mission
            );
            assert!(n.agreed < n.walks || bad > 0, "{d}: the {nc} control should differ");
        }
    }
}

/// Lane M16: the AI's AttackTick draws computed on a record with the AI's trace -- `client::aidraws`
/// rebuilds the stream (the particle tick's and the overlay's quiet draws put back between the `Zp` /
/// `Zr` anchors, each anchor's count and state and each traced value held), `sim::airand::frame_draws`
/// (lane S34, with M51's gate) gives each AttackTick's draws, and every particle tick's window takes
/// the AI's share as the model's rather than the census's: the stream then held at every particle tick
/// and overlay as before. Negative controls: the model's timer not run down on the firing path
/// (ainorundown: `Neg::no_rundown`), each particle tick's restored draws one short (aigap). MZ_AI_RECS
/// (colon-separated), default ~/.cache/socom-mstart/rec24a (`PLAT_AI_TRACE=1 PLAT_SIM_TRACE=1
/// PAD=test/mstart_region.pad RUN_TIMEOUT=16000 PLAT_RAND_TRACE=2 FRAME_EVERY=100000
/// tools/mstart_record.sh ~/.cache/socom-mstart/rec24a <rec22v's ranges>`: rec22v's run, ~88 min,
/// 4.4 GB). Missing records FAIL (SIM_ALLOW_SKIP=1: a skip).
#[test]
fn mzanim_ai() {
    let _turn = NC.lock().unwrap_or_else(|e| e.into_inner());
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("MZ_AI_RECS").unwrap_or(format!("{home}/.cache/socom-mstart/rec24a"));
    let present: Vec<&str> = recs.split(':').filter(|d| gamez::runlog::exists(format!("{d}/run.log"))).collect();
    if present.is_empty() {
        if std::env::var("SIM_ALLOW_SKIP").as_deref() == Ok("1") {
            println!("SKIP: mzanim_ai: none of its records ({recs}) exist (SIM_ALLOW_SKIP=1)");
            return;
        }
        panic!("mzanim_ai: none of its records exist ({recs}); make one (see the test's doc) or set SIM_ALLOW_SKIP=1");
    }
    for d in present {
        let dir = std::path::Path::new(d);
        let Some(r) = run(dir, false, false) else {
            println!("SKIP: no disc");
            return;
        };
        let z = &r.z;
        println!(
            "{d}: {} of {} walks agree; rand at the particle tick {}/{}, at the overlay {}/{}; particle buffer {} elements differ; {:?}",
            r.agreed,
            r.walks,
            z.zp.0,
            z.zp.0 + z.zp.1,
            z.zr.0,
            z.zr.0 + z.zr.1,
            r.p.elems.1,
            r.err
        );
        assert_eq!(r.agreed, r.walks, "{d}: {:?}", r.err);
        assert!(
            z.zp.0 > 0 && z.zp.1 == 0 && z.zr.1 == 0 && z.split_bad == 0,
            "{d}: the rand stream by frame"
        );
        assert!(r.p.elems.1 == 0, "{d}: the particles");
        let Some(ai) = &r.ai else {
            panic!("{d}: no AI trace ([ai] At lines)")
        };
        let rc = &ai.recon;
        println!(
            "{d}: the AI's draws (M16): stream rebuilt -- {} traced, {} restored, anchors {}/{}, overlay {}/{}, values bad {}, gaps bad {}; {} At lines over {} frames with draws: model {} computed + {} fed = the record's {} ({} ticks differ: {:?}); in the windows {} computed + {} fed of {}, {} split bad; the rest fed {} + {}",
            rc.traced,
            rc.restored,
            rc.anchors.0,
            rc.anchors.0 + rc.anchors.1,
            rc.overlay.0,
            rc.overlay.0 + rc.overlay.1,
            rc.values_bad,
            rc.gaps_bad,
            ai.ticks.len(),
            ai.frames,
            ai.ticks.iter().map(|t| u64::from(t.ours)).sum::<u64>(),
            ai.ticks.iter().map(|t| u64::from(t.fed)).sum::<u64>(),
            ai.ticks.iter().map(|t| u64::from(t.nd)).sum::<u64>(),
            ai.nd_diff,
            ai.nd_first_diff,
            z.ai_ours,
            z.ai_fed,
            z.ai_nd,
            z.ai_split_bad,
            z.fed_a,
            z.fed_b
        );
        assert!(
            rc.anchors.1 == 0 && rc.values_bad == 0 && rc.overlay.1 == 0 && rc.gaps_bad == 0,
            "{d}: the stream rebuilt"
        );
        assert!(z.ai_ours > 0 && z.ai_split_bad == 0 && ai.nd_diff == 0, "{d}: the AI's draws");
        // lane M17: camera_jiggle on the player's camera_effects node, PLAYER_INDOORS (the body's
        // m_inside from its altitude polygon) and CAMERA_INDOORS (the camera's ground) computed
        let i = &r.i;
        println!(
            "{d}: lane M17: PLAYER_INDOORS + CAMERA_INDOORS computed {} (altitude hits found {}, not {}; inside bits taken {}; walks with the player inside {}, the camera {}); HUD_TRIGGER_MISSION_CAM (started, one playing, not found, ticks) {:?}, cleared {}; camera_effects at the end {:?}",
            i.ticks, i.alt_found, i.alt_missing, i.taken, i.inside_frames, i.cam_inside_frames, i.mcam, i.mcam_cleared, r.fx
        );
        assert!(
            i.ticks > 0 && i.inside_frames > 0 && i.cam_inside_frames > 0 && r.fx.is_some(),
            "{d}: the indoors tests and the camera's effects node"
        );
        assert!(i.mcam.0 > 0 && i.mcam.3 > 0 && i.mcam.2 == 0, "{d}: the mission cameras");
        println!("{d}: lane M17: LIGHT computed {}", i.light_ticks);
        assert!(i.light_ticks > 0, "{d}: LIGHT");
        let mut byc: Vec<(&String, &u64)> = z.rand_by_caller.iter().collect();
        byc.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        for (k, n) in byc.iter().filter(|x| x.0.starts_with("fed ")).take(25) {
            println!("{d}:   traced draws fed {n:7} {k}");
        }
        for nc in ["nofx", "indoorsnow", "cam0", "mcamdone", "lightnow"] {
            unsafe { std::env::set_var("MZ_NC", nc) };
            let n = run(dir, false, false).unwrap();
            unsafe { std::env::remove_var("MZ_NC") };
            println!("{d}: negative control {nc}: {} of {} walks agree ({:?})", n.agreed, n.walks, n.err);
            assert!(n.agreed < n.walks, "{d}: the {nc} control should differ");
        }
        for nc in ["ainorundown", "aigap"] {
            unsafe { std::env::set_var("MZ_NC", nc) };
            let n = run(dir, false, false).unwrap();
            unsafe { std::env::remove_var("MZ_NC") };
            let (nz, na) = (&n.z, n.ai.as_ref().unwrap());
            println!(
                "{d}: negative control {nc}: rand at the particle tick {} differ, at the overlay {} differ, ticks {} differ ({:?}), stream values bad {} anchors bad {}, buffer elements {} differ",
                nz.zp.1, nz.zr.1, na.nd_diff, na.nd_first_diff, na.recon.values_bad, na.recon.anchors.1, n.p.elems.1
            );
            assert!(
                (nz.zp.1 + nz.zr.1 + n.p.elems.1) as u64 + na.recon.values_bad > 0 && na.nd_diff > 0 || na.recon.values_bad > 0,
                "{d}: the {nc} control should differ"
            );
        }
    }
}

/// Lane pworld6: CAMERA_PARAMS (CCamera::CmdBeginParams / CmdTickParams, `client::camparams`) computed on the world's
/// camera from CSaveLoad::Load's parameters: after every walk the camera's tag_CAMERA_PARAMS (words 4-35: the fog
/// colour, the FOVs, the three planes, the fog's ranges, colours and flags; fog A/B from RenderWorld's Update) equal to
/// the walk's `[ms] W` -- init_lens_fx, the lens effects' to_first/to_third_person, the cutscene's m51bs and otc_init
/// with their saves and restores. MZ_CP_RECS (colon-separated), default ~/.cache/socom-mstart/rec23s (mzanim_shells').
/// PlayMPEG (the mission's UI command 0x101: objectives' films, `client::mzfree::Mpeg`) computed too: each call's
/// answer the record's walk. Negative controls: the tracks not applied (cpskip), RESTORE_PARAMS not run (cpnorestore),
/// PlayMPEG done at once (mpegdone: the walk diverges); the keys' interpolation
/// not made (cpnolerp: the last key at once) is reported, not asserted -- rec23s' commands all run at time 0. Missing records FAIL (SIM_ALLOW_SKIP=1: a skip).
#[test]
fn mzanim_camparams() {
    let _turn = NC.lock().unwrap_or_else(|e| e.into_inner());
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("MZ_CP_RECS").unwrap_or(format!("{home}/.cache/socom-mstart/rec23s"));
    let present: Vec<&str> = recs.split(':').filter(|d| gamez::runlog::exists(format!("{d}/run.log"))).collect();
    if present.is_empty() {
        if std::env::var("SIM_ALLOW_SKIP").as_deref() == Ok("1") {
            println!("SKIP: mzanim_camparams: none of its records ({recs}) exist (SIM_ALLOW_SKIP=1)");
            return;
        }
        panic!("mzanim_camparams: none of its records exist ({recs}); SIM_ALLOW_SKIP=1 to skip");
    }
    for d in present {
        let dir = std::path::Path::new(d);
        let Some(r) = run(dir, false, false) else {
            println!("SKIP: no disc");
            return;
        };
        println!(
            "{d}: {} of {} walks agree; CAMERA_PARAMS {} begins, {} ticks; the camera's parameters {} walks equal, {} differ; first differing words {:x?}; the far plane at a source's making equal to the frame's {}, differing {}; particle buffer {} frames / {} differ, {} elements differ; {:?}",
            r.agreed,
            r.walks,
            r.cp.3,
            r.cp.4,
            r.cp.0,
            r.cp.1,
            r.cp.2,
            r.cp_far.0,
            r.cp_far.1,
            r.p.frames.0,
            r.p.frames.1,
            r.p.elems.1,
            r.err
        );
        assert_eq!(r.agreed, r.walks, "{d}: {:?}", r.err);
        assert!(r.cp.3 > 0 && r.cp.4 > 0, "{d}: CAMERA_PARAMS ran");
        assert!(r.cp.0 > 0 && r.cp.1 == 0, "{d}: the camera's parameters: {:x?}", r.cp.2);
        let mp = r.mpeg.clone().unwrap_or_default();
        println!("{d}: PlayMPEG {} waiting, {} done; films {:?}", mp.calls.0, mp.calls.1, mp.films);
        let l = r.lens.clone().unwrap_or_default();
        println!(
            "{d}: TRUE_COLOR_SCALE {} ticks, the lens colours after {:?}; MESSAGE {} lines {:?}",
            l.ticks,
            l.color,
            l.messages.len(),
            l.messages
        );
        assert!(l.ticks > 0 && !l.messages.is_empty(), "{d}: TRUE_COLOR_SCALE and MESSAGE ran");
        println!(
            "{d}: the particles' texture list: {} frames equal to [ms] P, {} ours a prefix (the weapons' adds), {} differ {:?}",
            r.ptex.0, r.ptex.1, r.ptex.2, r.ptex.3
        );
        assert!(r.ptex.0 > 0 && r.ptex.2 == 0, "{d}: the particles' texture list");
        assert!(mp.calls.0 > 0 && mp.calls.1 == mp.calls.0, "{d}: PlayMPEG's calls");
        if std::env::var_os("MZ_CP_NO_NC").is_some() {
            continue;
        }
        for nc in ["cpskip", "cpnorestore", "mpegdone", "cpnolerp", "lensnotdone"] {
            unsafe { std::env::set_var("MZ_NC", nc) };
            let n = run(dir, false, false).unwrap();
            unsafe { std::env::remove_var("MZ_NC") };
            println!(
                "{d}: negative control {nc}: {} of {} walks; parameters {} equal, {} differ",
                n.agreed, n.walks, n.cp.0, n.cp.1
            );
            if nc != "cpnolerp" {
                assert!(n.cp.1 > 0 || n.agreed < n.walks, "{d}: the {nc} control should differ");
            }
        }
    }
}

/// Lane pworld8: DYNAMICS_RELEASE_CAMERA / DYNAMICS_ACQUIRE_CAMERA and SET/GET_CAMERA_REGION_TEST computed
/// (`client::mzfree::Film`): after every walk `CCamera::m_dynamics_controlled` equal to whether the record's frame
/// ticked the app camera (its `[sim] Ac` line: CAppCamera::Tick runs only under func_00299C00) -- the mission's films
/// (m51bs, M51's tutorial cameras: otc_init's release, its cleanup's acquire when the HUD's skip stops the camera's
/// anim). MZ_FILM_RECS (colon-separated), default rec23s and rec22v (rec22v traces no `[sim]` lines: no switch to hold). Negative control: MZ_NC=filmnoswitch (the switch
/// never changed: the released frames differ). Lane pworld9: while released, the walk's camera node after the walk equal
/// word for word to the frame's `[ms] W` camera (OBJECT_MOTION_SI_SCRIPT computed: m51tut01's camera); control
/// MZ_NC=sistill (the script's frames played, the node not moved). Missing records FAIL (SIM_ALLOW_SKIP=1: a skip).
#[test]
fn mzanim_film() {
    let _turn = NC.lock().unwrap_or_else(|e| e.into_inner());
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("MZ_FILM_RECS").unwrap_or(format!("{home}/.cache/socom-mstart/rec23s:{home}/.cache/socom-mstart/rec22v"));
    let present: Vec<&str> = recs.split(':').filter(|d| gamez::runlog::exists(format!("{d}/run.log"))).collect();
    if present.is_empty() {
        if std::env::var("SIM_ALLOW_SKIP").as_deref() == Ok("1") {
            println!("SKIP: mzanim_film: none of its records ({recs}) exist (SIM_ALLOW_SKIP=1)");
            return;
        }
        panic!("mzanim_film: none of its records exist ({recs}); SIM_ALLOW_SKIP=1 to skip");
    }
    for d in present {
        let dir = std::path::Path::new(d);
        let Some(r) = run(dir, false, false) else {
            println!("SKIP: no disc");
            return;
        };
        let fl = r.film_state.clone().unwrap_or_default();
        println!(
            "{d}: {} of {} walks agree; the camera's switch after the walk equal to the frame's camera tick on {} walks, differing {} (first {:?}), {} with no walk or no [sim] F; commands run {:?} (release, acquire, set region, get region), the region test {}; {:?}",
            r.agreed, r.walks, r.film.0, r.film.1, r.film.2, r.film.3, fl.ticks, fl.region_test, r.err
        );
        assert_eq!(r.agreed, r.walks, "{d}: {:?}", r.err);
        assert!(fl.ticks[0] > 0 && fl.ticks[1] > 0, "{d}: the switch commands ran");
        // (a record with no `[sim]` lines -- rec22v -- has no camera ticks to hold the switch to)
        let has_sim = r.film.0 + r.film.1 > 0;
        if has_sim {
            assert!(
                r.film.0 > 0 && r.film.1 == 0,
                "{d}: the camera's switch against its ticks: first differing {:?}",
                r.film.2
            );
        }
        println!(
            "{d}: released walks' camera node against the frame's [ms] W: {} equal, {} differ (first {:?}, max {})",
            r.film_cam.0, r.film_cam.1, r.film_cam.2, r.film_cam.3
        );
        assert!(
            r.film_cam.1 == 0,
            "{d}: the film's camera against [ms] W: first differing {:?}",
            r.film_cam.2
        );
        println!("{d}: BLUR3D ticks computed {} (the walks' done and dT)", r.st.blur_cmds);
        if std::env::var_os("MZ_FILM_NO_NC").is_some() {
            continue;
        }
        if has_sim {
            unsafe { std::env::set_var("MZ_NC", "filmnoswitch") };
            let n = run(dir, false, false).unwrap();
            unsafe { std::env::remove_var("MZ_NC") };
            println!(
                "{d}: negative control filmnoswitch: {} equal, {} differ (first {:?})",
                n.film.0, n.film.1, n.film.2
            );
            assert!(n.film.1 > 0, "{d}: the filmnoswitch control should differ");
        }
        // lane pworld9: OBJECT_MOTION_SI_SCRIPT's frames played without the node moved -- the film's camera differs
        unsafe { std::env::set_var("MZ_NC", "sistill") };
        let n = run(dir, false, false).unwrap();
        unsafe { std::env::remove_var("MZ_NC") };
        println!(
            "{d}: negative control sistill: the film's camera {} equal, {} differ (first {:?})",
            n.film_cam.0, n.film_cam.1, n.film_cam.2
        );
        assert!(n.film_cam.1 > 0, "{d}: the sistill control should differ");
    }
}

/// The record's message pop-ups, from its `[screen]` lines: each frame block that first shows the prompt
/// ("TO CONTINUE"), the lines new to it (the prompt left out) joined -- in order.
fn screen_popups(log: &std::path::Path) -> Vec<String> {
    let b = gamez::runlog::read(log).unwrap_or_default();
    let text = String::from_utf8_lossy(&b);
    let (mut out, mut prev, mut cur): (Vec<String>, Vec<String>, Vec<String>) = (vec![], vec![], vec![]);
    let mut open = false;
    let mut flush = |prev: &mut Vec<String>, cur: &mut Vec<String>, open: &mut bool| {
        let up = cur.iter().any(|l| l.contains("TO CONTINUE"));
        if up && !*open {
            let new: Vec<&str> = cur
                .iter()
                .filter(|l| !prev.contains(l) && !l.contains("TO CONTINUE"))
                .map(String::as_str)
                .collect();
            out.push(new.join(" ").split_whitespace().collect::<Vec<_>>().join(" "));
        }
        *open = up;
        *prev = std::mem::take(cur);
    };
    for l in text.lines() {
        if l.starts_with("[screen] frame ") {
            flush(&mut prev, &mut cur, &mut open);
        } else if let Some(t) = l.strip_prefix("[screen]   ") {
            cur.push(t.to_string());
        }
    }
    flush(&mut prev, &mut cur, &mut open);
    out
}

/// Lane pworld10: HUD_TRIGGER_POPUP computed (`client::popup`: hudTriggerPopup by the anim's name over hud.rdr's
/// AnimCmd triggers, hudOpenPopup's tests -- the menu state the film's, the player alive, the help valve, the abort
/// valve). Held: every walk agrees (the command done at once, its dT untouched); the messages opened, in order, are
/// the record's pop-ups (`[screen]`: the text the pop-up's lines show, the TextId through TranslateString -- the
/// HudC table's text); after each open the record's scheduler is stopped (no walk: PauseGame on the menu state 3). MZ_POPUP_RECS (colon-separated), default rec23s and rec22v. Control MZ_NC=popupnone
/// (the trigger found, nothing opened): no message opened.
#[test]
fn mzanim_popup() {
    let _turn = NC.lock().unwrap_or_else(|e| e.into_inner());
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("MZ_POPUP_RECS").unwrap_or(format!("{home}/.cache/socom-mstart/rec23s:{home}/.cache/socom-mstart/rec22v"));
    let present: Vec<&str> = recs.split(':').filter(|d| gamez::runlog::exists(format!("{d}/run.log"))).collect();
    if present.is_empty() {
        if std::env::var("SIM_ALLOW_SKIP").as_deref() == Ok("1") {
            println!("SKIP: mzanim_popup: none of its records ({recs}) exist (SIM_ALLOW_SKIP=1)");
            return;
        }
        panic!("mzanim_popup: none of its records exist ({recs}); SIM_ALLOW_SKIP=1 to skip");
    }
    for d in present {
        let dir = std::path::Path::new(d);
        let Some(r) = run(dir, false, false) else {
            println!("SKIP: no disc");
            return;
        };
        let p = r.popups.clone().expect("hud.rdr's pop-ups");
        let mut tables = ui::loc::Tables::default();
        {
            let disc = oracle::disc().unwrap();
            let game = disc
                .entries()
                .iter()
                .map(|e| e.path.to_ascii_lowercase())
                .find(|p| p.ends_with("/m51.zdb"))
                .unwrap();
            let mut files = gamez::files::Files::new(disc);
            files.mount(Some(&game)).unwrap();
            tables.load(&mut files, "HudC", 0);
        }
        let ours: Vec<String> = p
            .opened
            .iter()
            .map(|&k| {
                String::from_utf8_lossy(&client::popup::Popups::text(&tables, &p.triggers[k].message.text_id))
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        let theirs = screen_popups(&dir.join("run.log"));
        println!(
            "{d}: {} of {} walks agree; HUD_TRIGGER_POPUP ticks {}, opened {} (record {}), unknown names {}, refused by the game {}, fed closes {}; pauses {:?}; {:?}",
            r.agreed,
            r.walks,
            p.cmd_ticks,
            ours.len(),
            theirs.len(),
            p.unknown,
            p.refused_by_game,
            p.fed_closes,
            r.popup_pause,
            r.err
        );
        assert_eq!(r.agreed, r.walks, "{d}: {:?}", r.err);
        assert!(p.cmd_ticks > 0, "{d}: the command ran");
        for (i, (a, b)) in ours.iter().zip(&theirs).enumerate() {
            assert_eq!(a, b, "{d}: pop-up {i}");
        }
        assert_eq!(ours.len(), theirs.len(), "{d}: the pop-ups opened");
        // (a paused frame records no dT: the pause's length against ForceOpenTime is not held, only that it paused)
        for &(fr, n, _) in &r.popup_pause {
            assert!(n > 0, "{d}: the scheduler ran on after the open at frame {fr}");
        }
        unsafe { std::env::set_var("MZ_NC", "popupnone") };
        let n = run(dir, false, false).unwrap();
        unsafe { std::env::remove_var("MZ_NC") };
        let np = n.popups.unwrap();
        println!("{d}: negative control popupnone: opened {}", np.opened.len());
        assert!(np.opened.is_empty(), "{d}: the popupnone control opens nothing");
    }
}

/// Lane pworld10: the play camera with the mission's camera_effects, held to a mission record's camera lines -- the
/// sim camera (`sim::camera_rec`: the record's followed SEAL and probe answers, its `[sim] Ac` eye and matrix) with
/// each frame's effects node's matrix as this side's walk of the record left it (`client::mzanim`'s camera_jiggle:
/// the walk that precedes the camera's frame -- the scheduler's anims, then CAppCamera::Tick). Held bit for bit on
/// every camera tick: the eye and the matrix (the probes reported: rec23s' `[di]` lines carry no group, the camera's
/// told by the flag before the `Ac` -- 35 frames' chords another system's or ClipChord's; the skeleton root fed from
/// `[ms] T 1 skel_root`). Control: the effects one walk late (differs); with none the sway is under camera_record's
/// loose rule (1e-3), reported. MZ_JIGGLE_RECS, default rec23s.
#[test]
fn mzanim_camera_jiggle() {
    let _turn = NC.lock().unwrap_or_else(|e| e.into_inner());
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("MZ_JIGGLE_RECS").unwrap_or(format!("{home}/.cache/socom-mstart/rec23s"));
    let present: Vec<&str> = recs.split(':').filter(|d| gamez::runlog::exists(format!("{d}/run.log"))).collect();
    if present.is_empty() {
        if std::env::var("SIM_ALLOW_SKIP").as_deref() == Ok("1") {
            println!("SKIP: mzanim_camera_jiggle: none of its records ({recs}) exist (SIM_ALLOW_SKIP=1)");
            return;
        }
        panic!("mzanim_camera_jiggle: none of its records exist ({recs}); SIM_ALLOW_SKIP=1 to skip");
    }
    for d in present {
        let dir = std::path::Path::new(d);
        let Some(r) = run(dir, false, false) else {
            println!("SKIP: no disc");
            return;
        };
        assert_eq!(r.agreed, r.walks, "{d}: {:?}", r.err);
        let disc = oracle::disc().unwrap();
        let game = disc
            .entries()
            .iter()
            .map(|e| e.path.to_ascii_lowercase())
            .find(|p| p.ends_with("/m51.zdb"))
            .unwrap();
        let mut files = gamez::files::Files::new(disc);
        files.mount(Some(&game)).unwrap();
        let mut d2 = oracle::disc().unwrap();
        let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).unwrap();
        let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
        let mut eng = gamez::world::Engine::new();
        let world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
        let peek = sim::camera::Camera::peek_decay_rate(&mut files).unwrap_or(0.0);
        let regions = sim::camera_rec::regions(&world, &eng.assets);
        let log = gamez::runlog::read(dir.join("run.log")).unwrap();
        let text = String::from_utf8_lossy(&log);
        let mut frs = sim::camera_rec::frames_with(&text, true);
        // the skeleton root's place in the SEAL's space (PartInSpace(m_root, 0)): a mission record traces no `[sim] Pd`;
        // its `[ms] T 1 skel_root` (the player's first child, after the world frame's RenderWorld: the pose the camera's
        // tick read, the frame's SEAL tick before it) -- fed, the translation row of the part's matrix
        let mut roots: std::collections::HashMap<u32, [f32; 3]> = Default::default();
        let mut w = 0u32;
        for l in text.lines() {
            if let Some(r) = l.strip_prefix("[ms] W ") {
                w = r.split(' ').next().and_then(|x| x.parse().ok()).unwrap_or(0);
            } else if let Some(r) = l.strip_prefix("[ms] T 1 skel_root ") {
                let t: Vec<f32> = r
                    .split(' ')
                    .skip(1)
                    .filter_map(|x| u32::from_str_radix(x, 16).ok())
                    .map(f32::from_bits)
                    .collect();
                if t.len() >= 16 {
                    roots.entry(w).or_insert([t[12], t[13], t[14]]);
                }
            }
        }
        let fed_roots = std::env::var("MZ_JIGGLE_ROOT").map_or(0, |v| v.parse().unwrap_or(0));
        for f in frs.iter_mut() {
            if f.root.is_none() {
                f.root = f.w.and_then(|w| roots.get(&(w + 1 - fed_roots.min(1))).copied());
            }
        }
        drop(text);
        drop(log);
        // the walk before the camera's frame: the one preceding world frame w + 1 (`[sim] F n field dT w` follows W w)
        let fx = &r.effects;
        let at = |lag: u32| move |f: &sim::camera_rec::Fr| f.w.and_then(|w| fx.get(&(w + 1 - lag)).copied());
        let o = sim::camera_rec::run(&frs, &regions, &mut vu0, &at(0), peek, sim::camera_rec::Ctl::None, false);
        let with = frs.iter().filter(|f| f.ac.is_some() && at(0)(f).is_some()).count();
        println!(
            "{d}: camera ticks {} ({} with the walk's effects): eye and matrix equal bit for bit on {}, probes too on {}; first difference {:?}; probes alone differing first {:?}; peeking {}, after a peek {}",
            o.ticks, with, o.view_same, o.same, o.first, o.probe_only, o.peek, o.after_peek
        );
        assert!(o.ticks > 0 && with > 0, "{d}: no camera tick with the walk's effects");
        // (the record's probes carry no group: a probe of another system with the camera flag is not told apart, so
        // the probes are reported, the view -- the eye and the matrix camera_jiggle multiplies -- held)
        assert_eq!(o.view_same, o.ticks, "{d}: the camera with camera_jiggle: {:?}", o.first);
        // the effects not unit (the jiggle's sway moved the node) on the camera's frames: what the controls can see
        let swayed = frs
            .iter()
            .filter(|f| f.ac.is_some() && at(0)(f).is_some_and(|e| e != sim::camera_rec::UNIT))
            .count();
        println!("{d}: the effects node off the unit matrix on {swayed} camera frames");
        // (with no effects the rule is camera_record's sim one: the implied effects within 1e-3 of the unit, the eye
        // bit for bit -- the bit-for-bit matrix is the effects' alone)
        let n = sim::camera_rec::run(&frs, &regions, &mut vu0, &at(0), peek, sim::camera_rec::Ctl::NoEffects, false);
        println!(
            "{d}: control (no effects, the loose rule): eye and matrix {} of {}",
            n.view_same, n.ticks
        );
        let l = sim::camera_rec::run(&frs, &regions, &mut vu0, &at(1), peek, sim::camera_rec::Ctl::None, false);
        println!(
            "{d}: negative control (the effects a walk late): eye and matrix {} of {}",
            l.view_same, l.ticks
        );
        if swayed > 0 {
            assert!(l.view_same < l.ticks, "{d}: the late-effects control should differ");
        }
    }
}
