//! The world's collision (lane S3, `sim::collide`) held to the port's `[di]` lines: every grid
//! query of the mission (`PLAT_DI_TRACE=1 tools/sim_record.sh`), its hits. SOCOM_DI_RECS, default
//! ~/.cache/socom-sim/s3turn1. A query naming a node this world does not hold (a SEAL's) is
//! counted apart.
use sim::{body, collide};

struct Q {
    frame: usize,
    cam: bool,
    kind: u8,
    set: collide::Set,
    want: Vec<collide::Hit>,
}

fn hx(s: &str) -> f32 {
    sim::record::hexf(s).unwrap_or_else(|| panic!("bad float {s}"))
}

fn parse(log: &str) -> Vec<Q> {
    let old = std::env::var("DI_FMT").as_deref() == Ok("old");
    let mut out = vec![];
    let mut frame = 0;
    for l in log.lines() {
        if let Some(r) = l.strip_prefix("[sim] F ") {
            frame = r.split(' ').next().unwrap().parse().unwrap();
            continue;
        }
        let Some(r) = l.strip_prefix("[di] ") else { continue };
        let t: Vec<&str> = r.split(' ').collect();
        let f3 = |i: usize| [hx(t[i]), hx(t[i + 1]), hx(t[i + 2])];
        // the first records (DI_FMT=old) printed the type and the ray's character bit, no buffer
        let (word0, buf) = if old {
            let ty: u32 = t[1].parse().unwrap();
            let ch: u32 = t[2].parse().unwrap();
            (ty | ch << 16 | ch << 17, 256)
        } else {
            (u32::from_str_radix(t[1], 16).unwrap(), t[2].parse().unwrap())
        };
        let ignore = (t[3] != "-").then(|| t[3].as_bytes().to_vec());
        assert_eq!(t[4], "tail");
        let tail = f3(5);
        let tip = f3(9);
        let mask = u32::from_str_radix(t[13], 16).unwrap();
        let n: usize = t[15].parse().unwrap();
        let mut want = vec![];
        let mut i = 16;
        for _ in 0..n {
            assert_eq!(t[i], "h");
            let pos = f3(i + 1);
            let norm = f3(i + 4);
            let flags = if t[i + 7] == "-" { 0 } else { u32::from_str_radix(t[i + 7], 16).unwrap() };
            let index = t[i + 8].parse::<i64>().unwrap() as usize;
            let node = t[i + 9].as_bytes().to_vec();
            want.push(collide::Hit { pos, norm, flags, index, node, node_ptr: std::ptr::null() });
            i += 10;
        }
        let cam = t.get(i) == Some(&"cam") && t.get(i + 1) == Some(&"1");
        out.push(Q {
            frame,
            cam,
            kind: t[0].as_bytes()[0],
            set: collide::Set { word0, tail, tip, buf, mask, ignore, hits: vec![] },
            want,
        });
    }
    out
}

fn same(a: &collide::Hit, b: &collide::Hit) -> bool {
    a.pos.map(f32::to_bits) == b.pos.map(f32::to_bits)
        && a.norm.map(f32::to_bits) == b.norm.map(f32::to_bits)
        && a.flags == b.flags
        && a.index == b.index
        && a.node == b.node
}

fn show(h: &[collide::Hit]) -> String {
    h.iter()
        .map(|h| format!("[{:?} {:?} {:x} {} {}]", h.pos, h.norm, h.flags, h.index, String::from_utf8_lossy(&h.node)))
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn collision_records() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_DI_RECS").unwrap_or_else(|_| format!("{home}/.cache/socom-sim/s3turn1"));
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with("/m51.zdb"))
        .expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut eng = gamez::world::Engine::new();
    let world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let mut vu0 = body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
    let names: std::collections::HashSet<Vec<u8>> = {
        let mut s = std::collections::HashSet::new();
        world.tree.walk(&mut |n| {
            s.insert(n.name.clone());
        });
        for l in &eng.assets.libs {
            for m in &l.models {
                m.node.walk(&mut |n| {
                    s.insert(n.name.clone());
                });
            }
        }
        s
    };
    let max: usize = std::env::var("DI_SHOW").ok().and_then(|v| v.parse().ok()).unwrap_or(5);
    for dir in recs.split(':') {
        let Ok(log) = std::fs::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let qs = parse(&String::from_utf8_lossy(&log));
        let mut col = collide::Collide::new(&world, &eng.assets);
        let (mut same_n, mut diff, mut foreign, mut shown) = (0, 0, 0, 0);
        let mut by_kind = std::collections::BTreeMap::<u8, (usize, usize)>::new();
        let mut i = 0;
        while i < qs.len() {
            // a batch: the frame's consecutive B lines
            let mut j = i + 1;
            if qs[i].kind == b'B' {
                while j < qs.len() && qs[j].kind == b'B' && qs[j].frame == qs[i].frame {
                    j += 1;
                }
            }
            let mut sets: Vec<collide::Set> = qs[i..j].iter().map(|q| q.set.clone()).collect();
            let ign: Vec<*const gamez::node::Node> = sets.iter().map(|_| std::ptr::null()).collect();
            col.camera_flag = qs[i].cam;
            match qs[i].kind {
                b'B' => col.batch(&mut vu0, &mut sets, &ign),
                b'A' => col.altitude(&mut vu0, &mut sets[0], std::ptr::null()),
                _ => col.intersect(&mut vu0, &mut sets[0], std::ptr::null()),
            }
            for (q, s) in qs[i..j].iter().zip(&sets) {
                let e = by_kind.entry(q.kind).or_default();
                if q.want.iter().any(|h| !names.contains(&h.node)) {
                    foreign += 1;
                    continue;
                }
                let ok = q.want.len() == s.hits.len() && q.want.iter().zip(&s.hits).all(|(a, b)| same(a, b));
                if ok {
                    same_n += 1;
                    e.0 += 1;
                } else {
                    diff += 1;
                    e.1 += 1;
                    if shown < max && std::env::var("DI_KIND").map_or(true, |k| k.as_bytes()[0] == q.kind) {
                        shown += 1;
                        println!(
                            "frame {} {} {:x} tail {:?} tip {:?}\n  port {}\n  here {}",
                            q.frame,
                            q.kind as char,
                            q.set.word0,
                            q.set.tail,
                            q.set.tip,
                            show(&q.want),
                            show(&s.hits)
                        );
                    }
                }
            }
            i = j;
        }
        println!(
            "{dir}: {} queries, {same_n} agree, {diff} differ, {foreign} hit a mission node; by kind {:?}; refused {:?}; camera-flag polygons without the material test {}",
            qs.len(),
            by_kind.iter().map(|(k, v)| (*k as char, *v)).collect::<Vec<_>>(),
            col.refused,
            col.camera_material.get()
        );
    }
}
