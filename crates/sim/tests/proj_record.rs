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
//! SOCOM_PROJ_RECS (default -- lane S33 -- s33-weapon-7, s33-weapon-6 and
//! s33-weapon-8, every teammate posed: in place of s24-weapon-7, s26-weapon-6, s28-weapon-7 and s30-weapon-8). Lane S35: s23-weapon-6 left out of
//! the default -- s33-weapon-6 is its pad with every SEAL posed, the bodies computed where it fed 9 next-hit hits.
//! Lane S28: a ray's or an altitude's hit on a SEAL's limb (the PERSON material) or a node the stun's
//! `[sim] Xg` lines name a SEAL's (its held weapon, `di_1`) is the record's -- fed into the flight
//! (s28-weapon-8's second flashbang struck bravo2's rifle and forearm, 3426 and 3431), counted.
//! Fed: dT, the launch, the proximity's hits (a sphere set), the next-hit rays' far ends (the
//! node's box).
//! Lane S26: on a record with the SEALs' lines (socom-port `SIM=2`: s24-weapon-7 re-recorded in
//! place, s26-weapon-6) the blast's proximity is computed (`Collide::proximity` over the SEALs as
//! `collide::Character`s: the cube about the point against each node's box centre, the grid's walk
//! with each cell's list the last moved first) and each next-hit ray's far end (the node's box centre
//! in the world); the next-hit ray's world hits are computed (the SEALs' limbs and weapons the
//! record's: fed) and HandleNextHit's CheckHit decides which SEALs the flash reaches -- held to the
//! head ray each such SEAL's HandleDamageExplosive registers the next frame (buffer 64, the SEAL
//! ignored). Controls: a SEAL's limb stopping the blast, the cells' lists in the entity order, the
//! far end at the node's place.
//! Lane S31: on a record that poses every SEAL (s30-weapon-8) the flights' rays, the next hits' rays and
//! the altitudes are answered whole with the SEALs' bodies in the grid (`common::chars`): nothing fed;
//! control: the bodies left out. The others keep the fed hits above.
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
    /// (lane S26) every SEAL at the frame's end (socom-port `PLAT_SIM_TRACE=2`'s `[sim] S` lines:
    /// the entity's id, m_posW, m_quat) -- the grid's characters.
    seals: Vec<(u32, [f32; 3], [f32; 4])>,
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
                seals: vec![],
            });
        } else if let Some(r) = l.strip_prefix("[sim] Wf ") {
            let t: Vec<&str> = r.split(' ').collect();
            let f = |k: usize| hexf(t[k]);
            if let Some(fr) = out.last_mut() {
                fr.fires.push(([f(2), f(3), f(4)], [f(5), f(6), f(7)], t[1].parse().unwrap()));
            }
        } else if let Some(r) = l.strip_prefix("[sim] S ") {
            let t: Vec<&str> = r.split(' ').collect();
            let f = |k: usize| hexf(t[k]);
            if let Some(fr) = out.last_mut()
                && t.get(2) == Some(&"pos")
                && t.get(10) == Some(&"quat")
            {
                fr.seals.push((t[0].parse().unwrap(), [f(3), f(4), f(5)], [f(11), f(12), f(13), f(14)]));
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
    /// (lane S26) the proximity's hits computed over the SEALs and equal (order and nodes), or fed
    /// (a record without SEAL lines); the next hits' far ends computed and equal, or fed.
    /// (lane S26) the next hits' rays' world hits computed and equal, the SEAL limbs' hits fed;
    /// CheckHit's verdicts, equal to the head rays the record shows (and those reached).
    next_hits: usize,
    next_hits_same: usize,
    next_hits_fed: usize,
    next_hits_person: usize,
    flashes: usize,
    flashes_same: usize,
    flashes_reached: usize,
    prox_computed: usize,
    prox_hits_same: usize,
    prox_fed: usize,
    next_tips: usize,
    next_tips_same: usize,
    next_tips_fed: usize,
    /// (lane S28) a flight's ray hits on the SEALs' limbs and weapons, the record's (fed)
    ray_hits_fed: usize,
    alt_hits_fed: usize,
    /// (lane S31) on a record with every SEAL posed (`common::chars`): the rays', next hits' and
    /// altitudes' whole answers computed -- the world's and the SEALs' bodies' -- and the hits on bodies
    body_sets: usize,
    body_hits: usize,
    /// (lane S33) under the bodies' negative control: the sets whose whole answer differs from the port's
    answers_differ: usize,
    freed: usize,
    bounces: u32,
    rests: u32,
    liquids: u32,
    unclaimed: usize,
    first_diff: Option<(usize, String)>,
    refused: Option<(usize, &'static str)>,
}

/// (lane S26) the SEALs' node names by entity id: each named node's own rays (a set ignoring it:
/// the AI's looks, the player's probes) voted to the SEAL whose place at the frame's end lies
/// nearest the ray's tail on the flat.
fn seal_names(frames: &[Frame]) -> std::collections::HashMap<u32, Vec<u8>> {
    let mut votes: std::collections::HashMap<(u32, Vec<u8>), usize> = Default::default();
    for f in frames {
        for d in &f.di {
            let Some(name) = d.set.ignore.as_ref() else { continue };
            if d.kind != b'B' || name.is_empty() || name == b"-" {
                continue;
            }
            let t = d.set.tail;
            let best = f.seals.iter().min_by(|a, b| {
                let da = (a.1[0] - t[0]).powi(2) + (a.1[2] - t[2]).powi(2);
                let db = (b.1[0] - t[0]).powi(2) + (b.1[2] - t[2]).powi(2);
                da.total_cmp(&db)
            });
            if let Some(b) = best
                && (b.1[0] - t[0]).powi(2) + (b.1[2] - t[2]).powi(2) < 25.0
            {
                *votes.entry((b.0, name.clone())).or_default() += 1;
            }
        }
    }
    let mut best: std::collections::HashMap<u32, (Vec<u8>, usize)> = Default::default();
    for ((id, name), n) in votes {
        let e = best.entry(id).or_insert((name.clone(), 0));
        if n > e.1 {
            *e = (name, n);
        }
    }
    best.into_iter().map(|(k, v)| (k, v.0)).collect()
}

struct Ctx<'a> {
    /// zwep::personMaterialId (PERSON).
    person: usize,
    names: std::collections::HashMap<u32, Vec<u8>>,
    /// (lane S28) the nodes the record shows a SEAL holds (the `[sim] Xg` lines' hits with an
    /// owner): a flight's hit on one is fed
    char_nodes: std::collections::HashSet<Vec<u8>>,
    col: collide::Collide<'a>,
    vu0: sim::body::Vu0,
    mats: &'a sim::material::Materials,
    k: &'a dyn Fn(u8) -> Option<ProjK>,
    /// (lane S31) the bodies and the record's frames as `common::chars` reads them; `no_bodies` the
    /// negative control (the bodies left out)
    bodies: Option<&'a common::chars::Bodies>,
    lf: &'a [common::chars::LogFrame],
    no_bodies: bool,
}

/// (lane S31) a line's whole answer with the SEALs' bodies in the grid (`common::chars`): the bodies as
/// the frame before's end left them, or this frame's after the entity ticks (the line's place); none
/// without the bodies. The count of hits on a body comes back too.
fn body_hits(cx: &mut Ctx, fi: usize, k: usize, set: &Set, kind: u8, cam: Option<bool>) -> Option<(Vec<Hit>, usize)> {
    let b = cx.bodies?;
    let lf = &cx.lf[fi];
    let lp = &cx.lf[fi.checked_sub(1)?];
    let at = if lf.di_late[k] { lf } else { lp };
    let nodes = if cx.no_bodies { vec![] } else { b.nodes(at, Default::default()).ok()?? };
    cx.col.set_chars(nodes);
    let line = collide::DiLine { kind, set: set.clone(), hits: vec![], cam };
    let h = b.walk_cam(&mut cx.col, &mut cx.vu0, &line, b.asker(lf, k), lf.di_cam[k].as_ref(), true);
    let n = h.iter().filter(|x| b.owner(&cx.col, x).is_some()).count();
    cx.col.set_chars(vec![]);
    Some((h, n))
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

thread_local! {
    static ORDER: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// (lane S26) the grid's characters from a frame's S lines, named (an unnamed SEAL is left out: no
/// set names it), each cell's list the last moved first -- every SEAL's node is set each frame in
/// the entity list's order, so the list's later entity comes first (`ORDER` 1: the list's order,
/// the negative control; 2 the next hit's far end at the node's place).
fn chars_of(f: &Frame, names: &std::collections::HashMap<u32, Vec<u8>>) -> Vec<collide::Character> {
    let mut v: Vec<collide::Character> = f
        .seals
        .iter()
        .filter_map(|(id, pos, q)| Some(collide::Character::seal(names.get(id)?, q, *pos)))
        .collect();
    if ORDER.with(|c| c.get()) != 1 {
        v.reverse();
    }
    v
}

fn run(frames: &[Frame], cx: &mut Ctx) -> Report {
    let mut r = Report::default();
    let mut live: Vec<Proj> = vec![];
    let diff = |r: &mut Report, n: usize, s: String| {
        if r.first_diff.is_none() {
            r.first_diff = Some((n, s));
        }
    };
    // (lane S26) CheckHit's verdicts: the frame the SEAL's head ray is due, the blast's point, the
    // SEAL, whether it was reached
    let mut flashes: Vec<(usize, [f32; 3], Vec<u8>, bool)> = vec![];
    for (fi, f) in frames.iter().enumerate() {
        for (due, tail, node, reached) in flashes.iter().filter(|x| x.0 == f.n) {
            let i = (0..f.di.len()).find(|&i| {
                let d = &f.di[i];
                d.kind == b'B' && d.set.buf == 64 && d.set.ignore.as_deref() == Some(&node[..]) && bits(d.set.tail) == bits(*tail)
            });
            r.flashes += 1;
            if i.is_some() == *reached {
                r.flashes_same += 1;
                if *reached {
                    r.flashes_reached += 1;
                }
            } else {
                diff(
                    &mut r,
                    *due,
                    format!("CheckHit {reached} for {}, the port's head ray {}", String::from_utf8_lossy(node), i.is_some()),
                );
            }
        }
        // (lane S26) the SEALs as the last frame left them (the S lines at its end), in the order
        // the grid's cells list them -- see `chars_of`
        let chars = fi.checked_sub(1).map(|i| chars_of(&frames[i], &cx.names)).unwrap_or_default();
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
                    r.hits_n += 1;
                    if let Some((h, nb)) = body_hits(cx, fi, i, &s, b'B', d.cam) {
                        r.body_sets += 1;
                        r.body_hits += nb;
                        if same_hits(&h, &d.hits) {
                            r.hits_same += 1;
                        } else if cx.no_bodies {
                            r.answers_differ += 1;
                        } else {
                            diff(&mut r, f.n, format!("the ray's hits (the bodies computed): {} here, {} the port's", h.len(), d.hits.len()));
                        }
                        hits = h.iter().map(|h| to_phit(h, cx.mats)).collect();
                    } else {
                    let mut sets = [s];
                    cx.col.batch(&mut cx.vu0, &mut sets, &[std::ptr::null()]);
                    // (lane S28) a hit on a node the mission made -- a SEAL's limb or held weapon (no
                    // character polygons here) -- is the record's: fed into the flight, the world's
                    // hits held to the rest
                    // (a hit not made here on a node a SEAL holds: the trace names it its owner's)
                    let key = |h: &Hit| (bits(h.pos), bits(h.norm), h.flags, h.index, h.node.clone());
                    let ours: Vec<_> = sets[0].hits.iter().map(key).collect();
                    // (a SEAL's limb: AddDIPolys' PERSON material)
                    let is_char = |h: &Hit| {
                        !ours.contains(&key(h))
                            && (!cx.col.knows(&h.node) || cx.char_nodes.contains(&h.node) || to_phit(h, cx.mats).material == cx.person)
                    };
                    let world_only: Vec<Hit> = d.hits.iter().filter(|h| !is_char(h)).cloned().collect();
                    let fed: Vec<Hit> = d.hits.iter().filter(|h| is_char(h)).cloned().collect();
                    if same_hits(&sets[0].hits, &world_only) {
                        r.hits_same += 1;
                        if !fed.is_empty() {
                            r.ray_hits_fed += fed.len();
                            sets[0].hits.extend(fed);
                        }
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
                    hits = sets[0].hits.iter().map(|h| to_phit(h, cx.mats)).collect();
                    }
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
                    let theirs: Vec<Vec<u8>> = d.hits.iter().map(|h| h.node.clone()).collect();
                    let answer: Vec<Vec<u8>> = if f.seals.is_empty() && chars.is_empty() {
                        // (a record without the SEALs' lines: the proximity fed, as lane S24's)
                        r.prox_fed += 1;
                        theirs.clone()
                    } else {
                        // (lane S26) the sphere set computed over the SEALs (`Collide::proximity`)
                        let mut s: Set = d.set.clone();
                        s.tail = *at;
                        s.tip = [*radius, 0.0, 0.0];
                        cx.col.proximity(&mut s, &chars);
                        let ours: Vec<Vec<u8>> = s.hits.iter().map(|h| h.node.clone()).collect();
                        r.prox_computed += 1;
                        if ours == theirs {
                            r.prox_hits_same += 1;
                        } else {
                            let show = |v: &[Vec<u8>]| v.iter().map(|n| String::from_utf8_lossy(n).into_owned()).collect::<Vec<_>>();
                            diff(&mut r, f.n, format!("the proximity's hits {:?}, the port's {:?}", show(&ours), show(&theirs)));
                        }
                        ours
                    };
                    p.answer_prox(
                        answer
                            .into_iter()
                            .map(|node| PHit {
                                pos: [0.0; 3],
                                norm: [0.0; 3],
                                material: 0,
                                node,
                            })
                            .collect(),
                    );
                }
                Reg::Next { tail, node } => {
                    let mut continue_next = false;
                    r.nexts += 1;
                    let i = (0..f.di.len()).find(|&i| {
                        !claimed[i]
                            && f.di[i].kind == b'B'
                            && f.di[i].set.buf == 40
                            && f.di[i].set.ty() == 2
                            && bits(f.di[i].set.tail) == bits(*tail)
                    });
                    // (lane S26) the far end: the node's box centre in the world (the SEAL's matrix as
                    // the last frame left it) -- refused where the record has no SEAL lines
                    let far = chars
                        .iter()
                        .find(|c| &c.name == node)
                        .map(|c| if ORDER.with(|o| o.get()) == 2 { [c.m[12], c.m[13], c.m[14]] } else { c.center_w() });
                    let tip_ok = match (i, far) {
                        (Some(i), Some(t)) => {
                            r.next_tips += 1;
                            let ok = bits(t) == bits(f.di[i].set.tip);
                            if !ok {
                                diff(&mut r, f.n, format!("the next hit's far end {t:?}, the port's {:?}", f.di[i].set.tip));
                            }
                            ok
                        }
                        _ => {
                            r.next_tips_fed += 1;
                            true
                        }
                    };
                    match i {
                        Some(i) if f.di[i].set.ignore.as_deref() == Some(&node[..]) && tip_ok => {
                            claimed[i] = true;
                            r.nexts_same += 1;
                            if far.is_some() {
                                r.next_tips_same += 1;
                            }
                            // (lane S26) the second set's hits: the world's computed (held to the
                            // record's), a SEAL's limbs the record's (fed: no character's polygons
                            // here); then HandleNextHit's CheckHit -- the flash handed to the SEAL
                            // (OnWeaponHit, HandleDamageExplosive) shows as its head's ray from the
                            // blast's point the next frame (buffer 64, the SEAL ignored)
                            let d = &f.di[i];
                            if let Some((h, nb)) = body_hits(cx, fi, i, &d.set, b'B', d.cam) {
                                r.body_sets += 1;
                                r.body_hits += nb;
                                r.next_hits += 1;
                                if same_hits(&h, &d.hits) {
                                    r.next_hits_same += 1;
                                } else if cx.no_bodies {
                            r.answers_differ += 1;
                        } else {
                                    diff(&mut r, f.n, format!("the next hit's ray's hits (the bodies computed): {} here, {} the port's", h.len(), d.hits.len()));
                                }
                                let ph: Vec<PHit> = h.iter().map(|h| to_phit(h, cx.mats)).collect();
                                if ph.iter().any(|x| x.material == cx.person) {
                                    r.next_hits_person += 1;
                                }
                                let reached = p.check_hit(d.set.tail, d.set.tip, &ph, node, cx.mats);
                                flashes.push((f.n + 1, d.set.tail, node.clone(), reached));
                                continue_next = true;
                            }
                            if !continue_next {
                            let mut s: Set = d.set.clone();
                            let mut sets = [s.clone()];
                            cx.col.batch(&mut cx.vu0, &mut sets, &[std::ptr::null()]);
                            s.hits = std::mem::take(&mut sets[0].hits);
                            // every hit computed here is the port's; the port's others are on the
                            // mission's nodes (a SEAL's limbs -- AddDIPolys' PERSON material --, the
                            // weapons the SEALs hold): fed
                            let key = |h: &Hit| (bits(h.pos), bits(h.norm), h.flags, h.index, h.node.clone());
                            let theirs: Vec<_> = d.hits.iter().map(key).collect();
                            let ours: Vec<_> = s.hits.iter().map(key).collect();
                            r.next_hits += 1;
                            if ours.iter().all(|k| theirs.contains(k)) {
                                r.next_hits_same += 1;
                            } else {
                                diff(&mut r, f.n, format!("the next hit's ray's world hits: {} here not the port's", ours.iter().filter(|k| !theirs.contains(k)).count()));
                            }
                            let mut ph: Vec<PHit> = s.hits.iter().map(|h| to_phit(h, cx.mats)).collect();
                            for h in d.hits.iter().filter(|h| !ours.contains(&key(h))) {
                                r.next_hits_fed += 1;
                                if to_phit(h, cx.mats).material == cx.person {
                                    r.next_hits_person += 1;
                                }
                                ph.push(to_phit(h, cx.mats));
                            }
                            // (the record's order: the world's answer is sorted nearest first by
                            // neither side here -- CheckHit's walk is order-free but for which hit
                            // ends it first, and both end it the same way)
                            let reached = p.check_hit(d.set.tail, d.set.tip, &ph, node, cx.mats);
                            flashes.push((f.n + 1, d.set.tail, node.clone(), reached));
                            }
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
                        if let Some((h, nb)) = body_hits(cx, fi, i, &f.di[i].set, b'A', f.di[i].cam) {
                            r.body_sets += 1;
                            r.body_hits += nb;
                            if same_hits(&h, &f.di[i].hits) {
                                r.alts_same += 1;
                            } else if cx.no_bodies {
                            r.answers_differ += 1;
                        } else {
                                diff(&mut r, f.n, format!("the altitude's hits under {:?} (the bodies computed)", a.at));
                            }
                            continue;
                        }
                        let mut s = f.di[i].set.clone();
                        cx.col.altitude(&mut cx.vu0, &mut s, std::ptr::null());
                        // (lane S28) a blast over a SEAL: its limbs' and weapon's hits the record's
                        // (unread by the flight: the altitudes feed the anims and marks)
                        let key = |h: &Hit| (bits(h.pos), bits(h.norm), h.flags, h.index, h.node.clone());
                        let ours: Vec<_> = s.hits.iter().map(key).collect();
                        let theirs: Vec<Hit> = f.di[i]
                            .hits
                            .iter()
                            .filter(|h| {
                                let ch = !ours.contains(&key(h))
                                    && (!cx.col.knows(&h.node) || cx.char_nodes.contains(&h.node) || to_phit(h, cx.mats).material == cx.person);
                                if ch {
                                    r.alt_hits_fed += 1;
                                }
                                !ch
                            })
                            .cloned()
                            .collect();
                        if same_hits(&s.hits, &theirs) {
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
        // (lane S35: s23-weapon-6 dropped -- s33-weapon-6 is the same pad with every SEAL posed: the same 4 launches,
        // 256 rays and 5 next hits, each control first at the same frame, and its 9 next-hit hits computed, not fed)
        let mut v: Vec<String> = vec![];
        // (lane S26: s24-weapon-7 re-recorded in place with the SEALs' lines; s26-weapon-6 is
        // sim_weapon6.pad again on today's port with them -- s23-weapon-6's AI drew differently)
        // (lane S28: s28-weapon-7 -- sim_weapon7.pad on today's port with the stun's X lines -- and
        // s28-weapon-8, sim_weapon8.pad's flashes near the player and over the SEALs)
        // (lane S33: s33-weapon-6/7/8 -- sim_weapon6/7/8.pad with every teammate posed -- in place of
        // s26-weapon-6, s24-weapon-7 and s28-weapon-7, and s30-weapon-8)
        for n in ["s33-weapon-7", "s33-weapon-6", "s33-weapon-8"] {
            let d = format!("{home}/.cache/socom-sim/{n}");
            if std::path::Path::new(&format!("{d}/run.log")).exists() {
                v.push(d);
            }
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
        let text = String::from_utf8_lossy(&log);
        let frames = parse(&text);
        // (lane S31) the bodies, where the record poses every SEAL (PLAT_POSE_TRACE=2); else the SEALs'
        // hits are fed as before
        let lf = common::chars::frames(&text);
        assert_eq!(lf.len(), frames.len(), "{dir}: the frames");
        let mut vu0b = sim::body::Vu0::new(&ovl.ftscore).expect("VU0");
        let bodies = match common::chars::Bodies::load(common::chars::Disc { files: &mut files, ovl: &ovl, vu0: &mut vu0b }, &mut eng.assets, &world, &mats, &text, &lf) {
            Ok(b) => Some(b),
            Err(e) => {
                println!("  {dir}: the bodies not built ({e}): the SEALs' hits fed");
                None
            }
        };
        // (lane S28) `[sim] Xg ... h <x y z> <mat> <flags> <owner> <node>`: the nodes with an owner
        let mut char_nodes = std::collections::HashSet::new();
        for l in text.lines().filter(|l| l.starts_with("[sim] Xg ")) {
            let t: Vec<&str> = l.split(' ').collect();
            for (j, w) in t.iter().enumerate() {
                if *w == "h" && j + 7 < t.len() && t[j + 6] != "-1" {
                    char_nodes.insert(t[j + 7].as_bytes().to_vec());
                }
            }
        }
        let names = seal_names(&frames);
        println!("  the SEALs' names by id: {:?}", {
            let mut v: Vec<_> = names.iter().map(|(k, v)| (*k, String::from_utf8_lossy(v).into_owned())).collect();
            v.sort();
            v
        });
        let mut cx = Ctx {
            person,
            names,
            char_nodes,
            col: collide::Collide::new(&world, &eng.assets),
            vu0: sim::body::Vu0::new(&ovl.ftscore).expect("VU0"),
            mats: &mats,
            k: &kof,
            bodies: bodies.as_ref(),
            lf: &lf,
            no_bodies: false,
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
        let has_seals = frames.iter().any(|f| !f.seals.is_empty());
        assert!(
            !has_seals || r.prox_computed == r.prox && r.prox_hits_same == r.prox && r.next_tips == r.nexts && r.next_tips_same == r.nexts,
            "{dir}: the proximity and the far ends computed"
        );
        assert!(r.next_hits_same == r.next_hits && r.flashes_same == r.flashes && r.flashes == r.nexts, "{dir}: CheckHit");
        assert!(
            r.freed == r.launches && r.prox == r.launches && r.prox_same == r.prox,
            "{dir}: every launch flown to its removal"
        );
        assert!(
            r.alts_same == r.alts && r.nexts_same == r.nexts && r.unclaimed == 0,
            "{dir}: the detonations"
        );
        if cx.bodies.is_some() {
            assert!(r.body_hits > 0 && r.ray_hits_fed == 0 && r.alt_hits_fed == 0 && r.next_hits_fed == 0, "{dir}: the bodies' hits computed");
            cx.no_bodies = true;
            let n = run(&frames, &mut cx);
            cx.no_bodies = false;
            println!(
                "  negative control (the bodies left out): {} sets' answers differ; first outcome {:?} refused {:?}",
                n.answers_differ,
                n.first_diff.as_ref().map(|d| (d.0, &d.1[..d.1.len().min(200)])),
                n.refused
            );
            // (lane S33: s33-weapon-7's body hits change no flight -- the answers differ, no outcome does)
            assert!(n.first_diff.is_some() || n.refused.is_some() || n.answers_differ > 0, "{dir}: the control (the bodies left out) made no difference");
        }
        for (k, what) in [
            (1u8, "the first hit undamped"),
            (2, "a liquid stopping the shot"),
            (3, "the fuse run from the launch frame"),
            (4, "a SEAL's limb stopping the blast (CheckHit)"),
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
            if (k != 2 || r.liquids > 0) && (k != 4 || r.next_hits_person > 0) {
                assert!(
                    n.first_diff.is_some() || n.refused.is_some(),
                    "{dir}: the control ({what}) made no difference"
                );
            }
        }
        // (lane S26) the grid's characters: each cell's list in the entity list's order (not the last
        // moved first); the next hit's far end at the node's place (not its box's centre)
        if r.prox_computed > 0 {
            for (k, what) in [(1u8, "the cells' lists in the entity order"), (2, "the far end at the node's place")] {
                ORDER.with(|o| o.set(k));
                let n = run(&frames, &mut cx);
                ORDER.with(|o| o.set(0));
                println!(
                    "  negative control ({what}): first {:?}",
                    n.first_diff.as_ref().map(|d| (d.0, &d.1[..d.1.len().min(200)]))
                );
                assert!(n.first_diff.is_some(), "{dir}: the control ({what}) made no difference");
            }
        }
    }
}
