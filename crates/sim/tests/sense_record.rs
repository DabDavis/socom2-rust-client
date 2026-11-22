//! Lane S9: the AI's perception ([`sim::sense`]: _GetTargetPerception per target, the unperceived
//! enemy's fade) and its alert raises ([`sim::alert`]: func_00558030 / func_00558440 from the record
//! before each) against the port's records with lane S9's second trace (`[ai] <id> T` with the
//! ` | ` groups, `[ai] A` with ` b ... ck .. md .. sa .. wl ..`): socom-port `PLAT_AI_TRACE=1
//! PLAT_RAND_TRACE=1 PLAT_DI_TRACE=1 SIM=2 tools/sim_record.sh OUT test/sim_ai_meet4.pad` (after decomp 6b6c0d96: the camera's plane at the host's offset, traced).
//! SOCOM_SENSE_RECS (default ~/.cache/socom-ai/s9-meet{E,F}).
mod common;
use sim::{alert, sense};

fn recs() -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    std::env::var("SOCOM_SENSE_RECS").unwrap_or_else(|_| ["s9-meetE", "s9-meetF"].map(|r| format!("{home}/.cache/socom-ai/{r}")).join(":"))
}

#[test]
fn sense_record() {
    let recs = recs();
    common::require_records("sense_record", &recs);
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir} (no run.log)");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        let senses = sense::senses(&log);
        // the AIs awake each frame: those with a T line (the trace's ai_traced)
        let awake: std::collections::HashSet<(usize, u32)> = senses.iter().map(|s| (s.frame, s.id)).collect();
        let ai_ids: std::collections::HashSet<u32> = senses.iter().map(|s| s.id).collect();
        let mut per: std::collections::BTreeMap<u32, [usize; 5]> = Default::default();
        let mut first: Option<String> = None;
        let mut neg = 0usize;
        let mut prev: std::collections::HashMap<(u32, u32), (usize, f32, bool)> = Default::default();
        let dts: std::collections::HashMap<usize, f32> = log
            .lines()
            .filter_map(|l| l.strip_prefix("[sim] F "))
            .filter_map(|r| {
                let t: Vec<&str> = r.split_whitespace().collect();
                Some((t.first()?.parse().ok()?, sim::record::hexf(t.get(2)?)?))
            })
            .collect();
        let (mut fades, mut fades_same, mut fades_live, mut fades_neg) = (0usize, 0usize, 0usize, 0usize);
        for s in &senses {
            let e = per.entry(s.id).or_default();
            for t in &s.targets {
                let dozing = ai_ids.contains(&t.id) && !awake.contains(&(s.frame, t.id));
                let enemy = t.team & s.team == 0;
                match sense::perceives(s, t, dozing) {
                    Err(_) => e[3] += 1,
                    Ok(seen) => {
                        e[0] += 1;
                        if seen {
                            e[1] += 1;
                        }
                        // the answer: a perceived target leaves with its ray pending, an unperceived
                        // enemy without; a friend's ray is never touched by the pass (not compared)
                        if enemy && t.alive {
                            if seen == t.ray {
                                e[2] += 1;
                            } else if first.is_none() {
                                first = Some(format!(
                                    "frame {} seal {} target {}: ours {seen}, ray {} ({t:?}, cone {:?})",
                                    s.frame, s.id, t.id, t.ray, s.cone
                                ));
                            }
                            // negative control: the cone's radius halved
                            let mut s2 = s.clone();
                            s2.cone.radius *= 0.5;
                            s2.cone.point_radius *= 0.5;
                            if sense::perceives(&s2, t, dozing) != Ok(seen) {
                                neg += 1;
                            }
                        } else {
                            e[2] += 1;
                        }
                        // the fade: an enemy unperceived this frame and last (no ray between) from last
                        // frame's visibility
                        if enemy
                            && t.alive
                            && !seen
                            && let Some(&(pf, pv, pray)) = prev.get(&(s.id, t.id))
                            && pf + 1 == s.frame
                            && !pray
                            && let Some(&dt) = dts.get(&s.frame)
                        {
                            fades += 1;
                            let (aw, v) = sense::fade(pv, dt);
                            // a visibility not yet 0 (the rest fade 0 to 0); negative control: the decay -0.16
                            if pv != 0.0 {
                                fades_live += 1;
                                if (-0.16f32 * pv * dt + pv).to_bits() != t.visibility.to_bits() {
                                    fades_neg += 1;
                                }
                            }
                            if aw.to_bits() == t.aware.to_bits() && v.to_bits() == t.visibility.to_bits() {
                                fades_same += 1;
                                e[4] += 1;
                            }
                        }
                    }
                }
                prev.insert((s.id, t.id), (s.frame, t.visibility, t.ray));
            }
        }
        let seen_total: usize = per.values().map(|x| x[1]).sum();
        println!(
            "{dir}: {} sensing passes; per SEAL [targets, perceived, agree, refused, fades agree]: {per:?}; fades {fades_same}/{fades} ({fades_live} from a visibility not 0; negative control -0.16 differs on {fades_neg}); perceived {seen_total}; negative control (the cone halved) changes {neg}; first {first:?}",
            senses.len()
        );
        assert!(!senses.is_empty(), "{dir}: no T lines with the perception's inputs");
        assert!(first.is_none(), "{dir}: {first:?}");
        assert_eq!(fades_same, fades, "{dir}: the fade");

        // the alerts
        let Some(mut d) = oracle::disc() else {
            println!("SKIP: no disc");
            return;
        };
        let ovl = overlay::overlays_cached(&mut d, overlay::cache_dir().as_deref()).expect("the overlays");
        let k = alert::Consts::new(&ovl.zsealetc).expect("the alert's constants");
        let raises = alert::raises(&log);
        let mut by: std::collections::BTreeMap<(u8, u32), [usize; 2]> = Default::default();
        let mut afirst: Option<String> = None;
        for x in &raises {
            let e = by.entry((x.level, x.ai)).or_default();
            e[0] += 1;
            match alert::replay(x, &k) {
                Ok((ans, a))
                    if ans == x.answer
                        && a == x.after
                        && a.time.to_bits() == x.after.time.to_bits()
                        && a.amount.to_bits() == x.after.amount.to_bits() =>
                {
                    e[1] += 1
                }
                r => {
                    afirst.get_or_insert(format!("frame {} {x:?}: ours {r:?}", x.frame));
                }
            }
        }
        println!(
            "{dir}: {} alert raises; per (level, AI) [raises, agree]: {by:?}; first {afirst:?}",
            raises.len()
        );
        assert!(afirst.is_none(), "{dir}: {afirst:?}");
    }
}
