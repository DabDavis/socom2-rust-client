//! Lane S28: the blast's stun (`sim::stun`) held to the port's record -- socom-port's `[sim] X` lines
//! (modules/port_trace_stun.cpp, PLAT_SIM_TRACE): HandleGrenadeExplosion's inputs (`Xg`: the
//! projectile's state and flags, the blast's point, the SEAL's place, the radius, the head ray's
//! hits with their materials and owners) and its return (`XG`: m_stunned, m_stunval, m_am_stunned),
//! HandleStunDamage (`Xd`), func_005A18B0's pellets (`Xn`), TickStun (`Xt`), and the controllers'
//! OnStunDamage (`Xp` the player's CSealCtrl -- the blind anims' states before and after --, `Xa`
//! CSealCtrlAi's gate and senses).
//!
//! Computed here: the head ray's world hits (`sim::collide`, each the port's), the walk from the blast
//! outward (blocked or not, and by which hit), the blast's scale at the SEAL, the stun by the item
//! (kind and amount) and HandleStunDamage's kept highest, the pellets from the record's `rand()` draws,
//! TickStun's run-down every frame from the stun taken to its end (m_stunned, all seven values,
//! m_am_stunned), the player's blind level, and the AI's gate (a Navy SEAL answers nothing past its
//! group's abort: its senses unchanged).
//! Lane S31: on a record that poses every SEAL (s30-weapon-8: `PLAT_POSE_TRACE=2`) the head ray's far
//! end (`aipose::head_w` on this side's pose) and its whole answer -- the world's and the SEALs' bodies'
//! hits (`common::chars`: the bones' boxes, the held rifle, the satchel PostSetupItems shows) -- are
//! computed, each hit's owner too (whose tree holds it), and the walk runs on them; control: the bodies
//! left out of the head ray. On the others (s28-weapon-7: `PLAT_POSE_TRACE=1`) the old way:
//! Fed (those records): the head ray's far end, its hits on the SEALs' limbs and held weapons and each
//! hit's owner (whose node holds it); fed everywhere: the SEAL's place (`Xg` pos: equal to its S line, counted), the rand draws, the
//! controller's facing axis (`Xp` fwd: held to the SEAL's quaternion, counted), whether an AI SEAL is a
//! Navy SEAL.
//! Lane S33: the defaults s33-weapon-8 and s33-weapon-7 (sim_weapon8.pad and sim_weapon7.pad on lane S33's port with
//! `PLAT_POSE_TRACE=2 PLAT_POSE_IDS=3,4,5` and the kit and camera lines) -- every SEAL posed in both, nothing fed.
//! Records: SOCOM_STUN_RECS (formerly ~/.cache/socom-sim/s30-weapon-8 -- lane S30: s28-weapon-8 re-made with the teammates posed, every older line equal -- and s28-weapon-7 when present:
//! socom-port `SIM=2 PLAT_RAND_TRACE=1 PLAT_POSE_TRACE=1 PLAT_DI_TRACE=1 tools/sim_record.sh
//! ~/.cache/socom-sim/s28-weapon-8 test/sim_weapon8.pad`, and test/sim_weapon7.pad the same way).
//! Negative controls (`sim::stun::set_control`): the walk not passing the SEAL's own nodes, a person's
//! polygon blocking, the kind's amount not kept at its highest, the run-down without the recovery
//! rate, the blind's facing inverted, the scale by the distance, nothing blocking the blast -- each must differ where the record
//! exercises it (reported otherwise), the frame reported.
mod common;
use sim::collide::{self, Hit};
use sim::stun::{self, Stun, WalkHit};

type P = [f32; 3];

fn hexf(s: &str) -> f32 {
    sim::record::hexf(s).unwrap_or_else(|| panic!("hex float {s}"))
}

fn bits(p: P) -> [u32; 3] {
    p.map(f32::to_bits)
}

#[derive(Clone, Debug)]
struct XgHit {
    pos: P,
    mat: i32,
    flags: [bool; 3],
    owner: i64,
    node: Vec<u8>,
}

#[derive(Clone, Debug)]
enum Ev {
    Rand(i32),
    Xg {
        id: u32,
        f9: bool,
        b19: bool,
        w: u8,
        from: P,
        pos: P,
        r: Option<f32>,
        hits: Vec<XgHit>,
    },
    XG {
        id: u32,
        stunned: u32,
        sv: [f32; 7],
        am: bool,
    },
    Xd {
        id: u32,
        kind: usize,
        amount: f32,
        sv: f32,
    },
    Xn {
        id: u32,
        n: i32,
    },
    Xt {
        id: u32,
        dt: f32,
        was: u32,
        after: u32,
        sv: [f32; 7],
        am: bool,
    },
    Xp {
        id: u32,
        kind: usize,
        from: Option<P>,
        pos: P,
        fwd: P,
        b19: bool,
        before: [i32; 3],
        after: [i32; 3],
    },
    Xa {
        id: u32,
        navy: bool,
        s28: bool,
        dec: [u32; 5],
        dec_after: [u32; 5],
        s28_after: bool,
    },
}

