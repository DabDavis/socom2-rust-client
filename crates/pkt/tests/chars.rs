//! Op 17 with SEALs in the world: SEALs of several types made as a mission makes them (op 25),
//! posed (op 26), then `CPipe::RenderWorld` from cameras that see them -- every kick byte for byte,
//! the trace (RenderMesh's nodes, the delayed gear and eyes), the texture commands with the
//! character sets' own buffers and their load chains, and the VIF1 stream with the palette
//! matrices the meshes' chains refer to. A fresh oracle per map (op 14 does not unload a world a
//! SEAL was made in). `CHARS_MAPS` ("all", or "m51,mp1", the default); `CHARS_N` SEALs a map (4).
//! SKIPs without the oracle or the disc.

mod common;
use common::*;
use gamez::files::Files;
use pkt::frame::{Frame, TexCmd};
use texmgr::{Data, TexManager};

/// The load chain against the oracle's (texmgr's tests/oracle.rs compare_chain, as a Result).
fn chain_diff(m: &TexManager, mine: &texmgr::Chain, o: &oracle::OracleChain, assets: &gamez::world::Assets) -> Result<(), String> {
    if o.status != 0 {
        return Err("the oracle's chain walk failed".into());
    }
    let mut raw = o.raw.clone();
    for r in &o.refs {
        raw[r.at as usize][1] = 0;
    }
    if mine.raw != raw {
        let k = mine.raw.iter().zip(&raw).position(|(a, b)| a != b).unwrap_or(mine.raw.len().min(raw.len()));
        return Err(format!("chain quadword {k} (lengths {} {})", mine.raw.len(), raw.len()));
    }
    if mine.refs.len() != o.refs.len() {
        return Err("chain refs".into());
    }
    for (a, b) in mine.refs.iter().zip(&o.refs) {
        let d = match b.kind {
            1 if b.item.0 >= 0 => m.texture(b.item.0 as usize, b.item.1 as usize).map(Data::Texture),
            2 => m.palette(b.item.0 as usize, b.item.1 as usize).map(Data::Palette),
            _ => None,
        };
        if Some((a.at as u32, a.qwc, a.data, a.offset)) != d.map(|d| (b.at, b.qwc, d, b.offset)) {
            return Err(format!("ref {a:?} vs {b:?}"));
        }
    }
    if m.gif(mine, assets).as_ref() != Some(&o.gif) {
        return Err("the chain's GIF stream".into());
    }
    Ok(())
}

/// The frame's texture commands run through the manager as the FIFO interrupt runs them (the
/// alpha buffer given the frame's list first), each load's chain against the oracle's.
fn run_cmds(
    m: &mut TexManager,
    wf: &pkt::frame::WorldFrame,
    t: &oracle::OracleWorldFrame,
    assets: &gamez::world::Assets,
    nchain: &mut u64,
) -> Result<(), String> {
    let tid = |m: &TexManager, id: u32| m.texture((id >> 16) as usize, (id & 0xFFFF) as usize).unwrap();
    let mut alpha = vec![];
    for a in &wf.alpha_textures {
        let own: Vec<usize> = a.textures.iter().map(|&i| tid(m, i)).collect();
        alpha.extend(if a.searched { m.with_mip_levels(&own) } else { own });
        alpha.extend(a.material.map(|i| tid(m, i)));
    }
    let ids = |v: &[(i32, i32)]| -> Vec<usize> { v.iter().map(|&(l, i)| m.texture(l as usize, i as usize).unwrap()).collect() };
    let (decals, parts) = (ids(&t.decals), ids(&t.particle_textures));
    let mut ch = t.chains.iter();
    for (cmd, _) in &wf.cmds {
        let b = match *cmd {
            TexCmd::Load(p, s) => {
                let b = m.phase_buf(p, s);
                if p == 11 {
                    let (tl, pl) = m.dyn_list(&alpha);
                    m.set_dyn_list(b, &tl, &pl);
                    if let Some(lm) = m.light_map {
                        m.add_dyn_tex(b, lm);
                    }
                    m.add_tex_list(b, &decals, true);
                    m.add_tex_list(b, &parts, true);
                }
                b
            }
            TexCmd::LoadSet(b, setup) => {
                let p = m.params;
                let (s, e) = match setup {
                    0 => (0.0, p[0]),
                    1 => (p[0], p[1]),
                    _ => (p[1], 1.0),
                };
                m.setup(b, s, e);
                b
            }
            TexCmd::Signal(p, s) => {
                let b = m.phase_buf(p, s);
                m.update_selects(b).map_err(|e| e.0.to_string())?;
                continue;
            }
            TexCmd::SignalSet(b) => {
                m.update_selects(b).map_err(|e| e.0.to_string())?;
                continue;
            }
        };
        let theirs = ch.next().ok_or("more loads than the oracle's")?;
        let mine = m.load(b).cloned();
        match (mine, theirs) {
            (Some(a), Some(th)) => {
                chain_diff(m, &a, th, assets).map_err(|e| format!("load of buffer {b}: {e}"))?;
                *nchain += 1;
            }
            (None, None) => {}
            (a, th) => return Err(format!("load of buffer {b}: a chain {} vs the oracle's {}", a.is_some(), th.is_some())),
        }
    }
    Ok(())
}

