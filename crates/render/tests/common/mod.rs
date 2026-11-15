//! What the render tests share: finding recordings, replaying a field through the GPU renderer,
//! comparing and picturing frames.
#![allow(dead_code)]

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gs::Gs;
use gs::record::{Event, Field, Recording, State, read_ppm};

pub fn recordings() -> Vec<Recording> {
    let root = std::env::var_os("SOCOM_GS_RECORD")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/socom-gs"));
    let mut out = Vec::new();
    let mut dirs = vec![root];
    while let Some(d) = dirs.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        let mut has = false;
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else if p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("field_")) {
                has = true;
            }
        }
        if has {
            out.push(Recording::new(d));
        }
    }
    out.sort_by(|a, b| a.dir.cmp(&b.dir));
    out
}

pub fn fields(rec: &Recording) -> Vec<u32> {
    let limit: usize = std::env::var("GS_FIELDS").ok().and_then(|s| s.parse().ok()).unwrap_or(usize::MAX);
    rec.fields()
        .into_iter()
        .filter(|f| rec.state_path(*f).exists() && rec.state_path(f - 1).exists())
        .take(limit)
        .collect()
}

pub fn out_dir() -> PathBuf {
    let d = std::env::var_os("SOCOM_GS_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/socom-gs/sbs"));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A frame buffer the field drew into, as the GPU left it and as gs.c's memory has it.
pub struct BufferCmp {
    pub fbp: u32,
    pub fbw: u32,
    pub psm: u32,
    pub w: u32,
    pub h: u32,
    pub gsc: Vec<u8>,
    pub mine: Vec<u8>,
    pub within: f64,
    pub psnr: f64,
    /// against the CPU model's own software render (its own texture decode: where gs.c's cache
    /// sampled a drawn-into texture stale, this is the GS's answer)
    pub soft_within: f64,
    pub soft_psnr: f64,
}

/// (w, h, port, mine, within, psnr)
pub type Frame = (u32, u32, Vec<u8>, Vec<u8>, f64, f64);
/// per (FBP, FBW, PSM) drawn: kicks, lines the scissor reached
type Drawn = std::collections::BTreeMap<(u32, u32, u32), (u32, u32)>;

pub struct Rendered {
    /// every buffer drawn, largest first
    pub buffers: Vec<BufferCmp>,
    /// the port's own frame of the next field (the buffer this one drew, displayed), against the
    /// GPU's: (w, h, port, mine, within, psnr), when the next field's frame is recorded and shows
    /// a buffer this field drew
    pub frame: Option<Frame>,
    pub stats: render::Stats,
}

fn read_buf(mem: &gs::mem::LocalMem, fbp: u32, fbw: u32, psm: u32, w: u32, h: u32) -> Vec<u8> {
    let r = gs::display::DisplayRect {
        fbp,
        fbw,
        psm,
        dbx: 0,
        dby: 0,
        w,
        h,
    };
    gs::display::read_rgb(mem, &r)
}

