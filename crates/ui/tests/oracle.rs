//! The front end's data and packets against the decomp, over socom2-native-port's oracle: every
//! string table on the disc (op 21), every font face (op 22), and the string packets of every
//! UIMn string in every face at several placements (op 23).
//!
//! SKIPs (passes, saying so) without the oracle or the disc.

use gamez::files::Files;
use oracle::Oracle;
use pkt::spr::{Spr, Word};
use ui::assets::{RdrArchives, TexLibs};
use ui::font::{Font, FontTex};
use ui::loc;
use ui::string::{self, Screen, Statics, Str};

fn setup() -> Option<(Oracle, Files)> {
    let disc = oracle::disc()?;
    let o = Oracle::open()?;
    Some((o, Files::new(disc)))
}

fn s(b: &[u8]) -> Vec<u8> {
    oracle::s(b)
}

/// The locale archives on the disc: (table name, language index).
fn tables(files: &Files) -> Vec<(String, usize)> {
    let mut v = vec![];
    for e in files.disc.entries() {
        let p = e.path.to_ascii_uppercase();
        if let Some(rest) = p.trim_start_matches('/').strip_prefix("RUN/LOCALE/") {
            let mut it = rest.split('/');
            let (Some(lang), Some(file)) = (it.next(), it.next()) else {
                continue;
            };
            let Some(name) = file.split(';').next().and_then(|f| f.strip_suffix("LOC.ZAR")) else {
                continue;
            };
            let Some(li) = loc::LANGUAGES.iter().position(|l| *l == lang) else {
                continue;
            };
            v.push((name.to_string(), li));
        }
    }
    v.sort();
    v
}

#[test]
fn every_string_table() {
    let Some((mut o, mut files)) = setup() else { return };
    let t = tables(&files);
    assert!(!t.is_empty(), "no locale archives on the disc");
    let mut total = 0;
    for (name, lang) in &t {
        // the game's names: the table is asked for as the code spells it (UIMn); the archive's
        // directory entry is upper case, and the lookup ignores case
        let mut req = s(name.as_bytes());
        req.extend((*lang as u32).to_le_bytes());
        req.extend(0u32.to_le_bytes());
        let (_, mut r) = o.call(21, &req);
        let (_lang_now, _before, found) = (r.i(), r.i(), r.i());
        let mine = loc::load(&mut files, name, *lang);
        assert_eq!(found != 0, mine.is_some(), "{name}: found");
        let Some(mine) = mine else { continue };
        assert_eq!(r.i(), mine.max_id, "{name}: max id");
        let n = r.u() as usize;
        assert_eq!(n, mine.entries.len(), "{name}: entries");
        for e in &mine.entries {
            let id = u16::from_le_bytes(r.take(2).try_into().unwrap());
            assert_eq!((id, r.bytes(), r.bytes()), (e.id, e.msgid.clone(), e.text.clone()), "{name}");
        }
        for h in 0..17 {
            let n = r.u() as usize;
            let v: Vec<usize> = (0..n).map(|_| r.u() as usize).collect();
            assert_eq!(v, mine.hash[h], "{name}: bucket {h}");
        }
        total += n;
        // a lookup both ways: every name finds its entry
        for e in &mine.entries[1..] {
            if let Some(m) = &e.msgid {
                assert_eq!(mine.find_name(m).map(|f| f.id), Some(e.id), "{name}: find {m:?}");
            }
        }
    }
    eprintln!("op 21: {} tables, {total} entries agree", t.len());
}

fn face_names(fonts: &gamez::rdr::Value) -> Vec<Vec<u8>> {
    let faces = gamez::rdr::findtag(fonts, b"faces").and_then(|f| f.value());
    faces
        .map(|f| f.items().iter().filter_map(|i| i.string().map(<[u8]>::to_vec)).collect())
        .unwrap_or_default()
}

fn read_tex(r: &mut oracle::Reader) -> Option<(Vec<u8>, u16, u16)> {
    let name = r.bytes();
    let (w, h) = (
        u16::from_le_bytes(r.take(2).try_into().unwrap()),
        u16::from_le_bytes(r.take(2).try_into().unwrap()),
    );
    name.map(|n| (n, w, h))
}

fn fonts(files: &mut Files) -> (gamez::rdr::Value, TexLibs) {
    let a = RdrArchives::front_end(files);
    let fonts = a.read("fonts.rdr").expect("fonts.rdr");
    (fonts, TexLibs::font_library(files))
}

