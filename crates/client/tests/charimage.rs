//! The SEALs' pictures held to the port's own GS (oracle op 19), as tests/image.rs holds the
//! worlds': SEALs of several types made (op 25) and posed (op 26) in the port, the same made with
//! `client::seals` here, then frames from cameras that see them drawn by the port's RenderWorld
//! through its VU1 into gs.c against `Pipeline::world_frame` into the CPU GS model (4 MiB byte for
//! byte) and the GPU (the displayed pixels within 8 levels). A fresh oracle and pipeline per map,
//! the MFIFO live, each map as a mission. `CHARIMG_MAPS` ("m51,mp2,m62" by default, or "all"),
//! `CHARIMG_N` SEALs a map (3), `IMG_GPU=0` the CPU model alone. Side-by-side PNGs (port | CPU |
//! GPU | difference x 4) to `~/.cache/socom-chars/imgcheck/` (`CHARIMG_OUT`): game-derived, never in a repository.

use client::pipeline::Pipeline;
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

fn look(eye: [f32; 3], at: [f32; 3]) -> [f32; 16] {
    let sub = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let norm = |v: [f32; 3]| {
        let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        [v[0] / n, v[1] / n, v[2] / n]
    };
    let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let z = norm(sub(eye, at));
    let x = norm(cross([0.0, 1.0, 0.0], z));
    let y = cross(z, x);
    [
        x[0], x[1], x[2], 0.0, y[0], y[1], y[2], 0.0, z[0], z[1], z[2], 0.0, eye[0], eye[1], eye[2], 1.0,
    ]
}

/// The share of pixels whose every channel is within `tol`, and the PSNR over all channels.
fn compare(a: &[u8], b: &[u8], tol: i32) -> (f64, f64) {
    let n = a.len() / 3;
    let (mut ok, mut se) = (0usize, 0f64);
    for (p, q) in a.chunks(3).zip(b.chunks(3)) {
        let mut good = true;
        for k in 0..3 {
            let d = p[k] as i32 - q[k] as i32;
            se += (d * d) as f64;
            good &= d.abs() <= tol;
        }
        ok += good as usize;
    }
    let mse = se / (3 * n.max(1)) as f64;
    (
        ok as f64 / n.max(1) as f64,
        if mse == 0.0 {
            f64::INFINITY
        } else {
            10.0 * (255.0 * 255.0 / mse).log10()
        },
    )
}

fn exact(a: &[u8], b: &[u8]) -> f64 {
    a.chunks(3).zip(b.chunks(3)).filter(|(p, q)| p == q).count() as f64 / (a.len() / 3).max(1) as f64
}

/// Panels side by side, then |first - last| x 4.
fn side_by_side(path: &Path, w: u32, h: u32, panels: &[&[u8]]) {
    let (w, h) = (w as usize, h as usize);
    let n = panels.len() + 1;
    let mut img = vec![0u8; w * n * h * 3];
    for y in 0..h {
        for x in 0..w {
            let s = (y * w + x) * 3;
            for (i, p) in panels.iter().enumerate() {
                img[(y * w * n + i * w + x) * 3..][..3].copy_from_slice(&p[s..s + 3]);
            }
            let (a, b) = (panels[0], panels[panels.len() - 1]);
            for k in 0..3 {
                img[(y * w * n + (n - 1) * w + x) * 3 + k] = ((a[s + k] as i32 - b[s + k] as i32).abs() * 4).min(255) as u8;
            }
        }
    }
    let f = std::fs::File::create(path).unwrap();
    let mut e = png::Encoder::new(std::io::BufWriter::new(f), (w * n) as u32, h as u32);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(&img).unwrap();
}

