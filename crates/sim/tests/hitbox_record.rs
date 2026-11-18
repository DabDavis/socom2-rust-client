//! Lane S30: the head ray's far end and the SEALs' hit-boxes (`sim::aipose`'s pose, `sim::collide`'s
//! characters) held to the port's record with the teammates' pose lines (socom-port lane S30:
//! `SIM=2 PLAT_POSE_TRACE=2 PLAT_POSE_IDS=3,4,5 PLAT_RAND_TRACE=1 PLAT_DI_TRACE=1 tools/sim_record.sh
//! ~/.cache/socom-sim/s30-weapon-8 test/sim_weapon8.pad`; SOCOM_HITBOX_REC overrides).
//!
//! - The head ray (HandleDamageExplosive's delayed ray, buffer 64, the SEAL's node ignored): its far end
//!   `PartInSpace(m_head)` turned by `m_quat` plus `m_posW`, computed on this side's pose (the teammates':
//!   `aipose::run` free; the player's: the record's pose lines -- its own pose is `mrun`'s) at the end of
//!   the frame before the ray's walk, against the line's tip.
//! - The characters' polygons: every SEAL made (`gamez::chars::Cast::make`, character.rdr's type the PN
//!   line names), posed (each bone's node as OrientParts left it, the rifle's model in the hand) and put
//!   in the grid; every batch ray of the record that may hit characters walked with them, its hits held to
//!   the line's -- the SEALs' bones and held weapons included.
//!
//! Negative controls: the head at the node's place (its far end the SEAL's place), the bones' box DIs
//! dropped (the characters' hits only), the bones' nodes unposed (the record's first pose throughout).
mod common;
use sim::aipose::{self, Mode};
use sim::collide::{self, DiLine};
use sim::record;
use std::collections::HashMap;

type P = [f32; 3];

fn bits(p: P) -> [u32; 3] {
    p.map(f32::to_bits)
}

struct Fr {
    n: usize,
    di: Vec<DiLine>,
    /// each [di] line's asking SEAL (`s <id>`, -1 outside every SEAL's phase)
    di_s: Vec<i64>,
    /// each [di] line came after the player's `e` line (the frame's entity ticks done)
    di_late: Vec<bool>,
    late: bool,
    /// the SEALs at the frame's end: id -> (place, quaternion)
    seals: HashMap<u32, (P, [f32; 4])>,
    /// Xg: (id, the blast's point)
    xg: Vec<(u32, P)>,
    /// (the asking SEAL's id, the node its set ignores)
    own: Vec<(u32, Vec<u8>)>,
}

fn frames(log: &str) -> Vec<Fr> {
    let mut v: Vec<Fr> = vec![];
    for line in log.lines() {
        if let Some(r) = line.strip_prefix("[sim] F ") {
            let n = r.split(' ').next().and_then(|x| x.parse().ok()).unwrap_or(0);
            v.push(Fr { n, di: vec![], di_s: vec![], di_late: vec![], late: false, seals: HashMap::new(), xg: vec![], own: vec![] });
        } else if let Some(f) = v.last_mut() {
            if line.starts_with("[di] ") {
                if let Some(d) = collide::parse_di(line, false) {
                    // (the SEAL whose phase asked: its own probes ignore its own node)
                    if let (Some(n), Some(sid)) = (&d.set.ignore, line.rsplit(' ').next().and_then(|x| x.parse::<u32>().ok())) {
                        f.own.push((sid, n.clone()));
                    }
                    f.di.push(d);
                    f.di_late.push(f.late);
                    f.di_s.push(line.rsplit(' ').next().and_then(|x| x.parse::<i64>().ok()).unwrap_or(-1));
                }
            } else if line.starts_with("[sim] e ") {
                f.late = true;
            } else if let Some(r) = line.strip_prefix("[sim] S ") {
                let t: Vec<&str> = r.split(' ').collect();
                let h = |k: usize| record::hexf(t[k]).unwrap();
                if let (Ok(id), Some(p)) = (t[0].parse::<u32>(), t.iter().position(|x| *x == "pos")) {
                    let q = t.iter().position(|x| *x == "quat").unwrap();
                    f.seals.insert(id, ([h(p + 1), h(p + 2), h(p + 3)], [h(q + 1), h(q + 2), h(q + 3), h(q + 4)]));
                }
            } else if let Some(r) = line.strip_prefix("[sim] Xg ") {
                let t: Vec<&str> = r.split(' ').collect();
                let k = t.iter().position(|x| *x == "from").unwrap();
                if t[k + 1] != "-" {
                    let h = |k: usize| record::hexf(t[k]).unwrap();
                    f.xg.push((t[0].parse().unwrap(), [h(k + 1), h(k + 2), h(k + 3)]));
                }
            }
        }
    }
    v
}

