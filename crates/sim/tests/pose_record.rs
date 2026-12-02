//! The pose (lane S6, `sim::pose`) held to the port's records made with the pose's lines
//! (socom-port `PLAT_POSE_TRACE=1 tools/sim_record.sh`: `[sim] PN`, `P<q|r|b|d>`). SOCOM_POSE_RECS,
//! default ~/.cache/socom-sim/s8-{walk,turn,stance,move,slope}-1 (lane S8: the newlib rand); the
//! staged test also s8-weapon-1 and s18-weapon-2 (lane S18: their pose lines file each part by its
//! slot and the weapons' parents, every stage asserted there -- the run free with the kit is
//! `weapon_record`'s). Lane S23: s22-weapon-5 staged as well (the selector, the flashbang's selection,
//! prone: 3,167 / 3,168 / 3,168 / 3,167 of as many, every stage), with a control of its own -- the tilt
//! told the SEAL is not prone (the d stage differs from 2043) -- where the d line's interpolation can
//! change nothing (no frame's b and d lines disagree on m_interp1 > 0: reported, not asserted).
//!
//! Staged: each stage from the record's state before it -- the pose of the top blend (`q`, from the
//! last frame's `d` and this frame's top blend, `kb`), Tick_0 after it (`r` from `q`), the smoothing
//! (`b` from `r`), PrePostTick's save and orient (`d` from `b`).
mod common;
use sim::pose::{self, Blender, Parts};
use sim::record;

use common::{motion_for, motion_with};

