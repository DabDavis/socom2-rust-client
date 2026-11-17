//! Lane S7: the AI's PathFollowTick whole ([`sim::ai::path_follow_tick`]: the point's gates, the line
//! walk, the leg walk, RouteLegBack over the AI map's centres) driving each AI SEAL's body, held to
//! the port's records with `[ai] o` lines (socom-port lane S7's: `PLAT_AI_TRACE=1 PLAT_RAND_TRACE=1
//! PLAT_DI_TRACE=1 SIM=2 tools/sim_record.sh`). SOCOM_AI_RECS (default ~/.cache/socom-ai/s7-walk{C,D}),
//! SOCOM_AI_IDS (default 6,8,23,3,4,5).
use sim::{ai, aimap};

#[test]
fn ai_brain_drive() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_AI_RECS")
        .unwrap_or_else(|_| ["s7-walkC", "s7-walkD"].map(|r| format!("{home}/.cache/socom-ai/{r}")).join(":"));
    let ids: Vec<u32> = std::env::var("SOCOM_AI_IDS")
        .unwrap_or_else(|_| "6,8,23,3,4,5".into())
        .split(',')
        .filter_map(|x| x.parse().ok())
        .collect();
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
    let rate = sim::body::turn_max_rate(&mut files).expect("dynamics.rdr");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let maps = aimap::AiMaps::load(&mut files, "m51", &ovl.zsealetc).expect("aimaps.mps");
    let brain = ai::Brain {
        maps: &maps,
        ladder_anims: ai::Brain::ladder_anims(&ovl.ftscore).expect("the climb's anims"),
        repel: std::env::var("AI_REPEL")
            .map_or(true, |v| v != "0")
            .then(|| ai::Brain::repel(&ovl.zsealetc).expect("the repel")),
        alert: std::env::var("AI_ALERT")
            .map_or(true, |v| v != "0")
            .then(|| sim::alert::Consts::new(&ovl.zsealetc).expect("the alert's constants")),
        meet: std::env::var("AI_COLLIDE")
            .map_or(true, |v| v != "0")
            .then(|| sim::players::meet_consts(&ovl.zsealetc).expect("0x64FCC0").0),
        tick: std::env::var("AI_TICK").map_or(true, |v| v != "0").then(|| {
            (
                sim::tick::TickConsts::new(&ovl.zsealetc).expect("the tick's tunings"),
                sim::alert::Consts::new(&ovl.zsealetc).expect("the alert's constants"),
            )
        }),
    };
    let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
    let c = ai::Consts::new(&ovl.zsealetc).expect("the AI's tunings");
    let mut failed = Vec::new();
    for dir in recs.split(':') {
        let Ok(log) = std::fs::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir} (no run.log)");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        let rec = ai::parse(&log);
        println!("{dir}: {} frames, {} [ai] o lines", rec.frames.len(), rec.occ_lines);
        for &id in &ids {
            let srec = ai::seal_record(&log, id);
            let old = ai::drive(&rec, &srec, id, &c, rate, &mut vu0, true);
            let d = ai::drive_with(&rec, &srec, id, &c, rate, &mut vu0, true, Some(&brain));
            println!(
                "{dir} seal {id}: frames {} thr {} (stops taken {}) quat {} pos {} | goals ours {} (leg walk alone {}) record {} | pft {} legs {}/{} stops {} refused {:?} repelled {} teleport {}/{} | collide {}/{} (in {}, cut {}, refused {}) first {:?} | first thr {:?} quat {:?} pos {:?} leg {:?}",
                d.frames,
                d.thr_same,
                d.thr_stop_taken,
                d.quat_same,
                d.pos_same,
                d.goals_ours,
                old.goals_ours,
                d.goals_record,
                d.pft,
                d.pft_legs_same,
                d.pft_legs_same + d.pft_legs_differ,
                d.pft_stops,
                d.pft_refused,
                d.repelled,
                d.quat_set_ours,
                d.quat_set,
                d.coll_same,
                d.coll_calls,
                d.coll_in_same,
                d.coll_moved,
                d.coll_refused,
                d.coll_first_diff,
                d.thr_first_diff,
                d.quat_first_diff,
                d.pos_first_diff,
                d.pft_leg_first_diff
            );
            println!(
                "{dir} seal {id}: follow dispatches {} stops {} refused {:?}; the alert's creeps stopped {}; mode 6/2 entered (throttles zeroed) {}; mode-4 creeps done {}; planning stops {}; alert tick (mode 6) agree {} first {:?} refused {:?}",
                d.follow_disp, d.follow_stops, d.follow_refused, d.alert_creep_stops, d.mode_zeroed, d.creep_rest, d.planning_stops, d.alert_agree, d.alert_first_diff, d.alert_refused
            );
            // negative control: the first map's x origin 0.01 on -- the legs RouteLegBack sets move
            let mut m2 = maps.clone();
            m2.first.min[0] += 0.01;
            let b2 = ai::Brain {
                maps: &m2,
                ladder_anims: brain.ladder_anims,
                repel: brain.repel,
                meet: brain.meet,
                alert: brain.alert,
                tick: brain.tick,
            };
            let n = ai::drive_with(&rec, &srec, id, &c, rate, &mut vu0, true, Some(&b2));
            println!(
                "{dir} seal {id} negative control (the map's min.x + 0.01): legs {}/{} thr {}",
                n.pft_legs_same,
                n.pft_legs_same + n.pft_legs_differ,
                n.thr_same
            );
            // every SEAL reported before the test fails (lane S13)
            if d.pft_legs_differ != 0 {
                failed.push(format!("{dir} seal {id}: the legs set"));
            }
            if d.thr_same != d.frames {
                failed.push(format!("{dir} seal {id}: the throttles {}/{}", d.thr_same, d.frames));
            }
            if d.quat_same != d.frames {
                failed.push(format!("{dir} seal {id}: the quaternion {}/{}", d.quat_same, d.frames));
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
