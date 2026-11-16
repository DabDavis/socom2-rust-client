//! The characters against the oracle's ops 25 and 26, a fresh oracle per map (op 14 does not
//! unload a world a SEAL was made in): character.rdr's types, and every type whose model the
//! map's world holds made as a mission makes it and posed. `CHARS_MAPS` ("all", or "m51,mp1",
//! the default). SKIPs without the oracle or the disc.

use gamez::chars::{BodyIds, Characters};
use gamez::files::Files;

fn maps(f: &Files) -> Vec<String> {
    let mut all: Vec<String> = f
        .disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .filter(|p| p.ends_with(".zdb") && !p.ends_with("apache00.zdb"))
        .collect();
    all.sort();
    let want = std::env::var("CHARS_MAPS").unwrap_or_else(|_| "m51,mp1".into());
    if want == "all" {
        return all;
    }
    let names: Vec<&str> = want.split(',').collect();
    all.into_iter()
        .filter(|p| names.iter().any(|n| p.rsplit('/').next().unwrap().trim_end_matches(".zdb") == *n))
        .collect()
}

#[test]
fn every_character_type() {
    let Some(disc) = oracle::disc() else { return };
    let mut f = Files::new(disc);
    let Some(rdr) = gamez::chars::read_rdr(&mut f, b"character.rdr") else {
        panic!("no character.rdr")
    };
    let mut ids = BodyIds::default();
    let chars = Characters::open(&rdr, &mut ids);
    let mut e = gamez::world::Engine::new();
    let (mut nmaps, mut ntypes, mut nheld) = (0, 0, 0);
    for game in maps(&f) {
        let Some(mut o) = oracle::Oracle::open() else { return };
        let db = game.rsplit('/').next().unwrap().trim_end_matches(".zdb").to_string();
        f.mount(Some(&game)).unwrap();
        o.package(&game);
        o.mission_zar(&db);
        assert!(o.world(&db).unwrap().0, "{db}: the oracle's world");
        let w = e.load_world(&mut f, &db).unwrap().unwrap();
        assert!(w.loaded);
        let theirs = o.character_types().expect("op 25's types");
        assert_eq!(theirs.len(), chars.types.len(), "{db}: the type count");
        for (t, m) in theirs.iter().zip(&chars.types) {
            assert_eq!(t.name.as_deref(), Some(m.name.as_slice()), "{db}: a type's name");
            assert_eq!(t.model, m.model_name, "{db}:{}: model", String::from_utf8_lossy(&m.name));
            assert_eq!(
                t.texture,
                m.texture_asset,
                "{db}:{}: texture asset",
                String::from_utf8_lossy(&m.name)
            );
            let held = m.model_name.as_deref().is_some_and(|n| e.assets.find_model(n).is_some());
            assert_eq!(t.held, held, "{db}:{}: held", String::from_utf8_lossy(&m.name));
            nheld += held as usize;
        }
        ntypes += theirs.len();
        nmaps += 1;
    }
    eprintln!("character types: {nmaps} maps, {ntypes} types, {nheld} held by their worlds -- equal");
}

fn params_diff(a: &[u8], b: &[u8], unset: u32) -> Option<String> {
    let mut b = b.to_vec();
    // bit 29 (m_mtx_is_identity) of a node the game makes: as the allocator left it
    if unset != 0 {
        let f = u32::from_le_bytes(a[0x5C..0x60].try_into().unwrap()) & unset;
        let g = u32::from_le_bytes(b[0x5C..0x60].try_into().unwrap()) & !unset | f;
        b[0x5C..0x60].copy_from_slice(&g.to_le_bytes());
    }
    let d: Vec<usize> = (0..0x60).filter(|&i| a[i] != b[i]).collect();
    if d.is_empty() {
        return None;
    }
    let w = |p: &[u8], i: usize| u32::from_le_bytes(p[i & !3..(i & !3) + 4].try_into().unwrap());
    Some(format!(
        "params bytes {:?} (word {:#x}: theirs {:#x} mine {:#x})",
        d,
        d[0] & !3,
        w(a, d[0]),
        w(&b, d[0])
    ))
}

