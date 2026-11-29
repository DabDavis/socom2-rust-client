//! The frame's speed-ups change nothing the GS ends with: `world_frame` with the GS on its own
//! thread (`Pipeline::set_threaded`) and its repeated transfers skipped (`gs::Gs::skip_transfers`)
//! against one thread feeding every transfer, frame after frame from a moving camera, the GS's
//! whole state compared after each: its 4 MiB of local memory (the frames drawn into it by the
//! software rasteriser, `gs::soft`), its registers, the CLUT buffer and the frame's counts. No
//! GPU: the CPU GS alone. The disc (and the overlays it decrypts) needed,
//! else SKIP. `THREAD_MAPS` ("mp1,m51,mp2" by default, or "all"), `THREAD_FRAMES` (6).

use client::camera::Fly;
use client::pipeline::Pipeline;

#[test]
fn threaded_and_skipping_frames_leave_the_gs_as_one_thread_does() {
    let Some(mut disc) = oracle::disc() else {
        eprintln!("SKIP: no disc");
        return;
    };
    let ovl = overlay::overlays(&mut disc).expect("the overlays");
    let mut all: Vec<String> = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .filter(|p| p.ends_with(".zdb") && !p.ends_with("apache00.zdb"))
        .collect();
    all.sort();
    let want = std::env::var("THREAD_MAPS").unwrap_or_else(|_| "mp1,m51,mp2".into());
    let maps: Vec<String> = all
        .into_iter()
        .filter(|p| want == "all" || want.split(',').any(|n| p.rsplit('/').next().unwrap().trim_end_matches(".zdb") == n))
        .collect();
    let frames: u32 = std::env::var("THREAD_FRAMES").ok().and_then(|s| s.parse().ok()).unwrap_or(6);
    let mut f = gamez::files::Files::new(disc);
    let (mut compared, mut skipped, mut fails) = (0, 0u64, vec![]);
    let mut control_caught = 0;
    for game in &maps {
        let db = game.rsplit('/').next().unwrap().trim_end_matches(".zdb").to_string();
        f.mount(Some(game)).unwrap();
        let mut e = gamez::world::Engine::new();
        let w = e.load_world(&mut f, &db).flatten().expect("LoadWorld");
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
        let mut cam = Fly::looking([c[0] - 300.0, c[1] + 120.0, c[2] - 300.0], c);
        let mk = || {
            let mut p = Pipeline::new(&ovl).unwrap();
            // drawn in software (gs.c's rasteriser): memory holds the frames too
            p.gs.rasterize = true;
            let t = client::textures::TexMgr::new(&e.assets, None).expect("the texture manager"); // the constructor's boundaries: both sides alike
            p.set_textures(Box::new(t), &e.assets);
            p
        };
        let (mut one, mut two) = (mk(), mk());
        one.gs.skip_transfers = false;
        // SAFETY: no kick hook
        unsafe { two.set_threaded(true) };
        for fr in 0..frames {
            // in towards the centre, turning
            let fw = cam.forward();
            for (e, f) in cam.eye.iter_mut().zip(fw) {
                *e += f * 10.0;
            }
            cam.yaw += 15.0;
            let m = cam.matrix();
            let a = one.world_frame(&w, &e.assets, &m, 0.0, u32::MAX);
            let b = two.world_frame(&w, &e.assets, &m, 0.0, u32::MAX);
            two.settle();
            let mut why = vec![];
            if one.gs.mem.bytes != two.gs.mem.bytes {
                let n = one.gs.mem.bytes.iter().zip(&two.gs.mem.bytes).filter(|(x, y)| x != y).count();
                why.push(format!("memory ({n} bytes)"));
            }
            if one.gs.regs != two.gs.regs {
                why.push("registers".into());
            }
            if one.gs.clut.c32 != two.gs.clut.c32 || one.gs.clut.c16 != two.gs.clut.c16 {
                why.push("CLUT".into());
            }
            if (a.xgkicks, a.gif_qw, a.tex_qw, a.vu_pairs) != (b.xgkicks, b.gif_qw, b.tex_qw, b.vu_pairs) {
                why.push("counts".into());
            }
            compared += 1;
            if !why.is_empty() {
                fails.push(format!("{db} frame {fr}: {}", why.join(", ")));
            }
        }
        skipped += two.gs.xfers_skipped;
        assert_eq!(one.gs.xfers_skipped, 0);
        // negative control: one more frame from a camera turned 1 degree on one side only (a map
        // whose default camera sees nothing draws the same either way: not every map catches it)
        let m = cam.matrix();
        cam.yaw += 1.0;
        one.world_frame(&w, &e.assets, &m, 0.0, u32::MAX);
        two.world_frame(&w, &e.assets, &cam.matrix(), 0.0, u32::MAX);
        two.settle();
        if one.gs.mem.bytes != two.gs.mem.bytes {
            control_caught += 1;
        } else {
            eprintln!("{db}: the control frame did not differ");
        }
        eprintln!("{db}: {frames} frames compared, {} transfers skipped", two.gs.xfers_skipped);
    }
    eprintln!(
        "{compared} frames on {} maps: {} differ; {skipped} transfers skipped; the camera turned 1 degree caught on {control_caught} of {} maps",
        maps.len(),
        fails.len(),
        maps.len()
    );
    for x in &fails {
        eprintln!("  {x}");
    }
    assert!(fails.is_empty(), "the threaded, skipping frame differs");
    assert!(maps.is_empty() || skipped > 0, "no transfer was skipped: the check checks nothing");
    assert!(
        maps.is_empty() || control_caught * 2 >= maps.len(),
        "the negative control was not caught"
    );
}