#[test]
fn seal_images_agree_with_the_ports_gs() {
    let Some(mut disc) = oracle::disc() else { return };
    if oracle::Oracle::open().is_none() {
        return;
    }
    let ovl = overlay::overlays(&mut disc).expect("the overlays");
    let mut all: Vec<String> = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .filter(|p| p.ends_with(".zdb") && !p.ends_with("apache00.zdb"))
        .collect();
    all.sort();
    let want = std::env::var("CHARIMG_MAPS").unwrap_or_else(|_| "m51,mp2,m62".into());
    let maps: Vec<String> = if want == "all" {
        all
    } else {
        let names: Vec<&str> = want.split(',').collect();
        all.into_iter()
            .filter(|p| names.iter().any(|n| p.rsplit('/').next().unwrap().trim_end_matches(".zdb") == *n))
            .collect()
    };
    let per_map: usize = std::env::var("CHARIMG_N").ok().and_then(|s| s.parse().ok()).unwrap_or(3);
    let gpu = if std::env::var("IMG_GPU").as_deref() == Ok("0") {
        None
    } else {
        match render::GpuGs::new() {
            Ok(g) => Some(Rc::new(RefCell::new(g))),
            Err(e) => {
                eprintln!("no GPU ({e}): the CPU model alone");
                None
            }
        }
    };
    // CHARIMG_OUT: a lane's own directory
    let out = std::env::var_os("CHARIMG_OUT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/socom-chars/imgcheck"));
    std::fs::create_dir_all(&out).unwrap();
    let mut f = gamez::files::Files::new(oracle::disc().unwrap());
    let rdr = gamez::chars::read_rdr(&mut f, b"character.rdr").expect("character.rdr");
    let builtin = client::seals::anim_type_names(&ovl).expect("the anim type names");
    let mut fails = vec![];
    let (mut nframes, mut nseals, mut worst_gpu) = (0, 0, 1.0f64);
    for game in &maps {
        let db = game.rsplit('/').next().unwrap().trim_end_matches(".zdb").to_string();
        let mut o = oracle::Oracle::open_env(&[
            ("PLAT_VU1", "1"),
            ("PLAT_GS", "1"),
            ("PLAT_VSYNC_HZ", "0"),
            ("PLAT_SCREENTEXT", "0"),
        ])
        .unwrap();
        f.mount(Some(game)).unwrap();
        o.package(game);
        o.mission_zar(&db);
        let boundary = gamez::world::dyntex_boundary(&mut f, &db);
        if !o.world(&db).unwrap().0 {
            continue;
        }
        let mut e = gamez::world::Engine::new();
        let mut w = e.load_world(&mut f, &db).unwrap().unwrap();
        let mut cast = gamez::chars::Cast::open(&rdr);
        cast.motion = gamez::motion::Motion::load(&mut f, &db);
        cast.animsets = gamez::animset::AnimSets::load(&mut f, &builtin, cast.motion.as_ref().unwrap());
        let held: Vec<usize> = (0..cast.chars.types.len())
            .filter(|&i| {
                cast.chars.types[i]
                    .model_name
                    .as_deref()
                    .is_some_and(|n| e.assets.find_model(n).is_some())
            })
            .collect();
        if held.is_empty() {
            continue;
        }
        let anims: Vec<Vec<u8>> = {
            let m = cast.motion.as_ref().unwrap();
            let mut v: Vec<_> = m.common.commons.iter().filter(|c| c.frames > 1).map(|c| c.name.clone()).collect();
            if let Some(a) = &m.map {
                v.extend(a.commons.iter().filter(|c| c.frames > 1).map(|c| c.name.clone()));
            }
            v
        };
        // the atoms' centre (pkt's cameras look at it)
        let pts: Vec<[f32; 3]> = w
            .tree
            .children
            .iter()
            .filter(|n| n.ty() != 10)
            .map(|n| {
                let m = n.matrix();
                [m[12], m[13], m[14]]
            })
            .collect();
        let k = pts.len().max(1) as f32;
        let c = pts
            .iter()
            .fold([0f32; 3], |a, p| [a[0] + p[0] / k, a[1] + p[1] / k, a[2] + p[2] / k]);
        let mk = |assets: &gamez::world::Assets| {
            let mut p = Pipeline::new(&ovl).unwrap();
            let t = client::textures::TexMgr::new(assets, boundary).expect("the texture manager");
            p.set_textures(Box::new(t), assets);
            p
        };
        let mut cpu = mk(&e.assets);
        cpu.gs.rasterize = true;
        let mut gp = gpu.as_ref().map(|g| {
            let mut p = mk(&e.assets);
            g.borrow_mut().reset();
            let g = g.clone();
            p.gs.kick_hook = Some(Box::new(move |_n, kind, ctx, v, mem, clut| {
                g.borrow_mut().kick(mem, clut, kind, ctx, v)
            }));
            p
        });
        let step = (held.len() / per_map).max(1);
        for k in 0..per_map.min(held.len()) {
            let ty = held[(k * step) % held.len()];
            let mut m = oracle::IDENTITY;
            let (s, co) = (std::f32::consts::FRAC_PI_4.sin(), std::f32::consts::FRAC_PI_4.cos());
            m[0] = co;
            m[2] = s;
            m[8] = -s;
            m[10] = co;
            m[12] = c[0] + 9.0 * k as f32 - 9.0;
            m[13] = c[1];
            m[14] = c[2] - 9.0 * k as f32 + 9.0;
            let name = format!("ci_{k}");
            // the first a player's (its shadow), the rest AIs; CHARS_AI=1 all AIs
            let ctl = if k == 0 && std::env::var_os("CHARS_AI").is_none() {
                gamez::chars::Control::Player
            } else {
                gamez::chars::Control::Ai
            };
            let theirs = o
                .character(&cast.chars.types[ty].name, name.as_bytes(), ctl as u32, &m)
                .expect("op 25");
            // the first in its creation pose, the others posed by a script
            let anim = if k == 0 {
                vec![]
            } else {
                anims[(k * 37 + 11) % anims.len()].clone()
            };
            let t = 0.3 + 0.2 * k as f32;
            o.pose(theirs.index, &anim, t, 7).expect("op 26");
            let mut pipes: Vec<&mut Pipeline> = vec![&mut cpu];
            if let Some(g) = gp.as_mut() {
                pipes.push(g);
            }
            client::seals::spawn(
                &mut cast,
                &mut e.assets,
                &mut w,
                &mut pipes,
                ty,
                name.as_bytes(),
                ctl,
                &m,
                (k != 0).then(|| (anim.as_slice(), t)),
            )
            .expect("spawned");
            nseals += 1;
        }
        let at = [c[0], c[1] + 10.0, c[2]];
        let views = [
            (look([c[0] - 55.0, c[1] + 16.0, c[2] - 55.0], at), u32::MAX),
            (look([c[0] - 30.0, c[1] + 13.0, c[2] - 26.0], at), u32::MAX),
        ];
        for (ci, (cam, regions)) in views.iter().enumerate() {
            let port = o.world_image(cam, 0.0, *regions, 1, 2, ci == 0, true).expect("op 19 refused");
            for _ in 0..2 {
                let st = cpu.world_frame(&w, &e.assets, cam, 0.0, *regions);
                if let Some(why) = st.refused {
                    fails.push(format!("{db} view {ci}: refused: {why}"));
                }
                if let Some(p) = gp.as_mut() {
                    p.world_frame(&w, &e.assets, cam, 0.0, *regions);
                }
            }
            nframes += 1;
            let mut pr = gs::record::Priv::default();
            for (k, &v) in [
                gs::record::Priv::PMODE,
                gs::record::Priv::SMODE2,
                gs::record::Priv::DISPFB1,
                gs::record::Priv::DISPLAY1,
                gs::record::Priv::DISPFB2,
                gs::record::Priv::DISPLAY2,
                gs::record::Priv::BGCOLOR,
            ]
            .iter()
            .zip(&port.privr)
            {
                pr.0[*k] = v;
            }
            let r = gs::display::rect(&pr).expect("the port displays nothing");
            let mut pm = gs::mem::LocalMem::new();
            pm.load(&port.mem);
            let theirs = gs::display::read_rgb(&pm, &r);
            let mine = gs::display::read_rgb(&cpu.gs.mem, &r);
            let bytes = cpu.gs.mem.bytes.iter().zip(&port.mem).filter(|(a, b)| a != b).count();
            let ce = exact(&theirs, &mine);
            let (gw, gpsnr, gimg) = match (gp.as_mut(), gpu.as_ref()) {
                (Some(p), Some(g)) => {
                    g.borrow_mut().sync(&mut p.gs.mem);
                    let img = gs::display::read_rgb(&p.gs.mem, &r);
                    let (a, b) = compare(&theirs, &img, 8);
                    (a, b, img)
                }
                _ => (f64::NAN, f64::NAN, mine.clone()),
            };
            let png = out.join(format!("{}_seals_{ci}.png", db.to_ascii_uppercase()));
            side_by_side(&png, r.w, r.h, &[&theirs, &mine, &gimg]);
            eprintln!(
                "{db} view {ci}: CPU model {:.3}% exact, {bytes} bytes of 4 MiB differ; GPU {:.2}% within 8, {gpsnr:.1} dB -> {}",
                ce * 100.0,
                gw * 100.0,
                png.display()
            );
            if bytes != 0 {
                fails.push(format!("{db} view {ci}: {bytes} bytes of GS memory differ from the port's"));
            }
            if gw < 0.99 {
                fails.push(format!(
                    "{db} view {ci}: the GPU's picture within 8 of the port's on {:.2}%",
                    gw * 100.0
                ));
            }
            if gw.is_finite() {
                worst_gpu = worst_gpu.min(gw);
            }
        }
    }
    eprintln!(
        "SEAL pictures (op 19): {nseals} SEALs, {nframes} views; the worst GPU view {:.2}% within 8",
        worst_gpu * 100.0
    );
    for x in &fails {
        eprintln!("FAIL {x}");
    }
    assert!(fails.is_empty());
}
