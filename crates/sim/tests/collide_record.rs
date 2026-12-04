//! The world's collision (lane S3, `sim::collide`) held to the port's `[di]` lines: every grid
//! query of the mission (`PLAT_DI_TRACE=1 tools/sim_record.sh`), its hits. SOCOM_DI_RECS, default
//! ~/.cache/socom-sim/s8-{walk,turn,move,stance,slope,wall2}-1 (lane S8, the newlib rand; earlier fix-*) (made after decomp 3768a518: the SEALs'
//! probe sets keep their hits). A hit on a node this world does not hold (a SEAL's) is counted apart.
//! Negative control: the camera's flag ignored -- its rays through volumetric and camera-passable
//! polygons then differ.
mod common;
use sim::{body, collide};

struct Q {
    frame: usize,
    /// the log line's number: a batch is a run of ADJACENT B lines (lane n37)
    line: usize,
    cam: bool,
    kind: u8,
    set: collide::Set,
    want: Vec<collide::Hit>,
}

fn parse(log: &str) -> Vec<Q> {
    let old = std::env::var("DI_FMT").as_deref() == Ok("old");
    let mut out = vec![];
    let mut frame = 0;
    for (line, l) in log.lines().enumerate() {
        if let Some(r) = l.strip_prefix("[sim] F ") {
            frame = r.split(' ').next().unwrap().parse().unwrap();
            continue;
        }
        if !l.starts_with("[di] ") {
            continue;
        }
        let d = collide::parse_di(l, old).unwrap_or_else(|| panic!("bad line {l}"));
        out.push(Q { frame, line, cam: d.cam == Some(true), kind: d.kind, set: d.set, want: d.hits });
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
    let recs = std::env::var("SOCOM_DI_RECS").unwrap_or_else(|_| {
        ["s8-walk-1", "s8-turn-1", "s8-move-1", "s8-stance-1", "s8-slope-1", "s8-wall2-1"]
            .map(|r| format!("{home}/.cache/socom-sim/{r}"))
            .join(":")
    });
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
    let mats = sim::material::Materials::load(&mut files, "m51", world.default_material.as_deref()).expect("materials.rdr");
    println!(
        "materials: {} (default {} {:?}), volumetric {:?}",
        mats.list.len(),
        mats.default,
        world.default_material.as_deref().map(String::from_utf8_lossy),
        mats.list.iter().filter(|m| m.volumetric).map(|m| String::from_utf8_lossy(&m.name).into_owned()).collect::<Vec<_>>()
    );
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
    common::require_records("collide_record", &recs);
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let qs = parse(&String::from_utf8_lossy(&log));
        let mut col = collide::Collide::new(&world, &eng.assets);
        col.materials = Some(&mats);
        let (mut same_n, mut diff, mut foreign, mut shown) = (0, 0, 0, 0);
        let mut by_kind = std::collections::BTreeMap::<u8, (usize, usize)>::new();
        let mut i = 0;
        while i < qs.len() {
            // a batch: a run of adjacent B lines (lane n37: any other line between ends it -- sn3-meet6A's frame 1536
            // has the pool's delayed batch and the down rays' a hundred lines apart; read as one, the first's sets met
            // oaktree_near once more, a cell the second marked)
            let mut j = i + 1;
            if qs[i].kind == b'B' {
                while j < qs.len() && qs[j].kind == b'B' && qs[j].line == qs[j - 1].line + 1 {
                    j += 1;
                }
            }
            let mut sets: Vec<collide::Set> = qs[i..j].iter().map(|q| q.set.clone()).collect();
            let ign: Vec<*const gamez::node::Node> = sets.iter().map(|_| std::ptr::null()).collect();
            col.camera_flag = qs[i].cam && std::env::var("DI_NEGATIVE").is_err();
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
                // the port's hits less those on nodes the mission made (a SEAL's limbs, an entity's
                // model: LoadVehicles' and the entities' nodes are not in LoadWorld's world) are ours, in
                // order: counted apart
                let mission_only = !ok
                    && q.want.len() > s.hits.len()
                    && {
                        let mut k = 0;
                        for w in &q.want {
                            if k < s.hits.len() && same(w, &s.hits[k]) {
                                k += 1;
                            }
                        }
                        k == s.hits.len()
                    };
                if mission_only {
                    foreign += 1;
                    if shown < max && std::env::var("DI_KIND").as_deref() == Ok("M") {
                        shown += 1;
                        println!("frame {} mission node: port {}", q.frame, show(&q.want));
                    }
                    continue;
                }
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
            "{dir}: {} queries, {same_n} agree, {diff} differ, {foreign} hit a node the mission made; by kind {:?}; refused {:?}; camera-flag polygons without the material test {}",
            qs.len(),
            by_kind.iter().map(|(k, v)| (*k as char, *v)).collect::<Vec<_>>(),
            col.refused,
            col.camera_material.get()
        );
        if std::env::var("DI_NEGATIVE").is_err() {
            assert_eq!(diff, 0, "{dir}: the collision");
            assert!(col.refused.is_none(), "{dir}: refused {:?}", col.refused);
        }
    }
}