fn cnode_diff(t: &oracle::OracleCNode, m: &gamez::node::Node, mesh: Option<&gamez::chars::MeshLods>, path: &str, out: &mut Vec<String>) {
    let here = format!("{path}/{}", String::from_utf8_lossy(&m.name));
    if t.name.as_deref() != Some(m.name.as_slice()) {
        out.push(format!(
            "{here}: name {:?}",
            t.name.as_ref().map(|n| String::from_utf8_lossy(n).to_string())
        ));
        return;
    }
    if let Some(d) = params_diff(&t.params, &m.params, m.unset) {
        out.push(format!("{here}: {d}"));
    }
    if t.region != m.region_mask || t.model != m.model || t.vid != m.vid as i32 {
        out.push(format!(
            "{here}: region/model/vid {} {:?} {} vs {} {:?} {}",
            t.region, t.model, t.vid, m.region_mask, m.model, m.vid
        ));
    }
    let mv: Vec<oracle::OracleCVisual> = m
        .visuals
        .iter()
        .map(|v| {
            let v = v.borrow();
            (v.ty as i32, v.flags, (v.ty == 2).then(|| (v.matrix_id.unwrap_or(0xABCD) as i32, 1)))
        })
        .collect();
    if t.visuals != mv {
        out.push(format!("{here}: visuals {:?} vs {:?}", t.visuals, mv));
    }
    match (&t.mesh, m.is_mesh()) {
        (Some(tm), true) => {
            let mm = mesh.expect("the mesh's levels");
            // a resolved texture select (type 5) carries the texture's host pointer: by its kind
            let tl: Vec<(f32, Option<Vec<u8>>)> = tm
                .lods
                .iter()
                .zip(mm.lods.iter().map(Some).chain(std::iter::repeat(None)))
                .map(|((d, h), m)| {
                    let mut h = h.clone();
                    if let (Some(h), Some((_, g))) = (h.as_mut(), m) {
                        for q in 1..h.len().min(g.len()) / 16 {
                            if h[16 * q + 2] == 5 && g[16 * q + 2] == 5 {
                                h[16 * q..16 * q + 16].copy_from_slice(&g[16 * q..16 * q + 16]);
                            }
                        }
                    }
                    (*d, h)
                })
                .collect();
            let theirs: Vec<(f32, Option<&[u8]>)> = tl.iter().map(|(d, h)| (*d, h.as_deref())).collect();
            let mine: Vec<(f32, Option<&[u8]>)> = mm.lods.iter().map(|(d, h)| (*d, Some(h.as_slice()))).collect();
            for (a, b) in theirs.iter().zip(&mine) {
                if let (Some(x), Some(y)) = (a.1, b.1)
                    && let Some(i) = (0..x.len().min(y.len())).find(|&i| x[i] != y[i])
                {
                    {
                        out.push(format!(
                            "{here}: head byte {i} of {}/{}: {:02x?} vs {:02x?}",
                            x.len(),
                            y.len(),
                            &x[i & !15..(i & !15) + 16],
                            &y[i & !15..(i & !15) + 16]
                        ));
                    }
                }
            }
            if theirs != mine {
                out.push(format!(
                    "{here}: mesh levels {:?} vs {:?}",
                    theirs.iter().map(|l| l.0).collect::<Vec<_>>(),
                    mine.iter().map(|l| l.0).collect::<Vec<_>>()
                ));
            }
            if (tm.palette, tm.matrices) != (mm.palette, mm.matrices) {
                out.push(format!(
                    "{here}: palette {} {} vs {} {}",
                    tm.palette, tm.matrices, mm.palette, mm.matrices
                ));
            }
        }
        (None, false) => {}
        _ => out.push(format!("{here}: a mesh on one side")),
    }
    if t.children.len() != m.children.len() {
        out.push(format!(
            "{here}: children {:?} vs {:?}",
            t.children
                .iter()
                .map(|c| String::from_utf8_lossy(c.name.as_deref().unwrap_or(b"")).to_string())
                .collect::<Vec<_>>(),
            m.children
                .iter()
                .map(|c| String::from_utf8_lossy(&c.name).to_string())
                .collect::<Vec<_>>()
        ));
        return;
    }
    for (a, b) in t.children.iter().zip(&m.children) {
        cnode_diff(a, b, None, &here, out);
    }
}

