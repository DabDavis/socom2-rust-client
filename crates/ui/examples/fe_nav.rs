//! The front end driven on its own -- no port record: dlgMenu loaded, then frames of a fixed time
//! (1/60 s unless FE_DT) with a scripted pad, the screens it reaches and the mission it sets.
//! Usage: fe_nav [SCRIPT]  -- SCRIPT: words `wait SECONDS`, `tap BUTTON` (cross, circle, triangle,
//! square, up, down, left, right, start), default the port's fe.pad after the title:
//! New Game, the rank, the controller preset, the memory card's prompts, the briefing.
use ui::fe::{pad, Frontend, Pad};

fn button(n: &str) -> Option<usize> {
    Some(match n {
        "cross" => pad::CROSS,
        "circle" => pad::CIRCLE,
        "triangle" => pad::TRIANGLE,
        "square" => pad::SQUARE,
        "up" => pad::UP,
        "down" => pad::DOWN,
        "left" => pad::LEFT,
        "right" => pad::RIGHT,
        "start" => pad::START,
        _ => return None,
    })
}

fn main() {
    let script = std::env::args().nth(1).unwrap_or(
        "wait 3 tap down wait 1 tap down wait 1 tap up wait 1 tap up wait 2 tap cross wait 5 tap down wait 1 \
         tap up wait 1 tap cross wait 4 tap cross wait 4 tap cross wait 4 tap cross wait 4 tap cross wait 6"
            .to_string(),
    );
    let dt: f32 = std::env::var("FE_DT").ok().and_then(|s| s.parse().ok()).unwrap_or(1.0 / 60.0);
    let mut fe = Frontend::from_disc(&|| oracle::disc().map(gamez::files::Files::new)).expect("the front end's data");
    fe.load(b"dlgMenu.rdr");
    fe.render();
    let mut held: Option<(usize, u32)> = None;
    let mut w = script.split_whitespace();
    let mut prev: Pad = [0; 16];
    let mut wait = 0.0f32;
    let mut t = 0.0f32;
    let mut taps: Vec<usize> = vec![];
    'run: loop {
        while wait <= 0.0 {
            match w.next() {
                Some("wait") => wait = w.next().and_then(|s| s.parse().ok()).unwrap_or(1.0),
                Some("tap") => {
                    if let Some(b) = w.next().and_then(button) {
                        taps.push(b);
                    }
                }
                Some(x) => {
                    eprintln!("the script's {x:?}?");
                    break 'run;
                }
                None => break 'run,
            }
            if !taps.is_empty() {
                break;
            }
        }
        // a tap: down for 12 frames (200 ms), as fe.pad's
        if held.is_none() {
            if let Some(b) = taps.pop() {
                held = Some((b, 12));
            }
        }
        let mut now: Pad = [0; 16];
        if let Some((b, n)) = held {
            now[b] = 1;
            held = if n > 1 { Some((b, n - 1)) } else { None };
        }
        // CPad's states: falling on the press, down while held, rising on the release
        let mut st: Pad = [0; 16];
        for i in 0..16 {
            st[i] = match (prev[i] != 0, now[i] != 0) {
                (false, true) => 1,
                (true, true) => 2,
                (true, false) => 3,
                _ => 0,
            };
        }
        prev = now;
        let n = fe.screens.len();
        let out = fe.tick(dt, &st);
        for s in &fe.screens[n..] {
            println!("{t:7.2} s: screen {}", String::from_utf8_lossy(&s.1));
        }
        if let ui::fe::Outcome::Deploy { mission, loadout } = &out {
            println!("{t:7.2} s: DEPLOY {:?}", mission.as_deref().map(String::from_utf8_lossy));
            for l in loadout {
                let w: Vec<_> = l.weapons.iter().map(|w| String::from_utf8_lossy(&w.1).into_owned()).collect();
                println!("  UiCharType{} ({}{}): {w:?}", l.index + 1, String::from_utf8_lossy(&l.base), if l.selected { ", selected" } else { "" });
            }
            break;
        }
        if let Some(r) = &fe.z.refused {
            println!("{t:7.2} s: refused: {r}");
            break;
        }
        t += dt;
        if held.is_none() && taps.is_empty() {
            wait -= dt;
        }
    }
    // FE_LOADOUT=1: the custom types' weapons and the equipment's valves where the run stopped
    if std::env::var("FE_LOADOUT").is_ok() {
        for (i, c) in fe.s.loadouts.custom.iter().enumerate() {
            if let Some(w) = c {
                let w: Vec<_> = w.iter().map(|x| format!("{}:{}", x.id, fe.s.weapons.get(x.id).map_or(String::new(), |w| String::from_utf8_lossy(&w.name).into_owned()))).collect();
                println!("  UiCharType{}: {w:?}", i + 1);
            }
        }
        for n in ["UiCharSet", "UiWeapon", "primsel", "secsel", "equip1sel", "equip2sel", "equip3sel", "UiCharLocked"] {
            if let Some(v) = fe.z.valve_by_name(n.as_bytes()) {
                print!(" {n}={}", fe.z.valves[v].value);
            }
        }
        println!();
    }
    // FE_VALVES=a,b,...: those valves' values where the run stopped (lane S23: the launchers' Enable_LAW,
    // Enable_RPG -- whether the equipment's picks may offer them)
    if let Ok(names) = std::env::var("FE_VALVES") {
        for n in names.split(',') {
            match fe.z.valve_by_name(n.as_bytes()) {
                Some(v) => print!(" {n}={}", fe.z.valves[v].value),
                None => print!(" {n}=(none)"),
            }
        }
        println!();
    }
    let m = &fe.s.menu;
    let focus = m.buttons.get(m.active_button).and_then(|&o| m.objs[o].obj.as_ref()).map(|o| String::from_utf8_lossy(&o.name).into_owned());
    println!(
        "at {t:.2} s: {:?}, the focus {focus:?}, the mission {:?}",
        String::from_utf8_lossy(&fe.s.reader),
        fe.s.mission.as_deref().map(String::from_utf8_lossy)
    );
}
