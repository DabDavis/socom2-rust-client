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
use ui::design::Design;
use ui::font::Font;
use ui::menu::{Menu, Packet, Paint};
use ui::string::{self, Screen, Statics};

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
/// Where a packet's words sit in the PATH2 data from `from` on (the mask's words compared).
fn find(path2: &[u32], words: &[u32], want: &[(usize, u32)], from: usize) -> Option<usize> {
    if path2.len() < words.len() {
        return None;
    }
    (from..path2.len() - words.len() + 1)
        .step_by(4)
        .find(|&i| want.iter().all(|&(o, m)| path2[i + o] & m == words[o] & m))
}

/// The menu built from the design and walked as CMenuState::Tick does (the backplane, then the
/// foreplane); each draw's packet looked for in the field's PATH2 data in the walk's order.
/// (found in order, found out of order, missing, not modelled)
fn probe_menu(menu: &Menu, paint: &Paint, path2: &[u32], verbose: bool) -> [usize; 4] {
    let mut n = [0usize; 4];
    let mut at = 0;
    let mut st = Statics { prim: 0x15E };
    for root in [menu.back, menu.fore] {
        for d in menu.walk(root) {
            let name = menu.objs[d.obj]
                .obj
                .as_ref()
                .map_or("-".to_string(), |o| String::from_utf8_lossy(&o.name).to_string());
            let pks = match menu.packets(&d, paint) {
                Ok(p) if p.is_empty() => continue,
                Ok(p) => p,
                Err(e) => {
                    n[3] += 1;
                    if verbose {
                        println!("    {name}: not modelled ({e})");
                    }
                    continue;
                }
            };
            let mut spr = pkt::spr::Spr::new();
            let mut parts: Vec<(Vec<u32>, Vec<(usize, u32)>)> = vec![];
            for pk in pks {
                parts.extend(match pk {
                    Packet::Text { mut s, font, depth } => {
                        if string::make_packet(&mut s, &font, &paint.scr, &mut st, &mut spr, depth).is_err() {
                            continue;
                        }
                        spr.take()
                            .into_iter()
                            .map(|k| {
                                let at = if k[0][0].bits() >> 28 == 3 { 2 } else { 1 };
                                let words: Vec<u32> = k[at..].iter().flat_map(|q| q.iter().map(|w| w.bits())).collect();
                                (words, written(k.len() - at))
                            })
                            .collect::<Vec<_>>()
                    }
                    Packet::Bitmap { b, m, .. } => {
                        b.make_packet_m(&mut spr, &paint.scr, ui::menu::MAX_Z, Some(&m), None);
                        spr.take()
                            .into_iter()
                            .map(|k| {
                                let words: Vec<u32> = k[1..].iter().flat_map(|q| q.iter().map(|w| w.bits())).collect();
                                let want = (0..words.len()).map(|i| (i, !0)).collect();
                                (words, want)
                            })
                            .collect::<Vec<_>>()
                    }
                    // (ui::draw's: the teletype and the scissor need the drawing's state)
                    Packet::Tty { .. } | Packet::Scissor(_) => continue,
                });
            }
            let mut ordered = true;
            let mut all = true;
            for (words, want) in &parts {
                match find(path2, words, want, at) {
                    Some(i) => at = i + words.len(),
                    None => {
                        ordered = false;
                        all &= find(path2, words, want, 0).is_some();
                    }
                }
            }
            let k = if ordered {
                0
            } else if all {
                1
            } else {
                2
            };
            n[k] += 1;
            if verbose && k != 0 {
                // what else of it is there: a bitmap with another alpha, or elsewhere
                let mut also = String::new();
                if let Some((words, want)) = parts.first().filter(|p| p.0.len() == 28) {
                    let no_a: Vec<_> = want.iter().copied().filter(|&(o, _)| o != 11 && o != 23).collect();
                    let no_xyz: Vec<_> = want
                        .iter()
                        .copied()
                        .filter(|&(o, _)| !(12..15).contains(&o) && !(24..27).contains(&o))
                        .collect();
                    if let Some(i) = find(path2, words, &no_a, 0) {
                        also = format!(" (there with alpha {} -- this side's {})", path2[i + 11], words[11]);
                    } else if let Some(i) = find(path2, words, &no_xyz, 0) {
                        also = format!(
                            " (there at x {} y {} z {} -- this side's {} {} {})",
                            path2[i + 12] as f32 / 16.0 - 1728.0,
                            path2[i + 13] as f32 / 16.0 - 1824.0,
                            path2[i + 14] / 16,
                            words[12] as f32 / 16.0 - 1728.0,
                            words[13] as f32 / 16.0 - 1824.0,
                            words[14] / 16
                        );
                    }
                }
                println!("    {name}: {}{also}", ["", "found out of the walk's order", "not found"][k]);
            }
        }
    }
    n
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (dir, out) = (&a[1], std::path::PathBuf::from(&a[2]));
    std::fs::create_dir_all(&out).unwrap();
    let rec = Recording::new(dir);
    let log = gamez::runlog::read(format!("{dir}/run.log")).unwrap_or_default();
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
    let mut eng = gamez::world::Engine::new();
    eng.load_world(&mut files, "ui").expect("refused").expect("ui.zed");
    let mut shown = std::collections::BTreeSet::new();
    let fields = rec.fields();
    // FE_EXEC=1 (a PLAT_ZANIM_TRACE=4 record): each recorded field's menu as ui::fe's run of the
    // scripts leaves it (from dlgMenu on; FE_EXEC_SHIFT: the frame whose field is that much off)
    let mut exec_menus: std::collections::BTreeMap<u32, Menu> = Default::default();
    if std::env::var("FE_EXEC").is_ok() {
        let shift: i64 = std::env::var("FE_EXEC_SHIFT").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
        let frames = ui::fe::record::parse(&String::from_utf8_lossy(&log));
        let mut fe = ui::fe::Frontend::from_disc(&|| oracle::disc().map(gamez::files::Files::new)).expect("the front end");
        let want: std::collections::BTreeSet<u32> = fields.iter().copied().collect();
        ui::fe::record::replay(&mut fe, &frames, "dlgMenu.rdr", |fe, _, f| {
            let at = (f.field as i64 + shift) as u32;
            if want.contains(&at) {
                let m = fe.drawn_menu(&tables);
                if std::env::var("FE_EXEC_DEBUG").is_ok() {
                    for d in m.walk(m.back).iter().chain(m.walk(m.fore).iter()) {
                        let n = m.objs[d.obj].obj.as_ref().map_or("-".into(), |o| String::from_utf8_lossy(&o.name).into_owned());
                        println!("  field {at}: {n} {:?} trans {:?} node opacity {} m {:?}", m.objs[d.obj].kind, d.trans, m.nodes[m.objs[d.obj].node].opacity, &d.m[12..15]);
                    }
                }
                exec_menus.insert(at, m);
            }
            fe.z.refused.is_none()
        });
        if let Some(r) = &fe.z.refused {
            println!("the scripts' run stopped: {r}");
        }
        println!("the scripts' menus at {} recorded fields", exec_menus.len());
    }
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
            for l in &d.libraries {
                eng.lib_ref(&mut files, l);
            }
            let has = |n: &[u8]| eng.assets.find_texture(n).is_some();
            let font = |n: &[u8]| Font::load(&fonts, n, &|t| libs.font_tex(t));
            let menu = exec_menus.get(&f).cloned().unwrap_or_else(|| Menu::load_from_design(&d, &has));
            let paint = Paint {
                scr,
                tables: &tables,
                font: &font,
                menu_font: d.font.clone(),
                has_texture: &has,
                uivar: &|_| None,
                ttys: &[],
                popup: None,
                ticked: exec_menus.contains_key(&f),
            };
            let verbose = !shown.contains(screen);
            let n = probe_menu(&menu, &paint, &path2, verbose);
            shown.insert(screen.to_string());
            println!(
                "field {f} ({screen}): the walk's packets: {} in order in PATH2, {} out of order, {} missing, {} not modelled",
                n[0], n[1], n[2], n[3]
            );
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