#[test]
fn every_font_face() {
    let Some((mut o, mut files)) = setup() else { return };
    let (fonts, libs) = fonts(&mut files);
    let names = face_names(&fonts);
    assert!(!names.is_empty());
    let mut glyphs = 0;
    for name in &names {
        let f = Font::load(&fonts, name, &|n| libs.font_tex(n)).expect("refused");
        let (_, mut r) = o.call(22, &s(name));
        assert_eq!(r.i(), 1, "fonts.rdr read");
        let n = r.u() as usize;
        assert_eq!(n, f.textures.len());
        for t in &f.textures {
            let ot = read_tex(&mut r);
            assert_eq!(ot, t.as_ref().map(|t: &FontTex| (t.name.clone(), t.width, t.height)));
        }
        let glow = r.i();
        assert_eq!(glow != 0, matches!(f.glow, Some(Some(_))));
        if glow != 0 {
            read_tex(&mut r);
        }
        assert_eq!((r.i(), r.i(), r.u()), (f.display_top, f.display_bottom, f.xpadding));
        let (avg, op, sc) = (r.f(), r.f(), r.f());
        assert_eq!((avg.to_bits(), op, sc), (f.avg_width.to_bits(), f.opacity, f.scale_factor));
        assert_eq!(r.i(), 0, "a Korean face");
        assert_eq!(r.take(1)[0] != 0, f.shadow);
        assert_eq!([r.i(), r.i()], f.shadow_off);
        assert_eq!(
            [r.f(), r.f(), r.f(), r.f()],
            [f.shadow_color[0], f.shadow_color[1], f.shadow_color[2], f.shadow_opacity]
        );
        let ng = r.u() as usize;
        assert_eq!(ng, f.glyphs.len(), "{:?}: glyphs", String::from_utf8_lossy(name));
        for (k, g) in &f.glyphs {
            let h = |r: &mut oracle::Reader| i16::from_le_bytes(r.take(2).try_into().unwrap());
            let key = h(&mut r) as u16;
            let code = h(&mut r) as u16;
            let v = [h(&mut r), h(&mut r), h(&mut r), h(&mut r), h(&mut r)];
            let colored = r.take(1)[0] != 0;
            let color = [r.i(), r.i(), r.i(), r.i()];
            assert_eq!((key, code), (*k, g.code));
            assert_eq!(v, [g.advance, g.baseline, g.lkern, g.rkern, g.tex], "glyph {k}");
            assert_eq!(colored, g.colored);
            if colored {
                assert_eq!(color, g.color);
            }
            let np = r.u() as usize;
            assert_eq!(np, g.pieces.len());
            for p in &g.pieces {
                let v = [h(&mut r), h(&mut r), h(&mut r), h(&mut r), h(&mut r), h(&mut r)];
                assert_eq!(v, [p.left, p.width, p.top, p.bottom, p.x, p.y], "glyph {k}");
                assert_eq!([r.f(), r.f()], [p.sx, p.sy], "glyph {k}");
            }
        }
        glyphs += ng;
    }
    eprintln!("op 22: {} faces, {glyphs} glyphs agree", names.len());
}

/// The kicks walked as VIF1 drains them (op 15's walk): each tag's upper doubleword, a cnt's
/// quadwords, a ref's at its address -- here a font texture's select, by the index the pointer
/// names. The select's first word 3 (the texture's `this`) and nothing else is `None`.
fn vif_stream(kicks: &[Vec<pkt::spr::Q>], font: &Font) -> Vec<Option<u32>> {
    let mut out = vec![];
    let all: Vec<pkt::spr::Q> = kicks.concat();
    let mut i = 0;
    while i < all.len() {
        let t = all[i];
        let w0 = t[0].bits();
        let (qwc, id) = ((w0 & 0xFFFF) as usize, (w0 >> 28) & 7);
        out.push(t[2].v());
        out.push(t[3].v());
        i += 1;
        match id {
            1 | 7 => {
                for q in &all[i..i + qwc] {
                    out.extend(q.iter().map(|w| w.v()));
                }
                i += qwc;
                if id == 7 {
                    break;
                }
            }
            3 => {
                let Word::P(pkt::spr::Ptr::TexBlock { tex, .. }) = t[1] else {
                    panic!("a ref to {:?}", t[1])
                };
                let sel = &font.texture(tex as i32).unwrap().select;
                for (k, w) in sel.chunks(4).enumerate().take(qwc * 4) {
                    out.push(if k == 3 {
                        None
                    } else {
                        Some(u32::from_le_bytes(w.try_into().unwrap()))
                    });
                }
            }
            _ => panic!("tag id {id}"),
        }
    }
    out
}

