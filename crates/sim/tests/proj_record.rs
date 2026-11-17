//! Lane S24: a thrown grenade's flight (`sim::proj`, CZProjectile) held to the port's record --
//! the projectile's own queries, which PLAT_DI_TRACE already prints: each frame's ray (`[di] B`,
//! the indirect-fire table's set, buffer 128, the owner ignored) from the frame's start to its end,
//! with its hits; the blast's proximity (a type-4 set at the point, its radius in the tip's x); the
//! detonation's two altitudes (`[di] A` under the point); RegisterNextHit's rays to each node the
//! blast reached (the direct-fire table's set, buffer 40, the node ignored); and the removal's
//! falls. Every launch of the record (the `Wf` lines: lane S23 holds them bit for bit to
//! `sim::throw`'s posed launch) is flown here from its place and velocity: every ray's tail and tip
//! bit for bit, its hits computed by `sim::collide` and compared, the bounces, the rest, the fuse,
//! the blast's point and radius, the altitudes' points and hits, the next-hit rays' order, tail
//! and node, the frame it is freed -- and no projectile line of the record left unclaimed.
//! SOCOM_PROJ_RECS (default ~/.cache/socom-sim/s23-weapon-6, plus s24-weapon-7 when present).
//! Fed: dT, the launch, the proximity's hits (a sphere set), the next-hit rays' far ends (the
//! node's box).
//! Negative controls (`sim::proj::set_control`): the first hit undamped, a liquid stopping the shot,
//! the fuse run from the launch frame -- each must differ, the frame reported.
mod common;
use sim::collide::{self, Hit, Set};
use sim::proj::{self, Alt, PHit, Proj, ProjK, Reg};

struct Frame {
    n: usize,
    dt: f32,
    fires: Vec<([f32; 3], [f32; 3], i32)>,
    di: Vec<collide::DiLine>,
}

fn hexf(s: &str) -> f32 {
    sim::record::hexf(s).unwrap_or_else(|| panic!("hex float {s}"))
}

fn parse(log: &str) -> Vec<Frame> {
    let mut out: Vec<Frame> = vec![];
    for l in log.lines() {
        if let Some(r) = l.strip_prefix("[sim] F ") {
            let t: Vec<&str> = r.split(' ').collect();
            out.push(Frame {
                n: t[0].parse().unwrap(),
                dt: hexf(t[2]),
                fires: vec![],
                di: vec![],
            });
        } else if let Some(r) = l.strip_prefix("[sim] Wf ") {
            let t: Vec<&str> = r.split(' ').collect();
            let f = |k: usize| hexf(t[k]);
            if let Some(fr) = out.last_mut() {
                fr.fires.push(([f(2), f(3), f(4)], [f(5), f(6), f(7)], t[1].parse().unwrap()));
            }
        } else if l.starts_with("[di] ")
            && let Some(fr) = out.last_mut()
        {
            fr.di.push(collide::parse_di(l, false).unwrap_or_else(|| panic!("bad line {l}")));
        }
    }
    out
}

fn bits(p: [f32; 3]) -> [u32; 3] {
    p.map(f32::to_bits)
}

fn same_hits(a: &[Hit], b: &[Hit]) -> bool {
    let key = |h: &Hit| (bits(h.pos), bits(h.norm), h.flags, h.index, h.node.clone());
    let mut x: Vec<_> = a.iter().map(key).collect();
    let mut y: Vec<_> = b.iter().map(key).collect();
    x.sort();
    y.sort();
    x == y
}

/// A projectile line of the record: the indirect-fire set's (buffer 128) or a next-hit ray (40).
fn is_proj(d: &collide::DiLine) -> bool {
    d.kind == b'B' && d.set.buf == 128
}

