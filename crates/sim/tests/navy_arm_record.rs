//! Lane aibody24: CSealCtrlAi::PreTick's Navy arm (seal_ai.cpp 7494) held to the records -- a Navy SEAL under PURSUE or
//! TARGET asks func_005FD3E0(the player) (`[ai] <id> M <e> <b> <dist> 2 ...`, its answer last) and, answered false,
//! runs its mode's CreepTick with `walk` false (`[ai] <id> k <walk> ...`, CSealCtrlAi::CreepTick's entry, the first
//! after the M line and before PreTick's return `g`). Checked per M line: `sim::tick::sight` on what it read is the
//! record's answer; false: the next creep's walk is 0 (mode 3 too: CreepTick, not PathFollowTick -- a `k` line is
//! there). True: the walk is the alert's (not fed: tallied). Control: the arm skipped (walk = !alert) -- every false
//! answer whose frame was not alerted would walk; counted as the false answers whose walk-1 control differs (those
//! with the alert's L line saying none: not parsed, so the control is the tally of true answers that walk).
//! SOCOM_NAVY_RECS (default s17-meet{C,D}, s36-hold{C,D}, s37-meet, cb-shoot-3), through gamez::runlog.
mod common;
use std::collections::BTreeMap;

#[test]
fn navy_arm_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_NAVY_RECS").unwrap_or_else(|_| {
        [
            format!("{home}/.cache/socom-ai/s17-meetC"),
            format!("{home}/.cache/socom-ai/s17-meetD"),
            format!("{home}/.cache/socom-ai/s36-holdC"),
            format!("{home}/.cache/socom-ai/s36-holdD"),
            format!("{home}/.cache/socom-ai/s37-meet"),
            format!("{home}/.cache/socom-combat/cb-shoot-3"),
        ]
        .join(":")
    });
    common::require_records("navy_arm_record", &recs);
    let sk = sim::tick::SightConsts::default();
    let (mut lines, mut held, mut falses, mut false_still, mut trues, mut true_walk, mut no_creep) = (0, 0, 0, 0, 0, 0, 0);
    let mut bad = vec![];
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let text = String::from_utf8_lossy(&log);
        // per SEAL: the last caller-2 answer waiting for its creep
        let mut wait: BTreeMap<u32, bool> = BTreeMap::new();
        let mut frame = 0usize;
        for l in text.lines() {
            if l.starts_with("[sim] F ") {
                frame += 1;
                continue;
            }
            let Some(r) = l.strip_prefix("[ai] ") else { continue };
            let t: Vec<&str> = r.split_whitespace().collect();
            let Some(id) = t.first().and_then(|x| x.parse::<u32>().ok()) else { continue };
            match t.get(1) {
                Some(&"M") if t.get(5) == Some(&"2") => {
                    let Some(m) = sim::tick::parse_m(&t[2..]) else { continue };
                    lines += 1;
                    let ours = sim::tick::sight(&sk, &m);
                    if ours == m.r {
                        held += 1;
                    } else {
                        bad.push(format!("{dir} frame {frame} SEAL {id}: func_005FD3E0 ours {ours}, the record's {}", m.r));
                    }
                    wait.insert(id, m.r);
                }
                Some(&"k") => {
                    if let Some(sees) = wait.remove(&id) {
                        let walk = t.get(2) == Some(&"1");
                        if sees {
                            trues += 1;
                            if walk {
                                true_walk += 1;
                            }
                        } else {
                            falses += 1;
                            if !walk {
                                false_still += 1;
                            } else {
                                bad.push(format!("{dir} frame {frame} SEAL {id}: func_005FD3E0 false, its creep walks"));
                            }
                        }
                    }
                }
                Some(&"g") => {
                    if let Some(sees) = wait.remove(&id)
                        && !sees
                    {
                        no_creep += 1;
                        bad.push(format!("{dir} frame {frame} SEAL {id}: func_005FD3E0 false, no creep before PreTick's return"));
                    }
                }
                _ => {}
            }
        }
    }
    println!(
        "navy_arm_record: {lines} func_005FD3E0 calls, {held} answered as ours; false {falses}: the creep's walk 0 in {false_still} (no creep {no_creep}); true {trues}: walking {true_walk} (the control, the arm skipped, walks every unalerted false answer)"
    );
    for b in bad.iter().take(20) {
        println!("  {b}");
    }
    assert!(bad.is_empty());
    assert!(falses > 0 && true_walk > 0);
}