#[test]
fn pose_records() {
    let home = std::env::var("HOME").unwrap_or_default();
    // (lane S18: the weapon records too -- the pistol's frames staged, asserted)
    let recs = std::env::var("SOCOM_POSE_RECS").unwrap_or_else(|_| {
        // (lane S23: s22-weapon-5 -- the selector, the flashbang's selection, prone, the blocked reticle)
        ["s8-walk-1", "s8-turn-1", "s8-stance-1", "s8-move-1", "s8-slope-1", "s8-weapon-1", "s18-weapon-2", "s22-weapon-5"]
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
    common::require_records("pose_record", &recs);
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let rec = record::parse(&String::from_utf8_lossy(&log));
        if rec.parts.is_empty() {
            println!("SKIP: {dir} has no pose lines");
            continue;
        }
        let motion = motion_for(&mut files, &rec);
        let mut bl = Blender::default();
        let mut d2 = oracle::disc().unwrap();
        let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
        let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
        // (lane S18: a weapon record -- its PN line names the pistol -- is asserted, every stage on
        // every frame; its negative controls: pass 1 func_005762E0's save tested on the d line's
        // m_interp1 (after the kit's push: lane S16's staging), pass 2 the kit Tick's push leaving the
        // parts unsaved -- which only a push with the body blending shows: s18-weapon-2's 1461)
        let weapons = rec.parts.iter().any(|p| p.2 == "pistol");
        // (lane S23: a record with prone frames -- s22-weapon-5 -- also runs pass 3, the tilt told the SEAL is
        // not prone: func_00548090's prone tilt left out must differ)
        let prone = rec.frames.iter().any(|f| f.phases[3].as_ref().is_some_and(|d| d.st == 2));
        for pass in 0..if weapons { if prone { 4 } else { 3 } } else { 1 } {
            let mut n = [0usize; 4];
            let mut same = [0usize; 4];
            let mut first: [Option<(usize, String)>; 4] = Default::default();
            let mut refused = std::collections::BTreeMap::<&str, usize>::new();
            let mut prev_d: Option<&record::PoseLine> = None;
            let mut last_aim: Option<sim::aim::Aim> = None;
            let max_slope_cos = sim::step::dynamics(&mut files).expect("dynamics.rdr").max_slope_cos;
            for f in &rec.frames {
                if let Some(l) = f.aim.iter().rev().find(|l| l.phase <= 1) {
                    last_aim = Some(l.after.aim);
                }
                let (Some(q), Some(kb), Some(b)) = (f.pose('q'), &f.machine[1], &f.phases[1]) else {
                    if let Some(d) = f.pose('d') {
                        prev_d = Some(d);
                    }
                    continue;
                };
                let mut note = |k: usize, d: Option<String>| {
                    n[k] += 1;
                    match d {
                        None => same[k] += 1,
                        Some(d) => {
                            first[k].get_or_insert((f.n, d));
                        }
                    }
                };
                // q: the pose of kb's top blend from the last frame's end
                if let Some(pd) = prev_d {
                    let mut parts = Parts::from_record(&rec.parts, pd).expect("the parts");
                    // (SaveParts in the anim step: the saved pose is the record's)
                    for p in parts.parts.iter_mut().flatten() {
                        let r = q.parts.iter().find(|r| r.id == p.id).unwrap();
                        p.saved_pos = r.saved_pos;
                        p.saved_rot = r.saved_rot;
                        p.active = r.active;
                    }
                    // (lane S18: the weapons' slots and parents as the pose leaves them -- the machine's
                    // part events in this frame's tick and func_005763E0 are the free run's, `weapon_record`)
                    let qp = Parts::from_record(&rec.parts, q).expect("the parts");
                    parts.slots = qp.slots;
                    // (and a weapon in no slot as the machine left it: SetPartAsGear's pose)
                    for (p, r) in parts.parts.iter_mut().zip(qp.parts.iter()) {
                        if let (Some(p), Some(r)) = (p, r)
                            && !qp.slots.iter().any(|s| *s == Some(r.id as usize))
                        {
                            p.pos = r.pos;
                            p.rot = r.rot;
                            p.node_t = r.node_t;
                            p.node_r = r.node_r;
                        }
                    }
                    for (p, r) in parts.parts.iter_mut().zip(qp.parts.iter()) {
                        if let (Some(p), Some(r)) = (p, r) {
                            p.parent = r.parent;
                        }
                    }
                    let cx = pose::Ctx {
                        motion: &motion,
                        interpolate: q.interpolate,
                        item: kb.item as u8,
                        // (the slots the q line's: func_005763E0 not run again)
                        changing: rec.parts.iter().any(|p| p.2 == "pistol"),
                    };
                    let top = kb.stack.top().expect("a top blend");
                    if std::env::var("POSE_DUMP").ok().and_then(|v| v.parse::<usize>().ok()) == Some(f.n) {
                        for a in &top.anims {
                            let c = a.script.unwrap().get(&motion).unwrap();
                            eprintln!(
                                "anim {} {:?} wt {} frame {} ffrac {} body_objects {} objects {:?} for_body {:?}",
                                a.id,
                                String::from_utf8_lossy(&c.name),
                                a.wt,
                                a.frame,
                                a.ffrac,
                                c.body_objects,
                                c.objects
                                    .iter()
                                    .map(|o| String::from_utf8_lossy(&o.name).into_owned())
                                    .collect::<Vec<_>>(),
                                c.for_body
                            );
                        }
                    }
                    let posed = if kb.overlay && kb.ov.is_none() {
                        Err("the body's overlay without its anim (a record without the ov group)")
                    } else {
                        pose::pose(&mut bl, &cx, &mut parts, top, kb.ov.as_ref(), kb.animset & 8 != 0)
                    };
                    match posed {
                        Ok(()) => note(0, parts.diff(q)),
                        Err(e) => *refused.entry(e).or_default() += 1,
                    }
                }
                // r: Tick_0 after the pose, from q
                if let Some(r) = f.pose('r') {
                    let mut parts = Parts::from_record(&rec.parts, q).unwrap();
                    let a = pose::After {
                        eae0: kb.stack.top().is_some_and(|t| rec.types.get("EAE0") == Some(&(t.anim_type as i32))),
                        animate_me: q.animate_me,
                        top_state: kb.stack.top().map_or(0, |t| t.state as i32),
                        wep_weight: b.ws.as_ref().map_or(0.0, |w| w.wep_weight),
                        state: b.st,
                        blend_26: false,
                        look_dir: q.look_dir,
                        look_done: q.looks[0].done,
                        lean: q.lean,
                        airborne: kb.airborne,
                        vel_r_y: b.mv.as_ref().map_or(0.0, |m| m.vel_r[1]),
                        vel_m_z: b.vel_m[2],
                        recoil_on: q.recoil_on,
                        recoil: q.recoil,
                        can_head_look: None,
                        // lane S18: CanPitch from the top blend's first anim's overlay chain, PitchAnim's
                        // aim the record's last A line's before Tick; Recoil's kick the q line's
                        pitch: last_aim.zip(kb.stack.top()).map(|(aim, top)| {
                            let a0 = &top.anims[0];
                            let last = a0.overlays.last().and_then(|o| o.0).or(a0.script);
                            let (st, ts) = (kb.stack.state, top.state as i32);
                            let barred = [8, 9, 10, 5, 4].contains(&st) || [8, 5, 4].contains(&ts);
                            let can = !barred && last.and_then(|s| s.get(&motion)).is_some_and(|c| c.pitchtwist);
                            let a = f.phases[0].as_ref().unwrap();
                            (can, pose::Pitch { goal: aim.goal, quat: a.quat, pos_w: a.pos, aim, max_slope_cos, m203: false, remote: false })
                        }),
                        recoil_in: Some(pose::RecoilIn {
                            on: q.recoil_on,
                            dt: f.phases[0].as_ref().and_then(|a| a.mv.as_ref()).map_or(f.dt, |m| m.m_2e0),
                            state: kb.stack.state,
                            desired: kb.desired_state,
                            item: kb.item,
                            eb8: f.phases[0].as_ref().and_then(|a| a.gate.as_ref()).is_some_and(|g| g.eb8),
                        }),
                        look: None,
                        ai_pitch: None,
                    };
                    match pose::after_pose_pitched(&mut parts, &a, Some(&mut vu0)) {
                        Ok(_) => note(1, parts.diff(r)),
                        Err(e) => *refused.entry(e).or_default() += 1,
                    }
                    // b: the smoothing, from r
                    if let Some(pb) = f.pose('b') {
                        let mut parts = Parts::from_record(&rec.parts, r).unwrap();
                        match pose::smooth(&mut parts, (r.interp1, r.m_10d0), (pb.interp1, pb.m_10d0), r.interp2) {
                            Ok(()) => note(2, parts.diff(pb)),
                            Err(e) => *refused.entry(e).or_default() += 1,
                        }
                    }
                }
                if let (Some(pb), Some(pd), Some(dd), Some(kd), Some(prev)) = (f.pose('b'), f.pose('d'), &f.phases[3], &f.machine[3], prev_d) {
                    let mut parts = Parts::from_record(&rec.parts, pb).unwrap();
                    // the root's node as the last frame left it
                    let r0 = prev.parts.iter().find(|p| p.id == 0).unwrap().rot;
                    let root = pose::named(&parts, "skel_root").unwrap();
                    parts.parts[root].as_mut().unwrap().node_r = Some(r0);
                    let up = parts.root_up().unwrap();
                    // (func_005762E0's test reads m_interp1 before the kit's Tick: the b line's -- lane
                    // S18: the d line's is the reload push's blend-in when one came)
                    if !((if pass == 1 { pd.interp1 } else { pb.interp1 }) > 0.0) {
                        parts.save();
                    }
                    parts.orient();
                    let top = kd.stack.top().unwrap();
                    let c = top.anims[0].script.unwrap().get(&motion).unwrap();
                    let is = |t: i32| top.anim_type as i32 == t;
                    let t = pose::Tilt {
                        airborne: kd.airborne,
                        top_state: top.state as i32,
                        tfrac: top.tfrac,
                        marks: c.tune.normalize,
                        ef08: is(rec.types["EF08"]),
                        blend_19_25: is(19) || is(25),
                        prone: dd.st == 2 && pass != 3,
                        norm: dd.alt_norm,
                        quat: dd.quat,
                    };
                    match pose::tilt(&mut parts, &mut vu0, &t, up) {
                        Ok(()) => {
                            // (lane S18) the kit's Tick after func_00548090: a reload pushed (or a blend
                            // popped) with the body blending saves the parts (PushBlend / PopBlend:
                            // SaveParts when m_interp1 > 0) -- the stack before it the c line's
                            if let Some(kc) = &f.machine[2] {
                                let key = |k: &sim::machine::Body| k.stack.blends.iter().map(|b| (b.anim_type, b.state)).collect::<Vec<_>>();
                                if key(kc) != key(kd) && pb.interp1 > 0.0 && pass != 2 {
                                    parts.save();
                                }
                            }
                            note(3, parts.diff(pd))
                        }
                        Err(e) => *refused.entry(e).or_default() += 1,
                    }
                }
                if let Some(d) = f.pose('d') {
                    prev_d = Some(d);
                }
                if let Some(l) = f.aim.last() {
                    last_aim = Some(l.after.aim);
                }
            }
            println!("{dir}{}: stages q r b d: {same:?} of {n:?}; refused {refused:?}", ["", " (negative control: the d line's interpolation)", " (negative control: the kit Tick's save dropped)", " (negative control: the tilt not prone)"][pass]);
            for (k, fd) in first.iter().enumerate() {
                if let Some((fr, d)) = fd {
                    println!("  stage {}: first diff frame {fr}: {d}", ["q", "r", "b", "d"][k]);
                }
            }
            if weapons && pass == 0 {
                assert!(same == n && refused.is_empty(), "{dir}: the staged pose differs");
            }
            if pass == 1 {
                // (lane S23: the control changes func_005762E0's test only on a frame whose b and d lines
                // disagree on m_interp1 > 0 -- a push blending in during the kit's Tick, a reload's: s22-weapon-5
                // has none, so there it can change nothing and is reported, not asserted)
                let moved = rec
                    .frames
                    .iter()
                    .filter(|f| matches!((f.pose('b'), f.pose('d')), (Some(b), Some(d)) if (b.interp1 > 0.0) != (d.interp1 > 0.0)))
                    .count();
                println!("  frames whose b and d lines' m_interp1 > 0 differ: {moved}");
                if moved > 0 {
                    assert!(same[3] < n[3], "{dir}: the d line's interpolation made no difference");
                }
            }
            if pass == 3 {
                assert!(same[3] < n[3], "{dir}: the tilt not prone made no difference");
            }
            if pass == 2 && dir.ends_with("s18-weapon-2") {
                assert!(same[3] < n[3], "{dir}: the kit Tick's save dropped made no difference");
            }
        }
    }
}

/// The machine and the pose run free together from each record's first frame (`mrun::run_posed`):
/// the machine's root (the turn in place's travel, InStateCrouch's root height) this side's pose.
#[test]
fn pose_free() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_POSE_RECS").unwrap_or_else(|_| {
        ["s8-walk-1", "s8-turn-1", "s8-stance-1", "s8-move-1", "s8-slope-1"]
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
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let builtin = gamez::animset::builtin_names(&|a, n| ovl.zsealetc.at(a, n).map(|b| b.to_vec())).expect("names");
    let (ease, water) = sim::machine::dynamics(&mut files).expect("dynamics.rdr");
    let rd = |a: u32| f32::from_le_bytes(ovl.ftscore.at(a, 4).expect("OVL1").try_into().unwrap());
    let (slack, slack_t) = (rd(0x3F3428), rd(0x3F3420));
    let mut all_ok = true;
    common::require_records("pose_record", &recs);
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let rec = record::parse_with_di(&String::from_utf8_lossy(&log));
        if rec.parts.is_empty() {
            println!("SKIP: {dir} has no pose lines");
            continue;
        }
        let motion = motion_for(&mut files, &rec);
        let sets = gamez::animset::AnimSets::load(&mut files, &builtin, &motion).expect("animset.rdr");
        let set = sets.find(b"Seal anim set").expect("the SEALs' anim set");
        let csl = rec.types["CrouchStrafeLeft"];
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
        let cx = sim::machine::Ctx {
            motion: &motion,
            sets: &sets,
            set: std::cell::Cell::new(set),
            moves: std::cell::Cell::new(sets.move_blends(set, &motion, csl)),
            types: rec.types.clone(),
            slack,
            slack_t,
            ease,
            water,
            step_height: sim::step::dynamics(&mut files).expect("dynamics.rdr").step_height,
            picks: Default::default(),
            draws: Default::default(),
        };
        let mut col = sim::collide::Collide::new(&world, &eng.assets);
        col.materials = Some(&mats);
        let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
        // (lane S8: Tick's turn and the quaternion run here -- the pose's lean and the tilt's
        // quaternion this side's, held to the record's velR and quaternion)
        let rate = sim::body::turn_max_rate(&mut files).expect("turn_maxrate");
        let r = sim::mrun::run_posed_free(&rec, &cx, Some((&mut col, &mut vu0)), Some(rd(0x3F3430)), rate);
        println!(
            "{dir}: Tick's velR this side's {} of {}, the quaternion {} of {}; first {:?} {:?}",
            r.velr_same, r.velr_n, r.quat_same, r.quat_n, r.first_velr_diff, r.first_quat_diff
        );
        all_ok &= r.velr_same == r.velr_n && r.quat_same == r.quat_n && r.quat_n > 0;
        // negative control: turn_maxrate one ulp up -- the turning frames' velR and the quaternion
        // after them differ
        // (a record that never turns -- stance1 -- has no frame for it to show on)
        let turns = rec.frames.iter().any(|f| f.phases[1].as_ref().and_then(|b| b.mv.as_ref()).is_some_and(|m| m.vel_r[1] != 0.0));
        if r.velr_n > 0 && turns {
            let n = sim::mrun::run_posed_free(
                &rec,
                &cx,
                Some((&mut col, &mut vu0)),
                Some(rd(0x3F3430)),
                f32::from_bits(rate.to_bits() + 1),
            );
            println!(
                "{dir}: negative control (turn_maxrate + 1 ulp): velR {} of {}, the quaternion {} of {}",
                n.velr_same, n.velr_n, n.quat_same, n.quat_n
            );
            all_ok &= n.quat_same < n.quat_n;
        }
        println!(
            "{dir} free with the pose: frames {} ticked {} (after Tick {} same, velM {}); posed {}: stages q r b d {:?} of {:?}; root tests {} (the ray's answer {}); stretches {:?}; refused {:?} first {:?}",
            r.frames,
            r.ticked,
            r.b_same,
            r.vel_same,
            r.posed,
            r.pose_same,
            r.pose_n,
            r.root_tests,
            r.root_tests_agree,
            r.stretches,
            r.refused,
            r.first_refused
        );
        println!(
            "{dir}: the foot pin on this side's parts: {} of {} frames; first diff {:?}",
            r.pins_same, r.pins, r.first_pin_diff
        );
        all_ok &= r.pins_same == r.pins;
        println!(
            "{dir}: PickVariant from the port's draws: bracketed {}, made {}, equal {}, not made {}; first {:?}",
            r.variant_lines, r.draws, r.draws_same, r.draws_left, r.first_draw_diff
        );
        all_ok &= r.variant_lines && r.draws_same == r.draws && r.draws_left == 0;
        for (k, d) in r.first_pose_diff.iter().enumerate() {
            if let Some((n, d)) = d {
                println!("  stage {}: first diff frame {n}: {d}", ["q", "r", "b", "d"][k]);
            }
        }
        for k in [&r.first_a_diff, &r.first_b_diff, &r.first_vel_diff] {
            if let Some((n, d)) = k {
                println!("  machine: first diff frame {n}: {d}");
            }
        }
        all_ok &= r.refused.is_empty() && r.pose_same == r.pose_n && r.vel_same == r.ticked;
        // PostPreTick's rays off this side's parts against the record's player probes
        let dy = sim::step::dynamics(&mut files).expect("dynamics.rdr");
        let fwd_scale = f32::from_le_bytes(ovl.zsealetc.at(0x64FCE8, 4).expect("OVL2").try_into().unwrap());
        let (mut rn, mut rsame, mut rref) = (0, 0, std::collections::BTreeMap::<&str, usize>::new());
        let mut rfirst: Option<(usize, String)> = None;
        let mut prev_parts: Option<&sim::pose::Parts> = None;
        let mut ray_map = std::collections::BTreeMap::new();
        let mut neg = 0;
        for f in &rec.frames {
            let (Some(parts), Some(b), Some(c), Some(kb)) = (r.parts.get(&f.n), &f.phases[1], &f.phases[2], &f.machine[1]) else {
                continue;
            };
            let (Some(cmv), Some(cpq), Some(cpp), Some(cws), Some(ctop)) = (&c.mv, &c.pq, &c.pp, &c.ws, &c.top) else {
                continue;
            };
            let top = kb.stack.top().unwrap();
            let ibits = c.ib.unwrap_or(0);
            let notdone = ibits & record::ib::F587FE0 != 0 && !top.is_done(&motion, cmv.m_2e0).unwrap_or(true);
            let inp = sim::ppt::In {
                ib: ibits,
                notdone,
                top_state: ctop.state,
                top_flags: ctop.flags as u16,
                state: c.st,
                bit_21c_2: cpq.bit_21c_2,
                carry: c.cut.as_ref().is_some_and(|x| x.carry),
                f44: b.mv.as_ref().unwrap().f44,
                vel_r_y: cmv.vel_r[1],
                vel_m: c.vel_m,
                dt: cmv.m_2e0,
                gravity: dy.gravity,
                step_height: dy.step_height,
                quat: c.quat,
                node_pos: c.pos,
                firept: cws.firept,
                firepos: cpq.firepos,
                wep_linear: cws.wep_linear_weight,
                m_1340: cpp.m_1340,
                fwd_scale,
                blend_17: kb.is_current(&cx, 17),
                blend_25: kb.is_current(&cx, 25),
                m_260: sim::body::turn_260(cmv.vel_r, cmv.m_2e0).0,
                nopush: true,
            };
            let want: Vec<([f32; 3], [f32; 3])> =
                f.di.iter()
                    .filter(|(seen, _)| *seen == 3)
                    .filter_map(|(_, l)| sim::collide::parse_di(l, false))
                    .filter(|x| x.kind == b'B' && x.set.ty() == 2 && x.set.ignore.as_deref() == Some(b"player".as_slice()))
                    .map(|x| (x.set.tail, x.set.tip))
                    .collect();
            // negative control: the last frame's parts
            if let Some(pp) = prev_parts
                && let Ok(g) = sim::ppt::rays(pp, &mut vu0, &inp)
                && g.iter()
                    .map(|(a, b)| (a.map(f32::to_bits), b.map(f32::to_bits)))
                    .ne(want.iter().map(|(a, b)| (a.map(f32::to_bits), b.map(f32::to_bits))))
            {
                neg += 1;
            }
            prev_parts = Some(parts);
            match sim::ppt::rays(parts, &mut vu0, &inp) {
                Ok(got) => {
                    rn += 1;
                    ray_map.insert(f.n, got.clone());
                    let bits = |v: &[([f32; 3], [f32; 3])]| {
                        v.iter()
                            .map(|(a, b)| (a.map(f32::to_bits), b.map(f32::to_bits)))
                            .collect::<Vec<_>>()
                    };
                    if bits(&got) == bits(&want) {
                        rsame += 1;
                    } else if rfirst.is_none() {
                        rfirst = Some((f.n, format!("{} rays {got:?}, the port's {} {want:?}", got.len(), want.len())));
                    }
                }
                Err(e) => *rref.entry(e).or_default() += 1,
            }
        }
        println!(
            "{dir}: PostPreTick's rays from this side's parts: {rsame} of {rn} frames; refused {rref:?}; negative control (the last frame's parts): {neg} frames differ"
        );
        all_ok &= rsame == rn && rref.is_empty() && neg > 0;
        if let Some((n, d)) = &rfirst {
            println!("  first diff frame {n}: {}", &d[..d.len().min(600)]);
        }
        // the step on this side's velM, rays and pins
        let first = r.stretches.first().map_or(usize::MAX, |s| s.0);
        let mut vel = r.vel.clone();
        for f in rec
            .frames
            .iter()
            .filter(|f| f.n < first || (f.pad.is_none() && r.refused.is_empty()))
        {
            if let Some(b) = &f.phases[1] {
                vel.entry(f.n).or_insert(b.vel_m);
            }
        }
        let posed = sim::step::Posed {
            rays: &ray_map,
            pins: &r.pin_f44,
        };
        let c = sim::step::run_chain_posed(&rec, &dy, &mats, &mut col, &mut vu0, false, Some(&vel), Some(posed));
        let ticked = c.frames - c.held_same;
        println!(
            "{dir}: the step on this side's velM, rays and pins: ticked {ticked}: f44 {} (+{} pinned by the record, {} pins this side's), onto the node {}, m_alt {}; rays this side's {}; refused {:?} first {:?}; first diffs cnp {:?} pos {:?}",
            c.cnp_same,
            c.foot_pins,
            c.pins_mine,
            c.pos_same,
            c.alt_same,
            c.rays_mine,
            c.refused,
            c.first_refused,
            c.cnp_first_diff,
            c.pos_first_diff
        );
        all_ok &= c.refused.is_empty() && c.cnp_same + c.foot_pins == ticked && c.pos_same == ticked && c.alt_same == ticked;
        // negative control: the weapon's part not filed for BodyAddAnim -- the rifle misses the
        // weapon object's turn
        let m2 = motion_with(&mut files, &rec, false);
        let cx2 = sim::machine::Ctx {
            motion: &m2,
            moves: std::cell::Cell::new(sets.move_blends(set, &m2, csl)),
            types: rec.types.clone(),
            picks: Default::default(),
            draws: Default::default(),
            ..cx
        };
        let n = sim::mrun::run_posed(&rec, &cx2, Some((&mut col, &mut vu0)), Some(rd(0x3F3430)));
        println!(
            "{dir}: negative control (the weapon's part unfiled): stage q {} of {}, first {:?}",
            n.pose_same[0], n.pose_n[0], n.first_pose_diff[0]
        );
        all_ok &= n.pose_same[0] < n.pose_n[0];
    }
    if std::env::var("POSE_ASSERT").as_deref() != Ok("0") {
        assert!(all_ok, "the free run with the pose differs");
    }
}
