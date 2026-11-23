//! Lane pplayer12: the pause menu's leaves (`client::hudpause`, CZPauseTest::Draw) held to the port record
//! p12-pause-1 (socom-port `test/sim_pause.pad` under `tools/hud_record.sh`, HD_EVERY=1): on every traced frame
//! with the menu open, the leaves from m_background (theHUD + 0x18950 on the host) through the twelve lines. The
//! lines' and the title's texts are the record's (GetString and the options': inputs here); the selected line is
//! the record's (the one not drawn at 100); the pulse and the bar are ticked from the open on the frames' dT.
//! `HUD_REC` the record (default ~/.cache/socom-hud/p12-pause-1). Control `PAUSE_NC=1`: the bar not slid.
use ui::hud::Leaf;

fn same(a: &Leaf, b: &Leaf) -> bool {
    let bits = |x: &[f32]| x.iter().map(|f| f.to_bits()).collect::<Vec<_>>();
    match (a, b) {
        (Leaf::Poly { on, flags, prim, rgb, uv, vertex, texture }, Leaf::Poly { on: o2, flags: f2, prim: p2, rgb: r2, uv: u2, vertex: v2, texture: t2 }) => {
            (on, flags & 0x4C, prim, bits(rgb.as_flattened()), bits(uv.as_flattened()), bits(vertex.as_flattened()), texture)
                == (o2, f2 & 0x4C, p2, bits(r2.as_flattened()), bits(u2.as_flattened()), bits(v2.as_flattened()), t2)
        }
        (Leaf::Bitmap { on, flags, x, y, w, h, prim, rgb, uv, texture, .. }, Leaf::Bitmap { on: o2, flags: f2, x: x2, y: y2, w: w2, h: h2, prim: p2, rgb: r2, uv: u2, texture: t2, .. }) => {
            (on, flags & 0x4C, x, y, w, h, prim, bits(rgb.as_flattened()), bits(uv.as_flattened()), texture)
                == (o2, f2 & 0x4C, x2, y2, w2, h2, p2, bits(r2.as_flattened()), bits(u2.as_flattened()), t2)
        }
        (
            Leaf::Str { on, num_chars, font, pos, scale, color, centered, text, .. },
            Leaf::Str { on: o2, num_chars: n2, font: fo2, pos: p2, scale: s2, color: c2, centered: ce2, text: t2, .. },
        ) => {
            // (a line never loaded: off, its text the options' -- not drawn)
            if !*on && !*o2 {
                return true;
            }
            (on, num_chars, font, bits(pos), scale.to_bits(), bits(color), centered, text) == (o2, n2, fo2, bits(p2), s2.to_bits(), bits(c2), ce2, t2)
        }
        _ => false,
    }
}

