//! Lane S11: the visibility a finished sensor ray gives ([`sim::vis`]: func_0060AA20's score from
//! CAiPerception's factors, func_0060B120's line of sight past the ray's hits, SensorTick's blend)
//! against the port's `[ai] <id> V` / `Vb` lines (socom-port lane S11: `PLAT_AI_TRACE=1
//! PLAT_RAND_TRACE=1 PLAT_DI_TRACE=1 SIM=2 tools/sim_record.sh OUT test/sim_ai_meet5.pad`).
//! SOCOM_VIS_RECS (default ~/.cache/socom-ai/s11-meet{C,D}).
mod common;
use sim::vis;

fn recs() -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    std::env::var("SOCOM_VIS_RECS").unwrap_or_else(|_| ["s11-meetC", "s11-meetD"].map(|r| format!("{home}/.cache/socom-ai/{r}")).join(":"))
}

#[test]
fn vis_record() {
    let recs = recs();
    common::require_records("vis_record", &recs);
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
    let mats = sim::material::Materials::load(&mut files, "m51", world.default_material.as_deref()).expect("materials");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let k = vis::Consts::new(&ovl.zsealetc).expect("the sensing's constants");
    let w = vis::weights();
    let mut half = mats.clone();
    for m in half.list.iter_mut() {
        m.opacity *= 0.5;
    }
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir} (no run.log)");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        let calls = vis::calls(&log);
        // [weights, range, compute, line, answer, blend], each (agree, of)
        let mut n = [[0usize; 2]; 6];
        let mut refused: std::collections::BTreeMap<&'static str, usize> = Default::default();
        let mut first: Option<String> = None;
        let mut neg = 0usize;
        let (mut neg_line, mut neg_blend) = (0usize, 0usize);
        let note = |first: &mut Option<String>, s: String| {
            first.get_or_insert(s);
        };
        // (lane aibody8) VIS_VIEWER=<id>: one viewer's calls alone (2: the player's own takes, PLAT_PV_TRACE=1)
        let only: Option<u32> = std::env::var("VIS_VIEWER").ok().and_then(|x| x.parse().ok());
        for c in calls.iter().filter(|c| only.is_none_or(|v| c.viewer == v)) {
            if let Some((p, comp, cw)) = &c.perc {
                let b = p.band as usize & 3;
                n[0][1] += 1;
                if cw.map(f32::to_bits) == w[b].map(f32::to_bits) {
                    n[0][0] += 1;
                } else {
                    note(
                        &mut first,
                        format!("frame {} {}->{}: weights {cw:?} ours {:?}", c.frame, c.viewer, c.target, w[b]),
                    );
                }
                let mut q = vis::Perception::new();
                q.set_range(c.range, c.max, c.inv);
                n[1][1] += 1;
                if q.band == p.band && q.factor[0].to_bits() == p.factor[0].to_bits() {
                    n[1][0] += 1;
                } else {
                    note(
                        &mut first,
                        format!(
                            "frame {} {}->{}: range {} band {} f0 {} ours {} {}",
                            c.frame, c.viewer, c.target, c.range, p.band, p.factor[0], q.band, q.factor[0]
                        ),
                    );
                }
                let ours = p.compute(&w);
                n[2][1] += 1;
                if ours.to_bits() == comp.to_bits() {
                    n[2][0] += 1;
                } else {
                    note(
                        &mut first,
                        format!("frame {} {}->{}: compute {p:?} {comp} ours {ours}", c.frame, c.viewer, c.target),
                    );
                }
                // negative control: the weights before any normalisation
                if p.compute(&vis::WEIGHTS0).to_bits() != comp.to_bits() {
                    neg += 1;
                }
            }
            if let Some((tail, _, hits)) = &c.ray {
                match vis::line_left(*tail, hits, &mats) {
                    Ok(v) => {
                        n[3][1] += 1;
                        if v.to_bits() == c.b120.to_bits() {
                            n[3][0] += 1;
                        } else {
                            note(
                                &mut first,
                                format!(
                                    "frame {} {}->{}: line {} ours {v} hits {hits:?}",
                                    c.frame, c.viewer, c.target, c.b120
                                ),
                            );
                        }
                    }
                    Err(e) => *refused.entry(e).or_default() += 1,
                }
                // negative control: every material's opacity halved
                if let Ok(v) = vis::line_left(*tail, hits, &half) {
                    if v.to_bits() != c.b120.to_bits() {
                        neg_line += 1;
                    }
                }
            }
            // the answer from the recorded parts: -1 unless any line is left, else Compute's, fogged in
            // the far bands, doubled for flag 0x100, all by the viewer's sensitivity
            let mut r = -1.0f32;
            let mut ok = true;
            if c.b120 > 0.0 {
                match &c.perc {
                    Some((p, comp, _)) => {
                        r = *comp;
                        let fog = c.fog_words.first().copied().unwrap_or(0.0);
                        if fog != 0.0 && p.band >= 2 {
                            match c.fog_vis {
                                Some(f) => r *= f * fog,
                                None => ok = false,
                            }
                        }
                        if c.flags & 0x100 != 0 && r > 0.0 {
                            r *= 2.0;
                        }
                    }
                    None => ok = false,
                }
            }
            r *= c.sens;
            if ok {
                n[4][1] += 1;
                if r.to_bits() == c.r.to_bits() {
                    n[4][0] += 1;
                } else {
                    note(
                        &mut first,
                        format!("frame {} {}->{}: answer {} ours {r}", c.frame, c.viewer, c.target, c.r),
                    );
                }
            } else {
                *refused.entry("the answer's parts").or_default() += 1;
            }
        }
        // the blend: each V's Vb (the same viewer and target, the next Vb line after it)
        let mut pending: std::collections::HashMap<(u32, u32), (f32, f32, f32)> = Default::default();
        let mut ci = 0usize;
        for line in log.lines() {
            let Some(rest) = line.strip_prefix("[ai] ") else { continue };
            let t: Vec<&str> = rest.split_whitespace().collect();
            match t.get(1) {
                Some(&"V") => {
                    if let Some(c) = calls.get(ci) {
                        pending.insert((c.viewer, c.target), (c.r, c.age, c.vis));
                    }
                    ci += 1;
                }
                Some(&"Vb") => {
                    let (Some(v), Some(tg)) = (
                        t.first().and_then(|x| x.parse::<u32>().ok()),
                        t.get(2).and_then(|x| x.parse::<u32>().ok()),
                    ) else {
                        continue;
                    };
                    let (Some(aw), Some(vi)) = (
                        t.get(3).and_then(|x| sim::record::hexf(x)),
                        t.get(4).and_then(|x| sim::record::hexf(x)),
                    ) else {
                        continue;
                    };
                    if let Some((x, age, v0)) = pending.remove(&(v, tg)) {
                        let (a, b, _) = vis::blend(x, age, v0, k.lo, k.hi, k.seen);
                        // negative control: the ray's age not weighing the score
                        if vis::blend(x, 1.0, v0, k.lo, k.hi, k.seen).1.to_bits() != vi.to_bits() {
                            neg_blend += 1;
                        }
                        n[5][1] += 1;
                        if a.to_bits() == aw.to_bits() && b.to_bits() == vi.to_bits() {
                            n[5][0] += 1;
                        } else {
                            note(
                                &mut first,
                                format!("{v}->{tg}: blend x {x} age {age} vis {v0}: {aw} {vi} ours {a} {b}"),
                            );
                        }
                    }
                }
                _ => {}
            }
        }
        println!(
            "{dir}: {} calls; [weights, range, compute, line, answer, blend] (agree, of) {n:?}; refused {refused:?}; negative controls differ: unnormalised weights {neg}, opacity halved {neg_line}, the age unweighed {neg_blend}; consts {k:?}; first {first:?}",
            calls.len()
        );
        assert!(!calls.is_empty(), "{dir}: no V lines");
        assert!(first.is_none(), "{dir}: {first:?}");
        // the player's rays (VIS_VIEWER=2 on ab8-pv) cross no translucent material: the opacity control cannot part there
        assert!(neg > 0 && (neg_line > 0 || only.is_some()) && neg_blend > 0, "{dir}: a negative control agreed");
    }
}