/// The weapon a SEAL's record shows it holding: the first pose line's kit item (`wi`), none for -1.
fn held_of(rec: &record::Record) -> Option<u8> {
    rec.frames
        .iter()
        .flat_map(|f| f.pose.iter())
        .find_map(|(_, l)| l.ax.as_ref().and_then(|a| a.vel).map(|v| v.2))
        .and_then(|w| u8::try_from(w).ok())
}

#[test]
fn hitbox_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = std::env::var("SOCOM_HITBOX_REC").unwrap_or_else(|_| format!("{home}/.cache/socom-sim/s30-weapon-8"));
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    common::require_records("hitbox_record", &dir);
    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with("/m51.zdb"))
        .expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let log = std::fs::read(format!("{dir}/run.log")).expect("run.log");
    let log = String::from_utf8_lossy(&log);
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
    let tables = sim::pose::LookTables::from_overlay(&ovl.zsealetc, &mut vu0).expect("the look tables");
    let builtin = gamez::animset::builtin_names(&|a, n| ovl.zsealetc.at(a, n).map(|b| b.to_vec())).expect("names");
    let frs = frames(&log);
    // the SEALs' node names: the head ray's ignored node at an Xg line is the SEAL's own
    let mut names: HashMap<u32, Vec<u8>> = HashMap::new();
    for f in &frs {
        for (id, from) in &f.xg {
            for d in &f.di {
                if d.kind == b'B' && d.set.buf == 64 && bits(d.set.tail) == bits(*from)
                    && let Some(n) = &d.set.ignore
                {
                    names.entry(*id).or_insert_with(|| n.clone());
                }
            }
        }
    }
    // (and from the SEALs' own probes, for a record's stretch before any blast)
    for f in &frs {
        for (id, n) in &f.own {
            names.entry(*id).or_insert_with(|| n.clone());
        }
    }
    println!("{dir}: the SEALs' names {:?}", names.iter().map(|(k, v)| (*k, String::from_utf8_lossy(v).into_owned())).collect::<Vec<_>>());
    // each SEAL's parts at each frame's end: the teammates' this side's pose, the player's the record's
    let player = record::parse(&log);
    let mut ends: HashMap<u32, std::collections::BTreeMap<usize, sim::pose::Parts>> = HashMap::new();
    let pmotion = common::motion_for(&mut files, &player);
    {
        let m = ends.entry(2).or_default();
        for f in &player.frames {
            if let Some(d) = f.pose('d') {
                m.insert(f.n, sim::pose::Parts::from_record(&player.parts, d).unwrap());
            }
        }
    }
    let _ = pmotion;
    let mut types: HashMap<u32, String> = HashMap::new();
    // the weapon each SEAL holds (the pose lines' `wi`: the kit's current item -- lane S30's second trace)
    let mut held_ids: HashMap<u32, u8> = HashMap::new();
    types.insert(2, player.char_type.as_ref().expect("the player's type").0.clone());
    if let Some(w) = held_of(&player) {
        held_ids.insert(2, w);
    }
    for id in [3u32, 4, 5] {
        let rec = record::seal_pose_record(&log, id);
        if rec.parts.is_empty() {
            continue;
        }
        if let Some((t, _)) = &rec.char_type {
            types.insert(id, t.clone());
        }
        if let Some(w) = held_of(&rec) {
            held_ids.insert(id, w);
        }
        let motion = common::motion_for(&mut files, &rec);
        let sets = gamez::animset::AnimSets::load(&mut files, &builtin, &motion).expect("animset.rdr");
        let r = aipose::run(&rec, &aipose::Inputs { motion: &motion, tables: &tables, prone: aipose::prone_script(&sets, &motion) }, &mut vu0, Mode::Free);
        println!("{dir} SEAL {id}: the pose free, stages {:?} of {:?}", r.same, r.n);
        if std::env::var("HITBOX_PARTIAL").is_err() {
            assert!(r.same == r.n && r.refused.is_empty(), "SEAL {id}: the pose");
        }
        ends.insert(id, r.parts_d);
    }
    // the head rays
    let mut n = 0;
    let mut same = 0;
    let mut ctl_same = 0;
    for (fi, f) in frs.iter().enumerate() {
        for d in &f.di {
            if d.kind != b'B' || d.set.buf != 64 {
                continue;
            }
            let Some(id) = names.iter().find(|(_, v)| Some(*v) == d.set.ignore.as_ref()).map(|(k, _)| *k) else { continue };
            // (a head ray: its SEAL's Xg this frame from the ray's tail -- the SEALs' own reaction rays are
            // buffer 64 too)
            if !f.xg.iter().any(|(i, from)| *i == id && bits(*from) == bits(d.set.tail)) {
                continue;
            }
            // the frame before the walk: its end's parts, place and quaternion
            let Some(prev) = fi.checked_sub(1).map(|i| &frs[i]) else { continue };
            let Some(parts) = ends.get(&id).and_then(|m| m.get(&prev.n)) else {
                println!("  frame {}: SEAL {id}'s head ray -- no pose at {}", f.n, prev.n);
                continue;
            };
            let Some(&(pos, quat)) = prev.seals.get(&id) else { continue };
            n += 1;
            let h = aipose::head_w(parts, &mut vu0, quat, pos).unwrap();
            if bits(h) == bits(d.set.tip) {
                same += 1;
            } else {
                println!("  frame {} SEAL {id}: head {h:?}, the ray's tip {:?}", f.n, d.set.tip);
            }
            if bits(pos) == bits(d.set.tip) {
                ctl_same += 1;
            }
        }
    }
    println!("{dir}: the head rays' far ends {same} of {n}; negative control (the SEAL's place): {ctl_same} of {n}");
    if std::env::var("HITBOX_PARTIAL").is_err() {
        assert!(n > 0 && same == n, "the head rays' far ends");
        assert!(ctl_same < n, "the negative control made no difference");
    }

    // ---- the hit-boxes ----
    // the SEALs made: each UiCharType<i+1> a copy of its vehicles.rdr entry's character (DEPLOY's custom
    // types: the mission's UiVehicles), its weapons the base type's
    let rdr = gamez::chars::read_rdr(&mut files, b"character.rdr").expect("character.rdr");
    let mut cast = gamez::chars::Cast::open(&rdr);
    let zw = files
        .disc_file("run/zweapon.zar")
        .and_then(|f| gamez::zar::Zar::open(&f, 0, 1))
        .and_then(|z| z.root.find(b"zweapon.rdr").and_then(|k| z.fetch(k)).and_then(gamez::rdr::create))
        .map(|r| ui::equip::Weapons::read(&r))
        .expect("zweapon.rdr");
    cast.weapons = zw.list.iter().map(|x| (x.name.clone(), x.id, x.model.clone())).collect();
    let z = files.open("run/sp/m51/readerm.zar").and_then(|f| gamez::zar::Zar::open(&f, 0, 1)).expect("readerm.zar");
    let read = |n: &[u8]| z.root.find(n).and_then(|k| z.fetch(k)).and_then(gamez::rdr::create);
    let (mission, vehicles) = (read(b"mission.rdr").expect("mission.rdr"), read(b"vehicles.rdr").expect("vehicles.rdr"));
    let mut by_entry: Vec<(Vec<u8>, Vec<u8>)> = vec![];
    for e in vehicles.item(0).expect("vehicles").items() {
        let Some(name) = gamez::rdr::find_string(e, b"name").flatten() else { continue };
        let ch = gamez::rdr::find_string(e, b"character").flatten().unwrap_or(b"");
        by_entry.push((name.to_vec(), ch.to_vec()));
    }
    let ui = gamez::rdr::findtag(&mission, b"UiVehicles").and_then(|f| f.value()).expect("UiVehicles");
    for i in 0..ui.count().min(32) {
        let Some(want) = ui.item(i).and_then(|it| gamez::rdr::find_string(it, b"Name").flatten()) else { continue };
        let Some(e) = by_entry.iter().find(|(n, _)| n.eq_ignore_ascii_case(want)) else { continue };
        let base = cast.chars.find(&e.1).expect("the base type");
        let mut weapons = cast.chars.types[base].weapons.clone();
        // (the custom type's weapons are DEPLOY's loadout: the held one first, as the record names it)
        let tname = format!("UiCharType{}", i + 1);
        if let Some((sid, _)) = types.iter().find(|(_, t)| **t == tname)
            && let Some(w) = held_ids.get(sid).and_then(|&w| zw.get(w))
        {
            weapons.insert(0, (w.name.clone(), None, 0, 0));
        }
        cast.chars.create_custom(format!("UiCharType{}", i + 1).as_bytes(), &e.1, weapons);
    }
    let mut eng = gamez::world::Engine::new();
    let world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
    let mats = sim::material::Materials::load(&mut files, "m51", world.default_material.as_deref()).expect("materials");
    let pname: Vec<u8> = ovl.ftscore.at(0x3FD328, 32).expect("OVL1").iter().take_while(|&&b| b != 0).copied().collect();
    let person = mats.resolve(&pname);
    // the SEALs in the cells' lists: the last moved first (the later entity)
    let order = [5u32, 4, 3, 2];
    let mut seals: HashMap<u32, gamez::chars::Seal> = HashMap::new();
    for id in [2u32, 3, 4, 5] {
        let ty = cast.chars.find(types[&id].as_bytes()).expect("the SEAL's type");
        let name = names.get(&id).cloned().unwrap_or_default();
        let ctl = if id == 2 { gamez::chars::Control::Player } else { gamez::chars::Control::Ai };
        let s = cast.make(&mut eng.assets, &world, ty, &name, ctl, &gamez::chars::IDENTITY).expect("the SEAL made");
        seals.insert(id, s);
    }
    let mut col = collide::Collide::new(&world, &eng.assets);
    col.materials = Some(&mats);
    // (a box DI's flags word above its type, count and material is never written -- SetDIBBox's `new CDIBBox`
    // leaves the allocator's bits there, 0x44000000 on the port's heap: masked for a box -- ptcount 0)
    let key = |h: &collide::Hit| {
        let box_di = h.flags & 3 == 3 && (h.flags >> 2) & 0xFF == 0;
        (bits(h.pos), bits(h.norm), if box_di { h.flags & 0x0003_FFFF } else { h.flags }, h.node.clone())
    };
    let first_pose: HashMap<u32, sim::pose::Parts> =
        order.iter().filter_map(|id| Some((*id, ends.get(id)?.values().next()?.clone()))).collect();
    // variant 0 the model; the negative controls: 1 the asking SEAL's own node left in its own probes, 2 the
    // bones' box DIs dropped, 3 the bones unposed (each SEAL's first pose throughout), 4 the satchel hidden
    let mut results = vec![];
    for variant in 0..5u8 {
        let (mut rays, mut rays_with, mut same_rays, mut char_hits) = (0, 0, 0, 0);
        let mut first: Option<(usize, String)> = None;
        let verbose = std::env::var("HITBOX_DEBUG").ok().and_then(|v| v.parse::<u8>().ok()) == Some(variant);
        for (fi, f) in frs.iter().enumerate() {
            let Some(prev) = fi.checked_sub(1).map(|i| &frs[i]) else { continue };
            // the characters as a frame's end left them (its parts after the d stage, its S lines): a ray before
            // the frame's entity ticks the last frame's, one after them this frame's
            let build = |at: &Fr, first: &mut Option<(usize, String)>| -> Option<Vec<gamez::node::Node>> {
                let mut nodes = vec![];
                for id in order {
                    let parts = if variant == 3 { first_pose.get(&id) } else { ends.get(&id).and_then(|m| m.get(&at.n)) };
                    let (Some(parts), Some(&(pos, quat))) = (parts, at.seals.get(&id)) else {
                        return None;
                    };
                    match aipose::char_node(&seals[&id], parts, quat, pos, person, Some(b"rifle"), if variant == 4 { &[] } else { &[b"Satchel"] }) {
                        Ok(mut n) => {
                            if variant == 2 {
                                n.walk_mut(&mut |x| x.dis.retain(|d| !d.points.is_empty()));
                            }
                            nodes.push(n)
                        }
                        Err(e) => {
                            first.get_or_insert((f.n, format!("SEAL {id}: {e}")));
                            return None;
                        }
                    }
                }
                Some(nodes)
            };
            let (Some(early), Some(late)) = (build(prev, &mut first), build(f, &mut first)) else { continue };
            for pass in 0..2 {
                col.set_chars(if pass == 0 { early.clone() } else { late.clone() });
                for (di_k, d) in f.di.iter().enumerate() {
                    if !(d.set.ray_chars() || d.set.alt_chars()) || d.set.ty() == 4 || f.di_late[di_k] != (pass == 1) {
                        continue;
                    }
                    // the asking SEAL's own node is not met by its own probes (observed: every probe a SEAL's
                    // phase asks -- `s <id>` -- passes its own body)
                    let asker = f.di_s[di_k];
                    let saved_chars = if variant != 1 && asker >= 0 {
                        let all = col.chars.clone();
                        let own = names.get(&(asker as u32)).cloned();
                        col.chars.retain(|c| Some(&c.node.name) != own.as_ref());
                        Some(all)
                    } else {
                        None
                    };
                    let ig = d
                        .set
                        .ignore
                        .as_ref()
                        .and_then(|n| col.chars.iter().find(|c| &c.node.name == n))
                        .map_or(std::ptr::null(), |c| &c.node as *const gamez::node::Node);
                    let run = |col: &mut collide::Collide, vu0: &mut sim::body::Vu0| {
                        let mut sets = [d.set.clone()];
                        match d.kind {
                            b'B' => col.batch(vu0, &mut sets, &[ig]),
                            b'I' => col.intersect(vu0, &mut sets[0], ig),
                            _ => col.altitude(vu0, &mut sets[0], ig),
                        }
                        sets[0].hits.iter().map(key).collect::<Vec<_>>()
                    };
                    col.camera_flag = d.cam == Some(true);
                    let chars = std::mem::take(&mut col.chars);
                    let world_only = run(&mut col, &mut vu0);
                    col.chars = chars;
                    let with = run(&mut col, &mut vu0);
                    if let Some(all) = saved_chars {
                        col.chars = all;
                    }
                    let mut ours: Vec<_> = with.iter().filter(|k| !world_only.contains(k)).cloned().collect();
                    let mut theirs: Vec<_> = d.hits.iter().map(key).filter(|k| !world_only.contains(k)).collect();
                    rays += 1;
                    if theirs.is_empty() && ours.is_empty() {
                        same_rays += 1;
                        continue;
                    }
                    rays_with += 1;
                    char_hits += theirs.len();
                    ours.sort();
                    theirs.sort();
                    if ours == theirs {
                        same_rays += 1;
                    } else {
                        if verbose {
                            let show = |v: &Vec<([u32; 3], [u32; 3], u32, Vec<u8>)>| {
                                v.iter().map(|k| (k.0.map(f32::from_bits), k.1.map(f32::from_bits), format!("{:x}", k.2), String::from_utf8_lossy(&k.3).into_owned())).collect::<Vec<_>>()
                            };
                            println!("  frame {} {} ray (ignore {:?}): ours {:?} the port's {:?}", f.n, d.kind as char, d.set.ignore.as_ref().map(|n| String::from_utf8_lossy(n).into_owned()), show(&ours), show(&theirs));
                        }
                        first.get_or_insert((f.n, format!("a {} ray's character hits", d.kind as char)));
                    }
                }
            }
        }
        println!(
            "{dir}{}: the character rays {same_rays} of {rays} agree ({rays_with} with character hits, {char_hits} hits); first {first:?}",
            ["", " (negative control: the asker's own body met)", " (negative control: the bones' box DIs dropped)", " (negative control: the bones unposed)", " (negative control: the satchel hidden)"][variant as usize]
        );
        results.push((rays, same_rays, rays_with));
    }
    if std::env::var("HITBOX_PARTIAL").is_err() {
        let (n, same, with) = results[0];
        assert!(with > 0 && same == n, "the characters' hits");
        for (k, r) in results.iter().enumerate().skip(1) {
            assert!(r.1 < r.0, "negative control {k} made no difference");
        }
    }
}