fn node_name(tree: &gamez::node::Node, p: &gamez::chars::Part) -> Option<Vec<u8>> {
    let mut n = tree;
    for &i in p.node.as_ref()? {
        n = &n.children[i];
    }
    Some(n.name.clone())
}

fn part_diff(t: &oracle::OraclePart, m: &gamez::chars::Part, tree: &gamez::node::Node) -> bool {
    let name = node_name(tree, m).or_else(|| m.name.clone());
    t.id == m.id && t.node == name && t.parent == m.parent && t.live == m.live
}

#[test]
fn every_character() {
    let Some(disc) = oracle::disc() else { return };
    let mut f = Files::new(disc);
    let rdr = gamez::chars::read_rdr(&mut f, b"character.rdr").expect("character.rdr");
    let (mut nmaps, mut nseals, mut nnodes, mut bad) = (0, 0, 0, 0);
    let (mut nanims, mut nparts, mut nmat, mut nunknown, mut npal, mut npal_unknown, mut nmoved) = (0, 0, 0, 0, 0, 0, 0);
    let mut first_pal: Vec<[f32; 16]> = vec![];
    let mut ngrid = 0;
    let builtin = builtin();
    for game in maps(&f) {
        let Some(mut o) = oracle::Oracle::open() else { return };
        let mut e = gamez::world::Engine::new();
        let mut cast = gamez::chars::Cast::open(&rdr);
        let db = game.rsplit('/').next().unwrap().trim_end_matches(".zdb").to_string();
        f.mount(Some(&game)).unwrap();
        o.package(&game);
        o.mission_zar(&db);
        assert!(o.world(&db).unwrap().0);
        let mut w = e.load_world(&mut f, &db).unwrap().unwrap();
        cast.motion = gamez::motion::Motion::load(&mut f, &db);
        cast.animsets = gamez::animset::AnimSets::load(&mut f, &builtin, cast.motion.as_ref().unwrap());
        let motion_list: Vec<oracle::OracleScript> = {
            let m = cast.motion.as_ref().expect("the motion archives");
            let mut v: Vec<_> = m
                .common
                .commons
                .iter()
                .map(|c| (c.name.clone(), c.frames as i32, c.looped, 1))
                .collect();
            if let Some(a) = &m.map {
                v.extend(a.commons.iter().map(|c| (c.name.clone(), c.frames as i32, c.looped, 2)));
            }
            v
        };
        assert_eq!(o.anims().expect("op 26's scripts"), motion_list, "{db}: the motion scripts");
        nanims += motion_list.len();
        let anims: Vec<&Vec<u8>> = motion_list.iter().filter(|a| a.1 > 1).map(|a| &a.0).collect();
        let held: Vec<usize> = (0..cast.chars.types.len())
            .filter(|&i| {
                cast.chars.types[i]
                    .model_name
                    .as_deref()
                    .is_some_and(|n| e.assets.find_model(n).is_some())
            })
            .collect();
        for (k, &ty) in held.iter().enumerate().take(120) {
            let mut m = oracle::IDENTITY;
            m[12] = 100.0 * k as f32;
            let name = format!("oc_{k}");
            let control = if k == 0 {
                gamez::chars::Control::Player
            } else {
                gamez::chars::Control::Ai
            };
            let theirs = o
                .character(&cast.chars.types[ty].name, name.as_bytes(), control as u32, &m)
                .expect("op 25");
            let mut mine = cast.make(&mut e.assets, &w, ty, name.as_bytes(), control, &m).expect("made");
            let mut out = vec![];
            cnode_diff(&theirs.node, &mine.node, mine.mesh.as_ref(), "", &mut out);
            let tp: Vec<_> = theirs
                .parts
                .iter()
                .map(|p| p.as_ref().map(|p| (p.id, p.node.clone(), p.parent, p.live)))
                .collect();
            let mp: Vec<_> = mine
                .parts
                .iter()
                .map(|p| {
                    p.as_ref()
                        .map(|p| (p.id, node_name(&mine.node, p).or_else(|| p.name.clone()), p.parent, p.live))
                })
                .collect();
            if tp != mp {
                out.push(format!("parts {:?}\n   vs {:?}", tp, mp));
            }
            let ta: Vec<_> = theirs.aux.iter().map(|p| (p.id, p.node.clone(), p.parent, p.live)).collect();
            let ma: Vec<_> = mine
                .aux
                .iter()
                .map(|p| (p.id, node_name(&mine.node, p), p.parent, p.live))
                .collect();
            if ta != ma {
                out.push(format!("aux {:?}\n   vs {:?}", ta, ma));
            }
            let _ = part_diff;
            // the pose: op 26 with OrientParts and BuildMatrixPalette
            let anim = anims[(k * 37) % anims.len()];
            for t in [0.3f32, 0.8] {
                let flags = if t == 0.3 { 3 } else { 7 };
                let tp = o.pose(theirs.index, anim, t, flags).expect("op 26");
                let (a, c) = cast.motion.as_ref().unwrap().find(anim).unwrap();
                let common = if a == 0 {
                    &cast.motion.as_ref().unwrap().common.commons[c]
                } else {
                    &cast.motion.as_ref().unwrap().map.as_ref().unwrap().commons[c]
                };
                let posed = mine.pose(common, t, true, flags & 4 != 0).expect("posed");
                if (tp.frame, tp.ffrac, tp.frames) != (posed.frame, posed.ffrac, posed.frames as i32) {
                    out.push(format!("pose {t}: frame {} {} {} vs {posed:?}", tp.frame, tp.ffrac, tp.frames));
                }
                for id in &posed.moved {
                    let (tpart, mpart) = (tp.parts[*id as usize].as_ref().unwrap(), mine.parts[*id as usize].as_ref().unwrap());
                    if (tpart.pos, tpart.rot) != (mpart.pos, mpart.rot) {
                        out.push(format!(
                            "pose {t}: part {id}: {:?} {:?} vs {:?} {:?}",
                            tpart.pos, tpart.rot, mpart.pos, mpart.rot
                        ));
                    }
                    nparts += 1;
                }
                let mut mm = vec![];
                mine.node.walk(&mut |n| mm.push((n.name.clone(), n.matrix(), n.unknown)));
                assert_eq!(mm.len(), tp.matrices.len(), "{db}: the pose's nodes");
                for ((tn, tmx), (mn, mmx, unknown)) in tp.matrices.iter().zip(&mm) {
                    if tn != mn {
                        out.push("pose: node order".into());
                        break;
                    }
                    if *unknown {
                        nunknown += 1;
                    } else if tmx != mmx {
                        out.push(format!("pose {t}: {}: {:?} vs {:?}", String::from_utf8_lossy(mn), tmx, mmx));
                    } else {
                        nmat += 1;
                    }
                }
                let pal = mine.palette();
                let tpal = tp.palette.clone().unwrap_or_default();
                assert_eq!(pal.len(), tpal.len(), "{db}: the palette's size");
                for (i, (a, b)) in tpal.iter().zip(&pal).enumerate() {
                    match b {
                        Some(b) if a != b => out.push(format!("pose {t}: palette {i}: {a:?} vs {b:?}")),
                        Some(_) => npal += 1,
                        None => npal_unknown += 1,
                    }
                }
                if t == 0.3 {
                    first_pal = tpal;
                } else if first_pal != tpal {
                    nmoved += 1;
                }
            }
            mine.node.walk(&mut |_| nnodes += 1);
            mine.enter_world(&mut w);
            if !out.is_empty() {
                bad += 1;
                if bad <= 6 {
                    eprintln!(
                        "{db}:{}: {} differences:\n  {}",
                        String::from_utf8_lossy(&cast.chars.types[ty].name),
                        out.len(),
                        out.iter().take(8).cloned().collect::<Vec<_>>().join("\n  ")
                    );
                }
            }
            nseals += 1;
        }
        // the grid with every SEAL in it (op 18)
        let g = o.grid().expect("op 18");
        for (ci, (tc, mc)) in g.cells.iter().zip(&w.cells.cells).enumerate() {
            let mine: Vec<i32> = mc.atoms.iter().map(|&a| a as i32).collect();
            let theirs: Vec<i32> = tc.atoms.iter().map(|a| a.0).collect();
            if mine != theirs {
                bad += 1;
                eprintln!("{db}: cell {ci}: atoms {theirs:?} vs {mine:?}");
                break;
            }
        }
        ngrid += 1;
        nmaps += 1;
    }
    eprintln!("the grid (op 18) with the SEALs in it: {ngrid} maps equal");
    eprintln!("characters (op 25): {nmaps} maps, {nseals} SEALs ({nnodes} nodes), {bad} differ");
    eprintln!(
        "poses (op 26): {nanims} scripts listed; {nparts} parts moved, {nmat} node matrices equal ({nunknown} on the creation pose, not known here), {npal} palette matrices equal ({npal_unknown} not known); a later time moved {nmoved} of {nseals} palettes"
    );
    assert!(nseals == 0 || nmoved > 0, "negative control: a later time never moved a pose");
    assert_eq!(bad, 0);
}

