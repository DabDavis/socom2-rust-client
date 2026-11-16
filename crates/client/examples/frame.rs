//! One map's frames through the pipeline on the CPU GS (no GPU), timed: `cargo run --release -p
//! client --example frame -- MP1 [frames]`. The disc from `$SOCOM_ISO` or `run/socom.iso`.
//! `WORLD=1`: RenderWorld's whole frame (`world_frame`) with the texture manager, as the viewer
//! draws it; `EYE=x,y,z YAW=deg PITCH=deg`: the camera (the viewer's `--shot` JSON's), else the
//! map's default. A profile without a GPU: valgrind runs it
//! (`--tool=callgrind '--toggle-collect=<client::pipeline::Pipeline>::world_frame'`).
fn rss() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmHWM"))
                .map(|l| l.split_whitespace().nth(1).unwrap().parse().unwrap())
        })
        .unwrap_or(0)
}
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let db = args.get(1).map(|s| s.to_ascii_lowercase()).unwrap_or("mp1".into());
    let frames: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(3);
    let path = std::env::var("SOCOM_ISO").unwrap_or("run/socom.iso".into());
    let mut disc = iso::Iso::open(&path).expect("the disc");
    let ovl = overlay::overlays(&mut disc).expect("overlays");
    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with(&format!("/{db}.zdb")))
        .expect("map");
    let mut f = gamez::files::Files::new(disc);
    f.mount(Some(&game));
    let mut e = gamez::world::Engine::new();
    let w = e.load_world(&mut f, &db).flatten().expect("world");
    eprintln!("loaded, rss {} MB", rss() / 1024);
    let mut p = client::pipeline::Pipeline::new(&ovl).unwrap();
    if let Ok(v) = std::env::var("WALK_FLAGS") {
        p.walk_flags = v.parse().unwrap();
    }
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
    let mut fly = client::camera::Fly::looking([c[0] - 300.0, c[1] + 120.0, c[2] - 300.0], c);
    let num = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<f32>().ok());
    if let Ok(v) = std::env::var("EYE") {
        let e: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        if e.len() == 3 {
            fly.eye = [e[0], e[1], e[2]];
        }
    }
    fly.yaw = num("YAW").unwrap_or(fly.yaw);
    fly.pitch = num("PITCH").unwrap_or(fly.pitch);
    let cam = fly.matrix();
    let world = std::env::var_os("WORLD").is_some();
    if world {
        let t = client::textures::TexMgr::new(&e.assets, None).expect("the texture manager"); // the constructor's boundaries (the viewer reads dyntex.rdr's)
        p.set_textures(Box::new(t), &e.assets);
    }
    p.keep_kicks = std::env::var("DUMP").is_ok();
    for i in 0..frames {
        let t = std::time::Instant::now();
        let s = if world {
            p.world_frame(&w, &e.assets, &cam, 0.0, u32::MAX)
        } else {
            p.frame(&w, &e.assets, &cam, 0.0, u32::MAX)
        };
        eprintln!(
            "frame {i}: {:.1} ms (pkt {:.1}, vu {:.1}, gs {:.1}), {} visuals {} alpha, {} launches {} xgkicks {} qw, {} pairs, {} unknown, refused {:?}, rss {} MB, decodes {}",
            t.elapsed().as_secs_f64() * 1e3,
            s.t_pkt * 1e3,
            s.t_vu * 1e3,
            s.t_gs * 1e3,
            s.visuals,
            s.alpha,
            s.launches,
            s.xgkicks,
            s.gif_qw,
            s.vu_pairs,
            s.unknown_words,
            s.refused,
            rss() / 1024,
            p.gs.stats.decodes
        );
        if i == 0 && p.keep_kicks {
            let mut hist = std::collections::BTreeMap::new();
            for (_, d) in &p.kicks {
                *hist.entry(d.len()).or_insert(0u32) += 1;
            }
            eprintln!("packet sizes (qw: count): {hist:?}");
            for (q, d) in p.kicks.iter().filter(|k| k.1.len() > 8).take(2) {
                eprintln!("kick at {q}, {} qw:", d.len());
                for x in d.iter().take(12) {
                    eprintln!("  {:08x} {:08x} {:08x} {:08x}", x[0], x[1], x[2], x[3]);
                }
            }
            for (q, d) in p.kicks.iter().take(3) {
                eprintln!("kick at {q}, {} qw:", d.len());
                for x in d.iter().take(6) {
                    eprintln!("  {:08x} {:08x} {:08x} {:08x}", x[0], x[1], x[2], x[3]);
                }
            }
        }
    }
}