/// One field: gs.c's state before it, its events through `Gs` with the GPU renderer on its kicks,
/// everything drawn written back; each buffer it drew against gs.c's memory after it, and the
/// port's frame of the next field against the same buffer.
pub fn render_field(gpu: &Rc<RefCell<render::GpuGs>>, rec: &Recording, f: u32) -> Option<Rendered> {
    let before = State::read(&rec.state_path(f - 1)).ok()?;
    let after = State::read(&rec.state_path(f)).ok()?;
    let field = Field::read(&rec.field_path(f)).ok()?;
    gpu.borrow_mut().reset();
    gpu.borrow_mut().stats = render::Stats::default();
    let mut g = Gs::new();
    before.apply(&mut g);
    let drawn: Rc<RefCell<Drawn>> = Default::default();
    {
        let c = gpu.clone();
        let d = drawn.clone();
        g.kick_hook = Some(Box::new(move |_n, kind, ctx, v, mem, clut| {
            let mut d = d.borrow_mut();
            let e = d.entry((ctx.fbp, ctx.fbw, ctx.fpsm)).or_insert((0, 0));
            e.0 += 1;
            e.1 = e.1.max((ctx.scy1 + 1) as u32);
            c.borrow_mut().kick(mem, clut, kind, ctx, v)
        }));
    }
    for e in &field.events {
        match e {
            Event::Data { path, words } => g.gif_feed(*path as usize & 3, words),
            Event::Kick1 => g.path1_kick(),
            Event::GifReset => g.gif_reset(),
            _ => {}
        }
    }
    g.kick_hook = None;
    let mut gpu = gpu.borrow_mut();
    gpu.sync(&mut g.mem);
    let mut am = gs::mem::LocalMem::new();
    am.load(&after.mem);
    // the CPU model's own software render of the field
    let mut soft = Gs::new();
    before.apply(&mut soft);
    soft.rasterize = true;
    let mut pr = before.privr;
    gs::record::replay(&mut soft, &field, &mut pr);
    let mut buffers = Vec::new();
    for (&(fbp, fbw, psm), &(_n, rows)) in drawn.borrow().iter() {
        let (w, h) = (fbw * 64, rows.min(render::ROWS));
        let gsc = read_buf(&am, fbp, fbw, psm, w, h);
        let mine = read_buf(&g.mem, fbp, fbw, psm, w, h);
        let (within, psnr) = compare(&gsc, &mine, 8);
        let (soft_within, soft_psnr) = compare(&read_buf(&soft.mem, fbp, fbw, psm, w, h), &mine, 8);
        buffers.push(BufferCmp {
            fbp,
            fbw,
            psm,
            w,
            h,
            gsc,
            mine,
            within,
            psnr,
            soft_within,
            soft_psnr,
        });
    }
    buffers.sort_by_key(|b| std::cmp::Reverse(b.w * b.h));
    // the next field's frame, if it shows a buffer this field drew
    let mut frame = None;
    if let (Ok((w, h, port)), Ok(next)) = (read_ppm(&rec.frame_path(f + 1)), Field::read(&rec.field_path(f + 1)))
        && let Some(r) = next.vsync().and_then(|v| gs::display::rect(&v.privr))
        && (r.w, r.h) == (w, h)
        && drawn.borrow().contains_key(&(r.fbp, r.fbw, r.psm))
    {
        let mine = gs::display::read_rgb(&g.mem, &r);
        let (within, psnr) = compare(&port, &mine, 8);
        frame = Some((w, h, port, mine, within, psnr));
    }
    Some(Rendered {
        buffers,
        frame,
        stats: gpu.stats,
    })
}

/// The share of pixels equal in every channel.
pub fn exact(a: &[u8], b: &[u8]) -> f64 {
    a.chunks(3).zip(b.chunks(3)).filter(|(p, q)| p == q).count() as f64 / (a.len() / 3) as f64
}

/// The share of pixels whose every channel is within `tol`, and the PSNR over all channels.
pub fn compare(a: &[u8], b: &[u8], tol: i32) -> (f64, f64) {
    let n = a.len() / 3;
    let mut ok = 0;
    let mut se = 0f64;
    for (p, q) in a.chunks(3).zip(b.chunks(3)) {
        let mut good = true;
        for k in 0..3 {
            let d = p[k] as i32 - q[k] as i32;
            se += (d * d) as f64;
            good &= d.abs() <= tol;
        }
        ok += good as usize;
    }
    let mse = se / (3 * n) as f64;
    (
        ok as f64 / n as f64,
        if mse == 0.0 {
            f64::INFINITY
        } else {
            10.0 * (255.0 * 255.0 / mse).log10()
        },
    )
}

/// port | mine | |difference| x 4, as a PNG.
pub fn side_by_side(path: &Path, w: u32, h: u32, a: &[u8], b: &[u8]) {
    let mut img = vec![0u8; (w * 3 * h * 3) as usize];
    for y in 0..h as usize {
        for x in 0..w as usize {
            let s = (y * w as usize + x) * 3;
            for k in 0..3 {
                let row = y * (w as usize * 3) * 3;
                img[row + x * 3 + k] = a[s + k];
                img[row + (w as usize + x) * 3 + k] = b[s + k];
                img[row + (2 * w as usize + x) * 3 + k] = ((a[s + k] as i32 - b[s + k] as i32).abs() * 4).min(255) as u8;
            }
        }
    }
    let f = std::fs::File::create(path).unwrap();
    let mut e = png::Encoder::new(std::io::BufWriter::new(f), w * 3, h);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(&img).unwrap();
}
