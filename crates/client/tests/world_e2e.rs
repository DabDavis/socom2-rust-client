//! Op 17 end to end (see endtoend.rs for the method).

use client::pipeline::{Pipeline, Reloc};

fn look(eye: [f32; 3], at: [f32; 3]) -> [f32; 16] {
    let sub = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let norm = |v: [f32; 3]| {
        let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        [v[0] / n, v[1] / n, v[2] / n]
    };
    let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let z = norm(sub(eye, at));
    let x = norm(cross([0.0, 1.0, 0.0], z));
    let y = cross(z, x);
    [
        x[0], x[1], x[2], 0.0, y[0], y[1], y[2], 0.0, z[0], z[1], z[2], 0.0, eye[0], eye[1], eye[2], 1.0,
    ]
}

/// pkt's tests' cameras (crates/pkt/tests/oracle.rs `cameras`).
fn cameras(w: &gamez::world::World) -> Vec<([f32; 16], u32)> {
    let pts: Vec<[f32; 3]> = w
        .tree
        .children
        .iter()
        .filter(|n| n.ty() != 10)
        .map(|n| {
            let m = n.matrix();
            [m[12], m[13], m[14]]
        })
        .collect();
    let k = pts.len().max(1) as f32;
    let c = pts
        .iter()
        .fold([0f32; 3], |a, p| [a[0] + p[0] / k, a[1] + p[1] / k, a[2] + p[2] / k]);
    vec![
        (look([c[0] - 300.0, c[1] + 120.0, c[2] - 300.0], c), 0),
        (
            look([c[0] + 40.0, c[1] + 15.0, c[2] + 25.0], [c[0] + 400.0, c[1], c[2] - 300.0]),
            u32::MAX,
        ),
        (look([c[0] + 200.0, c[1] + 400.0, c[2] + 10.0], [c[0], c[1], c[2]]), u32::MAX),
    ]
}

#[derive(Default, Debug)]
struct N {
    frames: u64,
    groups: u64,
    packets: u64,
    qw: u64,
    pointer_words: u64,
    stopped: u64,
    /// (GIF tag's register at that position or "tag", count)
    where_ptr: std::collections::BTreeMap<String, u64>,
}

/// Each 32-bit word's role in a GIF packet: "tag" or the register (A+D: "A+D lo/hi/addr").
fn roles(p: &[[u32; 4]]) -> Vec<String> {
    let mut out = vec![String::new(); p.len() * 4];
    let mut q = 0;
    while q < p.len() {
        let t = p[q];
        let nloop = t[0] & 0x7FFF;
        let flg = (t[1] >> 26) & 3;
        let nreg = match (t[1] >> 28) & 0xF {
            0 => 16,
            n => n,
        };
        for k in 0..4 {
            out[q * 4 + k] = if k == 3 && nreg <= 8 {
                "GIF tag word 3 (REGS 8-15, unread: NREG <= 8)".into()
            } else {
                format!("GIF tag word {k} (NREG {nreg})")
            };
        }
        let regs = t[2] as u64 | (t[3] as u64) << 32;
        q += 1;
        let n = match flg {
            0 => nloop * nreg,
            1 => (nloop * nreg).div_ceil(2),
            _ => nloop,
        } as usize;
        for i in 0..n.min(p.len() - q) {
            let r = if flg == 0 { (regs >> (4 * (i as u32 % nreg))) & 0xF } else { 99 };
            for k in 0..4 {
                out[(q + i) * 4 + k] = match (r, k) {
                    (0xE, 0 | 1) => format!("A+D data w{k} (reg {:#x})", p[q + i][2] & 0xFF),
                    (0xE, 2) => "A+D address".into(),
                    (0xE, _) => "A+D w3 (unused)".into(),
                    (99, _) => format!("flg {flg} data"),
                    _ => format!("PACKED reg {r:#x} w{k}"),
                };
            }
        }
        q += n;
        if (t[0] >> 15) & 1 != 0 {
            break;
        }
    }
    out
}