struct Frame {
    n: usize,
    dt: f32,
    di: Vec<collide::DiLine>,
    ev: Vec<Ev>,
    /// every SEAL at the frame's end: id, place, quaternion, m_state
    seals: Vec<(u32, P, [f32; 4], i32)>,
    /// the scheduler held at this frame's end (the `I` line: the controller's menu state 2-4, or
    /// theReco's m_running bit) -- the next frame ticks no entity
    holds: bool,
}

fn from_of(t: &[&str], k: usize) -> (Option<P>, usize) {
    // `from x y z` or `from -`
    assert_eq!(t[k], "from");
    if t[k + 1] == "-" {
        (None, k + 2)
    } else {
        (Some([hexf(t[k + 1]), hexf(t[k + 2]), hexf(t[k + 3])]), k + 4)
    }
}

fn parse(log: &str) -> Vec<Frame> {
    let mut out: Vec<Frame> = vec![];
    for l in log.lines() {
        if let Some(r) = l.strip_prefix("[sim] F ") {
            let t: Vec<&str> = r.split(' ').collect();
            out.push(Frame {
                n: t[0].parse().unwrap(),
                dt: hexf(t[2]),
                di: vec![],
                ev: vec![],
                seals: vec![],
                holds: false,
            });
            continue;
        }
        let Some(fr) = out.last_mut() else { continue };
        if let Some(r) = l.strip_prefix("[sim] I ") {
            let t: Vec<&str> = r.split(' ').collect();
            let ms = t.iter().position(|x| *x == "ms").and_then(|i| t.get(i + 1)?.parse::<i32>().ok());
            let reco = t.iter().position(|x| *x == "reco").and_then(|i| u32::from_str_radix(t.get(i + 1)?, 16).ok());
            fr.holds = matches!(ms, Some(2..=4)) || reco.is_some_and(|r| r & 2 != 0);
        } else if let Some(r) = l.strip_prefix("[sim] S ") {
            let t: Vec<&str> = r.split(' ').collect();
            let f = |k: usize| hexf(t[k]);
            if t.get(2) == Some(&"pos") && t.get(10) == Some(&"quat") && t.get(15) == Some(&"st") {
                fr.seals.push((t[0].parse().unwrap(), [f(3), f(4), f(5)], [f(11), f(12), f(13), f(14)], t[16].parse().unwrap()));
            }
        } else if l.starts_with("[di] ") {
            fr.di.push(collide::parse_di(l, false).unwrap_or_else(|| panic!("bad line {l}")));
        } else if let Some(r) = l.strip_prefix("[rand] ") {
            // `[rand] <caller> <value>` (a seed line is not a draw)
            let t: Vec<&str> = r.split(' ').collect();
            if t.len() == 2 && t[0] != "seed" {
                fr.ev.push(Ev::Rand(t[1].parse().unwrap()));
            }
        } else if let Some(r) = l.strip_prefix("[sim] X") {
            let t: Vec<&str> = r.split(' ').collect();
            let id: u32 = t[1].parse().unwrap();
            let f = |k: usize| hexf(t[k]);
            let sv = |k: usize| -> [f32; 7] { std::array::from_fn(|i| hexf(t[k + i])) };
            match t[0] {
                "g" => {
                    let (from, k) = from_of(&t, 10);
                    assert_eq!(t[k], "pos");
                    let pos = [f(k + 1), f(k + 2), f(k + 3)];
                    let rr = if t[k + 5] == "-" { None } else { Some(f(k + 5)) };
                    let n: usize = t[k + 9].parse().unwrap();
                    let mut hits = vec![];
                    let mut j = k + 10;
                    for _ in 0..n {
                        assert_eq!(t[j], "h");
                        let fl = t[j + 5].as_bytes();
                        hits.push(XgHit {
                            pos: [f(j + 1), f(j + 2), f(j + 3)],
                            mat: t[j + 4].parse().unwrap(),
                            flags: [fl[0] == b'1', fl[1] == b'1', fl[2] == b'1'],
                            owner: t[j + 6].parse().unwrap(),
                            node: t[j + 7].as_bytes().to_vec(),
                        });
                        j += 8;
                    }
                    fr.ev.push(Ev::Xg {
                        id,
                        f9: t[5] == "1",
                        b19: t[7] == "1",
                        w: t[9].parse::<i32>().unwrap() as u8,
                        from: from.expect("the blast's point"),
                        pos,
                        r: rr,
                        hits,
                    });
                }
                "G" => fr.ev.push(Ev::XG {
                    id,
                    stunned: t[3].parse().unwrap(),
                    sv: sv(5),
                    am: t[13] == "1",
                }),
                "d" => fr.ev.push(Ev::Xd {
                    id,
                    kind: t[2].parse().unwrap(),
                    amount: f(3),
                    sv: {
                        let (_, k) = from_of(&t, 4);
                        f(k + 1)
                    },
                }),
                "n" => fr.ev.push(Ev::Xn { id, n: t[2].parse().unwrap() }),
                "t" => fr.ev.push(Ev::Xt {
                    id,
                    dt: f(2),
                    was: t[3].parse().unwrap(),
                    after: t[4].parse().unwrap(),
                    sv: sv(6),
                    am: t[14] == "1",
                }),
                "p" => {
                    let (from, k) = from_of(&t, 4);
                    let b = |j: usize| -> [i32; 3] { std::array::from_fn(|i| t[j + i].parse().unwrap()) };
                    // ... pos x y z fwd x y z b19 v blind a b c -> a b c
                    fr.ev.push(Ev::Xp {
                        id,
                        kind: t[2].parse().unwrap(),
                        from,
                        pos: [f(k + 1), f(k + 2), f(k + 3)],
                        fwd: [f(k + 5), f(k + 6), f(k + 7)],
                        b19: t[k + 9] == "1",
                        before: b(k + 11),
                        after: b(k + 15),
                    });
                }
                "a" => {
                    let (_, k) = from_of(&t, 4);
                    let d = |j: usize| -> [u32; 5] { std::array::from_fn(|i| hexf(t[j + i]).to_bits()) };
                    // navy n s28 n grp n dec a b c d e | s28 n grp n dec a b c d e t ..
                    fr.ev.push(Ev::Xa {
                        id,
                        navy: t[k + 1] == "1",
                        s28: t[k + 3] == "1",
                        dec: d(k + 7),
                        s28_after: t[k + 14] == "1",
                        dec_after: d(k + 18),
                    });
                }
                _ => {}
            }
        }
    }
    out
}

