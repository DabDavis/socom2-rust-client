//! Lane hud5: the compass (`client::hudcompass`, MapCompass::Tick) held to a port record made after the
//! decomp's compass fix (socom-port `tools/hud_record.sh`, hd6): each tick's inputs on its `[hd] C` line
//! (the owner's look and place, its AI map cell, theCompass's anchors) run through the model in the
//! record's order, and every compass leaf the record draws (the strip's two triangles at theHUD + 0x52a0
//! / 0x5370, each anchor's icon and arrow -- the port's host layout) compared with the model's: vertices,
//! UVs, colour and alpha, prim, texture, and the on bit of the icons and arrows (the strip's is CHUD's
//! On/Off, taken from the record). Negative control: the look read as the port read it before the fix
//! (the node's up row) -- every strip leaf differs. `HUD_REC` the record (default ~/.cache/socom-hud/hd6).
use client::hudcompass::{Anchor, Compass, Input};
use ui::hud::Leaf;

fn hexf(s: &str) -> f32 {
    f32::from_bits(u32::from_str_radix(s, 16).unwrap())
}

fn rec() -> Option<String> {
    let p = std::env::var("HUD_REC").unwrap_or_else(|_| format!("{}/.cache/socom-hud/hd6", std::env::var("HOME").unwrap()));
    let p = format!("{p}/run.log");
    if !gamez::runlog::exists(&p) {
        eprintln!("skipped: no record at {p}");
        return None;
    }
    Some(String::from_utf8_lossy(&gamez::runlog::read(&p).unwrap()).into_owned())
}

fn engine() -> Option<gamez::world::Engine> {
    let disc = oracle::disc()?;
    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with("/m51.zdb"))?;
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game))?;
    let mut eng = gamez::world::Engine::new();
    eng.load_world(&mut files, "m51").flatten()?;
    Some(eng)
}

/// Which compass leaf an object offset is: 0/1 the strip's triangles, else (slot, arrow, triangle).
fn which(off: u64) -> Option<(usize, bool, usize)> {
    const BASE: u64 = 0x4fd0;
    let strip = BASE + 0x290 + 0x40;
    if off == strip || off == strip + 0xd0 {
        return Some((usize::MAX, false, ((off - strip) / 0xd0) as usize));
    }
    for (arrow, start) in [(false, BASE + 0x530), (true, BASE + 0x68f0)] {
        if off >= start + 0x40 && off < start + 38 * 0x2a0 {
            let r = off - start;
            let (slot, inner) = ((r / 0x2a0) as usize, r % 0x2a0);
            if inner == 0x40 || inner == 0x110 {
                return Some((slot, arrow, ((inner - 0x40) / 0xd0) as usize));
            }
        }
    }
    None
}

fn parse_c(t: &[&str]) -> (f32, [f32; 3], [f32; 3], u32, Vec<Option<Anchor>>) {
    let dt = hexf(t[1]);
    let fwd = [hexf(t[2]), hexf(t[3]), hexf(t[4])];
    let pos = [hexf(t[5]), hexf(t[6]), hexf(t[7])];
    let loc = u32::from_str_radix(t[8], 16).unwrap();
    let n: usize = t[9].parse().unwrap();
    let mut a = Vec::new();
    let mut i = 10;
    for _ in 0..n {
        if t[i] == "-" {
            a.push(None);
            i += 1;
            continue;
        }
        a.push(Some(Anchor {
            enabled: t[i] == "1",
            ty: t[i + 4].parse().unwrap(),
            pos: [hexf(t[i + 6]), hexf(t[i + 7]), hexf(t[i + 8])],
            maploc: (t[i + 9] != "-").then(|| u32::from_str_radix(t[i + 9], 16).unwrap()),
            point: None,
        }));
        // the name: one token or more (a name may hold spaces) -- the next anchor starts with four
        // bits, a type, a bit and three 8-digit words
        i += 11;
        let starts = |j: usize| {
            j >= t.len()
                || t[j] == "-"
                || (t[j].len() == 1
                    && t.get(j + 6).is_some_and(|w| w.len() == 8 && u32::from_str_radix(w, 16).is_ok())
                    && t.get(j + 4).is_some_and(|w| w.parse::<u32>().is_ok()))
        };
        while !starts(i) {
            i += 1;
        }
    }
    assert_eq!(i, t.len(), "the [hd] C line's anchors");
    (dt, fwd, pos, loc, a)
}