/// Op 17's frames (RenderWorld whole: the grid's cells and clutter, the alpha pass in depth order,
/// the texture commands' FIFO packets) through this side's VU1 against the port's, XGKICK for
/// XGKICK, from two pointer bases as above. `E2E_MAPS` as above.
#[test]
fn world_frames_through_this_sides_vu1_agree_with_the_ports() {
    let Some(mut disc) = oracle::disc() else { return };
    if oracle::Oracle::open().is_none() {
        return;
    }
    let ovl = overlay::overlays(&mut disc).expect("the overlays");
    let mut all: Vec<String> = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .filter(|p| p.ends_with(".zdb") && !p.ends_with("apache00.zdb"))
        .collect();
    all.sort();
    let want = std::env::var("E2E_MAPS").unwrap_or_else(|_| "mp1,m51".into());
    let maps: Vec<String> = if want == "all" {
        all
    } else {
        let names: Vec<&str> = want.split(',').collect();
        all.into_iter()
            .filter(|p| names.iter().any(|n| p.rsplit('/').next().unwrap().trim_end_matches(".zdb") == *n))
            .collect()
    };
    let mut f = gamez::files::Files::new(oracle::disc().unwrap());
    let mut n = N::default();
    let mut fails = vec![];
    let mut controls = 0;
    for game in &maps {
        let db = game.rsplit('/').next().unwrap().trim_end_matches(".zdb").to_string();
        let mut o = oracle::Oracle::open_env(&[("PLAT_VU1", "1")]).unwrap();
        f.mount(Some(game)).unwrap();
        o.package(game);
        let (ok, _) = o.world(&db).unwrap();
        if !ok {
            continue;
        }
        let mut e = gamez::world::Engine::new();
        let Some(Some(w)) = e.load_world(&mut f, &db) else {
            panic!("{db}: refused")
        };
        let mut pa = Pipeline::new(&ovl).unwrap();
        let mut pb = Pipeline::new(&ovl).unwrap();
        pb.reloc = Reloc::with_base(0x0A00_0000);
        pa.keep_kicks = true;
        pb.keep_kicks = true;
        let mut first = None;
        for (ci, (cam, regions)) in cameras(&w).iter().enumerate() {
            let t = o.render_world(cam, 0.0, 4, *regions, 1).expect("op 17 refused");
            if ci == 0 {
                first = Some(t.kicks.gif.clone());
            }
            let sa = pa.world_frame(&w, &e.assets, cam, 0.0, *regions);
            pb.world_frame(&w, &e.assets, cam, 0.0, *regions);
            n.frames += 1;
            if let Some(why) = sa.refused {
                fails.push(format!("{db} camera {ci}: refused: {why}"));
                continue;
            }
            let theirs = &t.kicks.gif;
            if pa.kicks.len() != theirs.len() {
                fails.push(format!(
                    "{db} camera {ci}: {} XGKICKs vs the port's {}",
                    pa.kicks.len(),
                    theirs.len()
                ));
            }
            'k: for (k, (((qa, a), (_, b)), (q2, d2))) in pa.kicks.iter().zip(&pb.kicks).zip(theirs).enumerate() {
                if qa != q2 || a.len() * 16 != d2.len() || a.len() != b.len() {
                    fails.push(format!(
                        "{db} camera {ci} XGKICK {k}: at {qa} ({} qw) vs the port's {q2} ({} qw)",
                        a.len(),
                        d2.len() / 16
                    ));
                    break;
                }
                let role = roles(a);
                for (i, (wa, wb)) in a.iter().flatten().zip(b.iter().flatten()).enumerate() {
                    let wt = u32::from_le_bytes(d2[4 * i..4 * i + 4].try_into().unwrap());
                    if wa != wb {
                        n.pointer_words += 1;
                        *n.where_ptr.entry(role[i].clone()).or_default() += 1;
                    } else if *wa != wt {
                        fails.push(format!(
                            "{db} camera {ci} XGKICK {k} word {i} ({}): {wa:#010x} vs the port's {wt:#010x}",
                            role[i]
                        ));
                        break 'k;
                    }
                }
                n.packets += 1;
                n.qw += a.len() as u64;
            }
        }
        // the negative control: the first camera a hundredth of a unit along x, from a fresh
        // start-up -- its XGKICKs must differ from the port's
        let (cam, regions) = cameras(&w)[0];
        let mut m = cam;
        m[12] += 0.01;
        let mut pc = Pipeline::new(&ovl).unwrap();
        pc.keep_kicks = true;
        pc.world_frame(&w, &e.assets, &m, 0.0, regions);
        if let Some(theirs) = &first {
            let same = pc.kicks.len() == theirs.len()
                && pc
                    .kicks
                    .iter()
                    .zip(theirs)
                    .all(|((q, a), (q2, d))| q == q2 && a.iter().flatten().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>() == *d);
            controls += !same as u32;
        }
        eprintln!("{db}: {} frames, {} XGKICKs so far", n.frames, n.packets);
        o.package("");
    }
    eprintln!(
        "op 17 end to end: {} frames, {} XGKICKs ({} quadwords) equal; {} pointer words (two bases) at {:?}",
        n.frames, n.packets, n.qw, n.pointer_words, n.where_ptr
    );
    for x in fails.iter().take(20) {
        eprintln!("FAIL {x}");
    }
    eprintln!(
        "negative control: the camera moved 0.01 changed the XGKICKs on {controls} of {} maps",
        maps.len()
    );
    assert!(fails.is_empty(), "{} frames differ", fails.len());
    assert!(n.frames == 0 || controls > 0, "the negative control never differed");
}
