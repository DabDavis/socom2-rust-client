//! Lane aibody3: the sensor ray's frame end to end ([`sim::rayframe`]) on sn3-meet6A -- every (AI, target) slot's
//! visibility, awareness, flags and sighting time CARRIED on this side's own outputs from the pair's first `[ai] T`
//! line on (seeded there: the slot's vis/aware/flags as that line prints them, m_unk20 0 -- the constructor's), through
//! each frame's stages in the record's order:
//!
//! - SensorPreTick: the perception ([`sim::sense::perceives`] on the T line's cone, range and the target's neck and
//!   speed: the line's inputs) -- perceived: a ray asked (held: the T line's ray flag); not: the fade, its ray dropped
//!   and OnSetTargetVisible(false, no ray: fresh);
//! - SensorTick, at each `[ai] V` line: the ray's hits OUR world's (`Collide::batch` over the line's tail and tip,
//!   character hits off), func_0060B120's line left ours, func_0060AA20 with OUR slot's visibility and flags, the
//!   line visibility ours (ComputeLineVisibility over the AI maps), blended by the ray's age, then
//!   OnSetTargetVisible(seen, the ray: never fresh);
//!
//! and each slot compared after every OnSetTargetVisible (`Wx`: flags, m_unk20) and at every T line (vis, aware,
//! flags -- less bit 0, CTarget::GetRange's cache of the square root: set by GetRange's callers, cleared by the
//! target list's update, read by nothing else, the range the same either way). FED (each held by its own record test): the ray's age and ends (the pool: dipool_record, eyes_record);
//! the target's speed, light and stance and the fog's visibility (the V line's factors 1, 3, 4 and `fv`:
//! sight_record); OnSetTargetVisible's AI-side inputs (the W line: the AI's alertness, its own target, the clock,
//! the target's rush and weapon -- seen_record) and the aim bit where func_0060A6A0 runs. Negative control: the
//! carried visibility replaced by the line's at every V (the chain's carry then untested) must not be what holds it --
//! instead the blend's age doubled, which must part.
mod common;
use sim::{airand, rayframe, seen, sense, sight, target, vis};
use std::collections::HashMap;

