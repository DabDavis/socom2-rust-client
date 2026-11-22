//! Lane S13: the follow's sight test (func_005FD150 and its wedge), the alert record's tick
//! (func_00556370) and the way past another SEAL (func_00557190) -- [`sim::tick`] -- held to the port's
//! `[ai] <id> M` / `L` / `Y` lines (socom-port lane S13: `RUN_TIMEOUT=1800 PLAT_FPE_TRAP=1 PLAT_AI_TRACE=1
//! PLAT_RAND_TRACE=1 PLAT_DI_TRACE=1 PLAT_PT_TRACE=1 SIM=2 tools/sim_record.sh OUT test/sim_ai_meet5.pad`).
//! SOCOM_TICK_RECS (default ~/.cache/socom-ai/s17-meet{C,D}: lane S17's (lane S15's lines and more), with the `[ai] Q` lines -- the pushes'
//! answers ours -- and decomp e42ca05c's tracers). Records missing fail unless SIM_ALLOW_SKIP=1.
use sim::{ai, alert, tick};

fn bits(a: &alert::Alert) -> (u32, u32, u8, i32, u32, u8, u32, u32, u8) {
    (
        a.time.to_bits(),
        a.amount.to_bits(),
        a.level,
        a.c,
        a.m10.to_bits(),
        a.mode,
        a.loc,
        a.who,
        a.avoid,
    )
}

