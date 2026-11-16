//! The front end's reference (socom2-native-port's `tools/fe_record.sh`: the game run on a scripted
//! pad, its GS recorded over a window per screen) drawn by this side's GS: each recorded field
//! replayed from the state before its window through `gs` (gs.c's rasteriser model, its own texture
//! decode), the displayed frame read out as frames.c reads it, and written beside the port's own
//! frame with their difference (x4): port | gs | diff, one PNG per field, plus the share of pixels
//! within 8 levels. The screen each field shows is the run log's `[ui] screen` before it.
//!   cargo run --release -p ui --example fe_frames -- REC_DIR OUT_DIR
//! Game-derived output: keep OUT_DIR outside every repository (e.g. ~/.cache/socom-fe/shots).
use gs::Gs;
use gs::record::{Event, Field, Priv, Recording, State, read_ppm, replay};
use ui::assets::{RdrArchives, TexLibs};
use ui::design::{Design, Spec};
use ui::font::Font;
use ui::string::{self, Screen, Statics, Str};

/// The words of a string's GIF data this side writes in full (the GIF tag; per piece both colours,
/// both UVs' U and V, both corners' X and Y halves): (offset from the tag, mask) -- the rest is the
/// scratchpad's history (UV's upper pair, the first corner's Z and ADC, the halves above X and Y)
/// and the second corner's Z, the node's depth.
fn written(nq: usize) -> Vec<(usize, u32)> {
    let mut v: Vec<(usize, u32)> = (0..4).map(|w| (w, !0)).collect();
    let mut q = 1;
    while q + 6 <= nq {
        let b = q * 4;
        v.extend((0..4).map(|w| (b + w, !0)));
        v.extend([(b + 4, !0), (b + 5, !0), (b + 8, 0xFFFF), (b + 9, 0xFFFF)]);
        v.extend((12..16).map(|w| (b + w, !0)));
        v.extend([(b + 16, !0), (b + 17, !0), (b + 20, 0xFFFF), (b + 21, 0xFFFF)]);
        q += 6;
    }
    v
}

