//! Lane hud: the computed HUD (`client::hud`) held to a port record's leaves (socom-port
//! `tools/hud_record.sh`: the player's `[sim]` lines and, on every few frames, the HUD's `[hd]` leaves
//! each after the `[hd] o` line naming its object). Each record frame's modelled objects -- found in
//! the record by their place in theHUD (learned from the first frame: the object whose leaf this side
//! makes) -- are compared field for field with this side's, the HUD ticked every frame from the
//! record's own player state (its stance machine's `m_desiredState` / `m_stancechanged`, its kit
//! line, its dT). `HUD_REC` the record's directory (default ~/.cache/socom-hud/hd6: made after decomp 017fac6c2, the stance word ticked -- CROUCH and PRONE
//! drawn; hd1, recorded with the port's devirtualised PoseBitmap::Tick, shows STAND throughout and no longer agrees).

use client::hud::{Hud, KitView, Owner};
use std::collections::BTreeMap;
use ui::hud::Leaf;

/// The fields a leaf's packet is built from (the flags: the trans, texture and on bits) and its
/// text; `first` and a string's unset measures (length, lines, short length: read only when
/// centred or right-aligned) are not.
fn same(a: &Leaf, b: &Leaf) -> Result<(), String> {
    const F: u32 = 0x4C;
    let bits = |x: &[f32]| x.iter().map(|f| f.to_bits()).collect::<Vec<_>>();
    match (a, b) {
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
                on: on2,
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
            let l = (
                *on,
                flags & F,
                x,
                y,
                w,
                h,
                prim,
                bits(rgb.as_flattened()),
                bits(uv.as_flattened()),
                texture,
            );
            let r = (
                *on2,
                f2 & F,
                x2,
                y2,
                w2,
                h2,
                p2,
                bits(r2.as_flattened()),
                bits(u2.as_flattened()),
                t2,
            );
            if !*on && !*on2 {
                return Ok(());
            }
            if l != r {
                Err(format!("bitmap ours {l:?} record {r:?}"))
            } else {
                Ok(())
            }
        }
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
                on: on2,
                flags: f2,
                prim: p2,
                rgb: r2,
                uv: u2,
                vertex: v2,
                texture: t2,
            },
        ) => {
            let l = (
                *on,
                flags & F,
                prim,
                bits(rgb.as_flattened()),
                bits(uv.as_flattened()),
                bits(vertex.as_flattened()),
                texture,
            );
            let r = (
                *on2,
                f2 & F,
                p2,
                bits(r2.as_flattened()),
                bits(u2.as_flattened()),
                bits(v2.as_flattened()),
                t2,
            );
            if l != r {
                Err(format!("poly ours {l:?} record {r:?}"))
            } else {
                Ok(())
            }
        }
        (
            Leaf::Str {
                on,
                flags,
                num_chars,
                font,
                pos,
                scale,
                scale2,
                off,
                color,
                centered,
                right,
                bright,
                first_char,
                charwidth,
                text,
                ..
            },
            Leaf::Str {
                on: on2,
                flags: f2,
                num_chars: n2,
                font: fo2,
                pos: p2,
                scale: s2,
                scale2: ss2,
                off: o2,
                color: c2,
                centered: ce2,
                right: ri2,
                bright: b2,
                first_char: fc2,
                charwidth: cw2,
                text: t2,
                ..
            },
        ) => {
            if !*on && !*on2 {
                return Ok(());
            }
            let l = format!(
                "{:?}",
                (
                    (*on, flags & F, num_chars, font, pos, [scale, scale2], off, color),
                    (
                        centered,
                        right,
                        bright,
                        first_char,
                        charwidth.to_bits(),
                        String::from_utf8_lossy(text)
                    )
                )
            );
            let r = format!(
                "{:?}",
                (
                    (*on2, f2 & F, n2, fo2, p2, [s2, ss2], o2, c2),
                    (ce2, ri2, b2, fc2, cw2.to_bits(), String::from_utf8_lossy(t2))
                )
            );
            if l != r {
                Err(format!("string ours {l} record {r}"))
            } else {
                Ok(())
            }
        }
        _ => Err(format!("kinds differ: ours {a:?} record {b:?}")),
    }
}

/// A record frame's leaves by object (`[hd] o`'s), in order.
type Leaves = Vec<((u8, u64), Leaf)>;

fn hud_frames(log: &str) -> BTreeMap<u32, Leaves> {
    let mut out: BTreeMap<u32, Leaves> = BTreeMap::new();
    let mut cur: Option<u32> = None;
    let mut obj = (0u8, 0u64);
    for l in log.lines() {
        let Some(r) = l.strip_prefix("[hd] ") else { continue };
        let mut it = r.split_ascii_whitespace();
        let kind = it.next().unwrap_or("");
        if kind == "F" {
            cur = it.next().and_then(|x| x.parse().ok());
            if let Some(c) = cur {
                out.entry(c).or_default();
            }
            continue;
        }
        match ui::hud::parse(kind, &mut it, l) {
            Some(Leaf::Obj { space, off }) => obj = (space, off),
            Some(Leaf::Phase(_)) | None => {}
            Some(leaf) => {
                if let Some(c) = cur {
                    out.get_mut(&c).unwrap().push((obj, leaf));
                }
            }
        }
    }
    out
}

