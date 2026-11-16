//! Lane S10: the hot swap held to the port's weapon record (socom-port `tools/sim_record.sh` on
//! test/sim_weapon.pad: the pistol on L2 at frame 1082, its reload on R3 at 1211, the shots after).
//! The kit modelled (`sim::kit`): the swap's PreTick push (func_005A64C0's 53, func_0057D5E0's
//! pistol types), Tick_0's item overlays, the swap's callback and its end must agree on every frame
//! up to the reload, which is not written (the kit's fire delay, weapons.rdr's ReloadDelay): the
//! first difference is at 1211. Negative control: the kit off (the item the record's, the swap never
//! pushed) differs at the swap's frame. SOCOM_WEAPON_REC, default ~/.cache/socom-sim/s8-weapon-1.
mod common;
use sim::{machine, mrun, record};

#[test]
fn weapon_swap() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = std::env::var("SOCOM_WEAPON_REC").unwrap_or_else(|_| format!("{home}/.cache/socom-sim/s8-weapon-1"));
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    common::require_records("weapon_record", &dir);
    let Ok(log) = std::fs::read(format!("{dir}/run.log")) else { return };
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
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
    let vars = sim::kit::item_variants(&mut sets, &ovl.zsealetc).expect("the item variants");
    let (ease, water) = machine::dynamics(&mut files).expect("dynamics.rdr");
    let rd = |a: u32| f32::from_le_bytes(ovl.ftscore.at(a, 4).expect("OVL1").try_into().unwrap());
    let (slack, slack_t) = (rd(0x3F3428), rd(0x3F3420));
    let rec = record::parse_with_di(&String::from_utf8_lossy(&log));
    let mut types = rec.types.clone();
    for (k, v) in &vars {
        if let Some(t) = rec.types.get(k) {
            assert_eq!(t, v, "the static {k}");
        }
        types.entry(k.clone()).or_insert(*v);
    }
    // the decoded statics cover every one the record's T line prints (each equal, above)
    let missing: Vec<_> = rec.types.keys().filter(|k| !vars.contains_key(*k)).collect();
    assert!(missing.is_empty(), "statics the decode lacks: {missing:?}");
    let dy = sim::step::dynamics(&mut files).expect("dynamics.rdr");
    let r = gamez::chars::read_rdr(&mut files, b"dynamics.rdr").expect("dynamics.rdr");
    let real = |t: &[u8], d: f32| {
        let mut v = [d];
        gamez::rdr::find_real(&r, t, &mut v);
        v[0]
    };
    let mut jf = [0f32];
    assert!(gamez::rdr::find_real(&r, b"jump_factor", &mut jf));
    let g = dy.gravity;
    let ls = [real(b"FALLING_DAMAGE_LIGHT", 1.3), real(b"FALLING_DAMAGE_HEAVY", 2.6), real(b"FALLING_DAMAGE_DEATH", 8.0)]
        .map(|d| g * (2.0 * (d * 10.0) / g).sqrt());
    mrun::set_fall_dynamics(mrun::FallDyn {
        max_slope_cos: dy.max_slope_cos,
        jump_factor: jf[0],
        gravity: g,
        ground_touch: dy.ground_touch,
        land_speed: ls,
        land_hard_fall_rate: real(b"land_hard_fall_rate", f32::NAN),
    });
    let set = sets.find(b"Seal anim set").expect("the SEALs' anim set");
    let cx = machine::Ctx {
        motion: &motion,
        sets: &sets,
        set,
        moves: sets.move_blends(set, &motion, rec.types["CrouchStrafeLeft"]),
        types,
        slack,
        slack_t,
        ease,
        water,
        step_height: dy.step_height,
        picks: Default::default(),
        draws: Default::default(),
    };
    let mut col = sim::collide::Collide::new(&world, &eng.assets);
    col.materials = Some(&mats);
    let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
    mrun::set_kit(true);
    let free = mrun::run(&rec, &cx, false, Some((&mut col, &mut vu0)));
    println!(
        "{dir} (kit): frames {} ticked {}, after PreTick {} after Tick {} velM {} same; refused {:?}; first diffs a {:?} b {:?} velM {:?}",
        free.frames, free.ticked, free.a_same, free.b_same, free.vel_same, free.refused, free.first_a_diff, free.first_b_diff, free.first_vel_diff
    );
    mrun::set_kit(false);
    let n = mrun::run(&rec, &cx, false, Some((&mut col, &mut vu0)));
    println!(
        "{dir} negative control (the kit off): first diffs a {:?}, refused {:?}",
        n.first_a_diff, n.first_refused
    );
    // the swap (1082) through its end (1131) on to the reload's push (1211, not written)
    assert!(free.refused.is_empty(), "refused {:?}", free.first_refused);
    let first = free.first_a_diff.as_ref().map(|d| d.0);
    assert_eq!(first, Some(1211), "the first difference after PreTick: {:?}", free.first_a_diff);
    assert!(free.first_b_diff.as_ref().is_none_or(|d| d.0 >= 1211), "after Tick {:?}", free.first_b_diff);
    assert!(free.first_vel_diff.as_ref().is_none_or(|d| d.0 >= 1211), "velM {:?}", free.first_vel_diff);
    let neg = n.first_a_diff.as_ref().map(|d| d.0).or(n.first_refused.as_ref().map(|d| d.0));
    assert!(neg.is_some_and(|f| f <= 1083), "the kit off made no difference at the swap: {neg:?}");
}