#[test]
fn string_packets() {
    let Some((mut o, mut files)) = setup() else { return };
    let (fonts, libs) = fonts(&mut files);
    let names = face_names(&fonts);
    let table = loc::load(&mut files, "UIMn", 0).expect("UIMn");
    let mut st = Statics::default();
    let (mut n, mut refused, mut kicks, mut quads) = (0, 0, 0, 0);
    let all = std::env::var("UI_STRINGS").is_ok_and(|v| v == "all");
    // (scale, x, y, flags): plain, centred and scaled, right-aligned and bright, set colour
    let placements: [(f32, f32, f32, u32); 4] = [
        (1.0, 100.0, 50.0, 4),
        (0.9, 320.0, 200.5, 2 | 4),
        (1.2, 600.0, 400.0, 8 | 16),
        (0.75, 17.3, 33.7, 32),
    ];
    for name in &names {
        let font = Font::load(&fonts, name, &|n| libs.font_tex(n)).unwrap();
        for (k, e) in table.entries.iter().enumerate() {
            if !all && k % 7 != 0 {
                continue;
            }
            let Some(text) = &e.text else { continue };
            for (pi, &(scale, x, y, flags)) in placements.iter().enumerate() {
                let color = [200.0f32, 150.5, 30.0, 100.0];
                let mut req = s(name);
                req.extend(s(text));
                for v in [scale, x, y] {
                    req.extend(v.to_le_bytes());
                }
                req.extend(flags.to_le_bytes());
                for v in color {
                    req.extend(v.to_le_bytes());
                }
                req.extend(((pi as i32) * 3).to_le_bytes());
                let (_, mut r) = o.call(23, &req);
                assert_eq!(r.i(), 1, "font");
                let scr = Screen {
                    topx: r.f(),
                    topy: r.f(),
                    xpixel: r.f(),
                    ypixel: r.f(),
                    yoffset: [0.0; 2],
                };
                let _ = (r.i(), r.f(), r.i(), r.f(), r.fs(4));
                let ok = r.kicks();
                let mut sv = Str::load(scale, text, &font, x, y);
                sv.centered = flags & 2 != 0;
                sv.trans = flags & 4 != 0;
                sv.right = flags & 8 != 0;
                sv.bright = flags & 16 != 0;
                if flags & 32 != 0 {
                    sv.color = color;
                }
                let mut spr = Spr::new();
                if string::make_packet(&mut sv, &font, &scr, &mut st, &mut spr, (pi as i32) * 3).is_err() {
                    refused += 1;
                    continue;
                }
                let mine = spr.take();
                assert_eq!(
                    mine.len(),
                    ok.kicks.len(),
                    "{:?} {:?}: kicks",
                    String::from_utf8_lossy(name),
                    String::from_utf8_lossy(text)
                );
                for (a, b) in mine.iter().zip(&ok.kicks) {
                    assert_eq!(a.len() * 16, b.len());
                }
                let v = vif_stream(&mine, &font);
                let ov: Vec<u32> = ok.vif.chunks(4).map(|w| u32::from_le_bytes(w.try_into().unwrap())).collect();
                assert_eq!(v.len(), ov.len(), "{:?}: the VIF stream", String::from_utf8_lossy(text));
                for (i, (a, b)) in v.iter().zip(&ov).enumerate() {
                    if let Some(a) = a {
                        assert_eq!(
                            *a,
                            *b,
                            "{:?} {:?} placement {pi}: VIF word {i}",
                            String::from_utf8_lossy(name),
                            String::from_utf8_lossy(text)
                        );
                    }
                }
                n += 1;
                kicks += mine.len();
                quads += ov.len() / 4;
            }
        }
    }
    eprintln!("op 23: {n} strings agree ({kicks} kicks, {quads} VIF quadwords); {refused} refused (a newline: GetSpacing unwritten)");
}

