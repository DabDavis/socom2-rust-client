//! The viewer's pictures held to the port's own GS (oracle op 19): the same frames drawn by the
//! game's code end to end -- RenderWorld, its FIFO texture commands serviced by InterruptFromVIF1
//! as VIF1 reaches each marker (the loads down DMA channel 2 into the GIF, the signals'
//! UpdateTextureSelects), CCoreState::Tick's load of the world buffer, zVid_Swap's display
//! registers and frame restore -- through the port's VIF1/VU1 into its software GS (gs.c), against
//! this side's `Pipeline::world_frame` into
//!
//! - the CPU GS model rasterising (`gs::Gs::rasterize`): held to gs.c's 4 MiB, byte for byte, and
//!   the displayed buffer pixel for pixel;
//! - the GPU back end (`render::GpuGs`, what the viewer shows): the displayed buffer by the share
//!   of pixels within 8 levels in every channel and the PSNR (crates/render/tests/frames.rs).
//!
//! Each map from a fresh oracle (`PLAT_VU1=1 PLAT_GS=1`) and a fresh pipeline in step: the
//! prelude (the world buffer's load, zVid_Swap(false, true)) once, then per camera two frames (the
//! second on the clear in the fog colour the first set). The port's MFIFO drains live (op 19 flag
//! 2: every FIFO signal serviced before the EE builds on, as this side's pipeline orders them);
//! `IMG_LIVE=0` feeds the port's kicks after each frame is built instead (the GS a frame behind:
//! selects the EE copies -- the detail layers' -- are then the last frame's, MP2's floor). Each map
//! loads as a mission does (op 20: readerm.zar's dyntex.rdr; `IMG_MISSION=0` op 14's bare
//! environment). `IMG_CAMERA=n` one camera. `IMG_MAPS` ("mp1,m51,m62,mp9" by
//! default, or "all"), `IMG_GPU=0` the CPU model alone. Side-by-side PNGs (port | CPU model | GPU |
//! |port - GPU| x 4) to `$SOCOM_IMG_OUT` (default `~/.cache/socom-view/imgcheck`): game-derived,
//! never in a repository.

use client::pipeline::Pipeline;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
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

