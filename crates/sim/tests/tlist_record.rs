//! Lane sense: every entity's target list ([`sim::tlist`]: CEntity::UpdateTargetList whole -- the
//! removals, the additions, the round robin's OnUpdateTargetList and MSL's sort) computed from the
//! entities' places and flags, against socom-port lane sense's `[sn]` trace (`PLAT_SN_TRACE=1
//! PLAT_AI_TRACE=1 SIM=2 tools/sim_record.sh OUT test/sim_ai_meet5.pad`): each update's branch and
//! counts (`U`), every OnUpdateTargetList's sort flag and answer (`o`), the robin's next start (`u`),
//! every entity's list order after it (`L`, printed on change), and each traced AI's `[ai] <id> T`
//! line (the list's ids in order and every distance, bit for bit).
//!
//! Fed: the entities' places and flags as UpdateTargetList reads them (`E`), m_list's order (`N`);
//! m_target_inc at the first update (`I`). The include/update flags' changes between updates are
//! replayed as SetIncludeInTargetList / SetUpdateTargetList calls in m_list order (the add list's
//! order is then checked by the lists it builds).
//! SOCOM_TLIST_RECS (default ~/.cache/socom-sense/sn-meet{A,B,C,D}; C and D carry the `[sn] D` lines: the player's
//! list's SEALs and distances as UpdateLODFlags reads them, checked too).
mod common;
use sim::record::hexf;
use sim::tlist::{Branch, Ent, Lists};
use std::collections::HashMap;
use std::io::BufRead;

fn recs() -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    std::env::var("SOCOM_TLIST_RECS").unwrap_or_else(|_| ["sn-meetA", "sn-meetB", "sn-meetC", "sn-meetD"].map(|r| format!("{home}/.cache/socom-sense/{r}")).join(":"))
}

/// The negative controls: what each changes.
#[derive(Clone, Copy, PartialEq)]
enum Ctl {
    None,
    /// no first-SEAL rule in the robin: only the slice sorts
    NoSealRule,
    /// a stable sort (Rust's) in place of MSL's
    StableSort,
}

struct Run {
    ctl: Ctl,
    lists: Lists,
    bad: usize,
    first: Option<String>,
}

impl Run {
    fn miss(&mut self, s: String) {
        self.bad += 1;
        if self.first.is_none() {
            self.first = Some(s);
        }
    }
}

fn ent(t: &[&str]) -> Option<Ent> {
    Some(Ent {
        id: t[2].parse().ok()?,
        ty: t[3].parse().ok()?,
        upd: t[4] == "1",
        inc: t[5] == "1",
        alive: t[6] == "1",
        team: u32::from_str_radix(t[7], 16).ok()?,
        pos: [hexf(t[8])?, hexf(t[9])?, hexf(t[10])?],
        max_range_sq: hexf(t[11])?,
    })
}

/// UpdateTargetList under a control (the robin's rule or the sort swapped).
fn update(l: &mut Lists, ctl: Ctl, ents: &[Ent]) -> Result<(Branch, Vec<sim::tlist::OnUpdate>), String> {
    match ctl {
        Ctl::None => l.update(ents),
        Ctl::NoSealRule => {
            // the robin without its first-SEAL rule: every SEAL made a non-SEAL for the walk
            let e2: Vec<Ent> = ents.iter().map(|e| Ent { ty: if e.ty == 2 { 99 } else { e.ty }, ..*e }).collect();
            l.update(&e2)
        }
        Ctl::StableSort => {
            let before = l.shuffle;
            let r = l.update(ents)?;
            l.shuffle = before;
            for o in &r.1 {
                if o.sorted {
                    let v = l.targets.get_mut(&o.id).unwrap();
                    v.sort_by(|a, b| a.dist_sq.partial_cmp(&b.dist_sq).unwrap());
                }
            }
            Ok(r)
        }
    }
}

