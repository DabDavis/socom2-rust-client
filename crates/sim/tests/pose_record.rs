//! The pose (lane S6, `sim::pose`) held to the port's records made with the pose's lines
//! (socom-port `PLAT_POSE_TRACE=1 tools/sim_record.sh`: `[sim] PN`, `P<q|r|b|d>`). SOCOM_POSE_RECS,
//! default ~/.cache/socom-sim/s8-{walk,turn,stance,move,slope}-1 (lane S8: the newlib rand).
//!
//! Staged: each stage from the record's state before it -- the pose of the top blend (`q`, from the
//! last frame's `d` and this frame's top blend, `kb`), Tick_0 after it (`r` from `q`), the smoothing
//! (`b` from `r`), PrePostTick's save and orient (`d` from `b`).
mod common;
use sim::pose::{self, Blender, Parts};
use sim::record;

pub fn motion_for(files: &mut gamez::files::Files, rec: &record::Record) -> gamez::motion::Motion {
    motion_with(files, rec, true)
}

/// `weapons` false: the negative control -- the weapon's and pistol's parts not filed for BodyAddAnim.
pub fn motion_with(files: &mut gamez::files::Files, rec: &record::Record, weapons: bool) -> gamez::motion::Motion {
    let mut motion = gamez::motion::Motion::load(files, "m51").expect("the motion archives");
    // the body's parts as the record names them, the ids handed out as Seal::make does
    let mut ids = gamez::chars::BodyIds::default();
    let mut named: Vec<(i32, Vec<u8>)> = vec![];
    for (id, _, name) in &rec.parts {
        let got = ids.part(name.as_bytes());
        assert_eq!(got, *id, "the part {name}'s id");
        named.push((*id, name.as_bytes().to_vec()));
    }
    // AddWeapon's rifle and pistol, NewBodyPart's launcher (not filed) and the weapon's part: each
    // part filed with its node made under its name
    for n in [&b"rifle"[..], b"pistol", b"launcher", b"weapon"] {
        let id = ids.part(n);
        if weapons && n != b"launcher" && !named.iter().any(|(i, _)| *i == id) {
            named.push((id, n.to_vec()));
        }
    }
    motion.add_body_named(&named, &mut ids);
    motion
}

#[test]
fn pose_records() {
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
    common::require_records("pose_record", &recs);
    for dir in recs.split(':') {
        let Ok(log) = std::fs::read(format!("{dir}/run.log")) else {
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
        let mut n = [0usize; 4];
        let mut same = [0usize; 4];
        let mut first: [Option<(usize, String)>; 4] = Default::default();
        let mut refused = std::collections::BTreeMap::<&str, usize>::new();
        let mut prev_d: Option<&record::PoseLine> = None;
        for f in &rec.frames {
            let (Some(q), Some(kb), Some(b)) = (f.pose('q'), &f.machine[1], &f.phases[1]) else {
                if let Some(d) = f.pose('d') {
                    prev_d = Some(d);
                }
                continue;
            };
            // (lane S16: a frame whose lines list other parts than the PN line's -- the pistol in
            // hand slotted, the rifle out of its slot -- is not staged: the record lacks the pistol's
            // name and the unslotted rifle's pose)
            let listed = |l: &record::PoseLine| {
                l.parts.len() == rec.parts.len() && rec.parts.iter().all(|(id, _, _)| l.parts.iter().any(|p| p.id == *id))
            };
            if !['q', 'r', 'b', 'd'].iter().all(|&k| f.pose(k).is_none_or(listed)) || prev_d.is_some_and(|d| !listed(d)) {
                *refused.entry("the frame's parts other than the PN line's (the pistol slotted)").or_default() += 1;
                prev_d = f.pose('d');
                continue;
            }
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
                let cx = pose::Ctx {
                    motion: &motion,
                    interpolate: q.interpolate,
                    item: kb.item as u8,
                    changing: false,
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
                };
                match pose::after_pose(&mut parts, &a) {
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
                if !(pd.interp1 > 0.0) {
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
                    prone: dd.st == 2,
                    norm: dd.alt_norm,
                    quat: dd.quat,
                };
                match pose::tilt(&mut parts, &mut vu0, &t, up) {
                    Ok(()) => note(3, parts.diff(pd)),
                    Err(e) => *refused.entry(e).or_default() += 1,
                }
            }
            if let Some(d) = f.pose('d') {
                prev_d = Some(d);
            }
        }
        println!("{dir}: stages q r b d: {same:?} of {n:?}; refused {refused:?}");
        for (k, fd) in first.iter().enumerate() {
            if let Some((fr, d)) = fd {
                println!("  stage {}: first diff frame {fr}: {d}", ["q", "r", "b", "d"][k]);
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
        let Ok(log) = std::fs::read(format!("{dir}/run.log")) else {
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
            set,
            moves: sets.move_blends(set, &motion, csl),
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
            moves: sets.move_blends(set, &m2, csl),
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
