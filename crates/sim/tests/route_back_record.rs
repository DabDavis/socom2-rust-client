//! Lane aibody26: FollowRouteBack (seal_ai.cpp's inline in func_00556370, the alert tick's follow step 3:
//! CAiPath::PopPoint -- m_mapLocValid when there is none -- then func_0056C080 from it) held to the port's `[ai]`
//! `p` / `L` / `g` lines: a follower's L line whose tick (ours, [`sim::tick::alert_tick_with`] on the line's inputs)
//! takes step 3; its `p` line (before) gives the path and leg, its `g` line (after the move) what the step left.
//! With points left after the pop the leg is set from the popped cell's centre to the new back's (the move keeps
//! m_leg_from / m_leg_to); with the path's LAST point popped func_0056C080 takes its first arm -- m_strafe and m_60c
//! zeroed, m_leg_cell the cell, ClearLook(AIL_DEPLOY) -- and the leg's from / to stay the p line's (followai.rs's
//! end-of-path case; bravo2's refusal at clock 8.82 on the s37 film-freeze bench). Records: SOCOM_RB_RECS (default
//! cb-shoot-3 -- the films' freeze -- s36-refuseD and s37-meet): 8 steps, all with points left (8/8); NO record has
//! the empty arm (cb-shoot-3's path-1 pops are PathFollowTick's RouteLegBack: its L lines take no step, RB_DEBUG=1),
//! so the first arm is the decomp's alone here. Its control (the empty arm read as the second: the leg to the popped
//! cell's own centre) parts where one is met.
use sim::{ai, aimap};

#[test]
fn route_back_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_RB_RECS").unwrap_or_else(|_| {
        [format!("{home}/.cache/socom-combat/cb-shoot-3"), format!("{home}/.cache/socom-ai/s36-refuseD"), format!("{home}/.cache/socom-ai/s37-meet")].join(":")
    });
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let maps = aimap::AiMaps::load(&mut files, "m51", &ovl.zsealetc).expect("aimaps.mps");
    let tk = sim::tick::TickConsts::new(&ovl.zsealetc).expect("the tick's tunings");
    let ak = sim::alert::Consts::new(&ovl.zsealetc).expect("the alert's constants");
    let (mut steps, mut more, mut more_same, mut last, mut last_same, mut neg_parted) = (0, 0, 0, 0, 0, 0);
    let mut diff: Option<String> = None;
    for dir in recs.split(':') {
        if !gamez::runlog::exists(format!("{dir}/run.log")) {
            assert!(std::env::var("SIM_ALLOW_SKIP").is_ok(), "{dir}: no run.log (SIM_ALLOW_SKIP=1 to skip)");
            println!("SKIP: {dir}");
            continue;
        }
        let log = gamez::runlog::read(format!("{dir}/run.log")).expect("the run log");
        let rec = ai::parse(&String::from_utf8_lossy(&log));
        drop(log);
        for f in &rec.frames {
            for (id, sf) in &f.seals {
                let (Some(p), Some(g), Some(l)) = (sf.p.as_ref(), sf.g.as_ref(), sf.ticks.first()) else { continue };
                if l.follow_mode != 3 {
                    continue;
                }
                let way = sf.ways.first().map(|y| sim::tick::way_past(y).r);
                let qs = &sf.qs;
                let before = l.stack.clone();
                let can = move |kind: i32| sim::stack::push_answer(kind, &before, qs);
                let can_ref: Option<&dyn Fn(i32) -> Result<bool, &'static str>> = if qs.is_empty() { None } else { Some(&can) };
                let r = sim::tick::alert_tick_with(&tk, l, f.dt, way, &ak, can_ref);
                if std::env::var_os("RB_DEBUG").is_some() && p.path_len == 1 && g.path_len == 0 {
                    println!("debug {dir} f{} seal {id}: {:?}", f.n, r.as_ref().map(|o| o.follow_step));
                }
                let Ok(o) = r else { continue };
                if o.follow_step != Some(3) || p.path_len == 0 {
                    continue;
                }
                steps += 1;
                let flat = |c: [f32; 3]| [c[0], 0.0, c[2]];
                let to = aimap::Loc::from_word(p.path_tail[0].0);
                let ours = if p.path_len >= 2 {
                    more += 1;
                    let back = aimap::Loc::from_word(p.path_tail[1].0);
                    (maps.cell_center(to).map(flat), maps.cell_center(back).map(flat))
                } else {
                    last += 1;
                    // func_0056C080's first arm: the leg's ends as they were
                    (Some(p.leg_from), Some(p.leg_to))
                };
                let same = g.path_len + 1 == p.path_len
                    && ours.0.map(|v| v.map(f32::to_bits)) == Some(g.leg_from.map(f32::to_bits))
                    && ours.1.map(|v| v.map(f32::to_bits)) == Some(g.leg_to.map(f32::to_bits));
                if same {
                    if p.path_len >= 2 {
                        more_same += 1;
                    } else {
                        last_same += 1;
                    }
                } else {
                    diff.get_or_insert(format!("{dir} f{} seal {id}: path {} -> {}, ours {ours:?}, g {:?} {:?}, p {:?} {:?}", f.n, p.path_len, g.path_len, g.leg_from, g.leg_to, p.leg_from, p.leg_to));
                }
                if p.path_len == 1 {
                    // the control: the empty arm read as the second, the leg to the popped cell's centre from it
                    let c = maps.cell_center(to).map(flat);
                    if c.map(|v| v.map(f32::to_bits)) != Some(g.leg_to.map(f32::to_bits)) || c.map(|v| v.map(f32::to_bits)) != Some(g.leg_from.map(f32::to_bits)) {
                        neg_parted += 1;
                    }
                    println!("{dir} f{} seal {id}: the path's last point popped (look mode {} -> {}, m_60c / strafe after the move {} {})", f.n, p.look_mode, g.look_mode, g.leg_dot, g.strafe);
                }
            }
        }
    }
    println!("FollowRouteBack steps {steps}: points left {more_same}/{more}, the last point {last_same}/{last}; control (the empty arm as the second) parts {neg_parted}/{last}; first difference {diff:?}");
    assert!(steps > 0, "no FollowRouteBack in the records");
    assert_eq!(more_same, more, "{diff:?}");
    assert_eq!(last_same, last, "{diff:?}");
    assert!(last == 0 || neg_parted == last, "the control agrees");
}
