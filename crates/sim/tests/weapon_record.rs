//! Lane S10: the hot swap held to the port's weapon record (socom-port `tools/sim_record.sh` on
//! test/sim_weapon.pad: the pistol on L2 at frame 1082, its reload on R3 at 1211, the shots after).
//! Lane S16: the record re-made with the port's `ov` (the body's blend overlay) and `ws`/`am` (the
//! weapon-up, the aim) groups; the moving reload's overlay (MovingPistolReload, 1533) and the
//! weapon-up (SetWeaponState by the trigger, WeaponsTick) are this side's -- every frame to the
//! record's end agrees: the rifle swap back, its reload and its shot (1982) included.
//! The kit modelled (`sim::kit`): the swap's PreTick push (func_005A64C0's 53, func_0057D5E0's
//! pistol types), Tick_0's item overlays, the swap's callback and its end must agree on every frame
//! up to the reload, which is not written (the kit's fire delay, weapons.rdr's ReloadDelay): the
//! first difference is at 1211. Negative control: the kit off (the item the record's, the swap never
//! pushed) differs at the swap's frame. SOCOM_WEAPON_REC, default ~/.cache/socom-sim/s8-weapon-1.
//! Lane S18: the record re-made with the pose's slots (`p <id>@<slot>`, the rifle and the pistol
//! out of every slot as `@-`, the PN line naming them) and the aim's lines; the run posed with the
//! kit (`mrun::run_posed`: every pose stage on every ticked frame, the pistol's included -- the
//! weapons' parenting and slots logged by the machine, `PartEv`). A second record,
//! `s18-weapon-2` (socom-port test/sim_weapon2.pad: the swaps on the move, a reload and a swap cut
//! by the move), SOCOM_WEAPON_REC2.
//! Lane S20: the three records re-made or made with the camera's shot check (`Ac`/`Aa`/`Ab`/`AC`):
//! s8-weapon-1 and s18-weapon-2 re-recorded (every H, W, A and phase line equal to the old), and
//! `s20-weapon-4` (socom-port test/sim_weapon4.pad: a crouched and a standing reload cut by the walk
//! begun 0.6 s and 1.2 s in, the pistol's crouched reload cut likewise, a pistol shot), SOCOM_WEAPON_REC3.
//! The posed run takes the weapon models' aim and fire points, the shot's kick and CheckDIShoot
//! from this side.
//! Lane S22: `s22-weapon-5` (socom-port test/sim_weapon5.pad, the port's `[sim] Ws` lines: the
//! weapon selector after each HudTick), SOCOM_WEAPON_REC4 -- the selector (`sim::wsel`) on the
//! kit: R2 up to the pistol, down to the rifle on X, up twice to the flashbang (fire class 3: the
//! request, the hand's item kept and the parts saved), L1 back, its five-second close; prone with
//! the aim swept (the prone aim's AimAttainable on m_1344; the blocked reticle met on 62 frames);
//! stood and swept along the wall east of the insertion.
//! Lane S23: `s23-weapon-6` (socom-port test/sim_weapon6.pad, the port's `[sim] Wt` / `Wf` lines: the
//! throw's state, the rounds fired), SOCOM_WEAPON_REC5 -- the flashbang pulled and thrown crouched,
//! a tap aborted and a throw standing, a light pull prone, the selector's L2 assignment and triangle
//! close, the hot swaps to it and a throw from it: the throw's state (`sim::kit`), func_005499E0's
//! segments, and in the posed run each launch (`sim::throw::initalize` from the posed hand).
//! Lane S24: `s24-weapon-7` (socom-port test/sim_weapon7.pad), SOCOM_WEAPON_REC6 -- the throw
//! blocked: stood against the wall east of the insertion, four pulls turning left, the three facing
//! the wall met in func_005499E0's segment and aborted (the segment's control bites there), then a
//! peek right and a toss from it: the run refused at the peek (the machine's func_0057D810).
//! Lane S26: the peek written -- the controller's d-pad hold into m_desiredStance with
//! func_00596D60's side-room segment (`sim::peek`), func_0057D810's pushes and undo
//! (`Body::peek_step`), GetThrowAnim's peek toss (`sim::throw`) -- and s24-weapon-7 runs to its end
//! free and posed, the peek's toss launched bit for bit (the kit's node from the d line's m_quat).
//! The grenades' flight past the launch is `tests/proj_record.rs`'s.
mod common;
use sim::{machine, mrun, record};

thread_local! {
    /// (lane S28) a record of the peeks (s28-weapon-8): the peeks it begins, its side-room segments
    /// held and at least one answered blocked, the peek's controls run -- `blk`'s peek checks without
    /// its blocked throws.
    static PEEKS: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

#[test]
fn weapon_swap() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = std::env::var("SOCOM_WEAPON_REC").unwrap_or_else(|_| format!("{home}/.cache/socom-sim/s8-weapon-1"));
    weapon_record(&dir, true, false, false, false, false);
}

#[test]
fn weapon_moving() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = std::env::var("SOCOM_WEAPON_REC2").unwrap_or_else(|_| format!("{home}/.cache/socom-sim/s18-weapon-2"));
    weapon_record(&dir, false, true, false, false, false);
}

#[test]
fn weapon_reload_cut() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = std::env::var("SOCOM_WEAPON_REC3").unwrap_or_else(|_| format!("{home}/.cache/socom-sim/s20-weapon-4"));
    weapon_record(&dir, false, false, false, false, false);
}

