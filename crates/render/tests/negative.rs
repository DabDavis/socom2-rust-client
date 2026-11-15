//! Negative control for tests/frames.rs: the blend's A and B swapped in the GPU renderer
//! (`render::PLANT`) must drop the agreement with gs.c below what frames.rs accepts (95% of
//! pixels within 8), on a field whose agreement is above it without the plant. A test binary of
//! its own (the plant is process-wide). SKIPs without recordings or a GPU.

mod common;

use std::sync::atomic::Ordering;

#[test]
fn planted_blend_error_is_caught() {
    let recs = common::recordings();
    if recs.is_empty() {
        eprintln!("SKIP: no GS recordings");
        return;
    }
    let gpu = match render::GpuGs::new() {
        Ok(g) => std::rc::Rc::new(std::cell::RefCell::new(g)),
        Err(e) => {
            eprintln!("SKIP: {e}");
            return;
        }
    };
    let mut caught = 0;
    for rec in &recs {
        let Some(&f) = common::fields(rec).first() else { continue };
        render::PLANT.store(0, Ordering::Relaxed);
        let Some(good) = common::render_field(&gpu, rec, f) else { continue };
        render::PLANT.store(1, Ordering::Relaxed);
        let bad = common::render_field(&gpu, rec, f).unwrap();
        render::PLANT.store(0, Ordering::Relaxed);
        let (g, b) = (&good.buffers[0], &bad.buffers[0]);
        eprintln!(
            "{} {f} buffer {}: {:.2}% within 8 ({:.1} dB) -> planted {:.2}% ({:.1} dB)",
            rec.dir.display(),
            g.fbp,
            g.within * 100.0,
            g.psnr,
            b.within * 100.0,
            b.psnr
        );
        assert!(g.within >= 0.95, "unplanted, the field must pass");
        if b.within < 0.95 {
            caught += 1;
        }
    }
    assert!(caught > 0, "no recorded field caught the planted blend error");
}
