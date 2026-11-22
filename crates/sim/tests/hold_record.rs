//! Lane S19: the AI anim's hold ([`sim::hold`]) -- the sound word through func_00571010, func_00571150 and
//! func_005712F0, the clock ours -- held to socom-port lane S19's `O`/`N` lines, lane S17's `J` lines and the
//! `t` lines' word. SOCOM_HOLD_RECS (default ~/.cache/socom-ai/s19-meet{C,D}), SOCOM_AI_IDS. Negative controls:
//! the hold without its time test, without its top-blend test, func_0056C550 keeping the word.
mod common;
use sim::{hold, target};

#[test]
fn ai_hold() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_HOLD_RECS")
        .unwrap_or_else(|_| ["s19-meetC", "s19-meetD"].map(|r| format!("{home}/.cache/socom-ai/{r}")).join(":"));
    common::require_records("ai_hold", &recs);
    let ids: Vec<u32> = std::env::var("SOCOM_AI_IDS")
        .unwrap_or_else(|_| "3,4,5,6,7,8,9,23".into())
        .split(',')
        .filter_map(|x| x.parse().ok())
        .collect();
    let Some(mut disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
    let k = hold::Consts::new(&ovl.zsealetc).expect("the hold's constants");
    let mut failed = Vec::new();
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else { continue };
        let log = String::from_utf8_lossy(&log);
        let clock = target::Clock::from_log(&log);
        for &id in &ids {
            let r = hold::run(&log, id, &k, &clock, hold::Neg::default());
            let n1 = hold::run(&log, id, &k, &clock, hold::Neg { no_time: true, ..Default::default() });
            let n2 = hold::run(&log, id, &k, &clock, hold::Neg { keep_word: true, ..Default::default() });
            let n3 = hold::run(&log, id, &k, &clock, hold::Neg { no_top: true, ..Default::default() });
            println!("{dir} seal {id} negative control (the top blend not tested): O {}/{} held {}", n3.o_same, n3.o_lines, n3.held);
            println!(
                "{dir} seal {id}: O {}/{} (func_0056C550's {}, held {} on {:?}) clock {} | N {}/{} | J {}/{} | t {}/{} | first {:?} || negative controls: no time test O {}/{} t {}/{}; the word kept O {}/{} t {}/{}",
                r.o_same, r.o_lines, r.o_ramp, r.held, r.held_frames.iter().take(8).collect::<Vec<_>>(), r.ck_same, r.n_same, r.n_lines,
                r.j_same, r.j_lines, r.t_same, r.t_lines, r.first_diff, n1.o_same, n1.o_lines, n1.t_same, n1.t_lines, n2.o_same,
                n2.o_lines, n2.t_same, n2.t_lines
            );
            if r.o_same != r.o_lines || r.n_same != r.n_lines || r.j_same != r.j_lines || r.t_same != r.t_lines || r.ck_same != r.o_lines {
                failed.push(format!("{dir} seal {id}"));
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
