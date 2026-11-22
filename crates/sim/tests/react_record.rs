//! Lane aibody4: CSealCtrlAi::OnSetTargetVisible's alertness (seal_sensors.cpp, OVL2 0x5CA470) held to the records
//! where an AI sees the player -- `SetAiAware(AIA_SPECIFIC, 0, aware)` on a sighting (aware -1 for the react test's
//! at-once arm, else 0) and `SetAiAware(AIA_DIRECTION, 0, -1)` on a loss, through [`sim::aware::Aware::set_band`]
//! (the -1 time's delay data_0064FE60[difficulty][5], the default difficulty 1: m51 has no `ai_difficulty` valve).
//!
//! Each `[ai] <id> W 1` line (the call's entry: the target's flags, m_distSq, GetAiAware, IsNavySeal, the clock, the
//! AI's own target; `sx`'s last two words the alertness's value and goal) is run through [`sim::seen::on_visible`]
//! and the band call it asks for, and the `Wx` line after it (`aw <band> <value> <goal>`) compared bit for bit. The
//! react test's outcome is held to the window's draws: a `Chance` arm draws once (SensorChance(0.25)), the at-once
//! arm and no reaction draw nothing of their own (EnemyCallout / func_00605770's sound draws are counted apart: a
//! window with more draws than ours is said, not failed). Negative control (`REACT_NEG=1`): the band numbers lane
//! sense2 had written (3 for SPECIFIC, 1 for DIRECTION) must part.
mod common;
use sim::{airand, aware, seen, target};
use std::collections::HashMap;

