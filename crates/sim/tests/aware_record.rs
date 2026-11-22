//! Lane aistate: the alertness's run-down ([`sim::aware`]: CSealCtrlAi::Tick's m_awareTimer, DecayTick(&m_aware,
//! m_aiParams.aware_decay, dT), Saturate01) held to the records' `aw <value> <goal>` words: the `[ai] <id> g` line at
//! frame n (PreTick's return) against the `p` line at n + 1 (the next PreTick's entry) -- Tick runs between them.
//! The rate is the SEAL's own: the vehicles.rdr entry's `ai_params` merged over its character type's (character.rdr),
//! the entry found by the SEAL's place on its first `a` line against every entry's start cells (AiMaps' centres):
//! one entry within 1 unit, else the SEAL is refused (counted). dT is the frame's (`[sim] F`).
//! The timer (m_awareTimer/m_awarePending) is not traced: it is taken as 0 (not waiting), so a frame where it fires
//! shows as a raise; the frames a raise or a goal change crosses are other writers (SetAiAware's callers: the
//! alerts, DoReaction, shot-at) and are counted apart. Control: the default rate (-0.075) for every SEAL.
//! Records: SOCOM_AI_RECS (default ai_brain's 15), read through gamez::runlog.
mod common;
use sim::aware::{Aware, Decay, Who};

