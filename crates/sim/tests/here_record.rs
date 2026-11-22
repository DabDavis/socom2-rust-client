//! Lane aistate: the two words lane ai6's ai_carry found written between the PreTicks and never by PreTick -- `here`
//! (the SEAL's m_mapLocValid: CZSealBody::UpdateAiMapLoc in PostTick, `sim::aimap::AiMaps::update_loc`) and `face` (the
//! node matrix's -row 2 x/z: the body's turn, CQuat::ToMatrix of the body's quaternion -- `sim::mrun::to_matrix`) --
//! computed from the frame's last body line (`[ai] <id> e`: m_posW and the quaternion after the body's tick) and the
//! `g` line's here at frame n, against the `p` line at frame n + 1 (the next PreTick's entry), bit for bit.
//! Not traced: m_bit14 (the fall's flag: a cell kept when it did not move) -- a here that changed with ours not moved
//! is counted apart; a face that changed after the body's tick left it as PreTick saw it is another writer's (a
//! script's placement), counted apart. Controls: `here` with the walk's test dropped (every cell found taken), `face` from the frame
//! before's quaternion. Records: SOCOM_AI_RECS (default ai_brain's 15), read through gamez::runlog.
mod common;
use sim::aimap::Loc;
use sim::record::hexf;

#[test]
fn here_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_AI_RECS").unwrap_or_else(|_| {
        ["s17-meetC", "s17-meetD", "s19-meetC", "s19-meetD", "s21-meetC", "s21-meetD", "s27-hideC", "s27-hideD",
         "s29-meetC", "s29-meetD", "s35-meet", "s34-refuseC", "s34-refuseD", "s36-refuseC", "s36-refuseD"]
            .map(|r| format!("{home}/.cache/socom-ai/{r}"))
            .join(":")
    });
    common::require_records("here_record", &recs);
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let maps = sim::aimap::AiMaps::load(&mut files, "m51", &ovl.zsealetc).expect("aimaps.mps");
    // counts: here (same, moved & held, differ, bit14-like), its control; face (held, differ, written), its control
    let (mut h_same, mut h_moved, mut h_diff, mut h_b14, mut h_ctl) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let (mut f_held, mut f_turned, mut f_diff, mut f_ctl, mut f_other) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut bad = vec![];
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else { continue };
        let name = dir.rsplit('/').next().unwrap_or(dir).to_string();
        let text = String::from_utf8_lossy(&log);
        // per frame and SEAL: the g line's (here, face), the p line's, the e line's (pos, quat)
        type Per = std::collections::BTreeMap<u32, (Option<(u32, [f32; 2])>, Option<(u32, [f32; 2])>, Option<([f32; 3], [f32; 4])>)>;
        let mut frames: Vec<(usize, Per)> = vec![];
        for l in text.lines() {
            if let Some(r) = l.strip_prefix("[sim] F ") {
                let n = r.split(' ').next().and_then(|x| x.parse().ok()).unwrap_or(0);
                frames.push((n, Default::default()));
                continue;
            }
            let Some(r) = l.strip_prefix("[ai] ") else { continue };
            let Some((_, per)) = frames.last_mut() else { continue };
            let t: Vec<&str> = r.split(' ').collect();
            let (Some(id), Some(k)) = (t.first().and_then(|x| x.parse::<u32>().ok()), t.get(1)) else { continue };
            let at = |w: &str| t.iter().position(|x| *x == w);
            match *k {
                "p" | "g" => {
                    let (Some(h), Some(f)) = (at("here"), at("face")) else { continue };
                    let (Some(here), Some(a), Some(b)) =
                        (u32::from_str_radix(t[h + 1], 16).ok(), hexf(t[f + 1]), hexf(t[f + 2])) else { continue };
                    let e = per.entry(id).or_default();
                    if *k == "g" { e.0 = Some((here, [a, b])) } else { e.1 = Some((here, [a, b])) }
                }
                "e" if t.get(2) == Some(&"pos") => {
                    let (Some(q), true) = (at("quat"), t.len() > 6) else { continue };
                    let v: Vec<f32> = [3, 4, 5, q + 1, q + 2, q + 3, q + 4].iter().filter_map(|&i| t.get(i).and_then(|x| hexf(x))).collect();
                    if v.len() == 7 {
                        per.entry(id).or_default().2 = Some(([v[0], v[1], v[2]], [v[3], v[4], v[5], v[6]]));
                    }
                }
                _ => {}
            }
        }
        drop(text);
        drop(log);
        for w in frames.windows(3) {
            let ((n0, prev), (n1, a), (n2, b)) = (&w[0], &w[1], &w[2]);
            if *n1 != n0 + 1 || *n2 != n1 + 1 {
                continue;
            }
            for (id, (g, _, e)) in a {
                let (Some(g), Some(e), Some(p)) = (g, e, b.get(id).and_then(|x| x.1)) else { continue };
                // here
                let valid = Loc::from_word(g.0);
                let (_, ours, moved) = maps.update_loc(e.0, valid, valid, false);
                if ours.word() == p.0 {
                    if p.0 == g.0 { h_same += 1 } else { h_moved += 1 }
                } else if !moved && maps.location(e.0).is_some_and(|l| l.word() == p.0) {
                    h_b14 += 1;
                } else {
                    h_diff += 1;
                    if bad.len() < 8 {
                        bad.push(format!("{name} {n2} seal {id}: here g {:x} p {:x} ours {:x}", g.0, p.0, ours.word()));
                    }
                }
                if p.0 != g.0 && maps.location(e.0).is_some_and(|l| l.word() != p.0) {
                    h_ctl += 1;
                }
                // face
                let m = sim::mrun::to_matrix(e.1);
                let face = [-m[2][0], -m[2][2]];
                if face[0].to_bits() == p.1[0].to_bits() && face[1].to_bits() == p.1[1].to_bits() {
                    f_held += 1;
                    if p.1 != g.1 {
                        f_turned += 1;
                        if let Some(pe) = prev.get(id).and_then(|x| x.2) {
                            let m0 = sim::mrun::to_matrix(pe.1);
                            if [-m0[2][0], -m0[2][2]] != p.1 {
                                f_ctl += 1;
                            }
                        }
                    }
                } else if face == g.1 {
                    // the body's tick left the turn as PreTick saw it and something after it set the node (a script's
                    // placement: the mission's frame 34 sets of the start poses, ...): another writer
                    f_other += 1;
                } else {
                    f_diff += 1;
                    if bad.len() < 8 {
                        bad.push(format!("{name} {n2} seal {id}: face g {:?} p {:?} ours {face:?} quat {:?}", g.1, p.1, e.1));
                    }
                }
            }
        }
        println!("{name}: done");
    }
    println!("here: held {} (unchanged {h_same}, moved {h_moved}), differ {h_diff}, kept unmoved (m_bit14-like) {h_b14}; control (no walk test) differs {h_ctl}", h_same + h_moved);
    println!("face: held {f_held} (turned {f_turned}; the last frame's quaternion differs on {f_ctl}), set after the body's tick by another writer {f_other}, differ {f_diff}");
    assert!(bad.is_empty(), "{bad:#?}");
    assert!(h_moved > 0 && f_turned > 0 && f_ctl > 0, "vacuous");
}