fn after<'a>(t: &'a [&'a str], k: &str) -> Option<&'a [&'a str]> {
    let i = t.iter().position(|x| *x == k)?;
    Some(&t[i + 1..])
}

#[test]
fn react_records() {
    let home = std::env::var("HOME").unwrap_or_default();
    let c = format!("{home}/.cache/socom-combat");
    let recs = std::env::var("SOCOM_REACT_RECS")
        .unwrap_or_else(|_| format!("{c}/cb-shoot-1:{c}/cb-shoot-2:{c}/cb-shoot-3:{c}/cb-shoot-4:{c}/ai16-die-1:{c}/cb-die-1"));
    common::require_records("react_record", &recs);
    let Some(mut disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
    let k = sim::aitask::Consts::new(&ovl.zsealetc).expect("the AI's constants").with_difficulty(None);
    let delay = k.aware_delay();
    println!("SetAiAware's -1 delay (difficulty 1): {delay:?}");
    let neg = std::env::var("REACT_NEG").is_ok();
    let (mut total, mut same_all) = (0usize, 0usize);
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        let mut open: HashMap<u32, (airand::ReactIn, seen::SeenIn, [f32; 2])> = HashMap::new();
        let mut frame = 0usize;
        let (mut n, mut same, mut by_kind) = (0usize, 0usize, std::collections::BTreeMap::<String, [usize; 2]>::new());
        let (mut draws_same, mut draws_more, mut draws_less) = (0usize, 0usize, 0usize);
        let mut miss: Vec<String> = vec![];
        for line in log.lines() {
            if let Some(r) = line.strip_prefix("[sim] F ") {
                frame = r.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(frame);
                continue;
            }
            let Some(rest) = line.strip_prefix("[ai] ") else { continue };
            let tk: Vec<&str> = rest.split_whitespace().collect();
            let Some(id) = tk.first().and_then(|x| x.parse::<u32>().ok()) else { continue };
            match tk.get(1).copied() {
                Some("W") if tk.get(2) == Some(&"1") => {
                    let p = (|| {
                        let r = airand::ReactIn {
                            ent: tk.get(3)?.parse().ok()?,
                            visible: *tk.get(4)? == "1",
                            flags: u32::from_str_radix(after(&tk, "fl")?.first()?, 16).ok()?,
                            dist_sq: sim::record::hexf(after(&tk, "ds")?.first()?)?,
                            aware: after(&tk, "aw")?.first()?.parse().ok()?,
                            navy: *after(&tk, "nv")?.first()? == "1",
                            clock: sim::record::hexf(after(&tk, "ck")?.first()?)?,
                            tg: target::Tg::parse(after(&tk, "tg")?)?,
                        };
                        let x = after(&tk, "sx")?;
                        let s = seen::SeenIn {
                            fresh: *x.first()? == "0",
                            friendly: *x.get(1)? == "1",
                            seal: *x.get(2)? == "1",
                            rushing: *x.get(3)? == "1",
                            weapon_state: x.get(4)?.parse().ok()?,
                            unk20: sim::record::hexf(x.get(5)?)?,
                            target_delay: sim::record::hexf(x.get(6)?)?,
                            current: r.tg.ent == r.ent,
                            sound64: false,
                            aim_bit: Some(false),
                        };
                        Some((r, s, [sim::record::hexf(x.get(7)?)?, sim::record::hexf(x.get(8)?)?]))
                    })();
                    if let Some(p) = p {
                        open.insert(id, p);
                    }
                }
                Some("Wx") => {
                    let Some((r, s, before)) = open.remove(&id) else { continue };
                    let p = (|| {
                        let a = after(&tk, "aw")?;
                        Some((tk.get(2)?.parse::<usize>().ok()?, a.first()?.parse::<u8>().ok()?, sim::record::hexf(a.get(1)?)?, sim::record::hexf(a.get(2)?)?))
                    })();
                    let Some((nd, band, value, goal)) = p else { continue };
                    let o = seen::on_visible(&r, &s, || false);
                    let mut aw = aware::Aware::default();
                    aw.decay.value = before[0];
                    aw.decay.goal = before[1];
                    let who = aware::Who { asleep15: false, alive: true };
                    let kind = match (o.aware, o.react) {
                        (None, _) => "no call".to_string(),
                        (Some((b, t)), rx) => {
                            let b = if neg {
                                if b == aware::SPECIFIC { 3 } else { 1 }
                            } else {
                                b
                            };
                            if let Err(e) = aw.set_band(who, b, t, r.navy, delay) {
                                miss.push(format!("f{frame} {id}: {e}"));
                            }
                            format!("SetAiAware({b}, {t}) react {rx:?}")
                        }
                    };
                    // the react test's own draw: one for the chance arm
                    let ours = usize::from(o.react == Some(airand::React::Chance));
                    match nd.cmp(&ours) {
                        std::cmp::Ordering::Equal => draws_same += 1,
                        std::cmp::Ordering::Greater => draws_more += 1,
                        std::cmp::Ordering::Less => draws_less += 1,
                    }
                    n += 1;
                    let e = by_kind.entry(kind.clone()).or_default();
                    e[1] += 1;
                    if aw.band() == band && aw.decay.value.to_bits() == value.to_bits() && aw.decay.goal.to_bits() == goal.to_bits() {
                        same += 1;
                        e[0] += 1;
                    } else if miss.len() < 8 {
                        miss.push(format!(
                            "f{frame} {id}->{}: {kind}: before {before:?} band {}; the record's {band} {value} {goal}, ours {} {} {}",
                            r.ent,
                            r.aware,
                            aw.band(),
                            aw.decay.value,
                            aw.decay.goal
                        ));
                    }
                }
                _ => {}
            }
        }
        println!("{dir}: OnSetTargetVisible's alertness {same}/{n}; the window's draws: ours {draws_same}, more (the callouts' own) {draws_more}, fewer {draws_less}");
        for (k, v) in &by_kind {
            println!("    {k}: {}/{}", v[0], v[1]);
        }
        for m in &miss {
            println!("    {m}");
        }
        assert_eq!(draws_less, 0, "a window with fewer draws than the react test's");
        total += n;
        same_all += same;
    }
    if neg {
        assert!(same_all < total, "the negative control (the old band numbers) holds: the band call is untested");
    } else {
        assert_eq!(same_all, total, "OnSetTargetVisible's SetAiAware parts");
    }
}
