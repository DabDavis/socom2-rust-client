//! Lane hud3: the HUD's on/off around the mission cameras and the pause menu -- `client::hud::Hud::on` /
//! `off` / `owner_died` (CHUD::On, CHUD::Off, CHUD::Tick's `data_00408F08 && !owner->m_socom2_e1_4` arm)
//! applied as a port record's `[hd] N` (each CHUD::On / Off, its caller) and `[hd] T` (after each
//! CHUD::Tick: data_00408F08 before and after) lines say they ran, held to the queues the record drew:
//! each `[hd] Q` (C2DMessage_Q::Draw, before its IsOn test) of m_messages (theMission+0x1c0) and
//! m_messages3 (+0xb80) is on exactly when leaves of that queue follow it. Negative control: CHUD::Off's
//! calls left out (hd4 never runs the owner-died arm: no death). `HUD_REC` the record (default ~/.cache/socom-hud/hd4).

#[derive(Default)]
struct Out {
    draws: usize,
    differ: usize,
    ons: usize,
    offs: usize,
    died: usize,
    first: Vec<String>,
}

fn run(log: &str, died_arm: bool, offs: bool) -> Out {
    let mut o = Out::default();
    // the modelled flags: m_messages, m_messages3 (CHUD::Init leaves both on)
    let mut q = [true, true];
    let mut alive = false;
    let mut frame = 0u32;
    // the open Draw: (queue index, our flag, leaves seen)
    let mut open: Option<(usize, bool, bool)> = None;
    let mut close = |open: &mut Option<(usize, bool, bool)>, o: &mut Out, frame: u32| {
        if let Some((i, ours, drawn)) = open.take() {
            o.draws += 1;
            if ours != drawn {
                o.differ += 1;
                if o.first.len() < 4 {
                    o.first.push(format!("frame {frame}: queue {i} ours {ours} record {drawn}"));
                }
            }
        }
    };
    for l in log.lines() {
        let Some(r) = l.strip_prefix("[hd] ") else { continue };
        let t: Vec<&str> = r.split_ascii_whitespace().collect();
        match t.first().copied() {
            Some("o") if t.get(1) == Some(&"m") => {
                if let Some(op) = open.as_mut() {
                    op.2 = true;
                }
            }
            Some("o") => {}
            Some("Q") => {
                close(&mut open, &mut o, frame);
                open = match t.get(1).copied() {
                    Some("1c0") => Some((0, q[0], false)),
                    Some("b80") => Some((1, q[1], false)),
                    _ => None,
                };
            }
            Some(k) => {
                close(&mut open, &mut o, frame);
                match k {
                    "F" => frame = t[1].parse().unwrap_or(0),
                    "N" if t[2] == "1" => {
                        o.ons += 1;
                        q[0] = true;
                        if alive {
                            q[1] = true;
                        }
                    }
                    "N" => {
                        o.offs += 1;
                        if offs {
                            q = [false, false];
                        }
                    }
                    "T" => {
                        let (b, a) = (t[2] == "1", t[3] == "1");
                        if died_arm && b && !a {
                            o.died += 1;
                            q = [false, false];
                        }
                        alive = a;
                    }
                    _ => {}
                }
            }
            None => {}
        }
    }
    close(&mut open, &mut o, frame);
    o
}

#[test]
fn hud_onoff() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = std::env::var("HUD_REC").unwrap_or(format!("{home}/.cache/socom-hud/hd4"));
    let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
        assert_eq!(
            std::env::var("SIM_ALLOW_SKIP").as_deref(),
            Ok("1"),
            "hud_onoff: no {dir}/run.log (SIM_ALLOW_SKIP=1 to skip)"
        );
        println!("SKIP: no {dir}/run.log");
        return;
    };
    let log = String::from_utf8_lossy(&log);
    let r = run(&log, true, true);
    println!(
        "{dir}: {} queue draws, {} differ ({} On, {} Off, {} owner-died arms); {:#?}",
        r.draws, r.differ, r.ons, r.offs, r.died, r.first
    );
    let n = run(&log, true, false);
    println!("negative control (CHUD::Off's calls left out): {} differ", n.differ);
    assert!(r.draws > 0 && r.offs > 0);
    assert_eq!(r.differ, 0);
    assert!(n.differ > 0);
}