#[derive(Default, Debug)]
struct Report {
    /// HandleGrenadeExplosion's calls (a blast reached the SEAL), the head rays found, their world
    /// hits computed and equal, the SEALs' hits fed
    explosions: usize,
    head_rays: usize,
    world_hits_same: usize,
    char_hits_fed: usize,
    /// (lane S31) on a record with every SEAL posed (`common::chars`): the head ray's far end computed
    /// (`aipose::head_w`, the frame before's pose) and equal; its whole answer -- the world's and the
    /// bodies' hits -- computed and equal (sorted; in the port's order too: `order_same`); each hit's
    /// owner computed (whose tree holds the node) against Xg's; the hits on bodies computed
    tips: usize,
    tips_same: usize,
    hits_all_same: usize,
    order_same: usize,
    owners: usize,
    owners_same: usize,
    char_hits_computed: usize,
    /// the walk's verdicts equal, those blocked
    walks_same: usize,
    blocked: usize,
    /// the place fed from Xg equal to the SEAL's S line (the frame before's end)
    pos_same: usize,
    /// the stun taken (HandleStunDamage) computed and equal: kind, amount, the value kept
    stuns: usize,
    stuns_same: usize,
    /// the pellets from the record's draws
    pellets: usize,
    pellets_same: usize,
    /// TickStun lines held, and SEAL-frames our state expected none and the record had none
    ticks: usize,
    ticks_same: usize,
    /// the dT TickStun ran with, the frame's
    dt_same: usize,
    /// the player's blind level computed and the anim the record activated
    blinds: usize,
    blinds_same: usize,
    fwd_same: usize,
    /// the AI's gate: Navy SEALs answered nothing (senses unchanged), others (not written)
    ai_navy: usize,
    ai_navy_same: usize,
    ai_other: usize,
    /// what the controls need: hits on the SEAL's own nodes, a stun taken over a value left, a
    /// stun whose amount reads the scale
    own_hits: usize,
    restuns: usize,
    scaled: usize,
    first_diff: Option<(usize, String)>,
    refused: Option<(usize, String)>,
}

struct Ctx<'a> {
    person: usize,
    /// each SEAL's node name by id (for the head ray's ignored node)
    names: std::collections::HashMap<u32, Vec<u8>>,
    col: collide::Collide<'a>,
    vu0: sim::body::Vu0,
    mats: &'a sim::material::Materials,
    recovery: i32,
    player: Option<u32>,
    /// (lane S31) the bodies (a record with every SEAL posed) and the record's frames as `common::chars`
    /// reads them (each [di] line's asker and place); `no_bodies` the negative control: the bodies left
    /// out of the head ray
    bodies: Option<&'a common::chars::Bodies>,
    lf: &'a [common::chars::LogFrame],
    no_bodies: bool,
}

