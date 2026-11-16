//! Which node draws a pixel: `cargo run --release -p client --example probe -- MAP CAMERA X Y`
//! (CAMERA 0-2: tests/image.rs's cameras, 0 the viewer's default). The frame is drawn twice on the
//! CPU GS model (the picture tests/image.rs holds to the port's GS); on the second, every draw that
//! changes the displayed pixel is printed with its RenderWorld kick, and op 17's trace (the port's
//! walk: the same kicks) names the atom / node / visual that kick belongs to.

use client::pipeline::Pipeline;
use std::cell::{Cell, RefCell};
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

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (map, ci, px, py) = (
        a[0].to_ascii_lowercase(),
        a[1].parse::<usize>().unwrap(),
        a[2].parse::<i32>().unwrap(),
        a[3].parse::<i32>().unwrap(),
    );
    let mut disc = oracle::disc().expect("the disc");
    let ovl = overlay::overlays(&mut disc).expect("the overlays");
    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with(&format!("/{map}.zdb")))
        .expect("no such map");
    let mut f = gamez::files::Files::new(oracle::disc().unwrap());
    f.mount(Some(&game)).unwrap();
    let mut e = gamez::world::Engine::new();
    let w = e.load_world(&mut f, &map).flatten().expect("LoadWorld refused");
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
    let cams = [
        (look([c[0] - 300.0, c[1] + 120.0, c[2] - 300.0], c), 0),
        (
            look([c[0] + 40.0, c[1] + 15.0, c[2] + 25.0], [c[0] + 400.0, c[1], c[2] - 300.0]),
            u32::MAX,
        ),
        (look([c[0] + 200.0, c[1] + 400.0, c[2] + 10.0], [c[0], c[1], c[2]]), u32::MAX),
    ];
    let (mut cam, mut regions) = cams[ci];
    // PROBE_DOWN=y: straight down from the camera's x, z at height y (the outdoors and every region)
    if let Some(y) = std::env::var("PROBE_DOWN").ok().and_then(|v| v.parse::<f32>().ok()) {
        let (x, z) = (cam[12], cam[14]);
        cam = look([x, y, z], [x, y - 100.0, z + 1.0]);
        regions = u32::MAX;
    }
    {
        // where the camera stands on the world's grid: its cell and that cell's atoms
        let g = &w.cells;
        let (ix, iz) = (
            ((cam[12] - g.origin[0]) / g.dim).floor() as i32,
            ((cam[14] - g.origin[2]) / g.dim).floor() as i32,
        );
        let at = (ix >= 0 && iz >= 0 && ix < g.cx && iz < g.cy).then(|| &g.cells[(iz * g.cx + ix) as usize]);
        let used = g.cells.iter().filter(|c| !c.atoms.is_empty()).count();
        println!(
            "eye {:?}; atoms' centre {c:?}; grid origin {:?} cell {} x {} by {}, {used} with atoms; the eye in cell ({ix},{iz}): {:?} atoms",
            &cam[12..15],
            g.origin,
            g.dim,
            g.cx,
            g.cy,
            at.map(|c| c.atoms.len())
        );
        if let Ok(fr) = pkt::frame::Frame::new(&w, &e.assets, &cam, 0.0, regions) {
            let p = &fr.cam.p;
            println!(
                "camera: near {} mid {} far {}; fog colour {:?} near {} far {} mid {} A {} B {} density {} top {} bottom {}; flags {:#010x}",
                p[10],
                p[11],
                p[12],
                &p[4..8],
                p[25],
                p[26],
                p[27],
                p[28],
                p[29],
                p[30],
                p[31],
                p[32],
                p[35].to_bits()
            );
        }
        println!("dyntex.rdr boundary {:?}", gamez::world::dyntex_boundary(&mut f, &map));
        if std::env::var_os("PROBE_EYE_ONLY").is_some() {
            return;
        }
    }
    let trace = oracle::Oracle::open().and_then(|mut o| {
        o.package(&game);
        o.world(&map).filter(|r| r.0)?;
        o.render_world(&cam, 0.0, 0, regions, 1).map(|t| t.trace)
    });
    let mut p = Pipeline::new(&ovl).unwrap();
    p.set_textures(
        Box::new(client::textures::TexMgr::new(&e.assets, gamez::world::dyntex_boundary(&mut f, &map)).unwrap()),
        &e.assets,
    );
    p.gs.rasterize = true;
    p.world_frame(&w, &e.assets, &cam, 0.0, regions);
    let cur = Rc::new(Cell::new(usize::MAX));
    let hits: Rc<RefCell<Vec<String>>> = Default::default();
    let last = Rc::new(Cell::new((u32::MAX, u64::MAX, String::new())));
    {
        let cur = cur.clone();
        p.kick_probe = Some(Box::new(move |k| cur.set(k)));
    }
    {
        let (cur, hits, last) = (cur.clone(), hits.clone(), last.clone());
        let lastd: Rc<RefCell<(u32, String)>> = Rc::new(RefCell::new((u32::MAX, String::new())));
        p.gs.kick_hook = Some(Box::new(move |_n, kind, ctx, v, mem, _clut| {
            // the pixel as the previous draw left it (in that draw's buffer)
            let mut ld = lastd.borrow_mut();
            if ld.0 != u32::MAX {
                let now = mem.read_pixel(0, ld.0, 10, px, py) as u64 | (mem.read_pixel(ctx.zpsm, ctx.zbp, 10, px, py) as u64) << 32;
                let (fbp, before, ref what) = last.take();
                if fbp == ld.0 && now != before {
                    hits.borrow_mut().push(format!("{what} -> z|rgba {now:#018x}"));
                }
            }
            let before = mem.read_pixel(0, ctx.fbp, 10, px, py) as u64 | (mem.read_pixel(ctx.zpsm, ctx.zbp, 10, px, py) as u64) << 32;
            let what = format!(
                "kick {} {kind:?} fbp {} tme {} tex0 {:?} rgba ({},{},{},{}) z {} xy ({},{}) ({},{}) ({},{})",
                cur.get() as i64,
                ctx.fbp,
                ctx.tme,
                ctx.tme.then(|| {
                    let t = &ctx.tex;
                    if let Some(x) = ctx.texture.as_ref() {
                        let out = std::path::PathBuf::from(std::env::var_os("HOME").unwrap())
                            .join(format!(".cache/socom-view/imgcheck/tex_{:x}_{:x}.png", t.tbp, t.psm));
                        let rgba: Vec<u8> =
                            x.px.iter()
                                .flat_map(|p| [*p as u8, (*p >> 8) as u8, (*p >> 16) as u8, 255])
                                .collect();
                        let f = std::fs::File::create(&out).unwrap();
                        let mut en = png::Encoder::new(std::io::BufWriter::new(f), x.w, x.h);
                        en.set_color(png::ColorType::Rgba);
                        en.write_header().unwrap().write_image_data(&rgba).unwrap();
                    }
                    format!(
                        "tbp {:#x} tbw {} psm {:#x} tw {} th {} tcc {} tfx {} cpsm {:#x} ate {} atst {} aref {} abe {} fge {}",
                        t.tbp, t.tbw, t.psm, t.tw, t.th, t.tcc, t.tfx, t.cpsm, ctx.ate, ctx.atst, ctx.aref, ctx.abe, ctx.fge
                    )
                }),
                v[0].r,
                v[0].g,
                v[0].b,
                v[0].a,
                v[0].z,
                v[0].x >> 4,
                v[0].y >> 4,
                v[1].x >> 4,
                v[1].y >> 4,
                v[2].x >> 4,
                v[2].y >> 4
            );
            last.set((ctx.fbp, before, what.clone()));
            *ld = (ctx.fbp, what);
        }));
    }
    p.world_frame(&w, &e.assets, &cam, 0.0, regions);
    p.gs.kick_hook = None;
    let shown = p.display().map(|r| p.gs.mem.read_pixel(r.psm, r.fbp, r.fbw, px, py));
    println!("{map} camera {ci} pixel ({px},{py}): displayed {shown:x?}");
    for h in hits.borrow().iter() {
        println!("  {h}");
        if let (Some(t), Some(k)) = (trace.as_ref(), h.split(' ').nth(1).and_then(|s| s.parse::<u32>().ok())) {
            let names: Vec<String> = t
                .iter()
                .filter(|e| e.1 <= k && e.0 <= 5)
                .rev()
                .take(3)
                .map(|e| format!("{}:{}", e.0, String::from_utf8_lossy(e.2.as_deref().unwrap_or(b""))))
                .collect();
            println!("    trace: {names:?}");
        }
    }
    // the world buffer's textures as the frame's selects place them (a TBP to look up: $PROBE_TBP)
    if let Some(tbp) = std::env::var("PROBE_TBP")
        .ok()
        .and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok())
    {
        let mut m = texmgr::TexManager::new(&e.assets, gamez::world::dyntex_boundary(&mut f, &map)).unwrap();
        let b = m.phase_buf(0, 0);
        m.load(b);
        m.update_selects(b).unwrap();
        for t in &m.tex {
            let tb = (t.tex0 & 0x3FFF) as u32;
            if tb == tbp || t.gsaddr == tbp {
                println!(
                    "  texture {:?} {} {}x{} format {} gsaddr {:#x} tex0 {:#x} lib {:?} pal {:?}",
                    String::from_utf8_lossy(&t.name),
                    t.gs_words,
                    t.width,
                    t.height,
                    t.format,
                    t.gsaddr,
                    t.tex0,
                    t.lib,
                    t.palette
                );
            }
        }
    }
    // a node's visuals' textures by name ($PROBE_NODE), wherever it is in the tree or the landmarks
    if let Ok(want) = std::env::var("PROBE_NODE") {
        fn walk(n: &gamez::node::Node, want: &str, e: &gamez::world::Engine, depth: usize) {
            let hit = String::from_utf8_lossy(&n.name).eq_ignore_ascii_case(want);
            if hit {
                println!(
                    "node {:?} model {:?}: {} visuals, {} children",
                    String::from_utf8_lossy(&n.name),
                    n.model_name.as_deref().map(String::from_utf8_lossy),
                    n.visuals.len(),
                    n.children.len()
                );
                for v in &n.visuals {
                    let v = v.borrow();
                    let names: Vec<String> = v
                        .textures
                        .iter()
                        .map(|&id| {
                            let l = &e.assets.libs[(id >> 16) as usize];
                            format!(
                                "{}/{}",
                                String::from_utf8_lossy(&l.name),
                                String::from_utf8_lossy(&l.textures[(id & 0xFFFF) as usize])
                            )
                        })
                        .collect();
                    println!(
                        "  visual key {:?} ty {} vtype {} textures {names:?} details {:?}",
                        String::from_utf8_lossy(&v.key),
                        v.ty,
                        v.vtype,
                        v.detail_tex
                    );
                }
            }
            for c in &n.children {
                walk(c, want, e, depth + 1);
            }
        }
        walk(&w.tree, &want, &e, 0);
        for l in &w.landmarks {
            walk(l, &want, &e, 0);
        }
    }
}