/// pkt's tests' cameras (the first is the viewer's default camera).
fn cameras(w: &gamez::world::World) -> Vec<([f32; 16], u32)> {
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
    vec![
        (look([c[0] - 300.0, c[1] + 120.0, c[2] - 300.0], c), 0),
        (
            look([c[0] + 40.0, c[1] + 15.0, c[2] + 25.0], [c[0] + 400.0, c[1], c[2] - 300.0]),
            u32::MAX,
        ),
        (look([c[0] + 200.0, c[1] + 400.0, c[2] + 10.0], [c[0], c[1], c[2]]), u32::MAX),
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

fn out_dir() -> PathBuf {
    let d = std::env::var_os("SOCOM_IMG_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/socom-view/imgcheck"));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn pipeline(ovl: &overlay::Overlays, assets: &gamez::world::Assets, boundary: Option<f32>) -> Pipeline {
    let mut p = Pipeline::new(ovl).unwrap();
    let t = client::textures::TexMgr::new(assets, boundary).expect("the texture manager");
    p.set_textures(Box::new(t), assets);
    p
}

#[test]
fn world_images_agree_with_the_ports_gs() {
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
    let want = std::env::var("IMG_MAPS").unwrap_or_else(|_| "mp1,m51,m62,mp9".into());
    let maps: Vec<String> = if want == "all" {
        all
    } else {
        let names: Vec<&str> = want.split(',').collect();
        all.into_iter()
            .filter(|p| names.iter().any(|n| p.rsplit('/').next().unwrap().trim_end_matches(".zdb") == *n))
            .collect()
    };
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
    let out = out_dir();
    // IMG_LIVE=0: the port's GS a frame behind the EE (the kicks fed after the frame is built)
    let live = std::env::var("IMG_LIVE").as_deref() != Ok("0");
    let mut f = gamez::files::Files::new(oracle::disc().unwrap());
    let mut fails = vec![];
    let mut rows = vec![];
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
        // as a mission's load: the map's readerm.zar registered (UpdateMissionArchive), so
        // doSetupBuffers reads its dyntex.rdr (a fresh oracle: no earlier map's TexBufParams)
        let boundary = if std::env::var("IMG_MISSION").as_deref() == Ok("0") {
            None
        } else {
            o.mission_zar(&db);
            gamez::world::dyntex_boundary(&mut f, &db)
        };
        let (ok, _) = o.world(&db).unwrap();
        if !ok {
            continue;
        }
        let mut e = gamez::world::Engine::new();
        let Some(Some(w)) = e.load_world(&mut f, &db) else {
            panic!("{db}: refused")
        };
        let mut cpu = pipeline(&ovl, &e.assets, boundary);
        cpu.gs.rasterize = true;
        let mut gp = gpu.as_ref().map(|g| {
            let mut p = pipeline(&ovl, &e.assets, boundary);
            g.borrow_mut().reset();
            let g = g.clone();
            p.gs.kick_hook = Some(Box::new(move |_n, kind, ctx, v, mem, clut| {
                g.borrow_mut().kick(mem, clut, kind, ctx, v)
            }));
            p
        });
        let only: Option<usize> = std::env::var("IMG_CAMERA").ok().and_then(|v| v.parse().ok());
        for (ci, (cam, regions)) in cameras(&w).iter().enumerate() {
            if only.is_some_and(|c| c != ci) {
                continue;
            }
            let t0 = std::time::Instant::now();
            let port = o
                .world_image(cam, 0.0, *regions, 1, 2, ci == only.unwrap_or(0), live)
                .expect("op 19 refused");
            let t_port = t0.elapsed().as_secs_f64();
            let t1 = std::time::Instant::now();
            for _ in 0..2 {
                let st = cpu.world_frame(&w, &e.assets, cam, 0.0, *regions);
                if let Some(why) = st.refused {
                    fails.push(format!("{db} camera {ci}: refused: {why}"));
                }
                if let Some(p) = gp.as_mut() {
                    p.world_frame(&w, &e.assets, cam, 0.0, *regions);
                }
            }
            let t_rust = t1.elapsed().as_secs_f64();
            if port.walk != 0 {
                fails.push(format!("{db} camera {ci}: the port's walk {}", port.walk));
            }
            // the display registers zVid_Swap left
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
            for k in [
                gs::record::Priv::PMODE,
                gs::record::Priv::SMODE2,
                gs::record::Priv::DISPFB2,
                gs::record::Priv::DISPLAY2,
            ] {
                if pr.0[k] != cpu.zvid.privr.0[k] {
                    fails.push(format!(
                        "{db} camera {ci}: privileged register {k}: {:#x} vs the port's {:#x}",
                        cpu.zvid.privr.0[k], pr.0[k]
                    ));
                }
            }
            let r = gs::display::rect(&pr).expect("the port displays nothing");
            let mut pm = gs::mem::LocalMem::new();
            pm.load(&port.mem);
            let theirs = gs::display::read_rgb(&pm, &r);
            let mine = gs::display::read_rgb(&cpu.gs.mem, &r);
            // GS memory by 8 KiB page (2048 words): which pages differ, and the displayed buffer
            let pages: Vec<usize> = (0..512)
                .filter(|&p| cpu.gs.mem.bytes[p * 8192..(p + 1) * 8192] != port.mem[p * 8192..(p + 1) * 8192])
                .collect();
            let bytes = cpu.gs.mem.bytes.iter().zip(&port.mem).filter(|(a, b)| a != b).count();
            let (cw, cp) = compare(&theirs, &mine, 8);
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
            let png = out.join(format!("{}_{ci}.png", db.to_ascii_uppercase()));
            side_by_side(&png, r.w, r.h, &[&theirs, &mine, &gimg]);
            eprintln!(
                "{db} camera {ci}: CPU model {:.3}% exact, {:.2}% within 8, {cp:.1} dB; {bytes} bytes in {} pages of 4 MiB differ{}; GPU {:.2}% within 8, {gpsnr:.1} dB (port {t_port:.1} s, here {t_rust:.1} s) -> {}",
                ce * 100.0,
                cw * 100.0,
                pages.len(),
                if pages.is_empty() {
                    String::new()
                } else {
                    format!(
                        " ({:?})",
                        if std::env::var_os("IMG_PAGES").is_some() {
                            &pages[..]
                        } else {
                            &pages[..pages.len().min(8)]
                        }
                    )
                },
                gw * 100.0,
                png.display()
            );
            // held: with the port's MFIFO live, the CPU model's GS memory equal byte for byte; the GPU
            // within 8 levels on 99% of the displayed pixels (frames.rs' bar is 95%)
            if live && bytes != 0 {
                fails.push(format!("{db} camera {ci}: {bytes} bytes of GS memory differ from the port's"));
            }
            if gw < 0.99 {
                fails.push(format!(
                    "{db} camera {ci}: the GPU's picture within 8 of the port's on {:.2}%",
                    gw * 100.0
                ));
            }
            rows.push((format!("{db} {ci}"), ce, gw, bytes));
        }
    }
    rows.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
    for (n, ce, gw, bytes) in rows.iter().take(10) {
        eprintln!(
            "worst: {n}: CPU {:.3}% exact ({bytes} bytes differ), GPU {:.2}% within 8",
            ce * 100.0,
            gw * 100.0
        );
    }
    for x in &fails {
        eprintln!("FAIL {x}");
    }
    assert!(fails.is_empty());
}
