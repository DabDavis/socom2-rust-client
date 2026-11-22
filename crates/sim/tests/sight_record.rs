//! Lane sense2: the ray's answer's parts lane S11 fed, computed ([`sim::sight`]) and held to the
//! port's `[ai] <id> V` lines: the line visibility (`lv`: ComputeLineVisibility(tail, tip, 1) over the
//! AI maps), the light's inputs (`l shadow inside spot ambient`: func_0060B470 about the target's
//! cell, GetLightIntensity of kinds 4 and 3 over the world's lights) and EntityLight's answer
//! (factor 3), the mission's AI parameters (`fg`: mission.rdr's ai_params), and the answer itself
//! with every computable part computed (the target's speed, visibility and stance -- factors 1, 2, 4
//! -- and the range taken from the line). SOCOM_SIGHT_RECS (default s11-meet{C,D}, sn-meet{C,D}, sn2-meet6{E,F} -- the last with the target's m_mapLoc, place
//! and stance: `tm`).
mod common;
use sim::{aimap, sight, vis};

fn recs() -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    std::env::var("SOCOM_SIGHT_RECS").unwrap_or_else(|_| {
        [format!("{home}/.cache/socom-ai/s11-meetC"), format!("{home}/.cache/socom-ai/s11-meetD"), format!("{home}/.cache/socom-sense/sn-meetC"), format!("{home}/.cache/socom-sense/sn-meetD"), format!("{home}/.cache/socom-sense/sn2-meet6E"), format!("{home}/.cache/socom-sense/sn2-meet6F")].join(":")
    })
}

fn hexf(x: &str) -> Option<f32> {
    if x == "-" {
        return None;
    }
    sim::record::hexf(x)
}

/// The `l` and `lv` fields of a V line: ((shadow, inside, spot, ambient) when EntityLight ran, lv).
fn extra(line: &str) -> (Option<[f32; 4]>, Option<f32>) {
    let t: Vec<&str> = line.split_whitespace().collect();
    let l = t.iter().rposition(|x| *x == "l").and_then(|i| Some([hexf(t.get(i + 1)?)?, hexf(t.get(i + 2)?)?, hexf(t.get(i + 3)?)?, hexf(t.get(i + 4)?)?]));
    let lv = t.iter().rposition(|x| *x == "lv").and_then(|i| hexf(t.get(i + 1)?));
    (l, lv)
}

/// lane sense2's `tm` group: the target's m_mapLoc word, its place, its GetStance(false) (-1: no SEAL).
fn target(line: &str) -> Option<(u32, [f32; 3], i32)> {
    let t: Vec<&str> = line.split_whitespace().collect();
    let i = t.iter().rposition(|x| *x == "tm")?;
    Some((
        u32::from_str_radix(t.get(i + 1)?, 16).ok()?,
        [hexf(t.get(i + 2)?)?, hexf(t.get(i + 3)?)?, hexf(t.get(i + 4)?)?],
        t.get(i + 5)?.parse().ok()?,
    ))
}

