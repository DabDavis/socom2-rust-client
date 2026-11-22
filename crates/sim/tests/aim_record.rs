//! Lane S18: the player's aim (`sim::aim`) held to the port's `[sim] A<p|u|w|q>` lines
//! (socom-port lane S18: SetAimPointW, UpdateAimDir, AimWeapon, UpdateAimParams, each with the aim's
//! state before and after) -- staged: each call from the record's state before it, its state after
//! compared whole, bit for bit. AimWeapon and UpdateAimParams read the posed parts: the last frame's
//! `d` pose line (PreTick's WeaponsTick) and this frame's (PrePostTick). (Lane S23 adds s23-weapon-6.)
//! SOCOM_AIM_RECS, default
//! ~/.cache/socom-sim/s8-weapon-1 and s18-weapon-2 (socom-port `PLAT_POSE_TRACE=1
//! tools/sim_record.sh` on test/sim_weapon.pad, test/sim_weapon2.pad).
mod common;
use sim::aim::{Aim, Limits};
use sim::record;

fn bits(a: &Aim) -> Vec<u32> {
    let mut v = vec![a.point_valid as u32, a.have_norm as u32, a.goal_valid as u32, a.prev_have_norm as u32, a.aimpt as u32, a.firept as u32];
    for p in [a.dir, a.goal, a.point, a.reticle, a.norm, a.prev_point, a.prev_reticle, a.prev_norm, a.aimpos, a.firepos] {
        v.extend(p.map(f32::to_bits));
    }
    v
}

/// The parts a pose line leaves, the weapons on the parents the line prints (`^<id>`); a record
/// made before it, by their slots (a weapon in a slot in the right hand -- wrong while
/// ChangeToPistolMode leaves the rifle slotted on the lower spine --, the rifle out of it on the
/// lower spine, the pistol on the right thigh).
fn parts_of(rec: &record::Record, l: &record::PoseLine) -> Option<sim::pose::Parts> {
    let mut p = sim::pose::Parts::from_record(&rec.parts, l)?;
    // (a record that prints the weapons' parents -- `^<id>` -- has them already)
    if l.parts.iter().any(|x| x.parent.is_some()) {
        return Some(p);
    }
    let id = |p: &sim::pose::Parts, n: &str| sim::pose::named(p, n);
    let (rh, sl, rt) = (id(&p, "rhand")?, id(&p, "spinelo")?, id(&p, "rthigh")?);
    for (n, out) in [("rifle", sl), ("pistol", rt)] {
        let i = id(&p, n)?;
        let slotted = p.slots.iter().any(|s| *s == Some(i));
        p.parts[i].as_mut()?.parent = if slotted { rh } else { out } as i32;
    }
    Some(p)
}

#[derive(Default, Debug)]
struct Tally {
    n: [usize; 4],
    same: [usize; 4],
    first: [Option<(usize, String)>; 4],
    refused: std::collections::BTreeMap<&'static str, usize>,
    /// Lane S20: UpdateAimDir and SetAimPointW calls made prone.
    prone: usize,
}