#[test]
fn pause_menu_leaves() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = std::env::var("HUD_REC").unwrap_or_else(|_| format!("{home}/.cache/socom-hud/p12-pause-1"));
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
        println!("SKIP: {dir}");
        return;
    };
    let log = String::from_utf8_lossy(&log).into_owned();
    // the frames: the pause's leaves (from `o h 18950` to the lines' last), the frame's dT (the [sim] F before it)
    let mut frames: Vec<(f32, Vec<Leaf>)> = vec![];
    let (mut dt, mut cur_dt, mut cur, mut take) = (0.0f32, 0.0f32, None::<Vec<Leaf>>, false);
    for l in log.lines() {
        if let Some(r) = l.strip_prefix("[sim] F ") {
            dt = r.split_whitespace().nth(2).and_then(sim::record::hexf).unwrap_or(0.0);
            continue;
        }
        let Some(r) = l.strip_prefix("[hd] ") else { continue };
        let mut it = r.split_ascii_whitespace();
        let kind = it.next().unwrap_or("");
        if kind == "F" {
            if let Some(v) = cur.take().filter(|v| !v.is_empty()) {
                frames.push((cur_dt, v));
            }
            // (the HUD's frame follows its tick's [sim] F: that frame's dT)
            cur_dt = dt;
            cur = Some(vec![]);
            take = false;
            continue;
        }
        match ui::hud::parse(kind, &mut it, l) {
            Some(Leaf::Obj { space, off }) => {
                if space == b'h' {
                    take = (0x18950..0x19ca0).contains(&off);
                } else if space != b'a' {
                    take = false;
                }
            }
            Some(Leaf::Phase(_)) | None => {}
            Some(leaf) => {
                if take && let Some(v) = cur.as_mut() {
                    v.push(leaf);
                }
            }
        }
    }
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let arch = ui::assets::RdrArchives::front_end(&mut files);
    let fonts = arch.read("fonts.rdr").expect("fonts.rdr");
    let font = ui::font::Font::load(&fonts, b"font_text_01", &|_| None).expect("font_text_01");
    let nc = std::env::var("PAUSE_NC").is_ok_and(|v| v == "1");
    let mut d = client::hudpause::PauseDraw::default();
    let (mut n, mut same_n, mut leaves, mut first) = (0, 0, 0, None);
    let mut open = false;
    let mut prev_sel = 0;
    let mut questions = 0;
    let mut fading = 0;
    for (fi, (dt, rec)) in frames.iter().enumerate() {
        // the record's inputs: the lines' texts (the strings after the bar's ACCEPT / BACK), the title, the selection
        let strs: Vec<(&Leaf, &[u8], bool, [f32; 4])> = rec
            .iter()
            .filter_map(|x| match x {
                Leaf::Str { on, text, color, .. } => Some((x, text.as_slice(), *on, *color)),
                _ => None,
            })
            .collect();
        let question = strs.iter().any(|s| s.1.starts_with(b"Are you sure"));
        if std::env::var("PAUSE_DBG").is_ok() {
            println!("rec frame {fi}: {} leaves, {} strings, question {question}, open {open}", rec.len(), strs.len());
        }
        // (the question's frames and the one between: fewer than the menu's fifteen strings; the record opens the
        // menu once)
        if question || (open && strs.len() < 15) {
            // the question up: HudTick pulses its buttons (the same pulse), the bar left; its leaves not compared here
            if open {
                d.tick(prev_sel, prev_sel, true, *dt);
                questions += 1;
            }
            continue;
        }
        if strs.len() < 15 {
            continue;
        }
        // the close's fade (TickOffState: the background's corners run down): not written -- counted
        if matches!(rec.first(), Some(Leaf::Poly { rgb, .. }) if rgb[0][3] != 100.0) {
            fading += 1;
            continue;
        }
        let title = strs[0].1.to_vec();
        let ls: Vec<_> = strs[strs.len() - 12..].to_vec();
        let lines: [Option<Vec<u8>>; 12] = std::array::from_fn(|i| ls[i].2.then(|| ls[i].1.to_vec()));
        // (the pulse at 0 draws the selected line at 100 too: the selection kept then)
        let sel = ls.iter().position(|s| s.2 && s.3[0] != 100.0).unwrap_or(if open { prev_sel } else { 0 });
        if !open {
            d.init(&std::array::from_fn(|i| lines[i].is_some()));
            d.open();
            open = true;
        } else {
            d.tick(if nc { 0 } else { prev_sel }, sel, false, *dt);
        }
        prev_sel = sel;
        let mut mine = vec![];
        d.leaves(&lines, Some(&title), sel, false, &font, "font_text_01", &mut mine);
        n += 1;
        leaves += rec.len();
        let ok = mine.len() == rec.len() && mine.iter().zip(rec).all(|(a, b)| same(a, b));
        if ok {
            same_n += 1;
        } else if first.is_none() {
            let k = mine.iter().zip(rec).position(|(a, b)| !same(a, b));
            first = Some(format!("frame {fi} (sel {sel}): {} leaves, the record's {}; first differing {k:?}: {:?} the record's {:?}", mine.len(), rec.len(), k.map(|k| &mine[k]), k.map(|k| &rec[k])));
        }
    }
    println!("{dir}: the question up on {questions} frames (ticked, not compared); the close's fade on {fading} (not written)");
    println!("{dir}: the menu open on {n} traced frames ({leaves} leaves): {same_n} equal; first difference {first:?}");
    assert!(n > 0, "no pause frame in the record");
    if nc {
        assert!(same_n < n, "the control agreed");
    } else {
        assert_eq!(same_n, n, "{first:?}");
    }
}