#[test]
fn sight_record() {
    let recs = recs();
    common::require_records("sight_record", &recs);
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut eng = gamez::world::Engine::new();
    let world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let maps = aimap::AiMaps::load(&mut files, "m51", &ovl.zsealetc).expect("aimaps.mps");
    let lights = pkt::frame::LightGrid::new(&world);
    let mission = files
        .open("run/sp/m51/readerm.zar")
        .and_then(|f| gamez::zar::Zar::open(&f, 0, 1))
        .and_then(|z| z.root.find(b"mission.rdr").and_then(|k| z.fetch(k)).and_then(gamez::rdr::create))
        .expect("mission.rdr");
    let vision = sight::Vision::read(&mission);
    println!("m51 vision {vision:?}");
    let w = vis::weights();
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir} (no run.log)");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        let calls = vis::calls(&log);
        let raw: Vec<&str> = log.lines().filter(|l| l.starts_with("[ai] ") && l.split_whitespace().nth(2) == Some("V")).collect();
        assert_eq!(calls.len(), raw.len(), "{dir}: every V line parsed");
        // [vision, line, shadow/inside, spot, ambient, light, answer], each (agree, of)
        let mut n = [[0usize; 2]; 7];
        let mut neg = [0usize; 2];
        let mut tip_cell = [0usize; 2];
        // the target's m_mapLoc against GetLocation(its place); its stance against factor 4
        let mut tml = [0usize; 2];
        let mut tst = [0usize; 2];
        let mut first: Vec<String> = vec![];
        let mut note = |s: String| {
            if first.len() < 6 {
                first.push(s);
            }
        };
        let mut refused: std::collections::BTreeMap<&'static str, usize> = Default::default();
        for (c, line) in calls.iter().zip(&raw) {
            let (l, lv) = extra(line);
            let tm = target(line);
            if let Some(v) = sight::Vision::from_words(&c.fog_words) {
                n[0][1] += 1;
                if v == vision {
                    n[0][0] += 1;
                }
            }
            if let Some((w, pos, _)) = tm {
                tml[1] += 1;
                if maps.location(pos).map(|l| l.word()) == Some(w) {
                    tml[0] += 1;
                }
            }
            let Some((tail, tip, _)) = &c.ray else { continue };
            let mut line_vis = None;
            if let Some(lv) = lv {
                n[1][1] += 1;
                match sight::line_visibility(&maps, *tail, *tip, 1) {
                    Ok(x) => {
                        line_vis = Some(x);
                        if x.to_bits() == lv.to_bits() {
                            n[1][0] += 1;
                        } else {
                            note(format!("f{} {}->{} lv {lv} ours {x}", c.frame, c.viewer, c.target));
                        }
                        // control: no cover (flag 2)
                        if sight::line_visibility(&maps, *tail, *tip, 3).unwrap().to_bits() != lv.to_bits() {
                            neg[0] += 1;
                        }
                    }
                    Err(e) => *refused.entry(e).or_default() += 1,
                }
            }
            let mut light = None;
            if let Some([sh, ins, spot, amb]) = l {
                // the target's cell: its m_mapLoc (`tm`, CZSealBody::UpdateAiMapLoc's GetLocation(m_posW)
                // -- held below); a record without it: the ray's tip's cell, counted apart
                let loc = match tm {
                    Some((w, _, _)) => Some(aimap::Loc::from_word(w)),
                    None => maps.location(*tip),
                };
                let (mut s2, mut i2) = sight::shadow_inside(&maps, loc);
                if tm.is_some() {
                    n[2][1] += 1;
                    if s2.to_bits() == sh.to_bits() && i2.to_bits() == ins.to_bits() {
                        n[2][0] += 1;
                    } else {
                        note(format!("f{} {}->{} shadow/inside {sh}/{ins} ours {s2}/{i2}", c.frame, c.viewer, c.target));
                    }
                } else {
                    tip_cell[1] += 1;
                    if s2.to_bits() == sh.to_bits() && i2.to_bits() == ins.to_bits() {
                        tip_cell[0] += 1;
                    }
                    (s2, i2) = (sh, ins);
                }
                // control: the cell alone, no neighbours
                if let Some(cell) = maps.location(*tip).and_then(|l| maps.map(l.map)?.cell(l))
                    && (0.25 * ((cell >> 22 & 3) + 1) as f32).to_bits() != sh.to_bits()
                {
                    neg[1] += 1;
                }
                let sp = lights.intensity(&world.global_light, *tip, sight::LIGHT_RADIUS, 4).unwrap();
                n[3][1] += 1;
                if sp.to_bits() == spot.to_bits() {
                    n[3][0] += 1;
                } else {
                    note(format!("spot {spot} ours {sp}"));
                }
                let am = lights.intensity(&world.global_light, *tip, sight::LIGHT_RADIUS, 3).unwrap();
                n[4][1] += 1;
                if am.to_bits() == amb.to_bits() {
                    n[4][0] += 1;
                }
                if let Some((p, _, _)) = &c.perc {
                    let x = sight::entity_light(&vision, s2, i2, sp, am);
                    light = Some(x);
                    n[5][1] += 1;
                    if x.to_bits() == p.factor[3].to_bits() {
                        n[5][0] += 1;
                    } else {
                        note(format!("f{} light {} ours {x}", c.frame, p.factor[3]));
                    }
                }
            }
            // the answer: the range, speed, visibility and stance off the line; the light (when this
            // call worked it out) and the line visibility computed
            if let Some((p, _, _)) = &c.perc {
                let stance = match tm {
                    Some((_, _, st)) => {
                        let st = (st >= 0).then_some(st as u32);
                        tst[1] += 1;
                        if st.is_some() == (p.valid & 0x10 != 0) {
                            tst[0] += 1;
                        }
                        st
                    }
                    None => (p.valid & 0x10 != 0).then(|| match p.factor[4] {
                        x if x == 0.0 => 2,
                        x if x == 0.5 => 1,
                        _ => 0,
                    }),
                };
                let i = sight::Inputs {
                    left: c.b120,
                    range: c.range,
                    item190: false,
                    max: c.max,
                    inv: c.inv,
                    speed: p.factor[1],
                    vis: p.factor[2],
                    stance,
                    light: light.unwrap_or(p.factor[3]),
                    line: line_vis.unwrap_or(p.factor[5]),
                    fog: vision.fog,
                    fog_vis: c.fog_vis.unwrap_or(0.0),
                    flags: c.flags,
                    sens: c.sens,
                };
                let (r, _) = sight::answer(&i, &w);
                n[6][1] += 1;
                if r.to_bits() == c.r.to_bits() {
                    n[6][0] += 1;
                } else {
                    note(format!("f{} {}->{} r {} ours {r}", c.frame, c.viewer, c.target, c.r));
                }
            }
        }
        println!(
            "{dir}: {} V lines; vision {}/{}, line visibility {}/{}, shadow/inside {}/{}, spot {}/{}, ambient {}/{}, light {}/{}, answer {}/{}; controls: no cover {} differ, the cell alone {} differ; refused {refused:?}",
            calls.len(),
            n[0][0], n[0][1], n[1][0], n[1][1], n[2][0], n[2][1], n[3][0], n[3][1], n[4][0], n[4][1], n[5][0], n[5][1], n[6][0], n[6][1], neg[0], neg[1]
        );
        println!(
            "  the tip's cell for m_mapLoc (records without tm): shadow/inside {}/{}; m_mapLoc = GetLocation(place now) {}/{}; stance's SEAL-ness {}/{}",
            tip_cell[0], tip_cell[1], tml[0], tml[1], tst[0], tst[1]
        );
        for f in &first {
            println!("  {f}");
        }
        for (i, k) in n.iter().enumerate() {
            assert_eq!(k[0], k[1], "{dir}: part {i}");
        }
    }
}
