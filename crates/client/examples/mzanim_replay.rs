//! `mzanim_replay REC_DIR [FRAMES]` (lane M9): the mission's ZAnim (`client::mzanim`) run walk by
//! walk against the port's record (socom-port `tools/mstart_record.sh`'s run.log): every `[fe] C`
//! line per anim, the instances' trees against `[ms] I`, the post effect against `[ms] Ep` / `[ms] E`.
//! MZ_FEED=hex,hex: command types fed although modelled (negative controls); MZ_DT=shift: each walk
//! given the next walk's dT (a timing control); MZ_VERBOSE=1 every walk's counts.
fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("REC_DIR"));
    let max: usize = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(usize::MAX);
    let disc = oracle::disc().expect("disc");
    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with("/m51.zdb"))
        .unwrap();
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).unwrap();
    let mz = ui::zanim::load(&mut files, "/run/sp/m51/mzanim.zar").expect("mzanim");
    let cz = ui::zanim::load(&mut files, "/run/czanim.zar").expect("czanim");
    let mut eng = gamez::world::Engine::new();
    let mut world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
    let valves = client::mzanim::read_fe_valves(&dir.join("run.log")).expect("run.log");
    let mut m = client::mzanim::Mission::new(&mz, &cz, &valves, &mut world.tree, &mut eng.assets);
    {
        let mut d2 = oracle::disc().expect("disc");
        let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("overlays");
        m.set_image(&ovl.ftscore);
        m.set_aimaps(sim::aimap::AiMaps::load(&mut files, "m51", &ovl.zsealetc).expect("aimaps.mps"));
        m.set_playlists(client::jukebox::load(&mut files, "m51").expect("sndjukeboxm.rdr"));
        // lane M17: PLAYER_INDOORS's ground probe (MZ_INDOORS=0: fed)
        if std::env::var("MZ_INDOORS").as_deref() != Ok("0") {
            m.altitude = client::mzanim::disc_altitude(&mut files, "m51", &ovl.ftscore);
        }
        // lane M17: the mission's cameras (HUD_TRIGGER_MISSION_CAM; MZ_MCAM=0: fed)
        if std::env::var("MZ_MCAM").as_deref() != Ok("0") {
            m.missioncams = client::mzanim::mission_cams(&mut files, "m51").expect("missioncams.rdr");
        }
        // lane M16: the AI's AttackTick draws computed (a record with the AI's trace; MZ_AI=0 off)
        if std::env::var("MZ_AI").as_deref() != Ok("0") {
            let neg = std::env::var("MZ_NC").is_ok_and(|v| v == "ainorundown").then(|| sim::airand::Neg {
                no_rundown: true,
                ..Default::default()
            });
            m.ai = client::aidraws::load_m51(&dir.join("run.log"), &mut files, &ovl.zsealetc, neg);
        }
    }
    // lane M14: the materials (OBJECT_MOTION's ground: a liquid stops it)
    if let Some(mats) = sim::material::Materials::load(&mut files, "m51", world.default_material.as_deref()) {
        m.set_materials(mats);
    }
    m.feed_types = std::env::var("MZ_FEED")
        .map(|v| v.split(',').filter_map(|x| u16::from_str_radix(x, 16).ok()).collect())
        .unwrap_or_default();
    let t0 = std::time::Instant::now();
    let rec = client::mzanim::read_record(&dir.join("run.log"), &m.names).expect("run.log");
    if std::env::var_os("MZ_SEEDDBG").is_some() {
        for f in rec
            .iter()
            .filter(|f| f.rand_abs.iter().any(|x| x.is_some()) || f.zr_abs.is_some())
            .take(20)
        {
            println!(
                "[seed] frame {}: rand {} abs0 {:?} n {} zr {:?} zr_abs {:?} seed {:?}",
                f.frame,
                f.rand.len(),
                f.rand_abs.iter().flatten().next(),
                f.rand_abs.iter().filter(|x| x.is_some()).count(),
                f.zr.map(|z| z.0),
                f.zr_abs,
                f.seed_at
            );
        }
        println!(
            "[seed] first frames: {:?}",
            rec.iter()
                .take(5)
                .map(|f| (f.frame, f.rand.len(), f.zr.map(|z| z.0)))
                .collect::<Vec<_>>()
        );
        let fz = rec.iter().position(|f| f.zr.is_some());
        println!(
            "[seed] first zr frame index {fz:?}: rand lines before it {}",
            rec.iter().take(fz.unwrap_or(0) + 1).map(|f| f.rand.len()).sum::<usize>()
        );
        return;
    }
    eprintln!(
        "[mz] {} walks read ({:.1} s); {} anims in the mission's sets",
        rec.len(),
        t0.elapsed().as_secs_f32(),
        m.names.len()
    );
    // lane M14: what the record allows computed (drop_item's motion, the fresh angle)
    m.prepare(&rec);
    // lane M15: the world's collision (OBJECT_MOTION's walls) on a record with the rays' [di] lines;
    // MZ_WALLS=0: the record's answers (fed)
    if std::env::var("MZ_WALLS").as_deref() != Ok("0") && rec.iter().any(|f| !f.di.is_empty()) {
        let mut d2 = oracle::disc().expect("disc");
        let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("overlays");
        if let Some(w) = client::mzanim::disc_walls(&mut files, "m51", &ovl.ftscore) {
            m.set_walls(w);
        }
    }
    // lane M12: the particles, the rand stream, the jukebox and the instances held up to the first
    // shot (MZ_HOLD=all: past it too)
    if std::env::var("MZ_HOLD").as_deref() != Ok("all") {
        m.hold_until = client::mzanim::hold_from(&rec);
    }
    eprintln!("[mz] held up to (hold_from): {:?}", m.hold_until);
    let verbose = std::env::var_os("MZ_VERBOSE").is_some();
    let shift = std::env::var("MZ_DT").is_ok_and(|v| v == "shift");
    let (mut ieq, mut ibad, mut iframes) = (0usize, 0usize, 0usize);
    let (mut peq, mut pbad, mut prefused) = (0usize, 0usize, 0usize);
    let mut ran = 0;
    // MZ_UNTIL=frame: the walks up to that frame (lane M12: rec20v's firefight from 6562 on -- the
    // weapons' particle sources and drops -- is not modelled)
    let until: u32 = std::env::var("MZ_UNTIL").ok().and_then(|v| v.parse().ok()).unwrap_or(u32::MAX);
    for (k, f) in rec.iter().enumerate().take(max).take_while(|(_, f)| f.frame <= until) {
        let mut f = f.clone();
        if shift {
            if let Some(n) = rec.get(k + 1) {
                f.dt = n.dt;
            }
        }
        if let Err(e) = m.tick(&mut world.tree, &mut eng.assets, &f) {
            println!("[mz] walk {k} (frame {}): {e}", f.frame);
            break;
        }
        ran += 1;
        // the instances (lane M8's [ms] I: before RenderWorld, after the walk)
        if (!f.zinst.is_empty() || !m.nodes.added.is_empty()) && m.hold_until.is_none_or(|h| f.frame < h) {
            let (e, b) = client::mzanim::compare_instances_in(&world.tree, &m.nodes.detached, &f);
            iframes += 1;
            ieq += e;
            if !b.is_empty() && ibad < 10 {
                println!("[mz] frame {}: instances differ: {}", f.frame, b.join("; "));
            }
            ibad += b.len();
        }
        // the post effect's tick (after the world frame) with the ring as the tick found it
        if let Some(ep) = &f.ep {
            let d = m.effect.differs(&ep.before);
            if !d.is_empty() && pbad < 10 {
                pbad += 1;
                println!(
                    "[mz] frame {}: the effect before its tick differs in words {d:?}: here {:08x?} there {:08x?}",
                    f.frame,
                    m.effect.words(),
                    ep.before
                );
            }
            // MZ_POST=stale: the ring a frame late (a negative control)
            let ring = if std::env::var("MZ_POST").is_ok_and(|v| v == "stale") {
                rec.get(k.wrapping_sub(1)).and_then(|p| p.ep.as_ref()).map_or(ep.ring, |p| p.ring)
            } else {
                ep.ring
            };
            // the target unset (the level at or past m_4, m_24 clear): refused, m_34 then the
            // record's (MZ_POST=zero: the unset target taken as 0.0, the port's stack word)
            let unset = std::env::var("MZ_POST").is_ok_and(|v| v == "zero").then_some(0.0f32);
            let fed = Some(f32::from_bits(ep.after[13]));
            let r = m.effect.tick_with(&ring, ep.ring_index, ep.frame_time, unset, fed);
            let d = m.effect.differs(&ep.after);
            if r.is_none() {
                prefused += 1;
            }
            if d.is_empty() {
                peq += 1;
            } else {
                pbad += 1;
                if pbad <= 10 {
                    println!("[mz] frame {}: the effect after its tick differs in words {d:?}", f.frame);
                }
            }
        }
        if verbose {
            println!("[mz] walk {k} frame {} dt {:e}: {} lines", f.frame, f.dt, f.lines.len());
        }
    }
    let s = &m.stats;
    println!("[mz] the walk's order first differs: {:?}", m.stats.order_first);
    println!(
        "[mz] {ran} of {} walks agree; {} lines ({} in the walk's order), {} commands computed or fed; fed {:?}",
        rec.len().min(max),
        s.lines,
        s.in_order,
        s.computed,
        s.fed
    );
    let fed: usize = s.fed.values().sum();
    println!("[mz] computed {} (lines less fed), fed {fed}", s.computed - fed.min(s.computed));
    // lane M16: the fed commands by type and anim
    println!("[mz] fed by type and anim: {:?}", s.fed_by_anim);
    println!(
        "[mz] walk draws fed by reason: {:?}; computed from the seed {}; the seed computed equal {} / differing {}; the first overlay's stream from the seed {}",
        s.walk_rand_fed, s.walk_rand_seed, s.seed_eq.0, s.seed_eq.1, m.pstats.rand_seeded
    );
    println!(
        "[mz] GetAvailable passes decided by a live particle source: {}",
        m.z.busy_by_sources
    );
    println!("[mz] the game's activations: {:?}", s.activated);
    println!(
        "[mz] valves fed: {} names, {} sets",
        s.valves_fed.len(),
        s.valves_fed.values().sum::<usize>()
    );
    if verbose {
        println!("[mz] valves fed by name: {:?}", s.valves_fed);
    }
    println!("[mz] pauses fed: {:?}", s.paused_fed);
    println!(
        "[mz] lane M14: OBJECT_MOTION computed {} (drop_item fed: {}): nodes at their next task {}/{}, velocity and acceleration after each tick {}/{}; ground tests: AI map {}, none {}, liquid {}; chains from [fe] Tc {} (the [ms] T trees {} / not {}); rotated angles fed {}; {:?}",
        m.motion_on,
        m.feed_anims.iter().any(|a| a == "drop_item"),
        s.motion_nodes.0,
        s.motion_nodes.0 + s.motion_nodes.1,
        s.motion_r.0,
        s.motion_r.0 + s.motion_r.1,
        s.ground.0,
        s.ground.1,
        s.ground.2,
        s.chains_tc,
        s.chains.0,
        s.chains.1,
        m.pstats.angle_fed,
        s.motion_first
    );
    println!(
        "[mz] lane M15: OBJECT_MOTION's whole record after each computed tick {}/{}; walk draws computed at the record's place {}/{} ({} without a [rand] line); wall rays' ends {}/{} ({} without a [di] line); walls computed {}/{}, fed {} ({} hits); bounce sounds {}",
        s.motion_whole.0,
        s.motion_whole.0 + s.motion_whole.1,
        s.motion_rand.0,
        s.motion_rand.0 + s.motion_rand.1,
        s.motion_rand.2,
        s.motion_rays.0,
        s.motion_rays.0 + s.motion_rays.1,
        s.motion_rays.2,
        s.motion_walls.0,
        s.motion_walls.0 + s.motion_walls.1,
        s.motion_walls.2,
        s.motion_wall_hits,
        s.motion_sounds
    );
    println!("[mz] sequences the game started: {:?}", s.seqs_fed);
    println!("[mz] instances: {iframes} frames, {ieq} nodes equal, {ibad} differ");
    let p = &m.pstats;
    println!(
        "[mz] particles: {} sources ({} matched to the record's, {} not); source ticks: before {}/{} equal, after {}/{} equal, draws {}/{} equal; {} refused, {} resynced; source list differs in {} frames; rand state fed {} frames; ripple node places fed {}; shut-offs fed {}",
        m.ps.sources.len(),
        m.source_ptr.len(),
        p.unmatched,
        p.before.0,
        p.before.0 + p.before.1,
        p.after.0,
        p.after.0 + p.after.1,
        p.draws.0,
        p.draws.0 + p.draws.1,
        p.refused,
        p.resynced,
        p.list_bad,
        p.rand_fed,
        p.seals_bound,
        p.shut_fed
    );
    println!(
        "[mz] particle buffer: {} frames equal, {} differ; {} elements equal, {} differ, {} not compared (the wind unknown); {} renders refused",
        p.frames.0, p.frames.1, p.elems.0, p.elems.1, p.elems_unknown, p.render_refused
    );
    println!(
        "[mz] rand census: the overlay's place {}/{} equal (others' draws fed: {}); the stream set from the record {} times",
        p.zr.0,
        p.zr.0 + p.zr.1,
        p.others_fed,
        p.rand_fed
    );
    for l in &p.first {
        println!("[mz]   {l}");
    }
    if std::env::var_os("MZ_SOURCES").is_some() {
        for (k, s) in &m.sources {
            println!(
                "[mz] source {} {} -> {s} {:x?}",
                String::from_utf8_lossy(m.z.anim_name(k.0).unwrap_or(b"?")),
                k.1,
                m.source_ptr.get(s)
            );
        }
    }
    println!("[mz] the post effect: {peq} ticks equal, {pbad} differ; {prefused} with the target unset (m_34 fed)");
    let r = &m.rstats;
    println!(
        "[mz] INREGION: ticks computed by kind {:?} ({} true); m_mapLoc {}/{} equal ({} taken from the census); {} pickups placed; nearest {:?}; census fed: {} entities, {} pickups",
        r.ticks,
        r.true_ticks,
        r.locs.0,
        r.locs.0 + r.locs.1,
        r.locs_fed,
        r.pickups,
        r.nearest,
        r.ents_fed,
        r.pickups_fed
    );
    for (q, n) in &r.asked {
        println!("[mz]   INREGION {q}: {n} ticks, {} true", r.asked_true.get(q).copied().unwrap_or(0));
    }
    for l in &r.first {
        println!("[mz]   {l}");
    }
    let z = &m.zstats;
    println!(
        "[mz] rand by frame (Zp): particle tick's place {}/{} equal, overlay's {}/{}; others fed {} before the wind, {} after the overlay ({} splits negative); jukebox ticks {}/{} draws equal ({} refused), state {}/{} equal, {} fed (mode/stopped), windows {}/{} equal to Zp's PlayRandom ({} draws computed)",
        z.zp.0,
        z.zp.0 + z.zp.1,
        z.zr.0,
        z.zr.0 + z.zr.1,
        z.fed_a,
        z.fed_b,
        z.split_bad,
        z.jb.0,
        z.jb.0 + z.jb.1,
        z.jb_refused,
        z.jb_state.0,
        z.jb_state.0 + z.jb_state.1,
        z.jb_fed,
        z.jb_window.0,
        z.jb_window.0 + z.jb_window.1,
        z.jb_draws
    );
    let i = &m.istats;
    println!(
        "[mz] lane M17: PLAYER_INDOORS and CAMERA_INDOORS computed {} (the altitude lines' hits found {}, not {}, without a polygon {}; inside bits taken {}; walks ending inside {}); first missing {:?}; CAMERA_INDOORS: the camera's ground with a polygon {}, none {}, inside {} walks; HUD_TRIGGER_MISSION_CAM (started, one playing, not found, ticks) {:?}, cleared {} (cross skips {}); LIGHT ticks {}; camera_effects {:?}",
        i.ticks,
        i.alt_found,
        i.alt_missing,
        i.alt_no_poly,
        i.taken,
        i.inside_frames,
        i.first_missing,
        i.cam_poly,
        i.cam_none,
        i.cam_inside_frames,
        i.mcam,
        i.mcam_cleared,
        i.mcam_skips,
        i.light_ticks,
        m.camera_effects()
    );
    // lane M17: the traced draws by what makes them, the callers' callers named
    let mut byc: Vec<(&String, &u64)> = z.rand_by_caller.iter().collect();
    byc.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    let mut classes: std::collections::BTreeMap<&str, u64> = std::collections::BTreeMap::new();
    for (k, n) in &byc {
        *classes.entry(k.split(' ').next().unwrap_or("")).or_default() += **n;
    }
    println!("[mz] lane M17: traced draws by class {classes:?}");
    for (k, n) in byc.iter().filter(|x| !x.0.starts_with("ai-attack")).take(60) {
        println!("[mz]   {n:7} {k}");
    }
    println!(
        "[mz] jukebox (lane M12): after its tick {}/{} equal, weights {}/{}, the first draw's place {}/{} computed ({} from the record), {} picks, cues {}/{} held to Jp ({} without Jp lines), dT the walk's {} / the line's {}, {} sounds unresolved fed, {} entries without a sound played (computed: the sound list)",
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
        z.jb_dt.1,
        z.jb_sounds_fed,
        z.jb_sounds_none
    );
    println!(
        "[mz] lane M13: sound-group pick windows split by caller {} ({} vocal-queue picks after the jukebox); the game's acts made mid-walk {}; activations given [ms] Aa's arguments {}, node arguments placed before their tasks {} (fed); sources' game nodes placed {} (fed), this side's nodes {}/{} equal to [pt] N; node chains found {} / not {}; rotated angles fed {}; walk draws after the jukebox {}",
        z.jb_picks_split,
        z.jb_vocal,
        m.stats.deferred,
        m.stats.aa_used,
        m.stats.node_args_fed,
        m.pstats.node_fed,
        m.pstats.node_eq,
        m.pstats.node_eq + m.pstats.node_bad,
        m.stats.chains.0,
        m.stats.chains.1,
        m.pstats.angle_fed,
        z.jb_walk_after
    );
    if let Some(ai) = &m.ai {
        let rc = &ai.recon;
        println!(
            "[mz] lane M16: the stream rebuilt ({} traced, {} restored, anchors {}/{}, overlay {}/{}, values bad {}); AI ticks {} ({} differ from nd: {:?}); in the windows {} computed + {} fed of the record's {}, {} split bad",
            rc.traced,
            rc.restored,
            rc.anchors.0,
            rc.anchors.0 + rc.anchors.1,
            rc.overlay.0,
            rc.overlay.0 + rc.overlay.1,
            rc.values_bad,
            ai.ticks.len(),
            ai.nd_diff,
            ai.nd_first_diff,
            z.ai_ours,
            z.ai_fed,
            z.ai_nd,
            z.ai_split_bad
        );
    }
    for l in &z.first {
        println!("[mz]   {l}");
    }
}