/// The SEALs' node names by id: the head ray's ignored node at an Xg line is the SEAL's own.
fn seal_names(frames: &[Frame]) -> std::collections::HashMap<u32, Vec<u8>> {
    let mut m = std::collections::HashMap::new();
    for f in frames {
        for e in &f.ev {
            if let Ev::Xg { id, from, .. } = e {
                for d in &f.di {
                    if d.kind == b'B' && d.set.buf == 64 && bits(d.set.tail) == bits(*from)
                        && let Some(n) = d.set.ignore.as_ref()
                    {
                        m.entry(*id).or_insert_with(|| n.clone());
                    }
                }
            }
        }
    }
    m
}

fn run(frames: &[Frame], cx: &mut Ctx) -> Report {
    let mut r = Report::default();
    let diff = |r: &mut Report, n: usize, s: String| {
        if r.first_diff.is_none() {
            r.first_diff = Some((n, s));
        }
    };
    let mut stuns: std::collections::HashMap<u32, Stun> = Default::default();
    // the head rays a frame's blasts already took (two SEALs' rays from one point)
    for (fi, f) in frames.iter().enumerate() {
        let prev = fi.checked_sub(1).map(|i| &frames[i]);
        let mut claimed = vec![false; f.di.len()];
        let mut ticked: std::collections::HashSet<u32> = Default::default();
        // the blast's m_b19 by SEAL (HandleGrenadeExplosion's projectile: the player's controller reads it)
        let mut xg_b19: std::collections::HashMap<u32, bool> = Default::default();
        let mut i = 0;
        while i < f.ev.len() {
            match &f.ev[i] {
                Ev::Xg { id, f9, b19, w, from, pos, r: radius, hits } => {
                    xg_b19.insert(*id, *b19);
                    r.explosions += 1;
                    let id = *id;
                    // the SEAL's place: its S line at the last frame's end
                    if let Some(p) = prev.and_then(|p| p.seals.iter().find(|s| s.0 == id)) {
                        if bits(p.1) == bits(*pos) {
                            r.pos_same += 1;
                        }
                    }
                    let Some(name) = cx.names.get(&id).cloned() else {
                        r.refused.get_or_insert((f.n, format!("SEAL {id}: no head ray named")));
                        i += 1;
                        continue;
                    };
                    let k = (0..f.di.len()).find(|&k| {
                        !claimed[k]
                            && f.di[k].kind == b'B'
                            && f.di[k].set.buf == 64
                            && f.di[k].set.ignore.as_deref() == Some(&name[..])
                            && bits(f.di[k].set.tail) == bits(*from)
                    });
                    let Some(k) = k else {
                        diff(&mut r, f.n, format!("SEAL {id}: HandleGrenadeExplosion with no head ray this frame"));
                        i += 1;
                        continue;
                    };
                    claimed[k] = true;
                    r.head_rays += 1;
                    let d = &f.di[k];
                    let wh: Vec<WalkHit> = if let Some(bodies) = cx.bodies {
                        // (lane S31) every SEAL posed: the far end and the whole answer computed -- the bodies
                        // as the frame before's end left them, or this frame's after the entity ticks (the
                        // line's place) -- and the walk fed from this side's answer in its own order
                        let key = |h: &Hit| (bits(h.pos), bits(h.norm), h.flags, h.index, h.node.clone());
                        let lf = &cx.lf[fi];
                        let lp = &cx.lf[fi.saturating_sub(1)];
                        let mut set = d.clone();
                        match (bodies.ends.get(&id).and_then(|m| m.get(&lp.n)), lp.seals.get(&id)) {
                            (Some(parts), Some(&(p, q))) if fi > 0 => {
                                let t = sim::aipose::head_w(parts, &mut cx.vu0, q, p).expect("the head");
                                r.tips += 1;
                                if bits(t) == bits(d.set.tip) {
                                    r.tips_same += 1;
                                } else {
                                    diff(&mut r, f.n, format!("SEAL {id}: the head ray's far end {t:?}, the port's {:?}", d.set.tip));
                                }
                                set.set.tip = t;
                            }
                            _ => {
                                r.refused.get_or_insert((f.n, format!("SEAL {id}: no pose for the head ray")));
                            }
                        }
                        let at = if lf.di_late[k] { lf } else { lp };
                        let nodes = if cx.no_bodies { Some(vec![]) } else { bodies.nodes(at, Default::default()).expect("the bodies") };
                        let Some(nodes) = nodes else {
                            r.refused.get_or_insert((f.n, format!("SEAL {id}: a body unposed at the head ray")));
                            i += 1;
                            continue;
                        };
                        cx.col.set_chars(nodes);
                        let hits_here = bodies.walk_cam(&mut cx.col, &mut cx.vu0, &set, bodies.asker(lf, k), lf.di_cam[k].as_ref(), true);
                        let owners: Vec<i64> = hits_here.iter().map(|h| bodies.owner(&cx.col, h).map_or(-1, |o| o as i64)).collect();
                        cx.col.set_chars(vec![]);
                        let mut ours: Vec<_> = hits_here.iter().map(key).collect();
                        let mut theirs: Vec<_> = d.hits.iter().map(key).collect();
                        if ours == theirs {
                            r.order_same += 1;
                        }
                        ours.sort();
                        theirs.sort();
                        if ours == theirs {
                            r.hits_all_same += 1;
                        } else {
                            if !cx.no_bodies { diff(&mut r, f.n, format!("SEAL {id}: the head ray's hits (the bodies computed) differ: {} here, {} the port's", ours.len(), theirs.len())); }
                        }
                        if hits_here.len() != hits.len() {
                            if !cx.no_bodies { diff(&mut r, f.n, format!("SEAL {id}: {} hits here, Xg lists {}", hits_here.len(), hits.len())); }
                        }
                        let mut wh = vec![];
                        for (j, (h, o)) in hits_here.iter().zip(&owners).enumerate() {
                            let material = if h.index == usize::MAX || (h.flags == 0 && h.index as i64 == -1) { 0 } else { cx.mats.of_poly(h.material()) };
                            if let Some(xh) = hits.get(j) {
                                if material as i32 != xh.mat || bits(h.pos) != bits(xh.pos) {
                                    if !cx.no_bodies { diff(&mut r, f.n, format!("SEAL {id}: hit {j}: {material} {:?}, Xg's {} {:?}", h.pos, xh.mat, xh.pos)); }
                                }
                                if *o == xh.owner {
                                    r.owners_same += 1;
                                } else {
                                    if !cx.no_bodies { diff(&mut r, f.n, format!("SEAL {id}: hit {j}'s owner {o}, Xg's {}", xh.owner)); }
                                }
                                let m = cx.mats.ex(material);
                                if [m.particle, m.liquid, m.pickup] != xh.flags {
                                    if !cx.no_bodies { diff(&mut r, f.n, format!("SEAL {id}: hit {j}'s material flags")); }
                                }
                            }
                            if *o >= 0 {
                                r.char_hits_computed += 1;
                            }
                            if *o == id as i64 {
                                r.own_hits += 1;
                            }
                            wh.push(WalkHit { pos: h.pos, material, mine: *o == id as i64 });
                        }
                        r.owners += hits.len();
                        wh
                    } else {
                            // the world's hits computed (the SEAL's own node ignored by the set; the SEALs'
                            // limbs and weapons the record's)
                            let mut sets = [d.set.clone()];
                            cx.col.batch(&mut cx.vu0, &mut sets, &[std::ptr::null()]);
                            let key = |h: &Hit| (bits(h.pos), bits(h.norm), h.flags, h.index, h.node.clone());
                            let theirs: Vec<_> = d.hits.iter().map(key).collect();
                            let ours: Vec<_> = sets[0].hits.iter().map(key).collect();
                            if ours.iter().all(|k| theirs.contains(k)) {
                                r.world_hits_same += 1;
                            } else {
                                diff(&mut r, f.n, format!("SEAL {id}: the head ray's world hits differ"));
                            }
                            // the walk's hits in the record's order (Xg lists m_Intersects as the walk reads
                            // them): each matched to the [di] line's, its material ours, its owner the record's
                            let mut wh: Vec<WalkHit> = vec![];
                            for (j, xh) in hits.iter().enumerate() {
                                let Some(h) = d.hits.get(j) else {
                                    diff(&mut r, f.n, format!("SEAL {id}: Xg's hit {j} not in the head ray's line"));
                                    break;
                                };
                                if bits(h.pos) != bits(xh.pos) || h.node != xh.node {
                                    diff(&mut r, f.n, format!("SEAL {id}: Xg's hit {j} is not the line's"));
                                }
                                if !ours.contains(&key(h)) {
                                    r.char_hits_fed += 1;
                                }
                                let material = if h.index == usize::MAX || (h.flags == 0 && h.index as i64 == -1) {
                                    0
                                } else {
                                    cx.mats.of_poly(h.material())
                                };
                                if material as i32 != xh.mat {
                                    diff(&mut r, f.n, format!("SEAL {id}: hit {j}'s material {material}, the port's {}", xh.mat));
                                }
                                let m = cx.mats.ex(material);
                                if [m.particle, m.liquid, m.pickup] != xh.flags {
                                    diff(&mut r, f.n, format!("SEAL {id}: hit {j}'s material flags"));
                                }
                                if xh.owner == id as i64 {
                                    r.own_hits += 1;
                                }
                                wh.push(WalkHit {
                                    pos: h.pos,
                                    material,
                                    mine: xh.owner == id as i64,
                                });
                            }
                        wh
                    };
                    let st = stuns.entry(id).or_default();
                    if st.val.iter().any(|v| *v > 0.0) {
                        r.restuns += 1;
                    }
                    if stun::stun_by_item(*w, None).0 == 4 {
                        r.scaled += 1;
                    }
                    let blast = stun::Blast {
                        item: *w,
                        flag9: *f9,
                        from: *from,
                        radius: radius.unwrap_or(0.0),
                    };
                    let player = cx.player == Some(id);
                    let o = stun::explode(st, &blast, *pos, player, d.set.tail, &wh, cx.mats, cx.person);
                    if o.blocked.is_some() {
                        r.blocked += 1;
                    }
                    // the record's: an Xd for this SEAL before its XG means the stun was taken
                    let mut j = i + 1;
                    let mut theirs_told: Vec<(usize, f32, f32)> = vec![];
                    let mut draws: Vec<i32> = vec![];
                    let mut xn: Option<i32> = None;
                    let mut xg: Option<(u32, [f32; 7], bool)> = None;
                    while j < f.ev.len() {
                        match &f.ev[j] {
                            Ev::Xd { id: d2, kind, amount, sv } if *d2 == id => theirs_told.push((*kind, *amount, *sv)),
                            Ev::Rand(v) if xn.is_none() && !theirs_told.is_empty() => draws.push(*v),
                            Ev::Xn { id: d2, n } if *d2 == id => xn = Some(*n),
                            Ev::XG { id: d2, stunned, sv, am } if *d2 == id => {
                                xg = Some((*stunned, *sv, *am));
                                break;
                            }
                            _ => {}
                        }
                        j += 1;
                    }
                    let walked = o.told.is_empty() == theirs_told.is_empty();
                    if walked {
                        r.walks_same += 1;
                    } else {
                        diff(
                            &mut r,
                            f.n,
                            format!("SEAL {id}: the walk blocked {:?} scale {:?}, the port's stun {theirs_told:?}", o.blocked, o.scale),
                        );
                    }
                    for (a, b) in o.told.iter().zip(&theirs_told) {
                        r.stuns += 1;
                        if a.0 == b.0 && a.1.to_bits() == b.2.to_bits() && st.val[a.0].to_bits() == b.2.to_bits() {
                            r.stuns_same += 1;
                        } else {
                            diff(&mut r, f.n, format!("SEAL {id}: the stun {a:?}, the port's {b:?}"));
                        }
                    }
                    if let Some(n) = xn {
                        r.pellets += 1;
                        let stance = prev.and_then(|p| p.seals.iter().find(|s| s.0 == id)).map_or(0, |s| s.3);
                        let mut it = draws.iter().copied();
                        let ours = stun::pellets(*pos, *from, ui::equip::id_type(*w), stance, &mut || it.next());
                        if ours == Some(n) {
                            r.pellets_same += 1;
                        } else {
                            diff(&mut r, f.n, format!("SEAL {id}: pellets {ours:?}, the port's {n} (draws {draws:?})"));
                        }
                    }
                    match xg {
                        Some((stunned, sv, am)) => {
                            if (stunned != 0) != st.stunned || bits7(&sv) != bits7(&st.val) || am != st.am_stunned {
                                diff(&mut r, f.n, format!("SEAL {id}: after the blast {st:?}, the port's {stunned} {sv:?} {am}"));
                            }
                        }
                        None => diff(&mut r, f.n, format!("SEAL {id}: no XG line")),
                    }
                }
                Ev::Xt { id, dt, was, after, sv, am } => {
                    ticked.insert(*id);
                    r.ticks += 1;
                    if dt.to_bits() == f.dt.to_bits() {
                        r.dt_same += 1;
                    }
                    let st = stuns.entry(*id).or_insert_with(|| Stun {
                        // (the first TickStun's m_stunned is the heap's: its byte as the record
                        // shows it, every value zero)
                        stunned: *was != 0,
                        ..Default::default()
                    });
                    let mut told = vec![];
                    let before = st.stunned;
                    st.tick(cx.recovery, *dt, &mut told);
                    if (before == (*was != 0)) && st.stunned == (*after != 0) && bits7(&st.val) == bits7(sv) && st.am_stunned == *am {
                        r.ticks_same += 1;
                    } else {
                        diff(
                            &mut r,
                            f.n,
                            format!("SEAL {id}: TickStun {before} -> {st:?}, the port's {was} -> {after} {sv:?} {am}"),
                        );
                    }
                }
                Ev::Xp { id, kind, from, pos, fwd, b19, before, after } => {
                    r.blinds += 1;
                    // the facing axis: the node's matrix's third row -- the SEAL's quaternion as the
                    // frame ends (its d line's, as lane S26's kit found: PrePostTick's steps; the
                    // quaternion the frame began with is a few ulps off on a peek)
                    if let Some(p) = f.seals.iter().find(|s| s.0 == *id) {
                        let m = sim::throw::node_matrix(&p.2, p.1);
                        if bits([m[8], m[9], m[10]]) == bits(*fwd) {
                            r.fwd_same += 1;
                        } else {
                            diff(&mut r, f.n, format!("SEAL {id}: the facing axis {fwd:?}, the quaternion's {:?}", [m[8], m[9], m[10]]));
                        }
                    }
                    if xg_b19.get(id) != Some(b19) {
                        diff(&mut r, f.n, format!("SEAL {id}: the controller's b19 {b19}, the blast's {:?}", xg_b19.get(id)));
                    }
                    let level = stun::blind_level(*kind, *from, *pos, *fwd, xg_b19.get(id).copied().unwrap_or(false));
                    let changed: Vec<usize> = (0..3).filter(|&k| before[k] != after[k]).collect();
                    let theirs = match changed[..] {
                        [] => None,
                        [k] => Some(k as u8 + 1),
                        _ => {
                            diff(&mut r, f.n, format!("SEAL {id}: two blind anims changed {before:?} -> {after:?}"));
                            None
                        }
                    };
                    if level == theirs {
                        r.blinds_same += 1;
                    } else {
                        diff(&mut r, f.n, format!("SEAL {id}: blind level {level:?}, the port's {theirs:?} ({before:?} -> {after:?})"));
                    }
                }
                Ev::Xa { id, navy, s28, dec, dec_after, s28_after } => {
                    if stun::ai_goes(*navy, false, *s28) {
                        r.ai_other += 1;
                        r.refused
                            .get_or_insert((f.n, format!("SEAL {id}: an AI SEAL's answer to the stun (the AI lane's)")));
                    } else {
                        r.ai_navy += 1;
                        if dec == dec_after && s28 == s28_after {
                            r.ai_navy_same += 1;
                        } else {
                            diff(&mut r, f.n, format!("SEAL {id}: a Navy SEAL's senses changed by the stun"));
                        }
                    }
                }
                _ => {}
            }
            i += 1;
        }
        // a SEAL stunned here that the record did not tick (TickStun prints when stunned or a value
        // is left): every SEAL ticks every frame the scheduler runs (not the frame after one whose
        // end held it: a HELP pop-up's menu state 3)
        let held = prev.is_some_and(|p| p.holds);
        if held && !ticked.is_empty() {
            diff(&mut r, f.n, "a TickStun line in a frame the scheduler held".into());
        }
        for (id, st) in stuns.iter().filter(|_| !held) {
            if !ticked.contains(id) && (st.stunned || st.val.iter().any(|v| *v != 0.0)) && f.seals.iter().any(|s| s.0 == *id) {
                diff(&mut r, f.n, format!("SEAL {id}: stunned here {st:?}, no TickStun line in the record"));
            }
        }
    }
    r
}