#[test]
fn tlist_record() {
    let recs = recs();
    common::require_records("tlist_record", &recs);
    for dir in recs.split(':') {
        let Ok(rd) = gamez::runlog::open(format!("{dir}/run.log")) else {
            println!("SKIP: {dir} (no run.log)");
            continue;
        };
        let mut runs: Vec<Run> = [Ctl::None, Ctl::NoSealRule, Ctl::StableSort]
            .into_iter()
            .map(|ctl| Run { ctl, lists: Lists::default(), bad: 0, first: None })
            .collect();
        let mut frame = 0usize;
        let mut order: Vec<u32> = vec![];
        let mut state: HashMap<u32, Ent> = HashMap::new();
        let mut prev: HashMap<u32, Ent> = HashMap::new();
        let mut want_l: HashMap<u32, Vec<u32>> = HashMap::new();
        let mut u_line: Vec<i64> = vec![];
        let mut o_lines: Vec<(u32, bool, bool)> = vec![];
        let mut seeded = false;
        let mut in_block = false;
        let (mut updates, mut ons, mut tlines, mut tdists, mut dlines) = (0usize, 0usize, 0usize, 0usize, 0usize);
        let mut branches = [0usize; 3];
        // the comparison of every list against the L lines, after an update's L lines are all in
        let mut pending_lcheck = false;
        let check_lists = |runs: &mut Vec<Run>, want_l: &HashMap<u32, Vec<u32>>, order: &[u32], frame: usize| {
            for r in runs.iter_mut() {
                for &id in order {
                    let ours: Vec<u32> = r.lists.list(id).iter().map(|t| t.id).collect();
                    let want = want_l.get(&id).cloned().unwrap_or_default();
                    if ours != want {
                        r.miss(format!("frame {frame} entity {id}: list {ours:?}, want {want:?}"));
                        // carry on from the record's order (one miss, not a cascade)
                        let v = r.lists.targets.entry(id).or_default();
                        let mut nv = vec![];
                        for w in &want {
                            if let Some(t) = v.iter().find(|t| t.id == *w) {
                                nv.push(*t);
                            }
                        }
                        if nv.len() == want.len() {
                            *v = nv;
                        }
                    }
                }
            }
        };
        let mut rd = rd;
        let mut buf = vec![];
        loop {
            buf.clear();
            match rd.read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => break,
                _ => {}
            }
            let line = String::from_utf8_lossy(&buf);
            let line = line.trim_end_matches('\n');
            if pending_lcheck && !line.starts_with("[sn] L ") {
                check_lists(&mut runs, &want_l, &order, frame);
                pending_lcheck = false;
            }
            if let Some(rest) = line.strip_prefix("[sim] F ") {
                frame = rest.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(frame);
                continue;
            }
            if let Some(rest) = line.strip_prefix("[ai] ") {
                let t: Vec<&str> = rest.split_whitespace().collect();
                if t.get(1) != Some(&"T") || t.get(2) != Some(&"cone") {
                    continue;
                }
                let Some(id) = t[0].parse::<u32>().ok() else { continue };
                let Some(n_at) = t.iter().position(|x| *x == "n") else { continue };
                let n: usize = t[n_at + 1].parse().unwrap();
                let mut k = n_at + 2;
                let mut rec = vec![];
                for _ in 0..n {
                    rec.push((t[k].parse::<u32>().unwrap(), hexf(t[k + 1]).unwrap()));
                    k += 17;
                }
                tlines += 1;
                let r = &mut runs[0];
                let ours: Vec<(u32, f32)> = r.lists.list(id).iter().map(|t| (t.id, t.dist_sq)).collect();
                tdists += rec.len();
                let same = ours.len() == rec.len() && ours.iter().zip(&rec).all(|(a, b)| a.0 == b.0 && a.1.to_bits() == b.1.to_bits());
                if !same {
                    let i = ours.iter().zip(&rec).position(|(a, b)| a.0 != b.0 || a.1.to_bits() != b.1.to_bits());
                    r.miss(format!("frame {frame} T line of {id}: first differing entry {i:?} (ours n {}, record n {})", ours.len(), rec.len()));
                }
                continue;
            }
            if line.starts_with("[sn] D ") {
                // the camera SEAL's (the player's) list as UpdateLODFlags reads it: its SEALs' ids in
                // order and distances, against ours
                if let Some((_, _, seals, _, _)) = sim::tlist::lod_lines(line).pop() {
                    let me: u32 = line.split_whitespace().nth(2).unwrap().parse().unwrap();
                    let ours: Vec<(u32, u32)> = runs[0]
                        .lists
                        .list(me)
                        .iter()
                        .filter(|t| state.get(&t.id).map(|e| e.ty) == Some(2))
                        .map(|t| (t.id, t.dist_sq.to_bits()))
                        .collect();
                    let rec: Vec<(u32, u32)> = seals.iter().map(|x| (x.id, x.dist_sq.to_bits())).collect();
                    dlines += 1;
                    if ours != rec {
                        runs[0].miss(format!("frame {frame}: the camera SEAL {me}'s list (D line) differs"));
                    }
                }
                continue;
            }
            let Some(rest) = line.strip_prefix("[sn] ") else { continue };
            let t: Vec<&str> = line.split_whitespace().collect();
            match rest.as_bytes()[0] {
                b'U' => {
                    u_line = t[2..].iter().map(|x| x.parse().unwrap()).collect();
                    o_lines.clear();
                    in_block = true;
                }
                b'N' => order = t[2..].iter().map(|x| x.parse().unwrap()).collect(),
                b'E' => {
                    let e = ent(&t).expect("E line");
                    state.insert(e.id, e);
                }
                b'I' => {
                    if !seeded && in_block {
                        // the first update: m_target_inc as the record has it, the add list every
                        // included entity not in it (m_list order), nothing to remove
                        let inc: Vec<u32> = t[2..].iter().map(|x| x.parse().unwrap()).collect();
                        for r in runs.iter_mut() {
                            r.lists.inc = inc.clone();
                            r.lists.add = order.iter().copied().filter(|i| state[i].inc && !inc.contains(i)).collect();
                        }
                        prev = state.clone();
                        seeded = true;
                    }
                }
                b'o' => o_lines.push((t[2].parse().unwrap(), t[4] == "1", t[6] == "1")),
                b'u' => {
                    in_block = false;
                    if !seeded {
                        continue;
                    }
                    // the flags' changes since the last update, as the calls that made them
                    for r in runs.iter_mut() {
                        for id in &order {
                            let (Some(now), Some(was)) = (state.get(id), prev.get(id).or(state.get(id))) else { continue };
                            r.lists.set_update(*id, was.upd, now.upd);
                            r.lists.set_include(*id, was.inc, now.inc);
                        }
                    }
                    prev = state.clone();
                    let ents: Vec<Ent> = order.iter().map(|i| state[i]).collect();
                    let rr_after: i32 = t[2].parse().unwrap();
                    updates += 1;
                    for r in runs.iter_mut() {
                        if r.lists.rem.len() as i64 != u_line[1] || r.lists.add.len() as i64 != u_line[2] || r.lists.inc.len() as i64 != u_line[3] {
                            r.miss(format!(
                                "frame {frame}: rem/add/inc {}/{}/{}, record {:?}",
                                r.lists.rem.len(),
                                r.lists.add.len(),
                                r.lists.inc.len(),
                                &u_line[1..4]
                            ));
                        }
                        let ctl = r.ctl;
                        match update(&mut r.lists, ctl, &ents) {
                            Err(e) => r.miss(format!("frame {frame}: {e}")),
                            Ok((b, o)) => {
                                if ctl == Ctl::None {
                                    branches[b as usize] += 1;
                                    ons += o.len();
                                }
                                let ours: Vec<(u32, bool, bool)> = o.iter().map(|x| (x.id, x.sort, x.sorted)).collect();
                                if ours != o_lines {
                                    let i = ours.iter().zip(&o_lines).position(|(a, b)| a != b);
                                    r.miss(format!("frame {frame}: OnUpdateTargetList calls differ at {i:?} (ours {}, record {})", ours.len(), o_lines.len()));
                                }
                                if r.lists.rr_first != rr_after {
                                    r.miss(format!("frame {frame}: rrTargetListFirst {} record {rr_after}", r.lists.rr_first));
                                    r.lists.rr_first = rr_after;
                                }
                            }
                        }
                    }
                    pending_lcheck = true;
                }
                b'L' => {
                    let id: u32 = t[2].parse().unwrap();
                    want_l.insert(id, t[5..].iter().map(|x| x.parse().unwrap()).collect());
                    pending_lcheck = true;
                }
                _ => {}
            }
        }
        if pending_lcheck {
            check_lists(&mut runs, &want_l, &order, frame);
        }
        println!(
            "{dir}: {updates} updates (removed {}, added {}, robin {}), {ons} OnUpdateTargetList, {tlines} T lines ({tdists} targets), {dlines} D lines (the player's list) to frame {frame}",
            branches[0], branches[1], branches[2]
        );
        for r in &runs {
            let name = match r.ctl {
                Ctl::None => "computed",
                Ctl::NoSealRule => "control: no first-SEAL rule",
                Ctl::StableSort => "control: a stable sort",
            };
            println!("  {name}: {} misses; first: {:?}", r.bad, r.first);
        }
        assert!(updates > 0, "{dir}: no [sn] updates (made without PLAT_SN_TRACE=1?)");
        assert_eq!(runs[0].bad, 0, "{dir}: {:?}", runs[0].first);
        assert!(runs[1].bad > 0, "{dir}: the first-SEAL rule's control agrees: vacuous");
    }
}