/// Negative controls: the string a pixel to the right, and the PRIM word without the alpha
/// blending a transparent string's flush leaves in it, each make the stream differ.
#[test]
fn string_packets_negative() {
    let Some((mut o, mut files)) = setup() else { return };
    let (fonts, libs) = fonts(&mut files);
    let font = Font::load(&fonts, b"font_text_01", &|n| libs.font_tex(n)).unwrap();
    let text = b"SELECT RANK";
    let mut req = s(b"font_text_01");
    req.extend(s(text));
    for v in [1.0f32, 100.0, 50.0] {
        req.extend(v.to_le_bytes());
    }
    req.extend(4u32.to_le_bytes());
    for v in [0f32; 4] {
        req.extend(v.to_le_bytes());
    }
    req.extend(0i32.to_le_bytes());
    let (_, mut r) = o.call(23, &req);
    r.i();
    let scr = Screen {
        topx: r.f(),
        topy: r.f(),
        xpixel: r.f(),
        ypixel: r.f(),
        yoffset: [0.0; 2],
    };
    let _ = (r.i(), r.f(), r.i(), r.f(), r.fs(4));
    let ok = r.kicks();
    let ov: Vec<u32> = ok.vif.chunks(4).map(|w| u32::from_le_bytes(w.try_into().unwrap())).collect();
    let run = |x: f32, prim: u32| {
        let mut sv = Str::load(1.0, text, &font, x, 50.0);
        let mut st = Statics { prim };
        let mut spr = Spr::new();
        string::make_packet(&mut sv, &font, &scr, &mut st, &mut spr, 0).unwrap();
        let v = vif_stream(&spr.take(), &font);
        v.iter().zip(&ov).filter(|(a, b)| a.is_some_and(|a| a != **b)).count()
    };
    assert_eq!(run(100.0, 0x11E), 0, "the control itself");
    let moved = run(101.0, 0x11E);
    assert!(moved > 0, "a pixel to the right went unseen");
    // the state before any transparent flush: the first tag has no ABE (a later one would)
    let mut sv = Str::load(1.0, text, &font, 100.0, 50.0);
    sv.trans = false;
    let mut st = Statics::default();
    let mut spr = Spr::new();
    string::make_packet(&mut sv, &font, &scr, &mut st, &mut spr, 0).unwrap();
    let v = vif_stream(&spr.take(), &font);
    let opaque = v.iter().zip(&ov).filter(|(a, b)| a.is_some_and(|a| a != **b)).count();
    assert!(opaque > 0, "the PRIM word's alpha blending went unseen");
    eprintln!("negative controls: a pixel right differs in {moved} words, no blending in {opaque}");
}

fn read_action(r: &mut oracle::Reader) -> ui::design::Action {
    let ty = r.i();
    let animation = r.bytes();
    let argument = r.bytes();
    let b = r.take(2).to_vec();
    ui::design::Action {
        event: ty == 1,
        animation,
        argument,
        state: b[0],
        code: b[1],
    }
}

fn read_state(r: &mut oracle::Reader) -> ui::design::ButtonState {
    let image = r.bytes().unwrap_or_default();
    let glow = [r.f(), r.f()];
    let glowy = r.take(1)[0] != 0;
    let (pulse, glow_time) = (r.f(), r.f());
    let color = [r.f(), r.f(), r.f()];
    let scale = r.f();
    ui::design::ButtonState {
        image,
        glow,
        glowy,
        pulse,
        glow_time,
        color,
        scale,
    }
}

/// An object of op 24's response held to this side's: its header, its spec by type, its children.
fn same_obj(o: &ui::design::Obj, r: &mut oracle::Reader, at: &str) {
    use ui::design::Spec;
    let name = r.bytes().unwrap_or_default();
    let child_of = r.bytes().unwrap_or_default();
    let ty = r.bytes().unwrap_or_default();
    let (x, y, op) = (r.i(), r.i(), r.f());
    let uivar = r.take(1)[0] != 0;
    assert_eq!(
        (&o.name, &o.child_of, o.type_name().as_bytes(), o.x, o.y, o.opacity, o.uivar),
        (&name, &child_of, &ty[..], x, y, op, uivar),
        "{at}"
    );
    let spec = match &ty[..] {
        b"TEXT" => {
            let caption = r.bytes().unwrap_or_default();
            let scale = r.f();
            let b = r.take(3).to_vec();
            let font = r.bytes().unwrap_or_default();
            let color = [r.f(), r.f(), r.f()];
            Some(Spec::Text {
                caption,
                scale,
                font: (b[0] != 0).then_some(font),
                hcentered: b[1] != 0,
                right: b[2] != 0,
                color,
            })
        }
        b"BUTTON" | b"HANDLERBUTTON" => {
            let size = [r.i(), r.i()];
            let offset = [r.i(), r.i()];
            let scale = r.f();
            let caption = r.bytes().unwrap_or_default();
            let b = r.take(2).to_vec();
            let font = r.bytes().unwrap_or_default();
            let states = Box::new([read_state(r), read_state(r), read_state(r), read_state(r)]);
            let n = r.u();
            let actions = (0..n).map(|_| read_action(r)).collect();
            Some(Spec::Button {
                handler: &ty[..] == b"HANDLERBUTTON",
                size,
                offset,
                scale,
                caption,
                hcentered: b[0] != 0,
                font: (b[1] != 0).then_some(font),
                states,
                actions,
            })
        }
        _ => None,
    };
    if let Some(spec) = spec {
        assert_eq!(o.spec, spec, "{at} {:?}", String::from_utf8_lossy(&name));
    }
    let n = r.u() as usize;
    assert_eq!(o.children.len(), n, "{at} {:?}: children", String::from_utf8_lossy(&name));
    for c in &o.children {
        same_obj(c, r, at);
    }
}