/// The mission's frame (`--play`'s: RenderWorld, the HUD's AlphaEnable and FIFO phases around a 2D
/// pass, the swap) queued to the GS thread against the same calls on one thread: the GS's state
/// compared every second frame (the frames between left in flight). `THREAD_MAPS` as above.
#[test]
fn threaded_mission_frames_leave_the_gs_as_one_thread_does() {
    let Some(mut disc) = oracle::disc() else {
        eprintln!("SKIP: no disc");
        return;
    };
    let ovl = overlay::overlays(&mut disc).expect("the overlays");
    let want = std::env::var("THREAD_MAPS").unwrap_or_else(|_| "m51".into());
    let paths: Vec<String> = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).collect();
    let mut f = gamez::files::Files::new(disc);
    let frames: u32 = std::env::var("THREAD_FRAMES").ok().and_then(|s| s.parse().ok()).unwrap_or(6);
    let (mut compared, mut fails, mut caught) = (0, vec![], 0);
    let names: Vec<String> = if want == "all" {
        let mut v: Vec<String> = paths
            .iter()
            .filter(|p| p.ends_with(".zdb") && !p.ends_with("apache00.zdb"))
            .map(|p| p.rsplit('/').next().unwrap().trim_end_matches(".zdb").to_string())
            .collect();
        v.sort();
        v
    } else {
        want.split(',').map(str::to_string).collect()
    };
    for db in names.iter().map(String::as_str) {
        let game = paths.iter().find(|p| p.ends_with(&format!("/{db}.zdb"))).expect("the map");
        f.mount(Some(game)).unwrap();
        let mut e = gamez::world::Engine::new();
        let w = e.load_world(&mut f, db).flatten().expect("LoadWorld");
        let mut cam = Fly::looking([619.0, 20.0, 470.0], [619.0, 15.0, 570.0]);
        let mk = || {
            let mut p = Pipeline::new(&ovl).unwrap();
            p.gs.rasterize = true;
            let t = client::textures::TexMgr::new(&e.assets, None).expect("the texture manager");
            p.set_textures(Box::new(t), &e.assets);
            p
        };
        let (mut one, mut two, mut three) = (mk(), mk(), mk());
        // SAFETY: no kick hook
        unsafe { two.set_threaded(true) };
        // (lane vujit2) VIF1/VU1 on a thread of their own as well
        unsafe {
            three.set_threaded(true);
            three.set_vu_threaded(true);
        }
        // a 2D pass's words: the z-write packets (DMA references into the image) as feed_vif takes them
        let frame = |p: &mut Pipeline, m: &[f32; 16]| {
            let st = p.render_world(&w, &e.assets, m, 0.0, u32::MAX);
            let par = (st.world_result & 1) as usize;
            p.ztest_on_write(false);
            p.fifo_phase(&e.assets, 13, par, true);
            p.fifo_phase(&e.assets, 12, par ^ 1, false);
            p.fifo_phase(&e.assets, 14, 0, true);
            p.fifo_phase(&e.assets, 13, par, false);
            p.fifo_load_phase0(&e.assets);
            p.fifo_phase(&e.assets, 14, 0, false);
            p.ztest_on_write(true);
            p.swap(true, true);
            (st.xgkicks, st.gif_qw, st.vu_pairs)
        };
        for fr in 0..frames {
            let fw = cam.forward();
            for (e, f) in cam.eye.iter_mut().zip(fw) {
                *e += f * 10.0;
            }
            cam.yaw += 15.0;
            let m = cam.matrix();
            let a = frame(&mut one, &m);
            let b = frame(&mut two, &m);
            frame(&mut three, &m);
            if a != b {
                fails.push(format!("{db} frame {fr}: counts"));
            }
            if fr % 2 == 0 {
                continue;
            }
            two.settle();
            three.settle();
            compared += 1;
            if one.gs.mem.bytes != two.gs.mem.bytes || one.gs.regs != two.gs.regs || one.gs.clut.c32 != two.gs.clut.c32 {
                fails.push(format!("{db} frame {fr}: the GS's state"));
            }
            if one.gs.mem.bytes != three.gs.mem.bytes || one.gs.regs != three.gs.regs || one.gs.clut.c32 != three.gs.clut.c32 {
                fails.push(format!("{db} frame {fr}: the GS's state (VU1 threaded)"));
            }
            if one.vu.mem != three.vu.mem || one.vif.top != three.vif.top {
                fails.push(format!("{db} frame {fr}: VU1's memory (VU1 threaded)"));
            }
        }
        // negative control: one frame more on one side only
        let m = cam.matrix();
        frame(&mut two, &m);
        two.settle();
        if one.gs.mem.bytes != two.gs.mem.bytes {
            caught += 1;
        } else {
            eprintln!("{db}: the control (one frame more) did not differ");
        }
    }
    assert!(
        caught * 2 >= names.len(),
        "the negative control was caught on {caught} of {} maps",
        names.len()
    );
    eprintln!("{compared} mission frames compared: {} differ", fails.len());
    for x in &fails {
        eprintln!("  {x}");
    }
    assert!(fails.is_empty(), "the threaded mission frame differs");
}