/// UpdateLODFlags ([`sim::tlist::update_lod_flags`]) against the `[sn] D` lines (records made after
/// socom-port lane sense's second trace commit): every target SEAL's flags after, and the camera
/// SEAL's own, from the flags before, the list's distances, the AI bits and the renderer's Rendered(2).
/// Negative control: Rendered(2) ignored (every SEAL taken as drawn). Vacuous on sn-meet{C,D}: the zoom (never zoomed).
#[test]
fn lod_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_LOD_RECS").unwrap_or_else(|_| ["sn-meetC", "sn-meetD"].map(|r| format!("{home}/.cache/socom-sense/{r}")).join(":"));
    common::require_records("lod_record", &recs);
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir} (no run.log)");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        let lines = sim::tlist::lod_lines(&log);
        let (mut ok, mut seals, mut neg, mut zoomed) = (0usize, 0usize, 0usize, 0usize);
        let mut first = None;
        for (frame, inp, s, after, own) in &lines {
            let mut ours = s.clone();
            let o = sim::tlist::update_lod_flags(inp, &mut ours);
            seals += s.len();
            let got: Vec<u8> = ours.iter().map(|x| x.flags).collect();
            if &got == after && o == *own {
                ok += 1;
            } else if first.is_none() {
                first = Some(format!("frame {frame}: ours {got:?} own {o}, record {after:?} own {own}"));
            }
            if inp.zoomed {
                zoomed += 1;
            }
            let mut c = s.clone();
            for x in c.iter_mut() {
                x.rendered = true;
            }
            sim::tlist::update_lod_flags(inp, &mut c);
            if c.iter().map(|x| x.flags).collect::<Vec<_>>() != *after {
                neg += 1;
            }
        }
        println!("{dir}: UpdateLODFlags {ok}/{} calls ({seals} target SEALs, {zoomed} zoomed); control: every SEAL taken as drawn {neg} differ; first: {first:?}", lines.len());
        assert!(!lines.is_empty(), "{dir}: no [sn] D lines");
        assert_eq!(ok, lines.len(), "{first:?}");
    }
}