/// Lane S22: the weapon selector (socom-port test/sim_weapon5.pad: R2, up to the pistol and R2,
/// down to the rifle and X; up twice to the flashbang and R2, L1 back; prone with the aim pitched
/// both ways and a shot; the selector left to close; crouched, stood, a shot pitched down).
#[test]
fn weapon_selector() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = std::env::var("SOCOM_WEAPON_REC4").unwrap_or_else(|_| format!("{home}/.cache/socom-sim/s22-weapon-5"));
    weapon_record(&dir, false, false, true, false, false);
}

/// Lane S23: the grenade's pull and throw (socom-port test/sim_weapon6.pad: the flashbang thrown
/// crouched, a tap and a throw standing, a light pull prone; the selector's L2 assignment of the
/// flashbang, its triangle close, the hot swaps L1 and L2 to it, a throw from it).
#[test]
fn weapon_throw() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = std::env::var("SOCOM_WEAPON_REC5").unwrap_or_else(|_| format!("{home}/.cache/socom-sim/s23-weapon-6"));
    weapon_record(&dir, false, false, true, true, false);
}

/// Lane S24: the throw blocked and a peek (socom-port test/sim_weapon7.pad: the flashbang selected,
/// stood, strafed left into the wall east of the insertion, turned left in four steps with a full
/// pull after each -- the first flies, the three facing the wall meet it in func_005499E0's segment
/// and abort --, turned back, a peek right and a light pull from it).
#[test]
fn weapon_throw_blocked() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = std::env::var("SOCOM_WEAPON_REC6").unwrap_or_else(|_| format!("{home}/.cache/socom-sim/s33-weapon-7"));
    weapon_record(&dir, false, false, true, true, true);
}

/// Lane S28: the peeks and the flash's stun (socom-port test/sim_weapon8.pad: sim_weapon7.pad's start --
/// the flashbang selected, stood, strafed left into the wall east of the insertion --, then the d-pad
/// held left and right standing, crouched and prone, and three light pulls: one ahead, one turned from,
/// a peek's toss). The stun itself is `tests/stun_record.rs`'s.
#[test]
fn weapon_peeks() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = std::env::var("SOCOM_WEAPON_REC7").unwrap_or_else(|_| format!("{home}/.cache/socom-sim/s33-weapon-8"));
    PEEKS.with(|p| p.set(Some(S28_PEEKS)));
    weapon_record(&dir, false, false, true, true, false);
}
/// s28-weapon-8's peeks begun (state 3 entered).
const S28_PEEKS: u32 = 6;