/// (leaves compared, leaves differing, the first difference)
fn run(log: &str, up_row: bool, eng: &gamez::world::Engine) -> (usize, usize, Option<String>) {
    let assets = &eng.assets;
    let size = |n: &[u8]| {
        let id = assets.find_texture(n)?;
        let t = assets.libs[(id >> 16) as usize].texdata.get((id & 0xFFFF) as usize)?;
        Some((t.width as i32, t.height as i32))
    };
    let mut c = Compass::init(&size);
    let (mut n, mut bad, mut first) = (0, 0, None);
    let mut obj = None;
    let mut ticked = false;
    for l in log.lines() {
        let Some(r) = l.strip_prefix("[hd] ") else { continue };
        let mut it = r.split_ascii_whitespace();
        match it.next().unwrap_or("") {
            "C" => {
                let t: Vec<&str> = r.split_ascii_whitespace().collect();
                let (dt, mut fwd, pos, maploc, anchors) = parse_c(&t[1..]);
                if up_row {
                    fwd = [0.0, 1.0, 0.0];
                }
                c.tick(&Input {
                    dt,
                    fwd,
                    pos,
                    maploc,
                    anchors: &anchors,
                });
                ticked = true;
            }
            "o" => {
                let t: Vec<&str> = it.collect();
                obj = (t[0] == "h").then(|| u64::from_str_radix(t[1], 16).ok()).flatten().and_then(which);
            }
            "p" if ticked => {
                let Some((slot, arrow, tri)) = obj else { continue };
                let Some(Leaf::Poly {
                    on,
                    flags,
                    prim,
                    rgb,
                    uv,
                    vertex,
                    texture,
                }) = ui::hud::parse("p", &mut it, l)
                else {
                    continue;
                };
                let p = if slot == usize::MAX {
                    &c.strip
                } else if arrow {
                    &c.arrows[slot]
                } else {
                    &c.icons[slot]
                };
                let mut m = p.leaves()[tri].clone();
                if slot == usize::MAX
                    && let Leaf::Poly { on: mo, flags: mf, .. } = &mut m
                {
                    *mo = on;
                    *mf = (*mf & !0x40) | (flags & 0x40);
                }
                let flags = flags & 0x7e; // bit 0 (`first`) not modelled
                n += 1;
                let rec = Leaf::Poly {
                    on,
                    flags,
                    prim,
                    rgb,
                    uv,
                    vertex,
                    texture,
                };
                if format!("{m:?}") != format!("{rec:?}") {
                    bad += 1;
                    if first.is_none() {
                        first = Some(format!("slot {slot} arrow {arrow} tri {tri}:\n model {m:?}\n rec   {rec:?}"));
                    }
                }
            }
            _ => {}
        }
    }
    (n, bad, first)
}

#[test]
fn hud_compass() {
    let Some(log) = rec() else { return };
    let Some(eng) = engine() else {
        eprintln!("skipped: no disc");
        return;
    };
    let (n, bad, first) = run(&log, false, &eng);
    eprintln!("compass: {n} leaves compared, {bad} differ");
    if let Some(f) = &first {
        eprintln!("first: {f}");
    }
    assert!(n > 0);
    assert_eq!(bad, 0);
    let (n2, bad2, _) = run(&log, true, &eng);
    eprintln!("control (the up row as the look): {n2} leaves, {bad2} differ");
    assert!(bad2 > 0);
}

