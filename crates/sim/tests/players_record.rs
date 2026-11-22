//! Lane S9: CollidePlayers ([`sim::players::collide_players`], func_0054F7E0 with the sweep
//! func_00550330) on every call of the port's records with the `[ai] C`/`D`/`A` lines (socom-port
//! lane S9: `PLAT_AI_TRACE=1 PLAT_RAND_TRACE=1 PLAT_DI_TRACE=1 SIM=2 tools/sim_record.sh OUT
//! test/sim_ai_meet4.pad`). SOCOM_AI_RECS (default ~/.cache/socom-ai/s9-meet{E,F}).
mod common;
use sim::players;

#[test]
fn players_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_AI_RECS")
        .unwrap_or_else(|_| ["s9-meetE", "s9-meetF"].map(|r| format!("{home}/.cache/socom-ai/{r}")).join(":"));
    common::require_records("players_record", &recs);
    let Some(mut d) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let ovl = overlay::overlays_cached(&mut d, overlay::cache_dir().as_deref()).expect("the overlays");
    let (meet, _amount) = players::meet_consts(&ovl.zsealetc).expect("0x64FCC0");
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir} (no run.log)");
            continue;
        };
        let calls = players::calls(&String::from_utf8_lossy(&log));
        let mut per: std::collections::BTreeMap<u32, [usize; 4]> = Default::default();
        let (mut same, mut alerts_same, mut refused, mut neg_differ) = (0usize, 0usize, 0usize, 0usize);
        let mut first: Option<String> = None;
        for c in &calls {
            let e = per.entry(c.me.id).or_default();
            e[0] += 1;
            if c.out.moved {
                e[1] += 1;
            }
            match players::collide_players(&c.me, &c.targets, meet) {
                Err(_) => refused += 1,
                Ok(o) => {
                    let bits = |v: [f32; 3]| v.map(f32::to_bits);
                    let eq = o.moved == c.out.moved
                        && bits(o.f44) == bits(c.out.f44)
                        && bits(o.m1350) == bits(c.out.m1350)
                        && o.alt_chars == c.out.alt_chars;
                    if eq {
                        same += 1;
                        e[2] += 1;
                    } else if first.is_none() {
                        first = Some(format!("frame {} seal {}: ours {o:?}, the port's {:?}", c.frame, c.me.id, c.out));
                    }
                    if o.alerts == c.out.alerts {
                        alerts_same += 1;
                        e[3] += c.out.alerts.len();
                    }
                    // negative control: every target 2% nearer -- the calls that collided move
                    let mut t2 = c.targets.clone();
                    for t in &mut t2 {
                        if let Some(s) = &mut t.seal {
                            s.pos = [
                                (s.pos[0] - c.me.pos[0]) * 0.98 + c.me.pos[0],
                                s.pos[1],
                                (s.pos[2] - c.me.pos[2]) * 0.98 + c.me.pos[2],
                            ];
                        }
                    }
                    if let Ok(n) = players::collide_players(&c.me, &t2, meet)
                        && (n.f44.map(f32::to_bits) != c.out.f44.map(f32::to_bits))
                    {
                        neg_differ += 1;
                    }
                }
            }
        }
        let moved: usize = calls.iter().filter(|c| c.out.moved).count();
        println!(
            "{dir}: {} calls ({moved} moved), agree {same}, alerts agree {alerts_same}, refused {refused}; per SEAL [calls, moved, agree, alerts]: {per:?}; negative control (targets 2% nearer) differs on {neg_differ}; first {first:?}",
            calls.len()
        );
        assert!(!calls.is_empty(), "{dir}: no [ai] C lines (a record before socom-port lane S9?)");
        assert_eq!(same + refused, calls.len(), "{dir}: {first:?}");
        assert_eq!(alerts_same + refused, calls.len(), "{dir}: the alerts");
    }
}