/// `blk` (lane S24): the blocked throws' record and its peek (lane S26: computed, to the end).
/// `one`: the first record (s8-weapon-1) and its own marks (the shots and reloads by the pad).
/// `saves`: the record shows the kit Tick's saves (a push with the body blending: s18-weapon-2's
/// 1461) -- its negative control must differ.
fn weapon_record(dir: &str, one: bool, saves: bool, sel: bool, thr: bool, blk: bool) {
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    common::require_records("weapon_record", dir);
    let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else { return };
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
    let rec = record::parse_with_di(&String::from_utf8_lossy(&log));
    // (lane S24) the peek: the record's first frame in state 3 (lane S26: written, no longer refused)
    let peek = rec.frames.iter().find(|f| f.phases[0].as_ref().is_some_and(|a| a.st == 3)).map(|f| f.n);
    println!("{dir}: the first peek frame {peek:?}");
    // (lane S18: the body's parts filed for BodyAddAnim as the record names them -- the posed run's
    // motion; the machine's runs read the same)
    let motion = common::motion_for(&mut files, &rec);
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let builtin = gamez::animset::builtin_names(&|a, n| ovl.zsealetc.at(a, n).map(|b| b.to_vec())).expect("names");
    let mut sets = gamez::animset::AnimSets::load(&mut files, &builtin, &motion).expect("animset.rdr");
    let vars = sim::kit::item_variants(&mut sets, &ovl.zsealetc).expect("the item variants");
    let (ease, water) = machine::dynamics(&mut files).expect("dynamics.rdr");
    let rd = |a: u32| f32::from_le_bytes(ovl.ftscore.at(a, 4).expect("OVL1").try_into().unwrap());
    let (slack, slack_t) = (rd(0x3F3428), rd(0x3F3420));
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
    let ls = [
        real(b"FALLING_DAMAGE_LIGHT", 1.3),
        real(b"FALLING_DAMAGE_HEAVY", 2.6),
        real(b"FALLING_DAMAGE_DEATH", 8.0),
    ]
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
        set: std::cell::Cell::new(set),
        moves: std::cell::Cell::new(sets.move_blends(set, &motion, rec.types["CrouchStrafeLeft"])),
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
    // lane S14: the weapon list (RUN/ZWEAPON.ZAR's zweapon.rdr, ZWepReader::ReadWeapon) the kit's
    // items are looked up in
    let wz = gamez::zar::Zar::open(&files.disc_file("run/zweapon.zar").expect("ZWEAPON.ZAR"), 0, 1).expect("ZWEAPON.ZAR");
    let wl = ui::equip::Weapons::read(&gamez::rdr::create(wz.fetch(wz.root.find(b"zweapon.rdr").expect("zweapon.rdr")).unwrap()).unwrap());
    // (`fire_wait_for_delay`: the negative control's reload wait, the weapon's FireWait)
    // (lane S20: ZWepReader's WorldScaled -- OVL1 0x3DFE10)
    let scale = rd(0x3DFE10);
    let kit_weapons = |fire_wait_for_delay: bool| -> Vec<sim::kit::KitWeapon> {
        wl.list
            .iter()
            .map(|w| sim::kit::KitWeapon {
                id: w.id,
                id_type: ui::equip::id_type(w.id),
                reload_time: w.reload_time,
                reload_delay: if fire_wait_for_delay { w.fire_wait } else { w.reload_delay },
                reload_delay_after_shot: w.reload_delay_after_shot,
                fire_wait: w.fire_wait,
                reload_after_shot: w.reload_after_shot,
                projectiles: w
                    .default_ammo
                    .as_ref()
                    .and_then(|n| wl.ammo.iter().position(|(a, _)| a == n))
                    .map_or(1, |i| wl.ammo_projectiles[i]),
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
    mrun::set_kit_weapons(kit_weapons(false));
    // (lane S22: the weapon selector, its middle row's height hud_main.cpp's bottom block less 134)
    let row_y = (rd(0x3E2FF8) - 10.0) - 124.0;
    mrun::set_selector(sel.then_some(row_y));
    for w in kit_weapons(false).iter().filter(|w| w.id == 62 || w.id == 16) {
        println!("  weapon {w:?}");
    }
    // (lane S23) the throw: dynamics.rdr's THROW_PARAMS and OVL2's pressure scale, let-go ratio,
    // ease rates and launch switch
    let rd2 = |a: u32| f32::from_le_bytes(ovl.zsealetc.at(a, 4).expect("OVL2").try_into().unwrap());
    let throw_k = sim::kit::ThrowK {
        params: sim::throw::ThrowParams::read(&r),
        scale: rd2(0x650660),
        release: rd2(0x650668),
        ease_up: rd2(0x6505E0),
        ease_down: rd2(0x6505D8),
        launch_on: ovl.zsealetc.at(0x650948, 1).expect("OVL2")[0] != 0,
    };
    println!("  the throw's constants {throw_k:?}");
    mrun::set_throw(thr.then_some(throw_k));
    mrun::set_kit(true);
    // (lane S26) the peek asked computed (the d-pad's hold, the side-room segment) on every weapon
    // record: none but s24-weapon-7 holds the d-pad, each must stay at none
    let action = rec.layout.as_deref().and_then(|k| k.get(6).copied());
    mrun::set_peek(action);
    let free = mrun::run(&rec, &cx, false, Some((&mut col, &mut vu0)));
    println!(
        "  the peek: m_desiredStance {} of {} equal, first diff {:?}; func_00596D60's segments {} of {} ({} clear); peeks begun {}",
        free.peek_same, free.peek_n, free.first_peek_diff, free.peek_rays_same, free.peek_rays, free.peek_room, free.peeks
    );
    let peeks = PEEKS.with(|p| p.get());
    // (lane S28) s24-weapon-7's start and no aim at a wall from close: what `blk` exempts
    let blkp = blk || peeks.is_some();
    assert!(
        free.peek_n > 1000 && free.peek_same == free.peek_n && free.peeks == peeks.unwrap_or(blk as u32),
        "the peek asked"
    );
    if blk || peeks.is_some() {
        assert!(
            free.peek_rays > 100 && free.peek_rays_same == free.peek_rays,
            "func_00596D60's segments"
        );
        // (lane S28) the side room answered blocked at least once
        assert!(peeks.is_none() || free.peek_room < free.peek_rays, "no side-room segment met anything");
        // negative controls: the room's answer inverted, the sides swapped, func_0057D810's first push
        // forward, its undo not waiting for the blend's end, GetThrowAnim's lean swapped
        let peek_first = |r: &mrun::Report| -> Option<usize> {
            [
                &r.first_peek_diff,
                &r.first_a_diff,
                &r.first_b_diff,
                &r.first_kit_diff,
                &r.first_d_diff,
                &r.first_throw_diff,
            ]
            .iter()
            .filter_map(|d| d.as_ref().map(|d| d.0))
            .chain(r.first_refused.map(|d| d.0))
            .min()
        };
        for (k, what) in [
            (1u8, "the room's answer inverted"),
            (2, "the sides swapped"),
            (3, "the first push forward"),
            (4, "the undo not waiting"),
            (5, "the lean swapped"),
        ] {
            sim::peek::set_control(k);
            let n = mrun::run(&rec, &cx, false, Some((&mut col, &mut vu0)));
            sim::peek::set_control(0);
            let first = peek_first(&n);
            println!(
                "  negative control ({what}): first {first:?} ({:?})",
                n.first_peek_diff
                    .as_ref()
                    .or(n.first_a_diff.as_ref())
                    .or(n.first_b_diff.as_ref())
                    .map(|d| (d.0, &d.1[..d.1.len().min(160)]))
            );
            assert!(first.is_some(), "the peek's control {k} made no difference");
        }
    }
    println!(
        "  the throw: {} of {} Wt lines equal, first diff {:?}; segments {} of {}; throws {} aborts {}",
        free.throw_same, free.throw_n, free.first_throw_diff, free.throw_rays_same, free.throw_rays, free.throws, free.aborts
    );
    println!(
        "  the selector: {} of {} HudTick lines equal, first diff {:?}",
        free.sel_same, free.sel_n, free.first_sel_diff
    );
    if sel {
        // negative controls: the scroll at the opening's speed; the walk taking every item; the
        // five-second close left out
        // (lane S23's record closes by triangle, not the clock, and assigns a hot-swap slot)
        // (lane S26: s24-weapon-7 assigns no slot and closes the selector by its clock -- its
        // controls 4-6 "differed" only at the peek's refusal, met no longer: the scroll's alone)
        // (lane S28: s28-weapon-8 likewise -- no slot assigned, the selector closed by its clock)
        let controls: &[(u8, &str)] = if blk || peeks.is_some() {
            &[(1u8, "the scroll at the opening's speed")]
        } else if thr {
            &[(1u8, "the scroll at the opening's speed"), (4, "no hot-swap assignment"), (5, "no triangle close"), (6, "the hot swaps under the open selector")]
        } else {
            &[(1u8, "the scroll at the opening's speed"), (2, "every item selectable"), (3, "no five-second close")]
        };
        for &(k, what) in controls {
            sim::wsel::set_control(k);
            let n = mrun::run(&rec, &cx, false, Some((&mut col, &mut vu0)));
            sim::wsel::set_control(0);
            // (lane S23: the kit's difference too -- the hot swap taken under the open selector)
            let first = n.first_sel_diff.as_ref().map(|d| d.0).or(n.first_refused.map(|d| d.0)).or(n.first_kit_diff.as_ref().map(|d| d.0));
            println!("  negative control ({what}): the selector {} of {}, first {first:?}", n.sel_same, n.sel_n);
            assert!(first.is_some(), "the selector's control {k} made no difference");
        }
    }
    println!(
        "{dir} (kit): frames {} ticked {}, after PreTick {} after Tick {} velM {} same; refused {:?}; first diffs a {:?} b {:?} velM {:?}",
        free.frames,
        free.ticked,
        free.a_same,
        free.b_same,
        free.vel_same,
        free.refused,
        free.first_a_diff,
        free.first_b_diff,
        free.first_vel_diff
    );
    println!(
        "  the kit: {} of {} W lines equal, first diff {:?}; after PrePostTick {} of {} equal, first diff {:?}",
        free.kit_same, free.kit_n, free.first_kit_diff, free.d_same, free.d_n, free.first_d_diff
    );
    // the first frame anything differs or is refused
    let first_any = |r: &mrun::Report| -> Option<usize> {
        [
            &r.first_a_diff,
            &r.first_b_diff,
            &r.first_vel_diff,
            &r.first_kit_diff,
            &r.first_d_diff,
        ]
        .iter()
        .filter_map(|d| d.as_ref().map(|d| d.0))
        .chain(r.first_refused.map(|d| d.0))
        .min()
    };
    // the record's own marks: the frames R3 (Reload) and R1 (Fire) were pressed
    let (reload_b, fire_b) = rec
        .layout
        .as_deref()
        .and_then(sim::kit::Kit::buttons_of)
        .map(|b| (b[3], b[2]))
        .unwrap();
    let pressed = |b: u8| -> Vec<usize> {
        rec.frames
            .iter()
            .filter(|f| f.pad.as_ref().is_some_and(|p| p.state.get(b as usize) == Some(&1)))
            .map(|f| f.n)
            .collect()
    };
    let (reloads, fires) = (pressed(reload_b), pressed(fire_b));
    println!("  R3 pressed at {reloads:?}, R1 at {fires:?}");
    // negative controls: the reload's wait the weapon's FireWait; the reload made at the ask (no
    // wait); the trigger down on the press's own frame; the kit off
    mrun::set_kit_weapons(kit_weapons(true));
    let n1 = mrun::run(&rec, &cx, false, Some((&mut col, &mut vu0)));
    mrun::set_kit_weapons(kit_weapons(false));
    sim::kit::set_control(1);
    let n2 = mrun::run(&rec, &cx, false, Some((&mut col, &mut vu0)));
    sim::kit::set_control(2);
    let n3 = mrun::run(&rec, &cx, false, Some((&mut col, &mut vu0)));
    // lane S16: the overlay started on its push's own frame; the weapon-up's weight unsmoothed
    sim::kit::set_control(3);
    let n4 = mrun::run(&rec, &cx, false, Some((&mut col, &mut vu0)));
    sim::kit::set_control(4);
    let n5 = mrun::run(&rec, &cx, false, Some((&mut col, &mut vu0)));
    sim::kit::set_control(0);
    println!(
        "  lane S16: the weapon-up's weight {} of {} equal (first diff {:?}); overlays begun {:?}, {} ticked frames with one; negative controls: the overlay started at its push {:?} ({:?}); the weight linear {:?} ({:?})",
        free.wep_same,
        free.wep_n,
        free.first_wep_diff,
        free.ov_begun,
        free.ov_frames,
        first_any(&n4),
        n4.first_d_diff,
        first_any(&n5),
        n5.first_wep_diff
    );
    println!(
        "  negative controls: FireWait as the reload's wait {:?}; the reload at the ask {:?}; the trigger on the press {:?} ({:?})",
        first_any(&n1),
        first_any(&n2),
        first_any(&n3),
        n3.first_kit_diff.as_ref()
    );
    mrun::set_kit(false);
    let n = mrun::run(&rec, &cx, false, Some((&mut col, &mut vu0)));
    println!(
        "{dir} negative control (the kit off): first diffs a {:?}, refused {:?}",
        n.first_a_diff, n.first_refused
    );
    let end = first_any(&free);
    println!("  the run's first difference or refusal: {end:?} {:?}", free.first_refused);
    // lane S18: the run posed, the kit on -- every stage of the pose (q after func_00577EA0, r after
    // Tick_0, b after the smoothing, d after PrePostTick: its kit Tick's saves included) on every
    // ticked frame, the frames with the pistol in hand among them
    let rdr = gamez::chars::read_rdr(&mut files, b"character.rdr").expect("character.rdr");
    let chars = gamez::chars::Characters::open(&rdr, &mut gamez::chars::BodyIds::default());
    mrun::set_gear(sim::pose::gear_of(&chars));
    mrun::set_kit(true);
    let along = Some(rd(0x3F3430));
    // (lane S18: the aim computed -- SetAimPointW from the camera's reticle, WeaponsTick's
    // UpdateAimDir and AimWeapon, UpdateAimParams -- PitchAnim and the shot reading it)
    let dyr = gamez::chars::read_rdr(&mut files, b"dynamics.rdr").expect("dynamics.rdr");
    mrun::set_aim_limits(Some(sim::aim::Limits::read(&dyr)));
    // (lane S20: UpdateAimParams' aim and fire nodes from the kit's weapon models -- the first W
    // line's items, zweapon.rdr's ModelName, the world's model's `aimpoint` / `firepoint` children)
    let items: Vec<i32> = rec.frames.iter().find_map(|f| f.kit[0].as_ref()).expect("a W line").items.iter().map(|i| i.id).collect();
    let points = sim::aim::Points::read(&eng.assets, &items, &|id| wl.list.iter().find(|w| w.id == id).map(|w| w.model.clone()));
    println!("  the weapon models' points (aim, fire) by fire class: {:?}", points.by_fc);
    mrun::set_weapon_points(Some(points));
    mrun::set_recoil_kick(true);
    // (lane S20: the camera's CheckDIShoot computed where the record has its Ac lines)
    mrun::set_shoot(Some(&mats));
    let posed = mrun::run_posed(&rec, &cx, Some((&mut col, &mut vu0)), along);
    println!(
        "{dir} posed: frames {} ticked {}, refused {:?}, first diffs a {:?} kit {:?} pose {:?} aim {:?} shoot {:?} sel {:?} launch {:?}",
        posed.frames,
        posed.ticked,
        posed.first_refused,
        posed.first_a_diff,
        posed.first_kit_diff,
        posed.first_pose_diff.iter().flatten().map(|d| d.0).min(),
        posed.first_aim_diff.as_ref().map(|d| d.0),
        posed.first_shoot_diff.as_ref().map(|d| d.0),
        posed.first_sel_diff.as_ref().map(|d| d.0),
        posed.first_launch_diff
    );
    println!(
        "{dir} posed: UpdateAimParams' nodes from the models {} of {} equal to the Aq lines, first diff {:?}",
        posed.points_same, posed.points_n, posed.first_points_diff
    );
    assert!(posed.points_n > 100 && posed.points_same == posed.points_n, "the weapon models' points");
    // negative control: the change's FindFirepoints left out (the first node kept across the swaps)
    mrun::set_points_control(1);
    let np = mrun::run_posed(&rec, &cx, Some((&mut col, &mut vu0)), along);
    mrun::set_points_control(0);
    println!(
        "  negative control (the change's lookup left out): the nodes {} of {}, first {:?}",
        np.points_same,
        np.points_n,
        np.first_points_diff.as_ref().map(|d| d.0)
    );
    // (lane S23's record changes no gun: the flashbang's selection keeps the rifle's node)
    assert!(thr || np.points_same != np.points_n, "the points' negative control made no difference");
    println!(
        "{dir} posed: the recoil's kick (m_recoilParam before Tick_0) {} of {}, first diff {:?}",
        posed.kick_same, posed.kick_n, posed.first_kick_diff
    );
    assert!(posed.kick_n > 100 && posed.kick_same == posed.kick_n, "the recoil's kick");
    // negative control: the shot's kick left out
    sim::kit::set_control(5);
    let nk = mrun::run_posed(&rec, &cx, Some((&mut col, &mut vu0)), along);
    sim::kit::set_control(0);
    println!("  negative control (the shot's kick left out): {} of {}, first {:?}", nk.kick_same, nk.kick_n, nk.first_kick_diff.as_ref().map(|d| d.0));
    // (lane S23's record fires no gun: a grenade's RecoilPct is 0)
    assert!(thr || nk.kick_same != nk.kick_n, "the kick's negative control made no difference");
    println!(
        "{dir} posed: CheckDIShoot {} of {} frames equal (the calls, the aim, m_retblocked, the reticle's hit), camera rays {} of {}, the probe on {}, blocked on {}; first diff {:?}",
        posed.shoot_same,
        posed.shoot_n,
        posed.shoot_rays_same,
        posed.shoot_rays,
        posed.shoot_probes,
        posed.shoot_blocked,
        posed.first_shoot_diff.as_ref().map(|(n, d)| (n, &d[..d.len().min(700)]))
    );
    let has_ac = rec.frames.iter().any(|f| !f.shoot.is_empty());
    assert!(has_ac, "{dir}: no Ac lines (a record from before socom-port lane S20)");
    println!("  the blocked-reticle probes {} of {} equal to the Ab lines ({} hit something short of the aim)", posed.probe_same, posed.probe_n, posed.probe_hits);
    assert!(posed.shoot_n > 100 && posed.shoot_same == posed.shoot_n && posed.shoot_rays_same == posed.shoot_rays, "CheckDIShoot");
    // (lane S24's record aims at no wall from close: its probe never runs)
    assert!(blkp || posed.probe_n > 50 && posed.probe_same == posed.probe_n, "the blocked-reticle probe");
    for (k, what) in [(1u8, "every hit stops a shot"), (2, "the range past the far plane"), (3, "the probe left out")] {
        sim::shoot::set_control(k);
        let n = mrun::run_posed(&rec, &cx, Some((&mut col, &mut vu0)), along);
        sim::shoot::set_control(0);
        let first = n.first_shoot_diff.as_ref().map(|d| d.0).or(n.first_refused.map(|d| d.0));
        println!("  negative control ({what}): CheckDIShoot {} of {}, the probes {} of {}, first {first:?}", n.shoot_same, n.shoot_n, n.probe_same, n.probe_n);
        // (lane S26: s24-weapon-7's probe never runs -- its control "differed" only at the peek's
        // refusal, met no longer)
        assert!(
            n.shoot_same != n.shoot_n || n.probe_same != n.probe_n || n.first_refused.is_some() || blkp && k == 3,
            "the shot check's control {k} made no difference"
        );
    }
    println!(
        "{dir} posed: the aim (SetAimPointW, UpdateAimDir, AimWeapon, UpdateAimParams) {:?} of {:?}, first diff {:?}",
        posed.aim_same,
        posed.aim_n,
        posed.first_aim_diff.as_ref().map(|(n, d)| (n, &d[..d.len().min(600)]))
    );
    assert!(
        posed.aim_same == posed.aim_n && posed.aim_n.iter().all(|&n| n > 100),
        "the aim computed: {:?} of {:?}",
        posed.aim_same,
        posed.aim_n
    );
    // the machine and the kit on this side's aim: every frame still equal (the shot's aim test
    // func_005DEE90, m_aim_point_valid and m_curr_firept are this side's)
    assert!(
        first_any(&posed).is_none(),
        "the posed run with the aim: a {:?} b {:?} kit {:?} d {:?}",
        posed.first_a_diff,
        posed.first_b_diff,
        posed.first_kit_diff,
        posed.first_d_diff
    );
    // negative control: UpdateAimDir keeping the aim point's own x and z
    sim::aim::set_control(1);
    let na = mrun::run_posed(&rec, &cx, Some((&mut col, &mut vu0)), along);
    sim::aim::set_control(0);
    println!("  negative control (the aim point's x and z kept): the aim {:?} of {:?}, first {:?}", na.aim_same, na.aim_n, na.first_aim_diff.as_ref().map(|d| d.0));
    assert!(na.aim_same != na.aim_n, "the aim's negative control made no difference");
    let pistol_frames = rec
        .frames
        .iter()
        .filter(|f| f.pose('q').is_some_and(|q| q.parts.iter().any(|p| p.id == 29 && p.slot.is_some())))
        .count();
    println!(
        "{dir} posed: frames {} ticked {}, posed {}: stages q r b d {:?} of {:?} ({} frames with the pistol slotted); refused {:?} first {:?}",
        posed.frames,
        posed.ticked,
        posed.posed,
        posed.pose_same,
        posed.pose_n,
        pistol_frames,
        posed.refused,
        posed.first_refused
    );
    for (k, d) in posed.first_pose_diff.iter().enumerate() {
        if let Some((n, d)) = d {
            println!("  stage {}: first diff frame {n}: {d}", ["q", "r", "b", "d"][k]);
        }
    }
    // negative controls: the weapons' slot events dropped; PrePostTick's kit Tick's saves dropped
    let mut neg = vec![];
    for k in [1u8, 2, 3, 4] {
        mrun::set_pose_control(k);
        let n = mrun::run_posed(&rec, &cx, Some((&mut col, &mut vu0)), along);
        let first = n.first_pose_diff.iter().flatten().map(|d| d.0).chain(n.first_refused.map(|d| d.0)).min();
        println!(
            "  negative control {k} ({}): stages {:?} of {:?}, first {first:?}",
            ["", "the slots' events dropped", "the kit Tick's saves dropped", "the pitch left out", "the recoil undecayed"][k as usize],
            n.pose_same,
            n.pose_n
        );
        neg.push(first);
    }
    mrun::set_pose_control(0);
    mrun::set_weapon_points(None);
    mrun::set_recoil_kick(false);
    mrun::set_shoot(None);
    mrun::set_aim_limits(None);
    mrun::set_kit(false);
    assert!(
        posed.first_refused.is_none() && posed.pose_same == posed.pose_n && posed.pose_n[0] == posed.ticked && posed.ticked > 500,
        "the posed run: {:?} of {:?}, ticked {}, refused {:?}",
        posed.pose_same,
        posed.pose_n,
        posed.ticked,
        posed.first_refused
    );
    assert!(thr || pistol_frames > 100, "the record's frames with the pistol slotted: {pistol_frames}");
    // (the kit Tick's saves show only where its push comes with the body blending: s18-weapon-2's
    // standing reload cut by the move, 1461; s8-weapon-1's reloads save what func_005762E0 saved)
    assert!(
        // (lane S23's record: no pistol to slot, no reload's push, no gun's kick -- the pitch's control
        // alone can differ there)
        // (lane S26: s24-weapon-7 never pitches the aim -- its pitch control differed only at the
        // peek's refusal)
        neg.iter().enumerate().all(|(k, f)| f.is_some() || (!saves && k == 1) || (thr && k != 2) || (blkp && k == 2)),
        "a pose negative control made no difference: {neg:?}"
    );
    if thr {
        // (lane S23) the throw's record: the pull, the power, the let-go, the throw's anim and wait,
        // the launch -- crouched, standing (a tap and a throw), prone (a light pull), from the hot
        // swap's flashbang -- every Wt line equal in the free run, every launch in the posed run
        println!(
            "{dir} (throw): Wt lines {} of {}, first diff {:?}; func_005499E0's segments {} of {}; throws {} aborts {}; posed: launches {} of {}, first diff {:?}",
            free.throw_same, free.throw_n, free.first_throw_diff, free.throw_rays_same, free.throw_rays, free.throws, free.aborts,
            posed.launch_same, posed.launch_n, posed.first_launch_diff
        );
        assert!(free.throw_n > 1000 && free.throw_same == free.throw_n, "the throw's state");
        let n_min = if blk { 1 } else { 3 };
        // (lane S28: s28-weapon-8's third throw is a peek's toss -- func_005499E0 asks no segment of a peek)
        let rays_min = if peeks.is_some() { 2 } else { 3 };
        assert!(free.throws >= n_min && free.throw_rays >= rays_min && free.throw_rays_same == free.throw_rays, "the throws and their segments");
        assert!(posed.launch_n >= n_min as usize && posed.launch_same == posed.launch_n, "the launches");
        // (lane S24) the throws whose way met the wall: each aborted
        println!("  segments that met something: {}", free.throw_blocked);
        assert!(!blk || free.throw_blocked >= 1 && free.aborts as usize >= free.throw_blocked, "the blocked throws");
        assert!(
            end.is_none() || free.first_refused.is_some_and(|r| r.1 == "a turn in place's root travel without both poses" && Some(r.0) == end),
            "the run's first difference or refusal: {end:?} {:?}",
            free.first_refused
        );
        assert!(free.sel_n > 50 && free.sel_same == free.sel_n, "the selector: {} of {}", free.sel_same, free.sel_n);
        // negative controls: the power eased at the falling rate; the throw's fraction 0.5; the launch
        // at full power (posed); the throw not modelled (the pull refused)
        mrun::set_kit(true);
        let mut firsts = vec![];
        for (k, what) in [(6u8, "the power eased at the falling rate"), (7, "the throw's fraction 0.5")] {
            sim::kit::set_control(k);
            let n = mrun::run(&rec, &cx, false, Some((&mut col, &mut vu0)));
            sim::kit::set_control(0);
            let first = n.first_throw_diff.as_ref().map(|d| d.0).or(n.first_refused.map(|d| d.0));
            println!("  negative control ({what}): Wt lines {} of {}, first {first:?}", n.throw_same, n.throw_n);
            firsts.push(first);
        }
        sim::kit::set_control(8);
        let n8 = mrun::run(&rec, &cx, false, Some((&mut col, &mut vu0)));
        sim::kit::set_control(0);
        println!(
            "  control (func_005499E0's segment not asked): Wt lines {} of {}, first {:?} (s23-weapon-6: no throw meets anything; sim_weapon7.pad -- s33-weapon-7: must differ)",
            n8.throw_same, n8.throw_n, n8.first_throw_diff
        );
        // (lane S24) with a throw facing the wall the segment's control must bite
        assert!(!blk || n8.first_throw_diff.is_some(), "the segment's control made no difference");
        mrun::set_kit(true);
        mrun::set_weapon_points(Some(sim::aim::Points::read(&eng.assets, &items, &|id| wl.list.iter().find(|w| w.id == id).map(|w| w.model.clone()))));
        mrun::set_recoil_kick(true);
        mrun::set_shoot(Some(&mats));
        mrun::set_aim_limits(Some(sim::aim::Limits::read(&dyr)));
        sim::kit::set_control(9);
        let n9 = mrun::run_posed(&rec, &cx, Some((&mut col, &mut vu0)), along);
        sim::kit::set_control(0);
        println!("  negative control (the launch at full power): launches {} of {}, first {:?}", n9.launch_same, n9.launch_n, n9.first_launch_diff.as_ref().map(|d| d.0));
        // (lane S26) the kit's node matrix from the c line's m_quat: the peek's toss (3170) off
        if blk {
            sim::peek::set_control(6);
            let n6 = mrun::run_posed(&rec, &cx, Some((&mut col, &mut vu0)), along);
            sim::peek::set_control(0);
            println!("  negative control (the node from the c line's quat): launches {} of {}, first {:?}", n6.launch_same, n6.launch_n, n6.first_launch_diff.as_ref().map(|d| d.0));
            assert!(n6.launch_same < n6.launch_n, "the node's control made no difference");
            assert!(posed.launch_n == 2, "sim_weapon7.pad's two launches (the standing throw, the peek's toss)");
        }
        mrun::set_weapon_points(None);
        mrun::set_recoil_kick(false);
        mrun::set_shoot(None);
        mrun::set_aim_limits(None);
        mrun::set_throw(None);
        let n0 = mrun::run(&rec, &cx, false, Some((&mut col, &mut vu0)));
        println!("  negative control (the throw not modelled): refused {:?}", n0.first_refused);
        mrun::set_kit(false);
        mrun::set_peek(None);
        assert!(firsts.iter().all(|f| f.is_some()), "a throw control made no difference: {firsts:?}");
        assert!(n9.launch_same < n9.launch_n, "the launch's control made no difference");
        assert!(n0.first_refused.is_some(), "the throw not modelled made no difference");
        return;
    }
    if sel {
        // (lane S22) the selector's record: nothing differs or is refused to its end -- the
        // selector's picks (the pistol by R2, the rifle by X, the flashbang: fire class 3, the
        // kit's request and the parts saved), the hot swap back, the five-second close, prone --
        // but the standing sweep's turn in place (3402), whose root travel needs the pose: the
        // posed run (above) holds every frame to the end
        assert!(
            end.is_none() || free.first_refused.is_some_and(|r| r.1 == "a turn in place's root travel without both poses" && Some(r.0) == end),
            "the run's first difference or refusal: {end:?} {:?}",
            free.first_refused
        );
        assert!(posed.frames > 3000 && posed.shoot_blocked > 0, "the posed run's frames {} and blocked reticles {}", posed.frames, posed.shoot_blocked);
        assert!(free.sel_n > 300 && free.sel_same == free.sel_n, "the selector: {} of {}", free.sel_same, free.sel_n);
        let grenade = rec
            .frames
            .iter()
            .filter(|f| f.kit[0].as_ref().is_some_and(|k| k.items.get(k.selected as usize).is_some_and(|i| gamez::chars::fire_class(i.id as u8) == 3)))
            .count();
        let prone = rec.frames.iter().filter(|f| f.phases[0].as_ref().is_some_and(|a| a.st == 2)).count();
        println!("  frames with the flashbang selected {grenade}, prone {prone}");
        assert!(grenade > 50 && prone > 200, "the record's flashbang ({grenade}) and prone ({prone}) frames");
        return;
    }
    if !one {
        // the second record: nothing differs or is refused to its end; the walking swap's overlay
        // both ways and the moving cuts' overlays begun
        assert_eq!(end, None, "the run's first difference or refusal");
        if saves {
            let m2p = cx.types["MovingRifle2Pistol"];
            assert!(free.ov_begun.get(&m2p).is_some_and(|&n| n >= 2), "the walking swaps: {:?}", free.ov_begun);
            assert!(first_any(&n4).is_some(), "the overlay started at its push made no difference");
        } else {
            // (lane S20's s20-weapon-4: the three reloads cut by the walk -- the crouched and the
            // standing rifle's, the crouched pistol's; Tick's cut starts each at once, so the
            // started-at-its-push control has nothing to change)
            let (mr, mp) = (cx.types["MovingRifleReload"], cx.types["MovingPistolReload"]);
            assert!(
                free.ov_begun.get(&mr).is_some_and(|&n| n >= 2) && free.ov_begun.get(&mp).is_some_and(|&n| n >= 1),
                "the reloads cut by the walk: {:?}",
                free.ov_begun
            );
        }
        return;
    }
    // the swap (1082), the reload standing (the first R3: the kit's Tick pushes it in PrePostTick),
    // both pistol shots (R1) and the walk with the pistol drawn -- every frame equal after PreTick,
    // Tick, PrePostTick, in velM and every W line -- to the second R3, a reload on the move, whose
    // MovingPistolReload is a blend overlay (AddBlendOverlay: not written), refused there
    let r3 = *reloads.first().expect("an R3 in the record");
    assert!(
        free.first_a_diff.is_none() && free.first_b_diff.is_none() && free.first_vel_diff.is_none(),
        "a difference"
    );
    assert!(
        free.first_kit_diff.is_none() && free.first_d_diff.is_none(),
        "a kit or PrePostTick difference"
    );
    // (the pistol's two shots come before the moving reload; the rifle's after it)
    let before: Vec<usize> = fires.iter().copied().filter(|&f| reloads.get(1).is_none_or(|&r| f < r)).collect();
    assert!(before.len() >= 2, "the pistol's shots before the moving reload: {fires:?}");
    assert!(
        before.iter().all(|&f| end.is_none_or(|e| e > f + 10)),
        "the shots {before:?}: first difference {end:?}"
    );
    // lane S16: nothing differs or is refused to the record's end -- the moving reload's overlay,
    // the rifle swap, its reload and the rifle's shot
    assert_eq!(end, None, "the run's first difference or refusal");
    assert!(free.first_refused.is_none(), "refused: {:?}", free.first_refused);
    assert!(fires.len() >= 3 && reloads.len() >= 3, "the record's shots {fires:?} and reloads {reloads:?}");
    let moving_reload = cx.types["MovingPistolReload"];
    assert!(
        free.ov_begun.get(&moving_reload).is_some_and(|&n| n >= 1) && free.ov_frames > 10,
        "the moving reload's overlay: {:?}, {} frames",
        free.ov_begun,
        free.ov_frames
    );
    assert!(free.wep_n > 500 && free.wep_same == free.wep_n, "the weapon-up's weight");
    let r2 = *reloads.get(1).expect("the moving reload's R3");
    assert!(
        first_any(&n4).is_some_and(|f| f == r2),
        "the overlay started at its push: {:?}",
        first_any(&n4)
    );
    assert!(
        first_any(&n5).is_some_and(|f| fires.first().is_some_and(|&f1| f <= f1 + 2)),
        "the weight linear: {:?}",
        first_any(&n5)
    );
    assert!(
        first_any(&n1).is_some_and(|f| f == r3),
        "FireWait as the reload's wait: {:?}",
        first_any(&n1)
    );
    assert!(
        first_any(&n2).is_some_and(|f| f == r3),
        "the reload at the ask: {:?}",
        first_any(&n2)
    );
    if let Some(&f1) = fires.first() {
        assert!(
            first_any(&n3).is_some_and(|f| f == f1),
            "the trigger on the press: {:?}",
            first_any(&n3)
        );
    }
    let neg = n.first_a_diff.as_ref().map(|d| d.0).or(n.first_refused.as_ref().map(|d| d.0));
    assert!(
        neg.is_some_and(|f| f <= 1083),
        "the kit off made no difference at the swap: {neg:?}"
    );
}