/// (lane hud6) theCompass as the mission's open makes it, from the AI maps alone: the nav points
/// (`hudcompass::mission_anchors`: CreateCompassNavPoints, then WhoIsTalking) and the extraction regions
/// (`extraction_anchors`: Sample_ExtractionLoc), held to every `[hd] C` line's anchors other than the
/// teammates' (ABLE / BRAVO: the SEALs' own `m_posW`) and the objectives' (TickObjectives': not computed) --
/// name, enabled, type, position bits, AI map cell --
/// and in theCompass's order: the mission's, the SEALs', the extraction's. Control: the nav points in the
/// table's order (unsorted) -- the order differs. (And the owner's cell word: GetLocation of the position a
/// line before.)
#[test]
fn hud_anchors() {
    let Some(log) = rec() else { return };
    let Some(disc) = oracle::disc() else {
        eprintln!("skipped: no disc");
        return;
    };
    let mut disc = disc;
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with("/m51.zdb"))
        .expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let maps = sim::aimap::AiMaps::load(&mut files, "m51", &ovl.zsealetc).expect("aimaps.mps");
    let head = client::hudcompass::mission_anchors(&maps);
    let tail = client::hudcompass::extraction_anchors(&maps);
    let key = |a: &Anchor| (a.enabled, a.ty, a.pos.map(f32::to_bits), a.maploc);
    let (mut lines, mut differ, mut first, mut objectives, mut loc_differ) = (0, 0, None, 0, 0);
    let (mut prev, mut valid_differ) = (None, 0);
    for l in log.lines() {
        let Some(r) = l.strip_prefix("[hd] C ") else { continue };
        let t: Vec<&str> = r.split_ascii_whitespace().collect();
        let (_, _, pos, maploc, anchors) = parse_c(&t);
        // the owner's cell word (CEntity 0xe8) against CAiMaps::GetLocation(the node's position)
        if maps.location(pos).map(|l| l.word()) != Some(maploc) {
            loc_differ += 1;
        }
        if prev.and_then(|p| maps.location(p)).map(|l| l.word()) != Some(maploc) {
            valid_differ += 1;
        }
        prev = Some(pos);
        let names = c_names(&t);
        lines += 1;
        let theirs: Vec<(Vec<u8>, Anchor)> = names
            .into_iter()
            .zip(anchors)
            .filter_map(|(n, a)| Some((n.into_bytes(), a?)))
            .collect();
        // TickObjectives' anchors (PRIMARY OBJ / SECONDARY OBJ: the objective list's current one, made
        // once a second after it) are not computed: left out, counted
        // (and seal.cpp's HOSTILE ACQUIRED, type 10: a sensed enemy's, the AI's)
        let core: Vec<&(Vec<u8>, Anchor)> = theirs
            .iter()
            .filter(|(n, _)| n != b"PRIMARY OBJ" && n != b"SECONDARY OBJ" && n != b"HOSTILE ACQUIRED")
            .collect();
        objectives += theirs.len() - core.len();
        let is_mate = |n: &[u8]| n == b"ABLE" || n == b"BRAVO";
        let mates = core.iter().filter(|(n, _)| is_mate(n)).count();
        let same_as = |a: &[&(Vec<u8>, Anchor)], b: &[(Vec<u8>, Anchor)]| {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.0 == b.0 && key(&a.1) == key(&b.1))
        };
        // theCompass's order: the mission's anchors, the SEALs', the extraction's
        let same = core.len() == head.len() + mates + tail.len()
            && same_as(&core[..head.len()], &head)
            && core[head.len()..head.len() + mates].iter().all(|(n, _)| is_mate(n))
            && same_as(&core[head.len() + mates..], &tail);
        if !same {
            differ += 1;
            first.get_or_insert_with(|| format!("{t:?}"));
        }
    }
    eprintln!(
        "anchors: {lines} [hd] C lines, {differ} differ ({} nav, {} extraction; {objectives} objective and hostile anchors not computed); first {first:?}",
        head.len() - 1,
        tail.len()
    );
    eprintln!("the owner's cell: GetLocation(its position) differs on {loc_differ} lines; the line before's position's on {valid_differ}");
    assert!(lines > 0);
    assert_eq!(differ, 0);
    // the cell is the one GetLocation gives the position a tick before (UpdateAiMapLoc in PostTick, the node
    // moved after it): all but the first line (no line before); the same tick's, the control, differs
    assert!(valid_differ <= 1 && loc_differ > 1);
    // control: the nav points in the maps' own name order
    let mut unsorted: Vec<Vec<u8>> = vec![];
    for m in maps.maps() {
        for ((_, n), k) in m.names.iter().zip(&m.name_kinds) {
            if *k == 1 {
                unsorted.push(n[..n.len().min(15)].to_vec());
            }
        }
    }
    let sorted: Vec<Vec<u8>> = head.iter().filter(|(_, a)| a.maploc.is_some()).map(|(n, _)| n.clone()).collect();
    eprintln!(
        "control: the table's order {:?}",
        unsorted.iter().map(|n| String::from_utf8_lossy(n).into_owned()).collect::<Vec<_>>()
    );
    assert_ne!(unsorted, sorted, "the control should differ");
}

/// The names of a `[hd] C` line's anchors (as `parse_c` walks them; "-" for an empty slot).
fn c_names(t: &[&str]) -> Vec<String> {
    let n: usize = t[9].parse().unwrap();
    let mut out = vec![];
    let mut i = 10;
    for _ in 0..n {
        if t[i] == "-" {
            out.push("-".into());
            i += 1;
            continue;
        }
        i += 10;
        let s = i;
        let starts = |j: usize| {
            j >= t.len()
                || t[j] == "-"
                || (t[j].len() == 1
                    && t.get(j + 6).is_some_and(|w| w.len() == 8 && u32::from_str_radix(w, 16).is_ok())
                    && t.get(j + 4).is_some_and(|w| w.parse::<u32>().is_ok()))
        };
        i += 1;
        while !starts(i) {
            i += 1;
        }
        out.push(t[s..i].join(" "));
    }
    out
}