#[test]
fn tick_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_TICK_RECS")
        .unwrap_or_else(|_| ["s17-meetC", "s17-meetD"].map(|r| format!("{home}/.cache/socom-ai/{r}")).join(":"));
    let Some(mut disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
    let tk = tick::TickConsts::new(&ovl.zsealetc).expect("the tick's tunings");
    let ak = alert::Consts::new(&ovl.zsealetc).expect("the alert's constants");
    let sk = tick::SightConsts::default();
    println!("tunings {tk:?} sight {sk:?}");
    let mut failed = Vec::new();
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            assert!(std::env::var("SIM_ALLOW_SKIP").is_ok(), "{dir}: no run.log (SIM_ALLOW_SKIP=1 to skip)");
            println!("SKIP: {dir}");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        let rec = ai::parse(&log);
        // the sight test
        let (mut m_n, mut m_same, mut m_neg, mut m_wedge) = (0, 0, 0, 0);
        let mut m_diff: Option<String> = None;
        let wide = tick::SightConsts {
            spread: sk.spread * 1.25,
            ..sk
        };
        // the way past
        let (mut y_n, mut y_same, mut y_neg_swap, mut y_neg_ai) = (0, 0, 0, 0);
        let mut y_diff: Option<String> = None;
        // the tick
        let (mut l_n, mut l_same, mut l_neg, mut l_acted) = (0, 0, 0, 0);
        let mut l_refused: std::collections::BTreeMap<&str, usize> = Default::default();
        let mut l_diff: Option<String> = None;
        let mut by_level: std::collections::BTreeMap<u8, [usize; 2]> = Default::default();
        let swapped = tick::TickConsts {
            lo: tk.hi,
            hi: tk.lo,
            ..tk
        };
        let hasty = tick::TickConsts { wait1: 0.0, ..tk };
        let mut l_neg_r = 0;
        let pushes_ours = std::cell::Cell::new(0usize);
        let pushes_differ = std::cell::Cell::new(0usize);
        let has_q = rec.frames.iter().any(|f| f.seals.values().any(|sf| !sf.qs.is_empty()));
        for f in &rec.frames {
            for (id, sf) in &f.seals {
                for m in &sf.sights {
                    m_n += 1;
                    let r = tick::sight(&sk, m);
                    if r == m.r {
                        m_same += 1;
                    } else {
                        m_diff.get_or_insert(format!("f{} seal {id}: ours {r} {m:?}", f.n));
                    }
                    if m.st4 == Some(false) && !(m.dist > 125.0 && m.b) && m.has_point {
                        m_wedge += 1;
                    }
                    let mut back = m.clone();
                    back.dir = back.dir.map(|x| -x);
                    if tick::sight(&wide, m) != m.r || tick::sight(&sk, &back) != m.r {
                        m_neg += 1;
                    }
                }
                let ways: Vec<tick::Way> = sf.ways.iter().map(tick::way_past).collect();
                for (y, w) in sf.ways.iter().zip(&ways) {
                    y_n += 1;
                    let thg_ok = w.thg0.is_none_or(|t| t.to_bits() == y.thg0.to_bits());
                    let fv_ok = w.fudge.is_none_or(|v| v.map(f32::to_bits) == y.fudge.map(f32::to_bits));
                    // lane S15's negative controls: the two SEALs' roles swapped (places and velocities), and the
                    // player met taken as an AI
                    let swapped = tick::WayLine {
                        mv: y.ov,
                        ov: y.mv,
                        mp: y.op,
                        op: y.mp,
                        ..y.clone()
                    };
                    let s = tick::way_past(&swapped);
                    if s.r != y.r || s.thg0.is_some_and(|t| t.to_bits() != y.thg0.to_bits()) || s.fudge.is_some_and(|v| v.map(f32::to_bits) != y.fudge.map(f32::to_bits)) {
                        y_neg_swap += 1;
                    }
                    if y.player {
                        let a = tick::way_past(&tick::WayLine { player: false, ai: true, ..y.clone() });
                        if a != *w {
                            y_neg_ai += 1;
                        }
                    }
                    if w.r == y.r && thg_ok && fv_ok {
                        y_same += 1;
                    } else {
                        y_diff.get_or_insert(format!("f{} seal {id}: ours {w:?} {y:?}", f.n));
                    }
                }
                let mut wi = 0;
                for l in &sf.ticks {
                    l_n += 1;
                    let way = ways.get(wi).map(|w| w.r);
                    // lane S15: the pushes' answers ours (CanPushAiState over the stack before the tick, its other
                    // inputs the frame's Q line for that kind) where the record has Q lines
                    let qs = &sf.qs;
                    let can = |kind: i32| -> Result<bool, &'static str> {
                        let q = qs.iter().find(|q| q.state == kind).ok_or("no Q line for the push")?;
                        if q.stack != l.stack {
                            return Err("the Q line's stack is not the L line's");
                        }
                        let mut st = sim::stack::Stack { kinds: l.stack.clone(), ..Default::default() };
                        st.update(q.group == Some(true));
                        let top = st.top();
                        let ours = sim::stack::can_push(kind, q.flags, &st, &q.i, || {
                            sim::stack::own_can_push(top, kind, q.i.script)
                        })?;
                        pushes_ours.set(pushes_ours.get() + 1);
                        if ours != q.r {
                            pushes_differ.set(pushes_differ.get() + 1);
                        }
                        Ok(ours)
                    };
                    let res = if !has_q {
                        tick::alert_tick(&tk, l, f.dt, way, &ak)
                    } else {
                        tick::alert_tick_with(&tk, l, f.dt, way, &ak, Some(&can))
                    };
                    match res {
                        Ok(o) => {
                            if o.way {
                                wi += 1;
                            }
                            if o.r {
                                l_acted += 1;
                            }
                            let e = by_level.entry(l.before.level).or_default();
                            e[0] += 1;
                            if o.r == l.r && bits(&o.after) == bits(&l.after) {
                                l_same += 1;
                                e[1] += 1;
                            } else {
                                l_diff.get_or_insert(format!(
                                    "f{} seal {id}: ours r {} {:?}, the port's r {} {:?} (before {:?})",
                                    f.n, o.r, o.after, l.r, l.after, l.before
                                ));
                            }
                            if let Ok(n) = tick::alert_tick(&hasty, l, f.dt, way, &ak)
                                && (n.r != l.r || n.collide != o.collide)
                            {
                                l_neg_r += 1;
                            }
                            if let Ok(n) = tick::alert_tick(&swapped, l, f.dt, way, &ak)
                                && bits(&n.after) != bits(&l.after)
                            {
                                l_neg += 1;
                            }
                        }
                        Err(e) => *l_refused.entry(e).or_default() += 1,
                    }
                }
            }
        }
        let (l_pushes_ours, l_pushes_differ) = (pushes_ours.get(), pushes_differ.get());
        println!(
            "{dir}: sight {m_same}/{m_n} (the wedge asked {m_wedge}; negative controls -- spread x1.25 or the view turned about -- differ on {m_neg}) first {m_diff:?}"
        );
        println!(
            "{dir}: way past {y_same}/{y_n} (negative controls: the roles swapped differ on {y_neg_swap}, the player taken as an AI on {y_neg_ai}) first {y_diff:?}"
        );
        println!(
            "{dir}: alert tick {l_same}/{l_n} (acted {l_acted}; the pushes' answers ours {l_pushes_ours}, against the Q line's differ {l_pushes_differ}) per level [ticks, agree] {by_level:?} refused {l_refused:?}; negative controls: the limit's ends swapped differs on {l_neg}, level 1's wait 0 acts otherwise on {l_neg_r}; first {l_diff:?}"
        );
        if m_same != m_n {
            failed.push(format!("{dir}: the sight test {m_same}/{m_n}"));
        }
        if y_same != y_n {
            failed.push(format!("{dir}: the way past {y_same}/{y_n}"));
        }
        if y_n > 0 && y_neg_swap == 0 {
            failed.push(format!("{dir}: the way past's negative control (roles swapped) rejected nothing"));
        }
        let refused: usize = l_refused.values().sum();
        if l_pushes_differ > 0 {
            failed.push(format!("{dir}: the pushes' answers differ on {l_pushes_differ}"));
        }
        if l_same + refused != l_n {
            failed.push(format!("{dir}: the alert tick {l_same}/{l_n}"));
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