fn after<'a>(t: &'a [&'a str], k: &str) -> Option<&'a [&'a str]> {
    let i = t.iter().position(|x| *x == k)?;
    Some(&t[i + 1..])
}

#[derive(Default, Debug)]
struct Tally {
    t_pairs: [usize; 2],
    ray_flag: [usize; 2],
    wx: [usize; 2],
    v_b: [usize; 2],
    v_r: [usize; 2],
    refused: usize,
    heard: usize,
    reseeded: usize,
    miss: Vec<String>,
}

/// HandleEvent's marks (seal_aievent.cpp: a heard enemy's 0x100 and its 0x400) -- the hearing's reactions, not the
/// ray's (lane sense5: HandleEvent not written): taken where the record's flags gain them outside the frame's calls.
fn heard(t: &mut Tally, sl: &mut rayframe::Slot, rec: u32) {
    let gained = rec & !sl.flags & 0x500;
    if gained != 0 && (sl.flags ^ rec) & !1 & !gained == 0 {
        sl.flags |= gained;
        t.heard += 1;
    }
}

fn note(t: &mut Tally, s: String) {
    if t.miss.len() < 12 {
        t.miss.push(s);
    }
}

#[test]
fn rayframe_records() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_RAYFRAME_RECS").unwrap_or_else(|_| format!("{home}/.cache/socom-sense/sn3-meet6A"));
    common::require_records("rayframe_record", &recs);
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut eng = gamez::world::Engine::new();
    let world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
    let mats = sim::material::Materials::load(&mut files, "m51", world.default_material.as_deref()).expect("materials.rdr");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let maps = sim::aimap::AiMaps::load(&mut files, "m51", &ovl.zsealetc).expect("aimaps.mps");
    let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
    let consts = vis::Consts::new(&ovl.zsealetc).expect("SensorTick's constants");
    let w = vis::weights();
    let mut col = sim::collide::Collide::new(&world, &eng.assets);
    col.materials = Some(&mats);
    let neg = std::env::var("RAYFRAME_NEG").is_ok();
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        let mut t = Tally::default();
        let mut slots: HashMap<(u32, u32), rayframe::Slot> = HashMap::new();
        let mut last_seen: HashMap<(u32, u32), usize> = HashMap::new();
        // the last V line's pair (the W after it is SensorTick's: a ray's call), its answer
        let mut last_v: Option<((u32, u32), Option<rayframe::Answer>)> = None;
        let mut open_w: HashMap<u32, (airand::ReactIn, seen::SeenIn, bool)> = HashMap::new();
        let mut pool = sim::dipool::Pool::default();
        let mut frame = 0usize;
        let mut dt = 0f32;
        let mut first: Option<usize> = None;
        for line in log.lines() {
            if let Some(r) = line.strip_prefix("[sim] F ") {
                let f: Vec<&str> = r.split_whitespace().collect();
                frame = f.first().and_then(|x| x.parse().ok()).unwrap_or(frame);
                dt = f.get(2).and_then(|x| sim::record::hexf(x)).unwrap_or(dt);
                continue;
            }
            let Some(rest) = line.strip_prefix("[ai] ") else { continue };
            let tk: Vec<&str> = rest.split_whitespace().collect();
            let Some(id) = tk.first().and_then(|x| x.parse::<u32>().ok()) else { continue };
            match tk.get(1).copied() {
                Some("T") => {
                    let Some(s) = sense::senses(line).into_iter().next() else { continue };
                    for tg in &s.targets {
                        let key = (id, tg.id);
                        // a pair missing from the AI's last frames (its SensorPreTick not run: asleep) either kept its
                        // CTarget or comes back a new one (out of the list and AddTarget'd again: the constructor's
                        // zeros, m_unk20 0) -- the second seeded again where the record's slot is not ours
                        if last_seen.insert(key, frame).is_some_and(|f| f + 1 < frame)
                            && let Some(sl) = slots.get(&key)
                            && (sl.vis.to_bits() != tg.visibility.to_bits() || sl.flags & !1 != tg.flags & !1)
                        {
                            // a new CTarget (all zero) loses m_unk20; one kept (its slot moved on while the AI printed
                            // no T line) keeps it
                            let kept = sl.unk20;
                            slots.remove(&key);
                            if tg.flags & !1 != 0 || tg.visibility != 0.0 {
                                slots.insert(key, rayframe::Slot { ray: 0, vis: tg.visibility, aware: tg.aware, flags: tg.flags, unk20: kept });
                            }
                            t.reseeded += 1;
                            continue;
                        }
                        let Some(sl) = slots.get_mut(&key) else {
                            slots.insert(key, rayframe::Slot { ray: 0, vis: tg.visibility, aware: tg.aware, flags: tg.flags, unk20: 0.0 });
                            first.get_or_insert(frame);
                            continue;
                        };
                        // the perception held against the record's ray flag (an enemy alive and perceivable); not
                        // perceived: the fade, its ray dropped (OnSetTargetVisible(false) was its W line, above)
                        if tg.team & s.team == 0 && tg.alive {
                            match sense::perceives(&s, tg, false) {
                                Ok(p) => {
                                    if !p {
                                        rayframe::pre_tick(&mut pool, sl, None, id, tg.id, dt);
                                    }
                                    t.ray_flag[1] += 1;
                                    if p == tg.ray {
                                        t.ray_flag[0] += 1;
                                    } else {
                                        note(&mut t, format!("f{frame} {id}->{}: perceived {p}, ray {}", tg.id, tg.ray));
                                    }
                                }
                                Err(e) => {
                                    t.refused += 1;
                                    if t.refused == 1 {
                                        note(&mut t, format!("f{frame} {id}->{}: perception refused: {e}", tg.id));
                                    }
                                }
                            }
                        }
                        t.t_pairs[1] += 1;
                        heard(&mut t, sl, tg.flags);
                        if sl.vis.to_bits() == tg.visibility.to_bits() && sl.aware.to_bits() == tg.aware.to_bits() && sl.flags & !1 == tg.flags & !1 {
                            t.t_pairs[0] += 1;
                        } else {
                            note(&mut t, format!("f{frame} T {id}->{}: vis {} aware {} fl {:x}; ours {} {} {:x}", tg.id, tg.visibility, tg.aware, tg.flags, sl.vis, sl.aware, sl.flags));
                            // carried on: re-seeded so one parting is counted once
                            *sl = rayframe::Slot { ray: 0, vis: tg.visibility, aware: tg.aware, flags: tg.flags, unk20: sl.unk20 };
                        }
                    }
                }
                Some("V") => {
                    let Some(c) = vis::calls(line).into_iter().next() else { continue };
                    let key = (c.viewer, c.target);
                    let Some(sl) = slots.get_mut(&key) else {
                        last_v = None;
                        continue;
                    };
                    let Some((tail, tip, _)) = c.ray.clone() else {
                        last_v = Some((key, None));
                        continue;
                    };
                    // the pool's request as SensorTick finds it (fed: its age and ends), registered with DiIntersect 0
                    let mut slot = 0;
                    pool = sim::dipool::Pool::default();
                    pool.request(&mut slot, tail, tip, c.viewer, c.target, c.target);
                    pool.reqs[slot - 1].state = 4;
                    pool.reqs[slot - 1].index = 0;
                    pool.reqs[slot - 1].age = if neg { c.age * 2.0 } else { c.age };
                    sl.ray = slot;
                    let mut set = vec![sim::collide::Set { word0: 2, tail, tip, buf: sim::dipool::HITS, mask: u32::MAX, ignore: None, hits: vec![] }];
                    col.batch(&mut vu0, &mut set, &[std::ptr::null()]);
                    let hits: Vec<vis::Hit> = set[0]
                        .hits
                        .iter()
                        .map(|h| vis::Hit { pos: h.pos, material: h.material() as i32, node: String::from_utf8_lossy(&h.node).into_owned(), seal: 0, under: false })
                        .collect();
                    let Some((p, _, _)) = c.perc.as_ref() else {
                        // no perception computed on the record's side: its line left was 0
                        last_v = Some((key, None));
                        let _ = rayframe::take(&mut pool, sl, &|_| Some(hits.clone()), &mats, inputs(&c, &maps, 0.0, 0.0, None, 0.0), &w, &consts, false);
                        continue;
                    };
                    let stance = match p.factor[4] {
                        x if x == 0.0 => Some(2),
                        x if x == 0.5 => Some(1),
                        _ => Some(0),
                    };
                    let inp = inputs(&c, &maps, p.factor[1], p.factor[3], stance, sl.flags as f32);
                    let inp = sight::Inputs { flags: sl.flags, ..inp };
                    match rayframe::take(&mut pool, sl, &|_| Some(hits.clone()), &mats, inp, &w, &consts, false) {
                        Ok(Some(Some(a))) => {
                            t.v_b[1] += 1;
                            if a.left.to_bits() == c.b120.to_bits() {
                                t.v_b[0] += 1;
                            }
                            t.v_r[1] += 1;
                            if a.x.to_bits() == c.r.to_bits() {
                                t.v_r[0] += 1;
                            } else {
                                note(&mut t, format!("f{frame} V {}->{}: r {} ours {} (b {} ours {})", c.viewer, c.target, c.r, a.x, c.b120, a.left));
                            }
                            last_v = Some((key, Some(a)));
                        }
                        r => {
                            t.refused += 1;
                            note(&mut t, format!("f{frame} V {}->{}: {r:?}", c.viewer, c.target));
                            last_v = None;
                        }
                    }
                }
                Some("W") if tk.get(2) == Some(&"1") => {
                    let p = (|| {
                        let r = airand::ReactIn {
                            ent: tk.get(3)?.parse().ok()?,
                            visible: *tk.get(4)? == "1",
                            flags: u32::from_str_radix(after(&tk, "fl")?.first()?, 16).ok()?,
                            dist_sq: sim::record::hexf(after(&tk, "ds")?.first()?)?,
                            aware: after(&tk, "aw")?.first()?.parse().ok()?,
                            navy: *after(&tk, "nv")?.first()? == "1",
                            clock: sim::record::hexf(after(&tk, "ck")?.first()?)?,
                            tg: target::Tg::parse(after(&tk, "tg")?)?,
                        };
                        let x = after(&tk, "sx")?;
                        let s = seen::SeenIn {
                            fresh: true,
                            friendly: *x.get(1)? == "1",
                            seal: *x.get(2)? == "1",
                            rushing: *x.get(3)? == "1",
                            weapon_state: x.get(4)?.parse().ok()?,
                            unk20: 0.0,
                            target_delay: sim::record::hexf(x.get(6)?)?,
                            current: r.tg.ent == r.ent,
                            sound64: false,
                            aim_bit: None,
                        };
                        Some((r, s))
                    })();
                    if let Some((r, s)) = p {
                        // SensorTick's call follows its V line for the same pair: a ray's (never fresh)
                        let by_ray = last_v.as_ref().is_some_and(|(k, _)| *k == (id, r.ent));
                        // a seen ray's visibility agrees with the call's (the blend's threshold, m_invisible)
                        if by_ray && let Some((_, Some(a))) = &last_v && a.seen != r.visible {
                            note(&mut t, format!("f{frame} W {id}->{}: visible {} ours {}", r.ent, r.visible, a.seen));
                        }
                        open_w.insert(id, (r, s, by_ray));
                        last_v = None;
                    }
                }
                Some("Wx") => {
                    let Some((r, mut s, by_ray)) = open_w.remove(&id) else { continue };
                    let Some(sl) = slots.get_mut(&(id, r.ent)) else { continue };
                    let (Some(fl), Some(u20)) = (
                        after(&tk, "fl").and_then(|x| u32::from_str_radix(x.first()?, 16).ok()),
                        after(&tk, "u20").and_then(|x| sim::record::hexf(x.first()?)),
                    ) else {
                        continue;
                    };
                    heard(&mut t, sl, r.flags);
                    s.fresh = !by_ray;
                    s.unk20 = sl.unk20;
                    let ri = airand::ReactIn { flags: sl.flags, ..r };
                    if seen::on_visible(&ri, &s, || false).own_update {
                        s.aim_bit = Some(fl & 0x800 != 0);
                    }
                    let o = seen::on_visible(&ri, &s, || false);
                    t.wx[1] += 1;
                    if o.flags & !1 == fl & !1 && o.unk20.to_bits() == u20.to_bits() {
                        t.wx[0] += 1;
                    } else {
                        note(&mut t, format!("f{frame} Wx {id}->{}: fl {fl:x} u20 {u20}; ours {:x} {} (in {:x}, the line's {:x}, by ray {by_ray})", r.ent, o.flags, o.unk20, sl.flags, r.flags));
                    }
                    sl.apply(&o);
                }
                _ => {}
            }
        }
        println!("{dir}: first slot at frame {first:?}, {} slots", slots.len());
        println!("  T lines' slots (vis, aware, flags carried) {}/{}", t.t_pairs[0], t.t_pairs[1]);
        println!("  the perception vs the ray flag {}/{}", t.ray_flag[0], t.ray_flag[1]);
        println!("  SensorTick's answer: line left {}/{}, r {}/{}; OnSetTargetVisible (Wx) {}/{}; refused {}; HandleEvent's marks fed {}; pairs back after a gap {}", t.v_b[0], t.v_b[1], t.v_r[0], t.v_r[1], t.wx[0], t.wx[1], t.refused, t.heard, t.reseeded);
        for m in &t.miss {
            println!("    {m}");
        }
        if neg {
            assert!(t.t_pairs[0] < t.t_pairs[1], "the negative control (the age doubled) holds: the carry is untested");
        } else {
            assert_eq!(t.t_pairs[0], t.t_pairs[1], "the carried slots part");
        }
    }
}

/// func_0060AA20's inputs off the V line where fed (range, the perception's limits, the fog's words and visibility,
/// the viewer's visual_sens; the target's speed, light and stance) and the line visibility computed.
fn inputs(c: &vis::VisCall, maps: &sim::aimap::AiMaps, speed: f32, light: f32, stance: Option<u32>, _f: f32) -> sight::Inputs {
    let line = c.ray.as_ref().and_then(|(a, b, _)| sight::line_visibility(maps, *a, *b, 1).ok()).unwrap_or(0.0);
    let fog = sight::Vision::from_words(&c.fog_words).map_or(0.0, |v| v.fog);
    sight::Inputs {
        left: 0.0,
        range: c.range,
        item190: false,
        max: c.max,
        inv: c.inv,
        speed,
        vis: 0.0,
        stance,
        light,
        line,
        fog,
        fog_vis: c.fog_vis.unwrap_or(0.0),
        flags: c.flags,
        sens: c.sens,
    }
}
