//! The pipeline end to end against the port: each map's frames from op 15's cameras (pkt's
//! tests' three: over the atoms' centre from above, from inside facing out, from high over it)
//! through THIS side's VU1 -- its start-up made from the disc ([`client::vu1init`]), carried
//! frame to frame as the port's is carried request to request -- and the XGKICKs compared,
//! group by group and packet for packet, with the port's (op 15 flag 4: its VIF1 and VU1 fed the
//! same stream). The oracle starts each map fresh, so its VU1 starts from the start-up too.
//!
//! The packets' host pointers are made concrete twice, from two different bases: a word that
//! differs between the two runs carries a pointer (and is reported, with where in its GIF packet
//! it sits); every other word must equal the port's. A group whose stream holds a word this side
//! cannot know (the specular frame's stack leftovers) ends the comparison of that frame.
//!
//! `E2E_MAPS` ("mp1,m51" by default; "all" every map). SKIPs without the oracle or the disc.

use client::pipeline::{Pipeline, Reloc};
use oracle::{Kicks, Record};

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

/// The port's per-group XGKICKs in record order (as `groups` orders this side's).
fn their_groups(t: &oracle::OracleRender) -> Vec<&Kicks> {
    let mut g = vec![&t.frame];
    for r in &t.records {
        match r {
            Record::Visual(d) if d.state == 1 => {
                if let Some(s) = &d.setup {
                    g.push(&s.kicks);
                }
                g.push(&d.kicks);
            }
            Record::Alpha { setup, kicks, .. } => {
                g.push(setup);
                g.push(kicks);
            }
            _ => {}
        }
    }
    g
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

#[test]
fn frames_through_this_sides_vu1_agree_with_the_ports() {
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
    let mut control_failed = 0;
    let t_start = std::time::Instant::now();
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
        eprintln!("  {db}: loaded at {:.1} s", t_start.elapsed().as_secs_f64());
        let mut pa = Pipeline::new(&ovl).unwrap();
        let mut pb = Pipeline::new(&ovl).unwrap();
        pb.reloc = Reloc::with_base(0x0A00_0000);
        for p in [&mut pa, &mut pb] {
            p.walk_flags = 2; // op 15's request in pkt's test: no cull, the landmarks
            p.keep_kicks = true;
        }
        let mut first = None;
        for (ci, (cam, regions)) in cameras(&w).iter().enumerate() {
            let t0 = std::time::Instant::now();
            let t = o.render(cam, 0.0, 6, 0, -1, *regions).expect("op 15 refused");
            eprintln!("  {db} camera {ci}: the oracle {:.1} s", t0.elapsed().as_secs_f64());
            let t1 = std::time::Instant::now();
            pa.frame(&w, &e.assets, cam, 0.0, *regions);
            pb.frame(&w, &e.assets, cam, 0.0, *regions);
            eprintln!("    this side's two frames {:.1} s", t1.elapsed().as_secs_f64());
            n.frames += 1;
            let theirs = their_groups(&t);
            if pa.group_marks.len() != theirs.len() {
                fails.push(format!(
                    "{db} camera {ci}: {} groups vs the port's {}",
                    pa.group_marks.len(),
                    theirs.len()
                ));
                continue;
            }
            'g: for (g, o) in theirs.iter().enumerate() {
                let (start, unknown) = pa.group_marks[g];
                if unknown {
                    n.stopped += 1;
                    break;
                }
                let end = pa.group_marks.get(g + 1).map(|m| m.0).unwrap_or(pa.kicks.len());
                let (mine_a, mine_b) = (&pa.kicks[start..end], &pb.kicks[start..end]);
                if mine_a.len() != o.gif.len() {
                    fails.push(format!(
                        "{db} camera {ci} group {g}: {} XGKICKs vs the port's {}",
                        mine_a.len(),
                        o.gif.len()
                    ));
                    break;
                }
                for (k, (((qa, a), (_, b)), (q2, d2))) in mine_a.iter().zip(mine_b).zip(&o.gif).enumerate() {
                    if qa != q2 || a.len() * 16 != d2.len() || a.len() != b.len() {
                        fails.push(format!(
                            "{db} camera {ci} group {g} kick {k}: at {qa} ({} qw) vs the port's {q2} ({} qw)",
                            a.len(),
                            d2.len() / 16
                        ));
                        break 'g;
                    }
                    let role = roles(a);
                    for (i, (wa, wb)) in a.iter().flatten().zip(b.iter().flatten()).enumerate() {
                        let wt = u32::from_le_bytes(d2[4 * i..4 * i + 4].try_into().unwrap());
                        if wa != wb {
                            n.pointer_words += 1;
                            *n.where_ptr.entry(role[i].clone()).or_default() += 1;
                        } else if *wa != wt {
                            fails.push(format!(
                                "{db} camera {ci} group {g} kick {k} word {i} ({}): {wa:#010x} vs the port's {wt:#010x}",
                                role[i]
                            ));
                            break 'g;
                        }
                    }
                    n.packets += 1;
                    n.qw += a.len() as u64;
                }
                n.groups += 1;
            }
            if ci == 0 {
                first = Some(t);
            }
        }
        eprintln!("  {db}: compared at {:.1} s", t_start.elapsed().as_secs_f64());
        // the negative control: VU1's data memory not filled (the start-up without zRndrInit's
        // fill) must make the first frame's packets differ from the port's -- group by group,
        // to the first that differs (VU1 on unmarked memory may run away)
        if let Some(t) = &first {
            let (cam, regions) = cameras(&w)[0];
            let mut pc = Pipeline::new(&ovl).unwrap();
            pc.vu.mem.fill(0);
            pc.keep_kicks = true;
            let mut fr = pkt::frame::Frame::new(&w, &e.assets, &cam, 0.0, regions).unwrap();
            let (block, _, _) = fr.render(2, 0, -1);
            let (mine, _) = client::pipeline::groups(&fr, &block);
            let mut st = Default::default();
            for (g, o) in mine.iter().zip(their_groups(t)) {
                pc.kicks.clear();
                pc.feed_group(&w, &e.assets, g, &mut st);
                let differs =
                    pc.kicks.len() != o.gif.len()
                        || pc.kicks.iter().zip(&o.gif).any(|((q, a), (q2, d))| {
                            q != q2 || a.iter().flatten().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>() != *d
                        });
                if differs {
                    control_failed += 1;
                    break;
                }
            }
        }
        eprintln!("  {db}: control at {:.1} s", t_start.elapsed().as_secs_f64());
        eprintln!("{db}: done ({} frames so far, {} packets)", n.frames, n.packets);
        o.package("");
    }
    eprintln!(
        "end to end: {} frames, {} groups, {} XGKICK packets ({} quadwords) agree with the port's; {} frames followed only to a word this side cannot know",
        n.frames, n.groups, n.packets, n.qw, n.stopped
    );
    eprintln!("words that move with the pointer bases: {} -- {:?}", n.pointer_words, n.where_ptr);
    eprintln!(
        "negative control (VU1's memory unfilled): {control_failed} of {} maps differ",
        maps.len()
    );
    for x in fails.iter().take(20) {
        eprintln!("FAIL {x}");
    }
    assert!(fails.is_empty(), "{} frames differ", fails.len());
    assert!(n.frames == 0 || control_failed > 0, "the negative control never failed");
}