#[derive(Default, Debug)]
struct Report {
    launches: usize,
    rays: usize,
    rays_same: usize,
    hits_same: usize,
    hits_n: usize,
    prox: usize,
    prox_same: usize,
    alts: usize,
    alts_same: usize,
    nexts: usize,
    nexts_same: usize,
    freed: usize,
    bounces: u32,
    rests: u32,
    liquids: u32,
    unclaimed: usize,
    first_diff: Option<(usize, String)>,
    refused: Option<(usize, &'static str)>,
}

struct Ctx<'a> {
    col: collide::Collide<'a>,
    vu0: sim::body::Vu0,
    mats: &'a sim::material::Materials,
    k: &'a dyn Fn(u8) -> Option<ProjK>,
}

fn to_phit(h: &Hit, mats: &sim::material::Materials) -> PHit {
    // (GetMaterial: the polygon's material, the default for 0; none without a polygon)
    let material = if h.index == usize::MAX || (h.flags == 0 && h.index as i64 == -1) {
        0
    } else {
        mats.of_poly(h.material())
    };
    PHit {
        pos: h.pos,
        norm: h.norm,
        material,
        node: h.node.clone(),
    }
}

fn run(frames: &[Frame], cx: &mut Ctx) -> Report {
    let mut r = Report::default();
    let mut live: Vec<Proj> = vec![];
    let mut diff = |r: &mut Report, n: usize, s: String| {
        if r.first_diff.is_none() {
            r.first_diff = Some((n, s));
        }
    };
    for f in frames {
        let mut claimed = vec![false; f.di.len()];
        let mut keep = vec![];
        for mut p in std::mem::take(&mut live) {
            let reg = p.pre_tick(f.dt);
            let mut hits: Vec<PHit> = vec![];
            match &reg {
                Reg::None => {}
                Reg::Ray { tail, tip, delayed } => {
                    r.rays += 1;
                    let i = (0..f.di.len()).find(|&i| !claimed[i] && is_proj(&f.di[i]) && f.di[i].set.ty() == 2);
                    let Some(i) = i else {
                        diff(&mut r, f.n, format!("a ray {tail:?} -> {tip:?}: none in the record"));
                        continue;
                    };
                    claimed[i] = true;
                    let d = &f.di[i];
                    if bits(d.set.tail) != bits(*tail) || bits(d.set.tip) != bits(*tip) || (d.set.word0 >> 19 & 1 == 1) != *delayed {
                        diff(
                            &mut r,
                            f.n,
                            format!(
                                "the ray {tail:?} -> {tip:?} delayed {delayed} vs {:?} -> {:?} word {:x}",
                                d.set.tail, d.set.tip, d.set.word0
                            ),
                        );
                    } else {
                        r.rays_same += 1;
                    }
                    // the world's answer to the record's set, computed here
                    let mut s: Set = d.set.clone();
                    s.tail = *tail;
                    s.tip = *tip;
                    let mut sets = [s];
                    cx.col.batch(&mut cx.vu0, &mut sets, &[std::ptr::null()]);
                    r.hits_n += 1;
                    if same_hits(&sets[0].hits, &d.hits) {
                        r.hits_same += 1;
                    } else {
                        diff(
                            &mut r,
                            f.n,
                            format!(
                                "the ray's hits: here {:?} port {:?}",
                                sets[0]
                                    .hits
                                    .iter()
                                    .map(|h| (h.pos, String::from_utf8_lossy(&h.node).into_owned()))
                                    .collect::<Vec<_>>(),
                                d.hits
                                    .iter()
                                    .map(|h| (h.pos, String::from_utf8_lossy(&h.node).into_owned()))
                                    .collect::<Vec<_>>()
                            ),
                        );
                    }
                    if d.hits.iter().any(|h| !cx.col.knows(&h.node)) {
                        r.refused
                            .get_or_insert((f.n, "a ray's hit on a node the mission made (a SEAL's: its owner test)"));
                    }
                    hits = sets[0].hits.iter().map(|h| to_phit(h, cx.mats)).collect();
                }
                Reg::Prox { at, radius } => {
                    r.prox += 1;
                    let i = (0..f.di.len()).find(|&i| !claimed[i] && is_proj(&f.di[i]) && f.di[i].set.ty() == 4);
                    let Some(i) = i else {
                        diff(&mut r, f.n, format!("the blast's proximity at {at:?}: none in the record"));
                        continue;
                    };
                    claimed[i] = true;
                    let d = &f.di[i];
                    if bits(d.set.tail) == bits(*at) && d.set.tip[0].to_bits() == radius.to_bits() {
                        r.prox_same += 1;
                    } else {
                        diff(
                            &mut r,
                            f.n,
                            format!("the proximity {at:?} r {radius} vs {:?} {:?}", d.set.tail, d.set.tip),
                        );
                    }
                    if d.hits.iter().any(|h| cx.col.knows(&h.node)) {
                        r.refused
                            .get_or_insert((f.n, "a blast's hit on a world node (its extension: not known)"));
                    }
                    // (fed: a sphere set)
                    p.answer_prox(
                        d.hits
                            .iter()
                            .map(|h| PHit {
                                pos: h.pos,
                                norm: h.norm,
                                material: 0,
                                node: h.node.clone(),
                            })
                            .collect(),
                    );
                }
                Reg::Next { tail, node } => {
                    r.nexts += 1;
                    let i = (0..f.di.len()).find(|&i| {
                        !claimed[i]
                            && f.di[i].kind == b'B'
                            && f.di[i].set.buf == 40
                            && f.di[i].set.ty() == 2
                            && bits(f.di[i].set.tail) == bits(*tail)
                    });
                    match i {
                        Some(i) if f.di[i].set.ignore.as_deref() == Some(&node[..]) => {
                            claimed[i] = true;
                            r.nexts_same += 1;
                        }
                        _ => diff(
                            &mut r,
                            f.n,
                            format!(
                                "the next hit's ray {tail:?} to {}: not in the record",
                                String::from_utf8_lossy(node)
                            ),
                        ),
                    }
                }
            }
            let mut alts: Vec<Alt> = vec![];
            match p.post_tick(f.dt, &hits, cx.mats, &mut alts) {
                Err(e) => {
                    r.refused.get_or_insert((f.n, e));
                    continue;
                }
                Ok(freed) => {
                    for a in &alts {
                        r.alts += 1;
                        let i = (0..f.di.len()).find(|&i| {
                            !claimed[i]
                                && f.di[i].kind == b'A'
                                && f.di[i].set.tail[0].to_bits() == a.at[0].to_bits()
                                && f.di[i].set.tail[2].to_bits() == a.at[2].to_bits()
                        });
                        let Some(i) = i else {
                            diff(&mut r, f.n, format!("the altitude under {:?}: none in the record", a.at));
                            continue;
                        };
                        claimed[i] = true;
                        let mut s = f.di[i].set.clone();
                        cx.col.altitude(&mut cx.vu0, &mut s, std::ptr::null());
                        if same_hits(&s.hits, &f.di[i].hits) {
                            r.alts_same += 1;
                        } else {
                            diff(&mut r, f.n, format!("the altitude's hits under {:?}", a.at));
                        }
                    }
                    if freed {
                        r.freed += 1;
                        r.bounces += p.bounces;
                        r.rests += p.rests;
                        r.liquids += p.liquids;
                        continue;
                    }
                }
            }
            keep.push(p);
        }
        live = keep;
        // the frame's launches (CZKit::Fire: inside the entities' tick, after the list's PreTick)
        for &(pos, vel, id) in &f.fires {
            let Some(k) = (cx.k)(id as u8) else {
                r.refused.get_or_insert((f.n, "a round of an item the flight does not read"));
                continue;
            };
            match Proj::launch(k, pos, vel, [0.0; 3]) {
                Ok(mut p) => {
                    proj::early_fuse(&mut p, f.dt);
                    r.launches += 1;
                    live.push(p);
                }
                Err(e) => {
                    r.refused.get_or_insert((f.n, e));
                }
            }
        }
        for (i, d) in f.di.iter().enumerate() {
            if !claimed[i] && is_proj(d) {
                r.unclaimed += 1;
                diff(
                    &mut r,
                    f.n,
                    format!(
                        "a projectile line not made here: {} {:x} {:?} -> {:?}",
                        d.kind as char, d.set.word0, d.set.tail, d.set.tip
                    ),
                );
            }
        }
    }
    r
}

