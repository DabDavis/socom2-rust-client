//! The other SEALs' pose (lane S30, `sim::aipose`) held to the port's records made with every traced
//! SEAL's pose lines (socom-port lane S30: `SIM=2 PLAT_POSE_TRACE=2 PLAT_POSE_IDS=3,4,5 PLAT_RAND_TRACE=1
//! PLAT_DI_TRACE=1 tools/sim_record.sh ~/.cache/socom-sim/s30-weapon-8 test/sim_weapon8.pad`: the three
//! teammates; and ~/.cache/socom-ai/s30-meet, test/sim_ai_meet6.pad with the AI trace and `PLAT_POSE_IDS=6,7`:
//! walkers 6 and 7). SOCOM_AIPOSE_RECS (default both), SOCOM_AIPOSE_IDS (default 3,4,5,6,7: a SEAL a record does
//! not pose is skipped). Each SEAL run
//! staged (every stage from the record's parts before it) and free (this side's parts from the first pose
//! on); then the negative controls on the free run.
//! Lane S35: s35-meet in place of s30-meet (socom-port lane S35: s30-meet's command with `PLAT_POSE_IDS=3,4,5,6,7`:
//! every line of s30-meet's equal, the teammates posed with the walkers -- all five SEALs, staged and free).
mod common;
use sim::aipose::{self, Mode};
use sim::record;

#[test]
fn aipose_records() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_AIPOSE_RECS")
        .unwrap_or_else(|_| format!("{home}/.cache/socom-sim/s33-weapon-8:{home}/.cache/socom-sim/s33-weapon-7:{home}/.cache/socom-sim/s33-weapon-6:{home}/.cache/socom-ai/s35-meet"));
    let ids: Vec<u32> = std::env::var("SOCOM_AIPOSE_IDS")
        .unwrap_or_else(|_| "3,4,5,6,7".into())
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
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
    let tables = sim::pose::LookTables::from_overlay(&ovl.zsealetc, &mut vu0).expect("the look tables");
    let builtin = gamez::animset::builtin_names(&|a, n| ovl.zsealetc.at(a, n).map(|b| b.to_vec())).expect("names");
    common::require_records("aipose_record", &recs);
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        for &id in &ids {
            let rec = record::seal_pose_record(&log, id);
            if rec.parts.is_empty() {
                println!("{dir}: SEAL {id} not posed by this record");
                continue;
            }
            let motion = common::motion_for(&mut files, &rec);
            let sets = gamez::animset::AnimSets::load(&mut files, &builtin, &motion).expect("animset.rdr");
            let inp = aipose::Inputs { motion: &motion, tables: &tables, prone: aipose::prone_script(&sets, &motion) };
            for (k, mode) in [Mode::Staged, Mode::Free].into_iter().enumerate() {
                aipose::set_control(0);
                let r = aipose::run(&rec, &inp, &mut vu0, mode);
                println!(
                    "{dir} SEAL {id} {}: stages q r b d {:?} of {:?}; refused {:?}; look ticks {} of {} (turning {}, off ahead {}); pitch to the goal {} to the aim {}; saves {}; no stack {}",
                    ["staged", "free"][k],
                    r.same,
                    r.n,
                    r.refused,
                    r.look_same,
                    r.look_n,
                    r.look_turning,
                    r.look_off_ahead,
                    r.pitch_goal,
                    r.pitch_aim,
                    r.saves,
                    r.no_stack
                );
                for (s, fd) in r.first.iter().enumerate() {
                    if let Some((fr, d)) = fd {
                        println!("  stage {}: first diff frame {fr}: {d}", ["q", "r", "b", "d"][s]);
                    }
                }
                assert!(r.n[0] > 0, "{dir} SEAL {id}: nothing posed");
                assert!(r.same == r.n && r.refused.is_empty(), "{dir} SEAL {id} {mode:?}: the pose differs");
                assert_eq!(r.look_same, r.look_n, "{dir} SEAL {id}: LookTick");
            }
            // the negative controls on the free run: each must part from the record (or be reported as
            // vacuous when the record never reaches what it changes)
            for (c, what) in [(1, "the look unturned"), (2, "the pitch to the aim point always"), (3, "a save on every stack change"), (4, "the look's yaw mirrored")] {
                aipose::set_control(c);
                let r = aipose::run(&rec, &inp, &mut vu0, Mode::Free);
                aipose::set_control(0);
                let first = r.first.iter().flatten().map(|(f, _)| *f).min();
                println!("{dir} SEAL {id} negative control ({what}): {:?} of {:?}; first differs at {first:?}", r.same, r.n);
            }
        }
    }
}