#[test]
fn aware_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_AI_RECS").unwrap_or_else(|_| {
        ["s17-meetC", "s17-meetD", "s19-meetC", "s19-meetD", "s21-meetC", "s21-meetD", "s27-hideC", "s27-hideD",
         "s29-meetC", "s29-meetD", "s35-meet", "s34-refuseC", "s34-refuseD", "s36-refuseC", "s36-refuseD"]
            .map(|r| format!("{home}/.cache/socom-ai/{r}"))
            .join(":")
    });
    common::require_records("aware_record", &recs);
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    // the mission's entries' rates and start cells
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let maps = sim::aimap::AiMaps::load(&mut files, "m51", &ovl.zsealetc).expect("aimaps.mps");
    let crdr = gamez::chars::read_rdr(&mut files, b"character.rdr").expect("character.rdr");
    let chars = gamez::chars::Characters::open(&crdr, &mut gamez::chars::BodyIds::default());
    let z = files.open("run/sp/m51/readerm.zar").and_then(|f| gamez::zar::Zar::open(&f, 0, 1)).expect("readerm.zar");
    let v = z.root.find(b"vehicles.rdr").and_then(|k| z.fetch(k)).and_then(gamez::rdr::create).expect("vehicles.rdr");
    let entries = sim::mstart::read_vehicles(&v);
    let mut starts: Vec<([f32; 3], usize, f32)> = vec![];
    for (i, e) in entries.iter().enumerate() {
        let Some(rate) = sim::aware::rate(e, &chars) else { continue };
        for s in &e.start {
            if let Some(c) = maps.location_named(&s.name).and_then(|l| maps.cell_center(l)) {
                starts.push((c, i, rate));
            }
        }
    }
    let (mut held, mut moved, mut ctl_diff, mut other, mut refused, mut lower) = (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
    let mut rates: std::collections::BTreeMap<String, usize> = Default::default();
    let mut bad = vec![];
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else { continue };
        let name = dir.rsplit('/').next().unwrap_or(dir).to_string();
        let text = String::from_utf8_lossy(&log);
        // each SEAL's first place after the first frame
        let mut first: std::collections::BTreeMap<u32, [f32; 3]> = Default::default();
        let mut started = false;
        for l in text.lines() {
            if l.starts_with("[sim] F ") {
                started = true;
            }
            let Some(r) = l.strip_prefix("[ai] ") else { continue };
            let t: Vec<&str> = r.split(' ').collect();
            if started && t.get(1) == Some(&"a") && t.get(2) == Some(&"pos") {
                let (Some(id), Some(x), Some(y), Some(zz)) = (t[0].parse::<u32>().ok(), t.get(3).and_then(|s| sim::record::hexf(s)),
                    t.get(4).and_then(|s| sim::record::hexf(s)), t.get(5).and_then(|s| sim::record::hexf(s))) else { continue };
                first.entry(id).or_insert([x, y, zz]);
            }
        }
        // per frame: (n, dT, per SEAL the g line's (aw, bits) and the p line's aw)
        type Per = std::collections::BTreeMap<u32, (Option<([f32; 2], u32)>, Option<[f32; 2]>)>;
        let mut frames: Vec<(usize, f32, Per)> = vec![];
        for l in text.lines() {
            if let Some(r) = l.strip_prefix("[sim] F ") {
                let t: Vec<&str> = r.split(' ').collect();
                let n = t.first().and_then(|x| x.parse().ok()).unwrap_or(0);
                frames.push((n, t.get(2).and_then(|x| sim::record::hexf(x)).unwrap_or(f32::NAN), Default::default()));
                continue;
            }
            let Some(r) = l.strip_prefix("[ai] ") else { continue };
            let Some((_, _, per)) = frames.last_mut() else { continue };
            let t: Vec<&str> = r.split(' ').collect();
            let (Some(id), Some(k)) = (t.first().and_then(|x| x.parse::<u32>().ok()), t.get(1)) else { continue };
            if *k != "g" && *k != "p" {
                continue;
            }
            let at = |w: &str| t.iter().position(|x| *x == w);
            let (Some(a), Some(b)) = (at("aw"), at("bits")) else { continue };
            let (Some(v), Some(g), Some(bits)) = (sim::record::hexf(t[a + 1]), sim::record::hexf(t[a + 2]), u32::from_str_radix(t[b + 1], 16).ok()) else { continue };
            let e = per.entry(id).or_default();
            if *k == "g" { e.0 = Some(([v, g], bits)) } else { e.1 = Some([v, g]) }
        }
        drop(text);
        drop(log);
        let mut rate_of: std::collections::BTreeMap<u32, f32> = Default::default();
        for (id, p) in &first {
            let near: Vec<&([f32; 3], usize, f32)> = starts
                .iter()
                .filter(|s| ((s.0[0] - p[0]).powi(2) + (s.0[2] - p[2]).powi(2)).sqrt() < 1.0)
                .collect();
            let mut ents: Vec<usize> = near.iter().map(|s| s.1).collect();
            ents.dedup();
            if ents.len() == 1 {
                rate_of.insert(*id, near[0].2);
                *rates.entry(format!("{} {}", String::from_utf8_lossy(&entries[ents[0]].name), near[0].2)).or_default() += 1;
            }
        }
        for w in frames.windows(2) {
            let ((n0, dt, a), (n1, _, b)) = (&w[0], &w[1]);
            if *n1 != n0 + 1 {
                continue;
            }
            for (id, (g, _)) in a {
                let (Some((gaw, gbits)), Some(paw)) = (g, b.get(id).and_then(|x| x.1)) else { continue };
                let Some(&rate) = rate_of.get(id) else {
                    refused += 1;
                    continue;
                };
                if paw[1] != gaw[1] {
                    other += 1;
                    continue;
                }
                let who = Who { asleep15: false, alive: true };
                let navy = gbits & 2 != 0;
                let run = |r: f32| {
                    let mut a = Aware { decay: Decay { value: gaw[0], goal: gaw[1], exponential: false }, ..Aware::default() };
                    a.tick(who, r, *dt, navy);
                    a.decay.value
                };
                let ours = run(rate);
                if ours.to_bits() == paw[0].to_bits() {
                    held += 1;
                    if gaw[0] != gaw[1] {
                        moved += 1;
                        if run(-0.075).to_bits() != paw[0].to_bits() {
                            ctl_diff += 1;
                        }
                    }
                } else if paw[0] > ours {
                    // raised past the decay: the timer's SetAiAware or another caller
                    other += 1;
                } else {
                    lower += 1;
                    if bad.len() < 8 {
                        bad.push(format!("{name} {n1} seal {id}: g {gaw:?} p {paw:?} ours {ours:e} rate {rate}"));
                    }
                }
            }
        }
        println!("{name}: SEALs placed {} of {}", rate_of.len(), first.len());
    }
    println!("entries matched: {rates:?}");
    println!("aware: held {held} (moving {moved}, the default rate differs on {ctl_diff}), other writers {other}, refused {refused}; lowered unexplained {lower}");
    assert!(bad.is_empty(), "{bad:#?}");
    assert!(moved > 0 && ctl_diff > 0, "vacuous");
}