#[test]
fn projectile_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_PROJ_RECS").unwrap_or_else(|_| {
        let mut v = vec![format!("{home}/.cache/socom-sim/s23-weapon-6")];
        let s24 = format!("{home}/.cache/socom-sim/s24-weapon-7");
        if std::path::Path::new(&format!("{s24}/run.log")).exists() {
            v.push(s24);
        }
        v.join(":")
    });
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    common::require_records("proj_record", &recs);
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
    let mats = sim::material::Materials::load(&mut files, "m51", world.default_material.as_deref()).expect("materials");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let rd = |a: u32| f32::from_le_bytes(ovl.ftscore.at(a, 4).expect("OVL1").try_into().unwrap());
    let scale = rd(0x3DFE10);
    // CZWeapon::Open: zwep::personMaterialId, ResolveMaterialIndex of OVL1 0x3FD328's name
    let pname: Vec<u8> = ovl
        .ftscore
        .at(0x3FD328, 32)
        .expect("OVL1")
        .iter()
        .take_while(|&&b| b != 0)
        .copied()
        .collect();
    let person = mats.resolve(&pname);
    println!(
        "  the world's scale {scale}; the person material {:?} -> {person}",
        String::from_utf8_lossy(&pname)
    );
    let wz = gamez::zar::Zar::open(&files.disc_file("run/zweapon.zar").expect("ZWEAPON.ZAR"), 0, 1).expect("ZWEAPON.ZAR");
    let wr = gamez::rdr::create(wz.fetch(wz.root.find(b"zweapon.rdr").expect("zweapon.rdr")).unwrap()).unwrap();
    let kof = |id: u8| ProjK::read(&wr, id, ui::equip::id_type(id), scale, person);
    println!("  the flashbang's flight: {:?}", kof(123));
    for dir in recs.split(':') {
        let Ok(log) = std::fs::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let frames = parse(&String::from_utf8_lossy(&log));
        let mut cx = Ctx {
            col: collide::Collide::new(&world, &eng.assets),
            vu0: sim::body::Vu0::new(&ovl.ftscore).expect("VU0"),
            mats: &mats,
            k: &kof,
        };
        cx.col.materials = Some(&mats);
        let r = run(&frames, &mut cx);
        println!("{dir}: {r:?}");
        assert!(r.launches >= 1, "{dir}: no launch");
        assert!(
            r.first_diff.is_none() && r.refused.is_none(),
            "{dir}: {:?} {:?}",
            r.first_diff,
            r.refused
        );
        assert!(r.rays > 0 && r.rays_same == r.rays && r.hits_same == r.hits_n, "{dir}: the rays");
        assert!(
            r.freed == r.launches && r.prox == r.launches && r.prox_same == r.prox,
            "{dir}: every launch flown to its removal"
        );
        assert!(
            r.alts_same == r.alts && r.nexts_same == r.nexts && r.unclaimed == 0,
            "{dir}: the detonations"
        );
        for (k, what) in [
            (1u8, "the first hit undamped"),
            (2, "a liquid stopping the shot"),
            (3, "the fuse run from the launch frame"),
        ] {
            proj::set_control(k);
            let n = run(&frames, &mut cx);
            proj::set_control(0);
            println!(
                "  negative control ({what}): first {:?} refused {:?}",
                n.first_diff.as_ref().map(|d| (d.0, &d.1[..d.1.len().min(200)])),
                n.refused
            );
            // (a liquid's control has nothing to change where no flight meets one: reported)
            if k != 2 || r.liquids > 0 {
                assert!(
                    n.first_diff.is_some() || n.refused.is_some(),
                    "{dir}: the control ({what}) made no difference"
                );
            }
        }
    }
}
