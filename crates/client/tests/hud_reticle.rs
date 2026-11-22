//! Lane hud2: the reticle's spread (`client::hudret`, BitmapReticule's HudTick kit part and UpdateAccuracy's
//! four corners) held to a port record (socom-port `tools/hud_record.sh`: the kit's reticle state on each
//! frame's `[hd] K` line, CZKit::TickReticule's, and on traced frames the corners' C2DPoly leaves). The
//! reticle type is the kit's selected item's (`[sim] Wk`, GetReticuleByIndex); the body is taken in third
//! person (the spread halved) unless the kit zooms, scopes or looks through binoculars (refused). The
//! corners' vertices, UVs, texture and on bit are compared; their colour (UpdateColor) is not modelled.
//! Negative control: the spread not halved. `HUD_REC` the record (default ~/.cache/socom-hud/hd3).
use client::hudret::{KitRet, Reticule, reticule_of};
use std::collections::BTreeMap;
use ui::hud::Leaf;

fn hexf(s: &str) -> f32 {
    sim::record::hexf(s).unwrap_or(f32::NAN)
}

type Bitmaps = BTreeMap<u32, Leaf>;

fn parse(log: &str) -> (BTreeMap<u32, KitRet>, BTreeMap<u32, Vec<Leaf>>, Bitmaps) {
    let mut k = BTreeMap::new();
    let mut frames: BTreeMap<u32, Vec<Leaf>> = BTreeMap::new();
    let mut bms = Bitmaps::new();
    let mut obj = 0u64;
    let mut cur = None;
    for l in log.lines() {
        let Some(r) = l.strip_prefix("[hd] ") else { continue };
        let mut it = r.split_ascii_whitespace();
        match it.next().unwrap_or("") {
            "F" => {
                cur = it.next().and_then(|x| x.parse::<u32>().ok());
                if let Some(c) = cur {
                    frames.entry(c).or_default();
                }
            }
            "K" => {
                let t: Vec<&str> = it.collect();
                let f: u32 = t[0].parse().unwrap();
                k.insert(
                    f,
                    KitRet {
                        pos: [hexf(t[2]), hexf(t[3])],
                        offset: [hexf(t[4]), hexf(t[5])],
                        retsize: hexf(t[6]),
                    },
                );
            }
            "o" => {
                let t: Vec<&str> = it.collect();
                obj = t.get(1).and_then(|x| u64::from_str_radix(x, 16).ok()).unwrap_or(0);
            }
            "b" if obj == 0x11e40 => {
                // (lane hud4) m_bitmap (theHUD + 0x11e40 in the port's layout: hd4's ret_*_01 leaf)
                if let (Some(leaf), Some(c)) = (ui::hud::parse("b", &mut it, l), cur) {
                    bms.insert(c, leaf);
                }
            }
            kind => {
                if let Some(leaf @ Leaf::Poly { .. }) = ui::hud::parse(kind, &mut it, l)
                    && let Leaf::Poly { texture: Some(t), .. } = &leaf
                    && [
                        "ret_sidearm_02.tif",
                        "ret_rifle_02.tif",
                        "ret_shotgun_02.tif",
                        "ret_rocket_02.tif",
                        "ret_binocs2.tif",
                        "ret_laser_designator.tif",
                    ]
                    .contains(&t.as_str())
                    && let Some(c) = cur
                {
                    frames.get_mut(&c).unwrap().push(leaf);
                }
            }
        }
    }
    (k, frames, bms)
}

fn same(a: &Leaf, b: &Leaf) -> bool {
    let bits = |x: &[f32]| x.iter().map(|f| f.to_bits()).collect::<Vec<_>>();
    match (a, b) {
        (
            Leaf::Poly {
                on, uv, vertex, texture, ..
            },
            Leaf::Poly {
                on: o2,
                uv: u2,
                vertex: v2,
                texture: t2,
                ..
            },
        ) => {
            (on, bits(uv.as_flattened()), bits(vertex.as_flattened()), texture)
                == (o2, bits(u2.as_flattened()), bits(v2.as_flattened()), t2)
        }
        _ => false,
    }
}