/// The screen's TEXT objects (not a child's: their place is the parent's node's) built by this side
/// at the design's XPOS/YPOS with the spec's scale, colour, justification and font, and each one's
/// GIF data looked for in the field's PATH2 words: found or not. A probe, not a reference: the
/// game places the string through its node's matrix (RenderUiNode), which this side has not written.
fn probe_texts(
    design: &Design,
    fonts: &gamez::rdr::Value,
    libs: &TexLibs,
    tables: &ui::loc::Tables,
    scr: &Screen,
    path2: &[u32],
) -> (usize, usize, Vec<String>) {
    let (mut found, mut tried, mut missed) = (0, 0, vec![]);
    let menu_font = Font::load(fonts, &design.font, &|n| libs.font_tex(n));
    for o in design.controls.iter().chain(&design.objects) {
        let Spec::Text {
            caption,
            scale,
            font,
            hcentered,
            right,
            color,
        } = &o.spec
        else {
            continue;
        };
        if !o.child_of.is_empty() || o.uivar {
            continue;
        }
        let f = match font {
            Some(n) => Font::load(fonts, n, &|n| libs.font_tex(n)),
            None => menu_font.clone(),
        };
        let Some(f) = f else { continue };
        let text: Vec<u8> = if caption.first() == Some(&b'_') {
            tables.string(tables.id(caption) as i32).to_vec()
        } else {
            caption.clone()
        };
        let mut s = Str::load(*scale, &text, &f, o.x as f32, o.y as f32);
        s.centered = *hcentered;
        s.right = *right;
        s.color[0] = color[0];
        s.color[1] = color[1];
        s.color[2] = color[2];
        let mut spr = pkt::spr::Spr::new();
        let mut st = Statics { prim: 0x15E };
        if string::make_packet(&mut s, &f, scr, &mut st, &mut spr, 0).is_err() {
            continue;
        }
        tried += 1;
        let mut all = true;
        for k in spr.take() {
            // the GIF data: past the texture's ref (if any) and the cnt tag
            let at = if k[0][0].bits() >> 28 == 3 { 2 } else { 1 };
            let words: Vec<u32> = k[at..].iter().flat_map(|q| q.iter().map(|w| w.bits())).collect();
            let want = written(k.len() - at);
            let hit = (0..path2.len().saturating_sub(words.len()) + 1)
                .step_by(4)
                .any(|i| want.iter().all(|&(o, m)| path2[i + o] & m == words[o] & m));
            all &= hit;
        }
        if all {
            found += 1;
        } else {
            missed.push(String::from_utf8_lossy(&o.name).to_string());
        }
    }
    (found, tried, missed)
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (dir, out) = (&a[1], std::path::PathBuf::from(&a[2]));
    std::fs::create_dir_all(&out).unwrap();
    let rec = Recording::new(dir);
    let log = std::fs::read(format!("{dir}/run.log")).unwrap_or_default();
    let screens: Vec<(u32, String)> = String::from_utf8_lossy(&log)
        .lines()
        .filter_map(|l| {
            let l = l.strip_prefix("[ui] screen ")?;
            let (name, rest) = l.split_once(" (frame ")?;
            Some((rest.trim_end_matches(')').parse().ok()?, name.to_string()))
        })
        .collect();
    let disc = oracle::disc().expect("the disc");
    let mut files = gamez::files::Files::new(disc);
    let arch = RdrArchives::front_end(&mut files);
    let fonts = arch.read("fonts.rdr").expect("fonts.rdr");
    let libs = TexLibs::font_library(&mut files);
    let mut tables = ui::loc::Tables::default();
    tables.load(&mut files, "UIMn", 0);
    let scr = Screen {
        topx: 1728.0,
        topy: 1824.0,
        xpixel: 1.0,
        ypixel: 1.0,
        yoffset: [0.0; 2],
    };
    let fields = rec.fields();
    let mut g: Option<Gs> = None;
    let mut last = 0;
    for &f in &fields {
        if g.is_none() || f != last + 1 {
            let Ok(st) = State::read(&rec.state_path(f - 1)) else { continue };
            let mut ng = Gs::new();
            st.apply(&mut ng);
            ng.rasterize = true;
            g = Some(ng);
        }
        last = f;
        let gs = g.as_mut().unwrap();
        let field = Field::read(&rec.field_path(f)).unwrap();
        let mut pr = Priv::default();
        replay(gs, &field, &mut pr);
        let Some(r) = gs::display::rect(&pr) else { continue };
        let mine = gs::display::read_rgb(&gs.mem, &r);
        let Ok((pw, ph, port)) = read_ppm(&rec.frame_path(f)) else {
            continue;
        };
        if (pw, ph) != (r.w, r.h) {
            println!("field {f}: the port's frame is {pw}x{ph}, this side's {}x{}", r.w, r.h);
            continue;
        }
        let (w, h) = (r.w as usize, r.h as usize);
        let mut img = vec![0u8; w * 3 * h * 3];
        let mut close = 0;
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 3;
                let mut worst = 0;
                for c in 0..3 {
                    let d = (port[i + c] as i32 - mine[i + c] as i32).unsigned_abs();
                    worst = worst.max(d);
                    let row = y * w * 3 * 3;
                    img[row + x * 3 + c] = port[i + c];
                    img[row + (w + x) * 3 + c] = mine[i + c];
                    img[row + (2 * w + x) * 3 + c] = (d * 4).min(255) as u8;
                }
                if worst <= 8 {
                    close += 1;
                }
            }
        }
        let screen = screens.iter().rev().find(|(at, _)| *at <= f).map_or("?", |s| s.1.as_str());
        let path2: Vec<u32> = field
            .events
            .iter()
            .filter_map(|e| {
                if let Event::Data { path: 2, words } = e {
                    Some(words.clone())
                } else {
                    None
                }
            })
            .flatten()
            .collect();
        if let Some(d) = arch.read(screen).and_then(|r| Design::load(&r)) {
            let (found, tried, missed) = probe_texts(&d, &fonts, &libs, &tables, &scr, &path2);
            println!("field {f} ({screen}): {found} of {tried} TEXT objects' string packets found in PATH2; not: {missed:?}");
        }
        let name = out.join(format!("field_{f:06}_{}.png", screen.trim_end_matches(".rdr")));
        let file = std::fs::File::create(&name).unwrap();
        let mut e = png::Encoder::new(std::io::BufWriter::new(file), (w * 3) as u32, h as u32);
        e.set_color(png::ColorType::Rgb);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().unwrap().write_image_data(&img).unwrap();
        println!(
            "field {f} ({screen}): {:.3}% of {} pixels within 8 -> {}",
            100.0 * close as f64 / (w * h) as f64,
            w * h,
            name.display()
        );
    }
}