#[test]
fn every_character_frame() {
    let Some(disc) = oracle::disc() else { return };
    let mut f = Files::new(disc);
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let img = |a: u32| {
        ovl.ftscore
            .at(a, 16)
            .map(|b| std::array::from_fn(|i| u32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap())))
    };
    let image: pkt::vif::Image = &img;
    let rdr = gamez::chars::read_rdr(&mut f, b"character.rdr").expect("character.rdr");
    let builtin = gamez::animset::builtin_names(&|a, n| ovl.zsealetc.at(a, n).map(|b| b.to_vec())).expect("the anim type names");
    let per_map: usize = std::env::var("CHARS_N").ok().and_then(|s| s.parse().ok()).unwrap_or(4);
    let mut n = Counts::default();
    let (mut nseals, mut nmesh, mut ndelayed, mut nchain, mut npal) = (0u64, 0u64, 0u64, 0u64, 0u64);
    let mut fails = vec![];
    let mut refused = vec![];
    let mut controls = [0u32; 2];
    let mut ncontrol = 0;
    let mut nunknown = 0u64;
    for game in maps(&f, "CHARS_MAPS") {
        let Some(mut o) = oracle::Oracle::open() else { return };
        let db = game.rsplit('/').next().unwrap().trim_end_matches(".zdb").to_string();
        f.mount(Some(&game)).unwrap();
        o.package(&game);
        o.mission_zar(&db);
        assert!(o.world(&db).unwrap().0);
        let phase = o.texmgr(&[]).expect("op 16").phase;
        let mut e = gamez::world::Engine::new();
        let mut w = e.load_world(&mut f, &db).unwrap().unwrap();
        let bound = gamez::world::dyntex_boundary(&mut f, &db);
        let mut tm = TexManager::new(&e.assets, bound).expect("the texture manager");
        let mut cast = gamez::chars::Cast::open(&rdr);
        cast.motion = gamez::motion::Motion::load(&mut f, &db);
        cast.animsets = gamez::animset::AnimSets::load(&mut f, &builtin, cast.motion.as_ref().unwrap());
        let anims: Vec<Vec<u8>> = {
            let m = cast.motion.as_ref().unwrap();
            let mut v: Vec<_> = m.common.commons.iter().filter(|c| c.frames > 1).map(|c| c.name.clone()).collect();
            if let Some(a) = &m.map {
                v.extend(a.commons.iter().filter(|c| c.frames > 1).map(|c| c.name.clone()));
            }
            v
        };
        let held: Vec<usize> = (0..cast.chars.types.len())
            .filter(|&i| cast.chars.types[i].model_name.as_deref().is_some_and(|n| e.assets.find_model(n).is_some()))
            .collect();
        if held.is_empty() {
            continue;
        }
        let cams = cameras(&w);
        let c = {
            let m = cams[0].0;
            // the default camera looks at the atoms' centre from (-300, 120, -300)
            [m[12] + 300.0, m[13] - 120.0, m[14] + 300.0]
        };
        let clib = e.assets.find_lib(b"clib").expect("a clib library");
        let mut seals = vec![];
        let step = (held.len() / per_map).max(1);
        for k in 0..per_map.min(held.len()) {
            let ty = held[(k * step) % held.len()];
            let mut m = oracle::IDENTITY;
            // facing the default camera, side by side across its view
            let (s, co) = (std::f32::consts::FRAC_PI_4.sin(), std::f32::consts::FRAC_PI_4.cos());
            m[0] = co;
            m[2] = s;
            m[8] = -s;
            m[10] = co;
            m[12] = c[0] + 14.0 * k as f32 - 21.0;
            m[13] = c[1];
            m[14] = c[2] - 14.0 * k as f32 + 21.0;
            let name = format!("cs_{k}");
            // AIs: a player's SEAL casts a shadow, which this side refuses
            let control = gamez::chars::Control::Ai;
            let theirs = o.character(&cast.chars.types[ty].name, name.as_bytes(), control as u32, &m).expect("op 25");
            let mut mine = cast.make(&mut e.assets, &w, ty, name.as_bytes(), control, &m).expect("made");
            // the first SEAL stands in its creation pose (the bind, oriented as a tick does); the
            // others posed by a script over it
            if k == 0 {
                o.pose(theirs.index, b"", 0.0, 7).expect("op 26");
                mine.orient_bind(cast.motion.as_ref().unwrap(), true).expect("the bind");
            } else {
                let anim = &anims[(k * 37 + 11) % anims.len()];
                let t = 0.3 + 0.1 * k as f32;
                o.pose(theirs.index, anim, t, 7).expect("op 26");
                let (a, ci) = cast.motion.as_ref().unwrap().find(anim).unwrap();
                let common = if a == 0 {
                    cast.motion.as_ref().unwrap().common.commons[ci].clone()
                } else {
                    cast.motion.as_ref().unwrap().map.as_ref().unwrap().commons[ci].clone()
                };
                mine.pose(&common, t, true, true).expect("posed");
            }
            let tex = mine.mesh_textures(&w).expect("FindMeshTextures");
            let i = mine.enter_world(&mut w);
            tm.add_texture_asset_character(&e.assets, &mut w, clib, i, &tex, mine.mesh.as_ref().map(|m| m.textures.as_slice())).expect("AddTextureAssetCharacter");
            // the character sets as op 25 reports them after this SEAL
            let sets: Vec<(Vec<u8>, bool, Vec<Vec<u8>>)> = w
                .char_sets
                .iter()
                .map(|s| {
                    (
                        e.assets.libs[s.lib].name.clone(),
                        s.buffer.is_some(),
                        s.nodes.iter().map(|&c| w.tree.children[c].name.clone()).collect(),
                    )
                })
                .collect();
            let tsets: Vec<(Vec<u8>, bool, Vec<Vec<u8>>)> = theirs
                .sets
                .iter()
                .map(|s| (s.lib.clone().unwrap_or_default(), s.buffer, s.nodes.clone()))
                .collect();
            if sets != tsets {
                fails.push(format!("{db}: the character sets {tsets:?}\n   vs {sets:?}"));
            }
            seals.push((i, mine));
            nseals += 1;
        }
        // the palettes as BuildMatrixPalette left them after each pose
        let mut pal0 = pkt::vif::Palettes::new();
        for (i, s) in &seals {
            for (k, p) in s.palette().into_iter().enumerate() {
                pal0.insert((*i, k as u32), p);
            }
        }
        let look_at = [c[0], c[1] + 9.0, c[2]];
        let views = [
            (look([c[0] - 60.0, c[1] + 25.0, c[2] - 60.0], look_at), u32::MAX),
            (look([c[0] - 300.0, c[1] + 120.0, c[2] - 300.0], c), 0),
            (look([c[0] - 25.0, c[1] + 12.0, c[2] - 10.0], look_at), u32::MAX),
        ];
        let mut rel = Reloc::default();
        let (mut in_view, mut palettes, mut lods) = (Default::default(), pal0.clone(), Default::default());
        for (vi, (cam, regions)) in views.iter().enumerate() {
            let t = o.render_world(cam, 0.0, 0, *regions, 1).expect("op 17 refused");
            if std::env::var("CHARS_DEBUG").is_ok() {
                eprintln!("lists {:?} delayed {} result {} cmds {:?}", t.lists, t.delayed, t.result, t.cmds);
                for (i, e) in t.trace.iter().take(12).enumerate() {
                    eprintln!("  {i}: {} @{} {:?}", e.0, e.1, e.2.as_ref().map(|b| String::from_utf8_lossy(b).to_string()));
                }
                for k in 0..8 {
                    let b = &t.kicks.kicks[k];
                    let w: Vec<String> = b.chunks(4).take(16).map(|c| format!("{:08x}", u32::from_le_bytes(c.try_into().unwrap()))).collect();
                    eprintln!("  kick {k}: {}", w.join(" "));
                }
            }
            let mut fr = Frame::new(&w, &e.assets, cam, 0.0, *regions).unwrap();
            fr.in_view = in_view;
            fr.palettes = palettes;
            fr.lods = lods;
            let mine = fr.render_world();
            n.frames += 1;
            in_view = mine.in_view.clone();
            palettes = mine.palettes.clone();
            lods = mine.lods.clone();
            if let Some(why) = &mine.refused {
                refused.push(format!("{db} view {vi}: {why}"));
                continue;
            }
            let r = compare(&w, &e.assets, &mine, &t, &phase, image, &mut rel, &mut n)
                .and_then(|_| {
                    if (mine.result, mine.delayed) != (t.result, t.delayed) {
                        Err(format!("result/delayed {} {} vs {} {}", mine.result, mine.delayed, t.result, t.delayed))
                    } else {
                        Ok(())
                    }
                })
                .and_then(|_| run_cmds(&mut tm, &mine, &t, &e.assets, &mut nchain));
            if let Err(why) = r {
                fails.push(format!("{db} view {vi}: {why}"));
                continue;
            }
            nmesh += mine.trace.iter().filter(|e| e.0 == 4).count() as u64;
            ndelayed += mine.delayed as u64;
            npal += mine.palettes.values().filter(|p| p.is_some()).count() as u64;
            // negative controls: a SEAL moved half a unit; the palette matrices a hair off
            if vi == 0 && mine.trace.iter().any(|e| e.0 == 4) {
                ncontrol += 1;
                let i0 = seals[0].0;
                let keep = w.tree.children[i0].matrix();
                let mut mm = keep;
                mm[12] += 0.5;
                w.tree.children[i0].set_matrix(&mm);
                {
                    let mut c0 = Frame::new(&w, &e.assets, cam, 0.0, *regions).unwrap();
                    c0.palettes = pal0.clone();
                    controls[0] += compare(&w, &e.assets, &c0.render_world(), &t, &phase, image, &mut Reloc::default(), &mut Counts::default()).is_err() as u32;
                }
                w.tree.children[i0].set_matrix(&keep);
                let mut c1 = Frame::new(&w, &e.assets, cam, 0.0, *regions).unwrap();
                c1.palettes = pal0.clone();
                let mut wf = c1.render_world();
                for m in wf.palettes.values_mut().flatten() {
                    m[12] += 0.001;
                }
                controls[1] += compare(&w, &e.assets, &wf, &t, &phase, image, &mut Reloc::default(), &mut Counts::default()).is_err() as u32;
            }
        }
        nunknown += rel.unknown;
        eprintln!("{db}: {nseals} SEALs so far, {} frames, {} kicks", n.frames, n.kicks);
    }
    eprintln!(
        "op 17 with SEALs: {nseals} SEALs, {} frames ({} refused), {} kicks ({} quadwords), {} VIF1 bytes, {} trace entries ({nmesh} RenderMesh), {ndelayed} delayed nodes, {npal} palette matrices known, {nchain} load chains, {} texture commands",
        n.frames,
        refused.len(),
        n.kicks,
        n.qw,
        n.vif,
        n.trace,
        n.cmds
    );
    eprintln!("words not known here (the creation pose's palette matrices): {nunknown}");
    eprintln!("negative controls ({ncontrol} frames each, must differ): a SEAL 0.5 over {}, the palette matrices 0.001 off {}", controls[0], controls[1]);
    for x in refused.iter().take(10) {
        eprintln!("REFUSED {x}");
    }
    for x in fails.iter().take(20) {
        eprintln!("FAIL {x}");
    }
    assert!(fails.is_empty(), "{} frames differ", fails.len());
    assert!(controls.iter().all(|&c| c as usize == ncontrol), "a negative control passed: {controls:?} of {ncontrol}");
}