fn bm_same(a: &Leaf, b: &Leaf) -> bool {
    let bits = |x: &[f32]| x.iter().map(|f| f.to_bits()).collect::<Vec<_>>();
    match (a, b) {
        (
            Leaf::Bitmap {
                on,
                x,
                y,
                w,
                h,
                prim,
                uv,
                texture,
                ..
            },
            Leaf::Bitmap {
                on: o2,
                x: x2,
                y: y2,
                w: w2,
                h: h2,
                prim: p2,
                uv: u2,
                texture: t2,
                ..
            },
        ) => (on, x, y, w, h, prim, bits(uv.as_flattened()), texture) == (o2, x2, y2, w2, h2, p2, bits(u2.as_flattened()), t2),
        _ => false,
    }
}

fn run(log: &str, halve: bool) -> (usize, usize, usize, usize, Vec<String>) {
    let disc = oracle::disc().unwrap();
    let rec = sim::record::parse(log);
    let (ks, frames, bms) = parse(log);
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
    let start = sim::play::mission_start(&rec).expect("the mission's first ticked frame");
    let mut ret = Reticule::init(&size);
    let (mut frames_n, mut leaves, mut differ, mut skipped) = (0, 0, 0, 0);
    let mut first = vec![];
    for f in &rec.frames[start..] {
        let Some(kl) = f.kit.iter().rev().flatten().next() else { continue };
        let Some(k) = ks.get(&f.frame_number) else { continue };
        let it = usize::try_from(kl.selected).ok().and_then(|i| kl.items.get(i));
        let id = it
            .and_then(|it| u8::try_from(it.id).ok())
            .filter(|&id| id != 0 && id != 254 && id != 255);
        let zoomed = f
            .phases
            .iter()
            .flatten()
            .filter_map(|p| p.gate.as_ref())
            .any(|g| g.zoom > 1.0 || g.scope || g.binocs);
        ret.hud_tick(k, reticule_of(id), halve && !zoomed, &size);
        let Some(r) = frames.get(&(f.frame_number + 1)) else { continue };
        if zoomed || f.pad.as_ref().and_then(|p| p.menustate) != Some(0) || ret.refused.is_some() {
            skipped += 1;
            ret.refused = None;
            continue;
        }
        frames_n += 1;
        let mut ours = vec![];
        ret.leaves(&mut ours);
        // (lane hud4) m_bitmap's leaf, where the record traced it (hd4 on)
        if let Some(b) = bms.get(&(f.frame_number + 1)) {
            leaves += 1;
            match ret.bitmap_leaf(&size) {
                Some(a) if bm_same(&a, b) => {}
                a => {
                    differ += 1;
                    if first.len() < 3 {
                        first.push(format!("frame {}: the bitmap ours {a:?} record {b:?}", f.frame_number));
                    }
                }
            }
        }
        let theirs: Vec<&Leaf> = r.iter().take(8).collect();
        if ours.len() != theirs.len() {
            differ += 1;
            if first.len() < 3 {
                first.push(format!(
                    "frame {}: {} leaves ours, {} the record's",
                    f.frame_number,
                    ours.len(),
                    theirs.len()
                ));
            }
            continue;
        }
        for (a, b) in ours.iter().zip(theirs) {
            leaves += 1;
            if !same(a, b) {
                differ += 1;
                if first.len() < 3 {
                    first.push(format!("frame {}: retsize {} ours {a:?} record {b:?}", f.frame_number, k.retsize));
                }
            }
        }
    }
    (frames_n, leaves, differ, skipped, first)
}

#[test]
fn hud_reticle() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = std::env::var("HUD_REC").unwrap_or(format!("{home}/.cache/socom-hud/hd3"));
    if oracle::disc().is_none() {
        println!("SKIP: no disc");
        return;
    }
    let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
        assert_eq!(
            std::env::var("SIM_ALLOW_SKIP").as_deref(),
            Ok("1"),
            "hud_reticle: no {dir}/run.log (SIM_ALLOW_SKIP=1 to skip)"
        );
        println!("SKIP: no {dir}/run.log");
        return;
    };
    let log = String::from_utf8_lossy(&log);
    let (n, leaves, differ, skipped, first) = run(&log, true);
    println!(
        "{dir}: {n} frames ({skipped} skipped: zoomed, a menu, refused), {leaves} corner leaves compared, {differ} differ; {first:#?}"
    );
    let (_, nl, nd, _, _) = run(&log, false);
    println!("negative control (the spread not halved in third person): {nl} compared, {nd} differ");
    assert!(n > 0 && leaves > 0);
    assert_eq!(differ, 0);
    assert!(nd > 0);
}