/// The engine's anim type names out of the decrypted OVL2 image.
fn builtin() -> Vec<Vec<u8>> {
    let mut d = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d, overlay::cache_dir().as_deref()).expect("the overlays");
    gamez::animset::builtin_names(&|a, n| ovl.zsealetc.at(a, n).map(|b| b.to_vec())).expect("the anim type names")
}

/// The creation pose (step 3): every held type made, its parts as func_0058C600's bind left them
/// against op 26 with no script (the parts, then OrientParts' node matrices and BuildMatrixPalette's
/// palette). Negative control: the bind at the script's second frame differs.
#[test]
fn creation_pose() {
    let Some(disc) = oracle::disc() else { return };
    if oracle::Oracle::open().is_none() {
        return;
    }
    let mut f = Files::new(disc);
    let rdr = gamez::chars::read_rdr(&mut f, b"character.rdr").expect("character.rdr");
    let builtin = builtin();
    let (mut nseals, mut nparts, mut nmat, mut npal, mut unknown, mut refused, mut control) = (0, 0, 0, 0, 0, 0, 0);
    let mut bad = vec![];
    for game in maps(&f) {
        let Some(mut o) = oracle::Oracle::open() else { return };
        let mut e = gamez::world::Engine::new();
        let mut cast = gamez::chars::Cast::open(&rdr);
        let db = game.rsplit('/').next().unwrap().trim_end_matches(".zdb").to_string();
        f.mount(Some(&game)).unwrap();
        o.package(&game);
        o.mission_zar(&db);
        assert!(o.world(&db).unwrap().0);
        let w = e.load_world(&mut f, &db).unwrap().unwrap();
        cast.motion = gamez::motion::Motion::load(&mut f, &db);
        cast.animsets = gamez::animset::AnimSets::load(&mut f, &builtin, cast.motion.as_ref().unwrap());
        assert!(cast.animsets.is_some(), "{db}: animset.rdr");
        let held: Vec<usize> = (0..cast.chars.types.len())
            .filter(|&i| cast.chars.types[i].model_name.as_deref().is_some_and(|n| e.assets.find_model(n).is_some()))
            .collect();
        for (k, &ty) in held.iter().enumerate().take(120) {
            let mut m = oracle::IDENTITY;
            m[12] = 100.0 * k as f32;
            let name = format!("cp_{k}");
            let tname = String::from_utf8_lossy(&cast.chars.types[ty].name).to_string();
            let theirs = o.character(&cast.chars.types[ty].name, name.as_bytes(), 1, &m).expect("op 25");
            let mut mine = cast.make(&mut e.assets, &w, ty, name.as_bytes(), gamez::chars::Control::Ai, &m).expect("made");
            nseals += 1;
            match &mine.bind {
                Some(Ok(_)) => {}
                Some(Err(why)) => {
                    refused += 1;
                    eprintln!("{db}:{tname}: the bind refused: {why}");
                    continue;
                }
                None => panic!("no anim sets"),
            }
            let tp = o.pose(theirs.index, b"", 0.0, 3).expect("op 26");
            let mut out = vec![];
            for (j, (a, b)) in tp.parts.iter().zip(&mine.parts).enumerate() {
                if let (Some(a), Some(b)) = (a, b) {
                    if !b.known {
                        unknown += 1;
                        if std::env::var("CP_DEBUG").is_ok() {
                            eprintln!("unknown part {j} {:?}", b.name.as_ref().map(|n| String::from_utf8_lossy(n).to_string()));
                        }
                    } else if (a.pos, a.rot) != (b.pos, b.rot) {
                        out.push(format!("part {j}: {:?} {:?} vs {:?} {:?}", a.pos, a.rot, b.pos, b.rot));
                    } else {
                        nparts += 1;
                    }
                }
            }
            // OrientParts and the palette, as op 26's flags 1 and 2 (this side's pose at frame 0
            // again, with OrientParts)
            let mut again = mine.clone();
            let (a, c) = mine.bind.clone().unwrap().unwrap();
            let common = {
                let mo = cast.motion.as_ref().unwrap();
                if a == 0 { mo.common.commons[c].clone() } else { mo.map.as_ref().unwrap().commons[c].clone() }
            };
            again.pose_at(&common, 0, 0.0, true, false).unwrap();
            let mut mm = vec![];
            again.node.walk(&mut |n| mm.push((n.name.clone(), n.matrix(), n.unknown)));
            for ((tn, tmx), (mn, mmx, u)) in tp.matrices.iter().zip(&mm) {
                if tn != mn {
                    out.push("node order".into());
                    break;
                }
                if *u {
                    unknown += 1;
                } else if tmx != mmx {
                    out.push(format!("{}: {:?} vs {:?}", String::from_utf8_lossy(mn), tmx, mmx));
                } else {
                    nmat += 1;
                }
            }
            let pal = again.palette();
            for (i, (a, b)) in tp.palette.clone().unwrap_or_default().iter().zip(&pal).enumerate() {
                match b {
                    Some(b) if a != b => out.push(format!("palette {i}")),
                    Some(_) => npal += 1,
                    None => unknown += 1,
                }
            }
            // negative control: the second frame
            if common.frames > 1 {
                let mut c2 = mine.clone();
                c2.pose_at(&common, 1, 0.0, true, false).unwrap();
                let mut m2 = vec![];
                c2.node.walk(&mut |n| m2.push(n.matrix()));
                control += (tp.matrices.iter().zip(&m2).any(|(a, b)| a.1 != *b)) as u32;
            } else {
                control += 1;
            }
            let _ = &mut mine;
            if !out.is_empty() {
                bad.push(format!("{db}:{tname}: {}", out.iter().take(4).cloned().collect::<Vec<_>>().join("; ")));
            }
        }
    }
    eprintln!(
        "the creation pose (op 26, no script): {nseals} SEALs ({refused} refused), {nparts} parts, {nmat} node matrices and {npal} palette matrices equal, {unknown} not known; the second frame differed on {control}"
    );
    for b in bad.iter().take(10) {
        eprintln!("FAIL {b}");
    }
    assert!(bad.is_empty(), "{} SEALs differ", bad.len());
    assert_eq!(control as usize, nseals - refused, "negative control");
}
