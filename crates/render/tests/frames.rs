//! The GPU renderer held to the port's own frames: every recorded field (`PLAT_GS_RECORD`, see
//! crates/gs/tests/recorded.rs for where recordings are found) replayed from gs.c's state before
//! it, its draws rendered by `GpuGs` and written back into memory; then every buffer the field
//! drew is compared with gs.c's memory after it, and the port's own frame of the next field (the
//! buffer this field drew, displayed: the game double-buffers, so frame F shows field F-1's
//! drawing) with the same buffer read out as frames.c reads it -- per field the share of pixels
//! within 8 levels in every channel and the PSNR. Side-by-side PNGs (port | wgpu | difference x4) go to `$SOCOM_GS_OUT` (default
//! `$HOME/.cache/socom-gs/sbs`). SKIPs without recordings or without a GPU adapter that has
//! dual-source blending and blendable float32 targets (`$SOCOM_WGPU_ADAPTER` picks one by name).
//! `GS_FIELDS=n` limits each recording to its first n fields.

mod common;

#[test]
fn recorded_frames_agree_with_the_port() {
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
    eprintln!("adapter: {}", gpu.borrow().adapter_name);
    let out = common::out_dir();
    let mut worst: Vec<(String, f64)> = Vec::new();
    for rec in &recs {
        eprintln!("{}:", rec.dir.display());
        let name = rec.dir.file_name().unwrap().to_string_lossy().to_string();
        for f in common::fields(rec) {
            let Some(r) = common::render_field(&gpu, rec, f) else { continue };
            for b in &r.buffers {
                eprintln!(
                    "  field {f} buffer {}/{}/{:#x} {}x{}: {:.2}% within 8 of gs.c's ({:.2}% exact), PSNR {:.1} dB; of the model's own software render {:.2}%, {:.1} dB",
                    b.fbp,
                    b.fbw,
                    b.psm,
                    b.w,
                    b.h,
                    b.within * 100.0,
                    common::exact(&b.gsc, &b.mine) * 100.0,
                    b.psnr,
                    b.soft_within * 100.0,
                    b.soft_psnr
                );
                // a buffer gs.c drew from a stale texture is held to the model's own render
                worst.push((format!("{name} {f} buffer {}", b.fbp), b.within.max(b.soft_within)));
            }
            let s = &r.stats;
            eprintln!(
                "    {} kicks, {} passes, {} batches, {} write-backs, {} textures from buffers, {} merges, {} approximated",
                s.kicks, s.passes, s.batches, s.writebacks, s.tex_from_buffers, s.merges, s.approximated
            );
            if let Some((w, h, port, mine, within, psnr)) = &r.frame {
                let sbs = out.join(format!("{name}_{f:06}.png"));
                common::side_by_side(&sbs, *w, *h, port, mine);
                eprintln!(
                    "    the port's frame {} (this field's buffer, displayed): {:.2}% within 8 ({:.2}% exact), PSNR {psnr:.1} dB -> {}",
                    f + 1,
                    within * 100.0,
                    common::exact(port, mine) * 100.0,
                    sbs.display()
                );
                worst.push((format!("{name} {f} frame"), *within));
            } else if let Some(b) = r.buffers.first() {
                let sbs = out.join(format!("{name}_{f:06}_buf{}.png", b.fbp));
                common::side_by_side(&sbs, b.w, b.h, &b.gsc, &b.mine);
            }
        }
    }
    worst.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
    if let Some((n, w)) = worst.first() {
        eprintln!("worst field: {n} at {:.2}%", w * 100.0);
        assert!(*w > 0.95, "a field agrees with the port's frame on fewer than 95% of its pixels");
    }
}