fn bits7(v: &[f32; 7]) -> [u32; 7] {
    v.map(f32::to_bits)
}

#[test]
fn stun_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_STUN_RECS").unwrap_or_else(|_| {
        ["s33-weapon-8", "s33-weapon-7"]
            .iter()
            .map(|n| format!("{home}/.cache/socom-sim/{n}"))
            .collect::<Vec<_>>()
            .join(":")
    });
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    common::require_records("stun_record", &recs);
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
    let pname: Vec<u8> = ovl.ftscore.at(0x3FD328, 32).expect("OVL1").iter().take_while(|&&b| b != 0).copied().collect();
    let person = mats.resolve(&pname);
    // character.rdr's recovery_factor (CCharacterType::Open's zrdr_findint, the constructor's 1, a
    // base's copied): every type's, which must agree for one rate to stand for all the SEALs
    let crdr = gamez::chars::read_rdr(&mut files, b"character.rdr").expect("character.rdr");
    let recovery = recovery_factor(&crdr);
    println!("  the person material {person}; recovery_factor {recovery}; FLASHBANG_DOT {}", stun::flashbang_dot());
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        let frames = parse(&log);
        let names = seal_names(&frames);
        // (lane S31) the bodies, where the record poses every SEAL (PLAT_POSE_TRACE=2); else the SEALs'
        // hits are fed as before
        let lf = common::chars::frames(&log);
        assert_eq!(lf.len(), frames.len(), "{dir}: the frames");
        let mut vu0b = sim::body::Vu0::new(&ovl.ftscore).expect("VU0");
        let bodies = match common::chars::Bodies::load(common::chars::Disc { files: &mut files, ovl: &ovl, vu0: &mut vu0b }, &mut eng.assets, &world, &mats, &log, &lf) {
            Ok(b) => Some(b),
            Err(e) => {
                println!("  {dir}: the bodies not built ({e}): the SEALs' hits fed");
                None
            }
        };
        // the player: the SEAL whose controller is CSealCtrl's (the Xp lines')
        let player = frames.iter().flat_map(|f| &f.ev).find_map(|e| if let Ev::Xp { id, .. } = e { Some(*id) } else { None });
        let mut cx = Ctx {
            person,
            names,
            col: collide::Collide::new(&world, &eng.assets),
            vu0: sim::body::Vu0::new(&ovl.ftscore).expect("VU0"),
            mats: &mats,
            recovery,
            player,
            bodies: bodies.as_ref(),
            lf: &lf,
            no_bodies: false,
        };
        cx.col.materials = Some(&mats);
        let r = run(&frames, &mut cx);
        println!("{dir}: {r:?}");
        assert!(r.explosions > 0, "{dir}: no blast reached a SEAL");
        assert!(r.first_diff.is_none() && r.refused.is_none(), "{dir}: {:?} {:?}", r.first_diff, r.refused);
        assert!(r.head_rays == r.explosions && r.walks_same == r.explosions && r.stuns_same == r.stuns, "{dir}: the walks");
        assert!(r.ticks_same == r.ticks && r.pellets_same == r.pellets && r.blinds_same == r.blinds, "{dir}: the stuns");
        if cx.bodies.is_some() {
            assert!(r.tips > 0 && r.tips_same == r.tips && r.tips == r.head_rays, "{dir}: the head rays' far ends");
            assert!(r.hits_all_same == r.head_rays && r.owners_same == r.owners && r.char_hits_fed == 0, "{dir}: the head rays' hits");
            // (lane S31) the negative control: the bodies left out of the head ray
            cx.no_bodies = true;
            let n = run(&frames, &mut cx);
            cx.no_bodies = false;
            println!(
                "  negative control (the bodies left out of the head ray): the whole answers {} of {} equal; first outcome {:?}",
                n.hits_all_same,
                n.head_rays,
                n.first_diff.as_ref().map(|d| (d.0, &d.1[..d.1.len().min(200)]))
            );
            // (lane S33: s33-weapon-7's two body hits are on the SEALs' own bodies, which the walk passes -- the
            // answers differ, no outcome does)
            assert!(n.first_diff.is_some() || n.hits_all_same < n.head_rays, "{dir}: the control (the bodies left out) made no difference");
        }
        for (k, what) in [
            (1u8, "the walk not passing the SEAL's own nodes"),
            (2, "a person's polygon blocking"),
            (3, "the kind's amount not kept at its highest"),
            (4, "the run-down without the recovery rate"),
            (5, "the blind's facing inverted"),
            (6, "the scale by the distance"),
            (7, "nothing blocking the blast"),
        ] {
            stun::set_control(k);
            let n = run(&frames, &mut cx);
            stun::set_control(0);
            println!(
                "  negative control ({what}): first {:?}",
                n.first_diff.as_ref().map(|d| (d.0, &d.1[..d.1.len().min(200)]))
            );
            let exercised = match k {
                1 => r.own_hits > 0,
                // (only where a second stun of a kind meets a higher one left)
                3 => r.restuns > 0,
                4 => recovery != 1,
                5 => r.blinds > 0,
                // (a flashbang's stun is two whatever the scale: only a kind-4 item's amount reads it)
                6 => r.scaled > 0,
                7 => r.blocked > 0,
                _ => true,
            };
            if exercised {
                assert!(n.first_diff.is_some(), "{dir}: the control ({what}) made no difference");
            }
        }
    }
}

/// Every character type's recovery_factor (the constructor's 1 where none is written; the rdr's
/// types inherit with `name : base`) -- the one value they share, or a panic naming the others.
fn recovery_factor(rdr: &gamez::rdr::Value) -> i32 {
    let mut seen = std::collections::BTreeSet::new();
    let mut walk = |v: &gamez::rdr::Value| {
        let mut x = [0i32];
        if gamez::rdr::find_int(v, b"recovery_factor", &mut x) {
            seen.insert(x[0]);
        }
    };
    if let Some(types) = gamez::rdr::findtag(rdr, b"characters").and_then(|t| t.value()) {
        for t in types.items() {
            if t.is_array() {
                walk(t);
            }
        }
    }
    println!("  character.rdr's recovery_factor values: {seen:?}");
    match seen.len() {
        0 => 1,
        1 => *seen.iter().next().unwrap(),
        _ => panic!("the types' recovery factors differ: {seen:?} (a SEAL's type would be needed)"),
    }
}
