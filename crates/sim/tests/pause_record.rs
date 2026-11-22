//! Lane pplayer10: `sim::pause` (CZPauseTest) held to the sim records' menu state (the `[sim] I` line's
//! `ms`, the controller's menu state after the frame) over every frame from the first the menu is up.
//!
//! What the record cannot give: the pad's connection (`m_dc`, scePad2GetState) -- off line a pad whose
//! state is not 1 opens the menu with no button, and every pause the s8/s18-s35 records hold opened so
//! (the port's pad: no START in the frame) -- so an open the model did not make is FED (counted, the frame
//! said); its closes, the line steps and the choices are the model's. The I line's pad state is printed
//! after the HUD's tick, so a face button ClosePauseMenu set to KEY_UP reads 0 there: a button that was
//! down (1/2) the frame before and 0 now was released (KEY_RISING), the transition CInput makes from down.
//! The controller's input switch is the last `a` line's gate (none on paused frames). SOCOM_PAUSE_RECS
//! overrides the records (default the s8 and weapon ones that pause). PAUSE_NC=1 is the negative control
//! (the released buttons not reconstructed: the closes are not made and the menu state differs).

mod common;

#[test]
fn pause_records() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_PAUSE_RECS").unwrap_or_else(|_| {
        ["s8-move-1", "s8-stance-1", "s8-jump-1", "s8-slope-1", "s8-wall2-1", "s20-weapon-4", "s33-cam-1"].map(|r| format!("{home}/.cache/socom-sim/{r}")).join(":")
    });
    common::require_records("pause_record", &recs);
    let mut total = (0usize, 0usize, 0usize, 0usize);
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let rec = sim::record::parse(&String::from_utf8_lossy(&log));
        drop(log);
        let mut p = sim::pause::Pause::new(None);
        p.since = 2.0;
        let mut opts = sim::pause::Options { pitch_factor: 1.0, auto_aim: true, help: true, rumble: true };
        let mut input = true;
        let mut prev: Option<Vec<u8>> = None;
        let mut menu: Option<i32> = None;
        let (mut n, mut same, mut fed, mut closes) = (0usize, 0usize, 0usize, 0usize);
        let mut first: Option<String> = None;
        for f in &rec.frames {
            if let Some(g) = f.phases[0].as_ref().and_then(|a| a.gate.as_ref()) {
                input = g.input_enabled;
            }
            let Some(pad) = &f.pad else { continue };
            let Some(ms) = pad.menustate else { continue };
            let mut state = pad.state.clone();
            // PAUSE_NC=1: the released buttons not reconstructed (the control: no close is made)
            if let Some(pv) = prev.as_ref().filter(|_| std::env::var("PAUSE_NC").is_err()) {
                for b in [sim::pause::CROSS, sim::pause::SQUARE, sim::pause::TRIANGLE, sim::pause::CIRCLE] {
                    if state[b] == 0 && (pv[b] == 1 || pv[b] == 2) {
                        state[b] = 3;
                    }
                }
            }
            prev = Some(pad.state.clone());
            let Some(m) = menu.as_mut() else {
                if ms == sim::pause::MENU_PAUSE {
                    // the first open: fed (the record's pad connection)
                    menu = Some(ms);
                    p.open = true;
                    p.old_menu = 0;
                    fed += 1;
                }
                continue;
            };
            // the menu state the HUD's tick starts from: the model's (a film's 5 is not modelled: the
            // record's when it is not the pause's)
            if !p.open && *m != ms && ms != sim::pause::MENU_PAUSE {
                *m = ms;
            }
            let was = p.open;
            p.hud_tick(&mut state, input, m, None, &mut opts, f.dt).expect("a line chosen the model refuses");
            if was && !p.open {
                closes += 1;
            }
            if !p.open && ms == sim::pause::MENU_PAUSE && *m != ms {
                // an open the model did not make (no START): fed
                p.open = true;
                p.old_menu = *m;
                *m = ms;
                fed += 1;
            }
            n += 1;
            if *m == ms {
                same += 1;
            } else {
                first.get_or_insert(format!("frame {}: {} the record's {ms} (open {})", f.n, *m, p.open));
            }
        }
        println!("{dir}: {same} of {n} frames' menu state equal; {fed} opens fed, {closes} closes computed; first diff {first:?}");
        assert!(first.is_none(), "{dir}: the pause's menu state differs");
        total = (total.0 + n, total.1 + same, total.2 + fed, total.3 + closes);
    }
    println!("all: {} of {} frames, {} opens fed, {} closes computed", total.1, total.0, total.2, total.3);
    assert!(total.3 > 0, "no close computed");
}