#[test]
fn hud_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = std::env::var("HUD_REC").unwrap_or(format!("{home}/.cache/socom-hud/hd6"));
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
        assert_eq!(
            std::env::var("SIM_ALLOW_SKIP").as_deref(),
            Ok("1"),
            "hud_record: no {dir}/run.log (SIM_ALLOW_SKIP=1 to skip)"
        );
        println!("SKIP: no {dir}/run.log");
        return;
    };
    let log = String::from_utf8_lossy(&log);
    let rec = sim::record::parse(&log);
    let hd = hud_frames(&log);
    println!("{dir}: {} sim frames, {} HUD frames", rec.frames.len(), hd.len());
    assert!(!hd.is_empty(), "no [hd] frames");

    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with("/m51.zdb"))
        .expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut eng = gamez::world::Engine::new();
    let _world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
    let assets = &eng.assets;
    let size = |n: &[u8]| {
        let id = assets.find_texture(n)?;
        let t = assets.libs[(id >> 16) as usize].texdata.get((id & 0xFFFF) as usize)?;
        Some((t.width as i32, t.height as i32))
    };
    let fonts = ui::assets::RdrArchives::front_end(&mut files).read("fonts.rdr").expect("fonts.rdr");
    let font = ui::font::Font::load(&fonts, b"font_text_01", &|_| None).expect("font_text_01");
    let wz = gamez::zar::Zar::open(&files.disc_file("run/zweapon.zar").expect("ZWEAPON.ZAR"), 0, 1).expect("ZWEAPON.ZAR");
    let wl = ui::equip::Weapons::read(&gamez::rdr::create(wz.fetch(wz.root.find(b"zweapon.rdr").expect("zweapon.rdr")).unwrap()).unwrap());
    // TranslateString over HUDC/UIMn: none of the HUD's words modelled here is a table's name
    // (the record's text and scale agree) -- the identity, held by the comparison
    let translate = |s: &[u8]| s.to_vec();

    // the HUD's start: the first frame the player's machine ticks (the mission's), CHUD::Init there
    let start = sim::play::mission_start(&rec).expect("the mission's first ticked frame");
    let mut hud = Hud::init(&font, "font_text_01", &size, &translate);
    let mut hud_neg = hud.clone();
    let mut texts: std::collections::BTreeSet<String> = Default::default();
    let mut neg_frames = (0usize, 0usize);
    // the objects: learned from the first HUD frame where a leaf of ours matches its record leaf's
    // kind and text/texture (then fixed for the run)
    let mut objs: Option<Vec<(u8, u64)>> = None;
    let (mut frames, mut compared, mut differ) = (0usize, 0usize, 0usize);
    let mut neg = (0usize, 0usize);
    let mut skipped = 0usize;
    let mut first_diff: Vec<String> = vec![];
    for f in &rec.frames[start..] {
        let Some(m) = f.machine.iter().rev().flatten().next() else {
            continue;
        };
        let Some(k) = f.kit.iter().rev().flatten().next() else { continue };
        let mut changed = m.stance_changed;
        hud.tick(
            Owner {
                desired_state: m.desired_state,
                stance_changed: &mut changed,
                kit: KitView::of_line(k, &wl, false),
            },
            f.dt,
            &size,
            &translate,
        );
        // the negative control: the same HUD fed the kit's next item as the selected one
        let mut kn = k.clone();
        if kn.num_items > 0 {
            kn.selected = (kn.selected + 1).rem_euclid(kn.num_items);
        }
        hud_neg.tick(
            Owner {
                desired_state: m.desired_state,
                stance_changed: &mut changed,
                kit: KitView::of_line(&kn, &wl, false),
            },
            f.dt,
            &size,
            &translate,
        );
        // the HUD's frame: `[hd] F` prints zVid.frameNumber at CPipe::KickOverlay, after RenderWorld,
        // one past the `[sim] F` number of the tick it shows (the HUD's Tick runs after the
        // scheduler's: a shot's count and the fade-in's clock agree only so)
        let Some(r) = hd.get(&(f.frame_number + 1)) else { continue };
        // compared only in play (the menu state none after the frame): the HUD's Off() callers --
        // the mission cameras, the pause menus -- are not modelled, CHUD::Tick's On() runs only there
        if f.pad.as_ref().and_then(|p| p.menustate) != Some(0) {
            skipped += 1;
            continue;
        }
        let ours: Vec<Leaf> = hud.leaves().into_iter().filter(|l| !matches!(l, Leaf::Phase(_))).collect();
        if objs.is_none() {
            // each of ours: the first record leaf of its kind whose texture or text matches, in order
            let key = |l: &Leaf| match l {
                Leaf::Bitmap { texture, x, y, .. } => format!("b {texture:?} {x} {y}"),
                Leaf::Poly { texture, vertex, .. } => format!("p {texture:?} {:?}", vertex[1]),
                Leaf::Str { pos, .. } => format!("s {pos:?}"),
                _ => String::new(),
            };
            let mut v = vec![];
            let mut from = 0;
            for o in &ours {
                let Some(i) = r[from..].iter().position(|(_, l)| key(l) == key(o)) else {
                    println!("frame {}: no record leaf for {}", f.frame_number, key(o));
                    break;
                };
                v.push(r[from + i].0);
                from += i + 1;
            }
            if v.len() < ours.len() {
                skipped += 1;
                continue;
            }
            println!("objects (learned at frame {}): {v:x?}", f.frame_number);
            objs = Some(v);
        }
        frames += 1;
        for l in &ours {
            match l {
                Leaf::Str { text, on: true, .. } => {
                    texts.insert(String::from_utf8_lossy(text).into_owned());
                }
                Leaf::Bitmap {
                    texture: Some(t),
                    on: true,
                    ..
                } => {
                    texts.insert(t.clone());
                }
                _ => {}
            }
        }
        {
            let negl: Vec<Leaf> = hud_neg.leaves().into_iter().filter(|l| !matches!(l, Leaf::Phase(_))).collect();
            let o = objs.as_ref().unwrap();
            let bad = o.iter().zip(&negl).enumerate().any(|(j, (ob, l))| {
                let nth = o[..j].iter().filter(|x| *x == ob).count();
                r.iter()
                    .filter(|(x, _)| x == ob)
                    .nth(nth)
                    .is_some_and(|(_, rl)| same(l, rl).is_err())
            });
            neg_frames.1 += 1;
            neg_frames.0 += bad as usize;
        }
        if std::env::var_os("HUD_DEBUG").is_some() {
            let st = r.iter().find_map(|(o, l)| match l {
                Leaf::Str { text, color, .. } if *o == objs.as_ref().unwrap()[9] => {
                    Some((String::from_utf8_lossy(text).into_owned(), color[3]))
                }
                _ => None,
            });
            let am = r.iter().find_map(|(_, l)| match l {
                Leaf::Str { text, color, .. } if text.contains(&b'/') => Some(color[3]),
                _ => None,
            });
            println!(
                "dbg frame {} field {} dt {} ds {} sc {} rec {:?} ammo a {:?} ours fade {}",
                f.frame_number, f.field, f.dt, m.desired_state, m.stance_changed, st, am, hud.fade_in
            );
        }
        for (o, l) in objs.as_ref().unwrap().iter().zip(&ours) {
            // the object's leaves in the record: a C2DBitmapPoly prints two (its triangles) under one object
            let recs: Vec<&Leaf> = r.iter().filter(|(x, _)| x == o).map(|(_, l)| l).collect();
            let nth = objs
                .as_ref()
                .unwrap()
                .iter()
                .zip(&ours)
                .take_while(|(_, y)| !std::ptr::eq(*y, l))
                .filter(|(x, _)| *x == o)
                .count();
            let Some(rl) = recs.get(nth) else {
                differ += 1;
                first_diff.push(format!("frame {}: object {o:x?} not drawn in the record", f.frame_number));
                continue;
            };
            compared += 1;
            if let Err(e) = same(l, rl) {
                differ += 1;
                if first_diff.len() < 12 {
                    first_diff.push(format!("frame {} (field {}): {e}", f.frame_number, f.field));
                }
            }
            // negative control: the same leaf against the record's NEXT recorded frame's
            if let Some((_, rn)) = hd.range(f.frame_number + 2..).next()
                && let Some((_, nl)) = rn.iter().filter(|(x, _)| x == o).nth(nth)
            {
                neg.1 += 1;
                neg.0 += same(l, nl).is_err() as usize;
            }
        }
    }
    println!("the texts and textures drawn: {texts:?}");
    println!(
        "control (the kit's next item selected): {} of {} frames differ",
        neg_frames.0, neg_frames.1
    );
    for d in &first_diff {
        println!("{d}");
    }
    println!(
        "{frames} HUD frames ({skipped} not in play or before the objects were learned), {compared} leaves compared, {differ} differ; refused: {:?}; control (the next recorded frame's leaf): {} of {} differ",
        hud.refused, neg.0, neg.1
    );
    assert!(frames > 0 && compared > 0);
    assert_eq!(differ, 0, "the computed HUD's leaves");
    assert!(neg_frames.0 * 2 > neg_frames.1, "the control should differ on most frames");
}
