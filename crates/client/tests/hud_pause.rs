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
        (
            Leaf::Poly {
                on,
                flags,
                prim,
                rgb,
                uv,
                vertex,
                texture,
            },
            Leaf::Poly {
                on: o2,
                flags: f2,
                prim: p2,
                rgb: r2,
                uv: u2,
                vertex: v2,
                texture: t2,
            },
        ) => {
            (
                on,
                flags & 0x4C,
                prim,
                bits(rgb.as_flattened()),
                bits(uv.as_flattened()),
                bits(vertex.as_flattened()),
                texture,
            ) == (
                o2,
                f2 & 0x4C,
                p2,
                bits(r2.as_flattened()),
                bits(u2.as_flattened()),
                bits(v2.as_flattened()),
                t2,
            )
        }
        (
            Leaf::Bitmap {
                on,
                flags,
                x,
                y,
                w,
                h,
                prim,
                rgb,
                uv,
                texture,
                ..
            },
            Leaf::Bitmap {
                on: o2,
                flags: f2,
                x: x2,
                y: y2,
                w: w2,
                h: h2,
                prim: p2,
                rgb: r2,
                uv: u2,
                texture: t2,
                ..
            },
        ) => {
            (
                on,
                flags & 0x4C,
                x,
                y,
                w,
                h,
                prim,
                bits(rgb.as_flattened()),
                bits(uv.as_flattened()),
                texture,
            ) == (
                o2,
                f2 & 0x4C,
                x2,
                y2,
                w2,
                h2,
                p2,
                bits(r2.as_flattened()),
                bits(u2.as_flattened()),
                t2,
            )
        }
        (
            Leaf::Str {
                on,
                num_chars,
                font,
                pos,
                scale,
                color,
                centered,
                text,
                ..
            },
            Leaf::Str {
                on: o2,
                num_chars: n2,
                font: fo2,
                pos: p2,
                scale: s2,
                color: c2,
                centered: ce2,
                text: t2,
                ..
            },
        ) => {
            // (a line never loaded: off, its text the options' -- not drawn)
            if !*on && !*o2 {
                return true;
            }
            (on, num_chars, font, bits(pos), scale.to_bits(), bits(color), centered, text)
                == (o2, n2, fo2, bits(p2), s2.to_bits(), bits(c2), ce2, t2)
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
    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with("/m51.zdb"))
        .expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let arch = ui::assets::RdrArchives::front_end(&mut files);
    let fonts = arch.read("fonts.rdr").expect("fonts.rdr");
    let font = ui::font::Font::load(&fonts, b"font_text_01", &|_| None).expect("font_text_01");
    // (lane pplayer13) the title: func_002A42A0 (r0001 0x2A42A0: `addiu v0, a0, 0xA0`) is CMission's m_description,
    // Read's mission.rdr "description", through TranslateString
    let zar = files
        .open("run/sp/m51/readerm.zar")
        .and_then(|f| gamez::zar::Zar::open(&f, 0, 1))
        .expect("readerm.zar");
    let mrdr = zar
        .root
        .find(b"mission.rdr")
        .and_then(|k| zar.fetch(k))
        .and_then(gamez::rdr::create)
        .expect("mission.rdr");
    let mut tables = ui::loc::Tables::default();
    // (the HUD's tables as CHUD's init and the load screen leave them: HudC -- which holds _60883_SeedingChaos_MSG --
    // then the mission's)
    tables.load(&mut files, "HudC", 0);
    tables.load(&mut files, "m51", 0);
    let name = client::hudpause::mission_name(&mrdr, &tables);
    println!(
        "the mission's name: {:?} (description {:?})",
        String::from_utf8_lossy(&name),
        ui::design::findstring(&mrdr, b"description").map(String::from_utf8_lossy)
    );
    let nc = std::env::var("PAUSE_NC").is_ok_and(|v| v == "1");
    // (lane pplayer13) control PAUSE_NC=2: the question's yes and no swapped; PAUSE_NC=3: no close (no fade)
    let nc2 = std::env::var("PAUSE_NC").is_ok_and(|v| v == "2");
    let nc3 = std::env::var("PAUSE_NC").is_ok_and(|v| v == "3");
    let mut d = client::hudpause::PauseDraw::default();
    let (mut n, mut same_n, mut leaves, mut first) = (0, 0, 0, None);
    let (mut questions, mut fading) = (0, 0);
    let strs_of = |rec: &[Leaf]| -> Vec<(Vec<u8>, bool, [f32; 4])> {
        rec.iter()
            .filter_map(|x| match x {
                Leaf::Str { on, text, color, .. } => Some((text.clone(), *on, *color)),
                _ => None,
            })
            .collect()
    };
    let bg_alpha = |rec: &[Leaf]| match rec.first() {
        Some(Leaf::Poly { rgb, .. }) => rgb[0][3],
        _ => 100.0,
    };
    // each frame's kind from the record: 0 the menu, 1 the question (or the frame its panel is still off), 2 the fade
    let kinds: Vec<u8> = frames
        .iter()
        .map(|(_, rec)| {
            let strs = strs_of(rec);
            if strs.iter().any(|s| s.0.starts_with(b"Are you sure")) || strs.is_empty() {
                1
            } else if bg_alpha(rec) != 100.0 {
                2
            } else {
                0
            }
        })
        .collect();
    let (mut sel, mut yes, mut question, mut title) = (0usize, false, -1i8, vec![]);
    let mut lines: [Option<Vec<u8>>; 12] = Default::default();
    for (fi, (dt, rec)) in frames.iter().enumerate() {
        let strs = strs_of(rec);
        let (kind, prev, next) = (kinds[fi], fi.checked_sub(1).map(|k| kinds[k]), kinds.get(fi + 1).copied());
        if std::env::var("PAUSE_DBG").is_ok() {
            println!("rec frame {fi}: {} leaves, {} strings, kind {kind}", rec.len(), strs.len());
            if std::env::var("PAUSE_DBG").is_ok_and(|v| v.split(',').any(|x| x == fi.to_string())) {
                for l in rec {
                    println!("  {l:?}");
                }
            }
        }
        let sel_before = sel;
        match kind {
            0 => {
                // the record's inputs: the lines' texts (the strings after ACCEPT / BACK), the title, the selection
                title = strs[0].0.clone();
                let ls = &strs[strs.len() - 12..];
                lines = std::array::from_fn(|i| ls[i].1.then(|| ls[i].0.clone()));
                // (the pulse at 0 draws the selected line at 100 too: the selection kept then)
                sel = ls.iter().position(|s| s.1 && s.2[0] != 100.0).unwrap_or(sel);
            }
            1 if !strs.is_empty() => {
                question = if strs.iter().any(|s| s.1 && s.0.starts_with(b"to abort")) {
                    2
                } else {
                    1
                };
                // YES pulsed (m_be4), else NO; neither (the pulse at 0) kept
                if strs[strs.len() - 2].2[0] != 100.0 {
                    yes = true;
                } else if strs[strs.len() - 1].2[0] != 100.0 {
                    yes = false;
                }
            }
            _ => {}
        }
        if kind == 1 {
            questions += 1;
        }
        if kind == 2 {
            fading += 1;
        }
        let ti = client::hudpause::TickIn {
            open_before: kind != 2,
            open: kind != 2 && (nc3 || next != Some(2)),
            sel_before,
            sel,
            panel_before: kind == 1 && prev == Some(1),
            panel: kind == 1,
            yes: yes != nc2,
            question,
            chosen: false,
            dt: *dt,
        };
        if fi == 0 {
            d.init(&std::array::from_fn(|i| lines[i].is_some()));
            d.open(0, *dt);
        } else if nc {
            d.tick(&client::hudpause::TickIn { sel_before: 0, ..ti });
        } else {
            d.tick(&ti);
        }
        let mut mine = vec![];
        d.leaves(&lines, Some(&name), kind == 1, question, &font, "font_text_01", &mut mine);
        if kind == 0 {
            assert_eq!(title, name, "the title");
        }
        n += 1;
        leaves += rec.len();
        let ok = mine.len() == rec.len() && mine.iter().zip(rec).all(|(a, b)| same(a, b));
        if ok {
            same_n += 1;
        } else if first.is_none() {
            let k = mine.iter().zip(rec).position(|(a, b)| !same(a, b));
            first = Some(format!(
                "frame {fi} (kind {kind} sel {sel}): {} leaves, the record's {}; first differing {k:?}: {:?} the record's {:?}",
                mine.len(),
                rec.len(),
                k.map(|k| &mine[k]),
                k.map(|k| &rec[k])
            ));
        }
    }
    println!(
        "{dir}: {n} traced frames ({leaves} leaves): {same_n} equal -- the question up on {questions}, the close's fade on {fading}; first difference {first:?}"
    );
    assert!(n > 0, "no pause frame in the record");
    assert!(fading > 0 && questions > 0);
    if nc || nc2 || nc3 {
        assert!(same_n < n, "the control agreed");
    } else {
        assert_eq!(same_n, n, "{first:?}");
    }
}