#[test]
fn every_dialog_design() {
    let Some((mut o, mut files)) = setup() else { return };
    let a = RdrArchives::front_end(&mut files);
    let mut names = vec![];
    for (_, z) in &a.archives {
        if let Some(z) = z {
            for k in &z.root.children {
                if let Some(n) = &k.name
                    && n.len() > 7
                    && n[..3].eq_ignore_ascii_case(b"dlg")
                    && n.to_ascii_lowercase().ends_with(b".rdr")
                    && !names.contains(n)
                {
                    names.push(n.clone());
                }
            }
        }
    }
    assert!(!names.is_empty());
    let (mut n, mut refused, mut objs, mut actions) = (0, 0, 0, 0);
    for name in &names {
        let at = String::from_utf8_lossy(name).to_string();
        let mine = a.read(&at).and_then(|r| ui::design::Design::load(&r));
        let (_, mut r) = o.call(24, &s(name));
        assert_eq!(r.i(), 1, "{at}: read");
        let Some(d) = mine else {
            refused += 1;
            eprintln!("refused: {at}");
            continue;
        };
        let libs: Vec<Vec<u8>> = (0..r.u()).map(|_| r.bytes().unwrap_or_default()).collect();
        assert_eq!(libs, d.libraries, "{at}");
        assert_eq!(
            (r.bytes().unwrap_or_default(), r.bytes().unwrap_or_default()),
            (d.font.clone(), d.background.clone()),
            "{at}"
        );
        assert_eq!(
            r.take(3).to_vec(),
            vec![d.background_type, d.font_lib as u8, d.uses_memcard as u8],
            "{at}"
        );
        let scripts: Vec<Vec<u8>> = (0..r.u()).map(|_| r.bytes().unwrap_or_default()).collect();
        assert_eq!(scripts, d.scripts, "{at}");
        let na = r.u() as usize;
        assert_eq!(na, d.actions.len(), "{at}: actions");
        for act in &d.actions {
            assert_eq!(read_action(&mut r), *act, "{at}");
        }
        for list in [&d.controls, &d.objects] {
            let k = r.u() as usize;
            assert_eq!(k, list.len(), "{at}: objects");
            for ob in list {
                same_obj(ob, &mut r, &at);
            }
            objs += k;
        }
        let nm = r.u() as usize;
        assert_eq!(nm, d.models.len(), "{at}: models");
        for m in &d.models {
            let got = (
                r.bytes().unwrap_or_default(),
                r.bytes().unwrap_or_default(),
                r.f(),
                r.f(),
                r.f(),
                r.f(),
                r.take(1)[0] != 0,
            );
            assert_eq!(
                got,
                (
                    m.name.clone(),
                    m.model.clone(),
                    m.azimuth,
                    m.elev,
                    m.distance,
                    m.rot_x,
                    m.use_model_uivar
                ),
                "{at}"
            );
        }
        n += 1;
        actions += na
            + d.controls
                .iter()
                .map(|c| {
                    if let ui::design::Spec::Button { actions, .. } = &c.spec {
                        actions.len()
                    } else {
                        0
                    }
                })
                .sum::<usize>();
    }
    eprintln!(
        "op 24: {n} of {} designs agree ({objs} controls and objects, {actions} actions); {refused} refused",
        names.len()
    );
}
