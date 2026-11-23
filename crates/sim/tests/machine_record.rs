//! The blend machine (lane S4, `sim::machine`, `sim::mrun`) held to the port's records made with the
//! machine's lines (socom-port `tools/sim_record.sh` after its lane S4 commit: `[sim] k<phase>`,
//! `[sim] T`). SOCOM_MACHINE_RECS, default ~/.cache/socom-sim/s8-{walk,turn,move,stance,slope,wall2}-1
//! (lane S8: re-recorded on the port's newlib rand with PickVariant bracketed -- its weighted picks
//! made here from the record's draws).
mod common;
use sim::{machine, mrun, record};

#[test]
fn machine_records() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_MACHINE_RECS").unwrap_or_else(|_| {
        ["s8-walk-1", "s8-turn-1", "s8-move-1", "s8-stance-1", "s8-slope-1", "s8-wall2-1", "s8-jump-1"]
            .map(|r| format!("{home}/.cache/socom-sim/{r}"))
            .join(":")
    });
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
    let mats = sim::material::Materials::load(&mut files, "m51", world.default_material.as_deref()).expect("materials");
    let motion = gamez::motion::Motion::load(&mut files, "m51").expect("the motion archives");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let builtin = gamez::animset::builtin_names(&|a, n| ovl.zsealetc.at(a, n).map(|b| b.to_vec())).expect("names");
    let mut sets = gamez::animset::AnimSets::load(&mut files, &builtin, &motion).expect("animset.rdr");
    // (lane S10: DefineFPAnims -- the pistol's and the first-person variants -- with the AnimTypes
    // statics InitializeAnimNames sets, read off OVL2; the kit modelled)
    let vars = sim::kit::item_variants(&mut sets, &ovl.zsealetc).expect("the item variants");
    sim::mrun::set_kit(std::env::var("SIM_KIT").as_deref() != Ok("0"));
    let (ease, water) = machine::dynamics(&mut files).expect("dynamics.rdr");
    // the slacks: OVL1 data 0x3F3428 and 0x3F3420
    let rd = |a: u32| f32::from_le_bytes(ovl.ftscore.at(a, 4).expect("OVL1").try_into().unwrap());
    let (slack, slack_t) = (rd(0x3F3428), rd(0x3F3420));
    println!("ease {ease:?} water {water:?} slack {slack} {slack_t}");
    common::require_records("machine_record", &recs);
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let rec = record::parse_with_di(&String::from_utf8_lossy(&log));
        // the player's set (character.rdr's SEAL types: "Seal anim set" first)
        let set = sets.find(b"Seal anim set").expect("the SEALs' anim set");
        let csl = rec.types["CrouchStrafeLeft"];
        // the decoded statics against the record's T line, then the rest added
        let mut types = rec.types.clone();
        for (k, v) in &vars {
            if let Some(t) = rec.types.get(k) {
                assert_eq!(t, v, "{dir}: the static {k}: InitializeAnimNames' {v}, the record's {t}");
            }
            types.entry(k.clone()).or_insert(*v);
        }
        assert_eq!(
            rec.slack.map(|s| (s.0.to_bits(), s.1.to_bits())),
            Some((slack.to_bits(), slack_t.to_bits())),
            "{dir}: the slacks"
        );
        assert_eq!(
            rec.ease.map(|e| e.map(f32::to_bits)),
            Some(ease.map(f32::to_bits)),
            "{dir}: the easing rates"
        );
        // (lane S8: the jump's dynamics -- max_slope's cosine, jump_factor, gravity)
        {
            let dy = sim::step::dynamics(&mut files).expect("dynamics.rdr");
            let r = gamez::chars::read_rdr(&mut files, b"dynamics.rdr").expect("dynamics.rdr");
            let real = |t: &[u8], d: f32| {
                let mut v = [d];
                gamez::rdr::find_real(&r, t, &mut v);
                v[0]
            };
            let mut jf = [0f32];
            assert!(gamez::rdr::find_real(&r, b"jump_factor", &mut jf), "jump_factor");
            // m_landSpeed: FALLING_DAMAGE_* (the constructor's 1.3, 2.6, 8 m) in world units --
            // CWorld::m_scale 10 (1 m = 10 units) -- as g * sqrtf(2 d / g)
            let g = dy.gravity;
            let ls = [real(b"FALLING_DAMAGE_LIGHT", 1.3), real(b"FALLING_DAMAGE_HEAVY", 2.6), real(b"FALLING_DAMAGE_DEATH", 8.0)]
                .map(|d| g * (2.0 * (d * 10.0) / g).sqrt());
            sim::mrun::set_fall_dynamics(sim::mrun::FallDyn {
                max_slope_cos: dy.max_slope_cos,
                jump_factor: jf[0],
                gravity: g,
                ground_touch: dy.ground_touch,
                land_speed: ls,
                land_hard_fall_rate: real(b"land_hard_fall_rate", f32::NAN),
            });
        }
        let cx = machine::Ctx {
            motion: &motion,
            sets: &sets,
            set: std::cell::Cell::new(set),
            moves: std::cell::Cell::new(sets.move_blends(set, &motion, csl)),
            types,
            slack,
            slack_t,
            ease,
            water,
            step_height: sim::step::dynamics(&mut files).expect("dynamics.rdr").step_height,
            picks: Default::default(),
            draws: Default::default(),
        };
        println!("{dir}: set {set} {:?}", String::from_utf8_lossy(sets.names()[set]));
        let mut col = sim::collide::Collide::new(&world, &eng.assets);
        col.materials = Some(&mats);
        let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
        let free = mrun::run(&rec, &cx, false, Some((&mut col, &mut vu0)));
        let st: Vec<_> = free.stretches.iter().collect();
        println!(
            "{dir} free: frames {} (PreTick {}, ticked {}), after PreTick {} same, after Tick {} same, velM {} same, cuts {}, frame ends {}; stance changes {}; rays {} (hits differing {}), root from the ray {}; stretches {st:?}; first diffs a {:?} b {:?} velM {:?} cut {:?}; refused {:?} first {:?}",
            free.frames,
            free.pre,
            free.ticked,
            free.a_same,
            free.b_same,
            free.vel_same,
            free.cuts_same,
            free.e_same,
            free.stance_changes,
            free.rays,
            free.ray_diff,
            free.root_from_ray,
            free.first_a_diff,
            free.first_b_diff,
            free.first_vel_diff,
            free.first_cut_diff,
            free.refused,
            free.first_refused
        );
        // the step after it, on the machine's velM
        let dy = sim::step::dynamics(&mut files).expect("dynamics.rdr");
        // (the frames before the machine's first -- it starts from the record's state at the end of
        // the record's first frame -- take the record's velM)
        let first = free.stretches.first().map_or(usize::MAX, |s| s.0);
        let mut vel = free.vel.clone();
        let last = free.stretches.last().map_or(0, |s| s.0 + s.1);
        // (and the record's last frame, cut off by the run's end: no pad line, the machine stops)
        for f in rec
            .frames
            .iter()
            .filter(|f| f.n < first || (f.n >= last && f.pad.is_none() && free.refused.is_empty()))
        {
            if let Some(b) = &f.phases[1] {
                vel.insert(f.n, b.vel_m);
            }
        }
        let c = sim::step::run_chain_vel(&rec, &dy, &mats, &mut col, &mut vu0, false, Some(&vel));
        let ticked = c.frames - c.held_same;
        println!(
            "{dir} step on the machine's velM: frames {} ticked {ticked}: f44 {} (+{} pinned), onto the node {}, y {} (+{} other), m_alt {}, m_1100 {}; refused {:?} first {:?}; first diffs cnp {:?} pos {:?}",
            c.frames,
            c.cnp_same,
            c.foot_pins,
            c.pos_same,
            c.y_same,
            c.y_other_path,
            c.alt_same,
            c.held_1100_same,
            c.refused,
            c.first_refused,
            c.cnp_first_diff,
            c.pos_first_diff
        );
        let all = std::env::var("MACHINE_ASSERT").as_deref() != Ok("0");
        println!(
            "{dir} PickVariant: bracketed {} -- picks made from the port's draws {}, equal {}, the port's not made {}; first {:?}",
            free.variant_lines, free.draws, free.draws_same, free.draws_left, free.first_draw_diff
        );
        println!(
            "{dir} PostCheckDIDown here (lane S8): {} frames, the fall after Tick equal {} (m_alt left out on {}: bit 9's root follow); first {:?}",
            free.fall_n, free.fall_same, free.fall_alt_root, free.first_fall_diff
        );
        if all {
            assert_eq!(free.fall_same, free.fall_n, "{dir}: the fall after Tick {:?}", free.first_fall_diff);
            assert!(
                free.variant_lines,
                "{dir}: a record without PickVariant's brackets (made before lane S8)"
            );
            assert_eq!(
                (free.draws_same, free.draws_left),
                (free.draws, 0),
                "{dir}: PickVariant's picks {:?}",
                free.first_draw_diff
            );
            assert!(free.refused.is_empty(), "{dir}: refused {:?}", free.first_refused);
            assert_eq!(free.a_same, free.frames, "{dir}: after PreTick");
            assert_eq!(free.b_same, free.ticked, "{dir}: after Tick");
            assert_eq!(free.vel_same, free.ticked, "{dir}: velM");
            assert_eq!(free.cuts_same, free.pre, "{dir}: PreTick's cuts");
            assert_eq!(free.ray_diff, 0, "{dir}: the probes' hits");
            // (lane S8: the step in the air -- m_next_velw held by a jump's anim, the push m_1350 --
            // is crate::step's, not written: those frames refused, every other equal)
            let air = c.refused.keys().all(|k| k.contains("m_next_velw") || k.contains("the push m_1350"));
            assert!(c.refused.is_empty() || air, "{dir}: the step refused {:?}", c.first_refused);
            let stepped = ticked - c.refused.values().sum::<usize>();
            assert_eq!(c.cnp_same + c.foot_pins, stepped, "{dir}: m_f44");
            assert_eq!(c.pos_same, stepped, "{dir}: the step onto the node");
            assert_eq!(c.alt_same, stepped, "{dir}: m_alt");
        }
        // negative control (lane S8): gravity a tenth up -- an airborne SEAL's fall after Tick differs
        if free.fall_n > 0 && rec.frames.iter().any(|f| f.phases[1].as_ref().and_then(|b| b.pq.as_ref()).is_some_and(|q| q.airborne)) {
            let d = sim::mrun::fall_dynamics().expect("set");
            sim::mrun::set_fall_dynamics(sim::mrun::FallDyn { gravity: d.gravity * 1.1, ..d });
            let n4 = mrun::run(&rec, &cx, false, Some((&mut col, &mut vu0)));
            sim::mrun::set_fall_dynamics(d);
            println!(
                "{dir}: negative control (gravity + 10%): the fall {} of {} equal, first {:?}",
                n4.fall_same, n4.fall_n, n4.first_fall_diff
            );
            if all {
                assert!(n4.fall_same < n4.fall_n, "{dir}: gravity made no difference");
            }
        }
        // negative control: SmoothXZThrottles' easing rates one ulp up -- the machine's run differs
        let cx2 = machine::Ctx {
            ease: ease.map(|e| f32::from_bits(e.to_bits() + 1)),
            moves: cx.moves,
            types: cx.types.clone(),
            picks: Default::default(),
            draws: Default::default(),
            ..cx
        };
        let n = mrun::run(&rec, &cx2, false, Some((&mut col, &mut vu0)));
        println!(
            "{dir}: negative control (easing rates + 1 ulp): velM {} of {} ticked, first diff {:?}",
            n.vel_same, n.ticked, n.first_vel_diff
        );
        if all && free.vel.values().any(|v| v[0] != 0.0 || v[2] != 0.0) {
            assert!(
                n.first_vel_diff.is_some() || n.first_b_diff.is_some(),
                "{dir}: the easing made no difference"
            );
        }
        // negative control (lane S8): every PickVariant draw moved half the generator's range -- the
        // picks made from them differ from the port's
        let mut rec3 = rec.clone();
        for f in &mut rec3.frames {
            for v in &mut f.variants {
                for r in &mut v.rand {
                    *r = ((*r as u32 + 0x4000_0000) & 0x7FFF_FFFF) as i32;
                }
            }
        }
        let cx3 = machine::Ctx {
            ease,
            moves: cx2.moves,
            types: cx2.types.clone(),
            picks: Default::default(),
            draws: Default::default(),
            ..cx2
        };
        let n3 = mrun::run(&rec3, &cx3, false, Some((&mut col, &mut vu0)));
        println!(
            "{dir}: negative control (the draws moved): picks {} of {} equal, first {:?}",
            n3.draws_same, n3.draws, n3.first_draw_diff
        );
        if all && free.draws > 0 {
            assert!(
                n3.draws_same < n3.draws || n3.first_draw_diff.is_some(),
                "{dir}: the draws made no difference"
            );
        }
    }
}