/// `control`: 0 none; 1 the body's quaternion not conjugated (the reticle's direction left in the
/// world's frame); 2 UpdateAimDir keeping the aim point's own x and z (`aim::set_control(1)`); 3
/// AimWeapon's axis +z for +x; 4 (lane S20) the prone aim always attainable; 5 (lane S22) the
/// prone aim's ground the altitude's normal (lane S20's stand-in), not `m_1344`.
fn run(rec: &record::Record, lim: &Limits, vu0: &mut sim::body::Vu0, control: u8) -> Tally {
    let mut t = Tally::default();
    let mut prev_d: Option<&record::PoseLine> = None;
    // (lane S20) the prone aim's camera z and ground normal: the last CheckDIShoot's (its Ac line's
    // matrix row 2, the frame's e line's altitude normal)
    let mut cam: Option<([f32; 3], [f32; 3])> = None;
    for f in &rec.frames {
        let here = f.shoot.iter().find_map(|l| match l {
            record::ShootLine::Enter { mat, .. } => Some([mat[8], mat[9], mat[10]]),
            _ => None,
        });
        // (lane S22: the ground AimAttainable reads is m_1344, the e line's pq group; control 5 the
        // altitude's normal lane S20 took)
        let here = here.zip(f.phases[4].as_ref().and_then(|e| if control == 5 { Some(e.alt_norm) } else { e.pq.as_ref().map(|q| q.m_1344) }));
        for l in &f.aim {
            let k = match l.kind {
                'p' => 0,
                'u' => 1,
                'w' => 2,
                _ => 3,
            };
            let mut a = l.before.aim;
            let mut b = l.before.body();
            if let Some((c, g)) = if l.phase >= 5 { here.or(cam) } else { cam } {
                b.cam_z = Some(c);
                b.ground = Some(g);
            }
            if control == 1 {
                b.quat = [-b.quat[0], -b.quat[1], -b.quat[2], b.quat[3]];
            }
            sim::aim::set_control(match control {
                2 => 1,
                4 => 2,
                _ => 0,
            });
            if b.state == 2 || b.state == 3 && b.base_state == 2 {
                t.prone += (l.kind == 'u' || l.kind == 'p') as usize;
            }
            let lim2 = *lim;
            let out: Result<Option<bool>, &'static str> = match l.kind {
                'p' => a.set_aim_point_w(vu0, &lim2, &b, l.pt, l.norm, l.keep).map(Some),
                'u' => a.update_aim_dir(vu0, &lim2, &b).map(Some),
                'w' => {
                    // PreTick's WeaponsTick: the parts as the last frame left them
                    let Some(parts) = prev_d.and_then(|d| parts_of(rec, d)) else {
                        *t.refused.entry("AimWeapon without the last frame's pose").or_default() += 1;
                        continue;
                    };
                    if control == 3 {
                        let id = sim::pose::named(&parts, if l.item == 2 { "pistol" } else { "rifle" }).unwrap();
                        parts
                            .part_in_space(vu0, id, None)
                            .and_then(|(_, q)| vu0.apply(&sim::body::Quat(q), [0.0, 0.0, 1.0]).ok_or("apply"))
                            .map(|d| {
                                a.dir = d;
                                None
                            })
                    } else {
                        a.aim_weapon(vu0, &parts, l.item as u8).map(|_| None)
                    }
                }
                _ => {
                    // PrePostTick: this frame's parts (the d line: the kit Tick's saves move no pose)
                    let Some(parts) = f.pose('d').and_then(|d| parts_of(rec, d)) else {
                        *t.refused.entry("UpdateAimParams without the frame's pose").or_default() += 1;
                        continue;
                    };
                    // the kit's current item's fire class (after PreTick: the kit's Tick comes later)
                    let Some(item) = f.kit[0].as_ref().and_then(|k| k.items.get(k.selected as usize)).map(|i| gamez::chars::fire_class(i.id as u8)) else {
                        *t.refused.entry("UpdateAimParams without the kit's line").or_default() += 1;
                        continue;
                    };
                    a.update_aim_params(vu0, &parts, item, b.quat, l.aim_node, l.fire_node)
                        .map(|_| None)
                }
            };
            match out {
                Err(e) => *t.refused.entry(e).or_default() += 1,
                Ok(r) => {
                    t.n[k] += 1;
                    let same = bits(&a) == bits(&l.after.aim) && r.is_none_or(|r| r == l.ret);
                    if same {
                        t.same[k] += 1;
                    } else if t.first[k].is_none() {
                        t.first[k] = Some((f.n, format!("aimpos {:?} firepos {:?} (the port's {:?} {:?}); {a:?} -> {r:?}, the port's {:?} -> {}", a.aimpos, a.firepos, l.after.aim.aimpos, l.after.aim.firepos, l.after.aim, l.ret)));
                    }
                }
            }
        }
        if let Some(d) = f.pose('d') {
            prev_d = Some(d);
        }
        if here.is_some() {
            cam = here;
        }
    }
    t
}

#[test]
fn aim_records() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_AIM_RECS").unwrap_or_else(|_| {
        ["s8-weapon-1", "s18-weapon-2", "s20-weapon-4", "s22-weapon-5", "s23-weapon-6"].map(|r| format!("{home}/.cache/socom-sim/{r}")).join(":")
    });
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    common::require_records("aim_record", &recs);
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb"));
    let mut files = gamez::files::Files::new(disc);
    files.mount(game.as_deref()).expect("the package");
    let dy = gamez::chars::read_rdr(&mut files, b"dynamics.rdr").expect("dynamics.rdr");
    let lim = Limits::read(&dy);
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let rec = record::parse(&String::from_utf8_lossy(&log));
        let lines: usize = rec.frames.iter().map(|f| f.aim.len()).sum();
        assert!(lines > 0, "{dir}: no aim lines (a record from before socom-port lane S18)");
        let t = run(&rec, &lim, &mut vu0, 0);
        println!("{dir}: SetAimPointW, UpdateAimDir, AimWeapon, UpdateAimParams: {:?} of {:?}; refused {:?}", t.same, t.n, t.refused);
        for (k, d) in t.first.iter().enumerate() {
            if let Some((n, d)) = d {
                println!("  {}: first diff frame {n}: {}", ["p", "u", "w", "q"][k], &d[..d.len().min(900)]);
            }
        }
        let mut negs = vec![];
        println!("  prone calls (UpdateAimDir, SetAimPointW): {}", t.prone);
        for c in 1..=5u8 {
            let n = run(&rec, &lim, &mut vu0, c);
            println!("  negative control {c}: {:?} of {:?}", n.same, n.n);
            // (4 only where the record has the aim prone; 5 reported, not required: s22-weapon-5's
            // m_1344 and altitude normal differ on 53 of 3,268 e lines, none where a still prone
            // aim's test turns on it)
            // (lane S23: s23-weapon-6's prone stretch -- 1,455 calls, the aim pitched down then left still --
            // keeps every still prone aim attainable: control 4 reported there, not required)
            negs.push(n.same != n.n || c == 4 && (t.prone == 0 || dir.ends_with("s23-weapon-6")) || c == 5);
        }
        sim::aim::set_control(0);
        assert!(t.same == t.n && t.n.iter().all(|&n| n > 0), "{dir}: the aim differs");
        assert!(negs.iter().all(|&b| b), "{dir}: a negative control made no difference: {negs:?}");
    }
}
