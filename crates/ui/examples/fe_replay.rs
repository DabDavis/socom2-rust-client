//! The front end's scripts replayed against the port's record (`PLAT_ZANIM_TRACE=4`, made by
//! socom-port's `ZANIM_TRACE=4 tools/fe_record.sh OUT`): from the frame the port loaded SCREEN
//! (default dlgMenu.rdr) on, each frame run with the port's own frame time and pad (`ui::fe`),
//! and compared with the port's frame field for field -- every command CmdTick ran (anim,
//! sequence, place, type, result) in order, the valves changed, the screens loaded.
//! Usage: fe_replay REC_DIR [SCREEN] [FRAMES]   (FE_VERBOSE=1: every frame's lines)
use std::collections::BTreeMap;
use ui::fe::Frontend;

use ui::fe::record::parse;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = &a[1];
    let screen = a.get(2).cloned().unwrap_or("dlgMenu.rdr".into());
    let limit: usize = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(usize::MAX);
    let verbose = std::env::var("FE_VERBOSE").is_ok();
    let log = String::from_utf8_lossy(&std::fs::read(format!("{dir}/run.log")).expect("run.log")).into_owned();
    let frames = parse(&log);
    let k = frames.iter().position(|f| f.screens.iter().any(|s| *s == screen)).expect("the screen's frame");
    let mut fe = Frontend::from_disc(&|| oracle::disc().map(gamez::files::Files::new)).expect("the front end's data");
    // the valves as they stood before the screen's frame
    let mut port_valves: BTreeMap<String, u16> = BTreeMap::new();
    for f in &frames[..k] {
        for (n, v) in &f.valves {
            port_valves.insert(n.clone(), *v);
        }
    }
    for (n, v) in &port_valves {
        let i = fe.z.valve_create(n.as_bytes(), 2);
        fe.z.valves[i].value = *v;
    }
    // the card's unwritten slot, as the port's run left it
    fe.s.card.changed_slot = frames
        .iter()
        .flat_map(|f| &f.valves)
        .find(|(n, v)| n == "mc_changed_slot" && *v != 0)
        .map(|(_, v)| *v as i32);
    fe.z.trace = Some(vec![]);
    fe.frame = k;
    let snap = |fe: &Frontend| -> BTreeMap<String, u16> {
        fe.z.valves.iter().map(|v| (String::from_utf8_lossy(&v.name).into_owned(), v.value)).collect()
    };
    let mut before = snap(&fe);
    let (mut same, mut cmds_same, mut cmds) = (0, 0, 0);
    let mut first_diff = None;
    // the run's first screen is CMenuState::Init's load: the same frame's Tick follows it
    let boot = frames[..k].iter().all(|f| f.screens.is_empty());
    if boot {
        // the port's first frame lists every valve made since its start (global_valves.rdr's too)
        before.clear();
        // start-up state the front end does not make, taken from the record: lodLevel (a tuner's
        // 100 over zVid's 1), NETCNF_REQUIRED (theNetwork's byte), NumMultiMissions
        // (missionlist.rdr's newest versions, CMultiMissionList::Read)
        for (n, v) in &frames[k].valves {
            if matches!(n.as_str(), "NETCNF_REQUIRED" | "NumMultiMissions") {
                let i = fe.z.valve_create(n.as_bytes(), 1);
                fe.z.valves[i].value = *v;
            }
        }
    }
    for (i, f) in frames.iter().enumerate().skip(k).take(limit) {
        let n0 = fe.screens.len();
        if i == k {
            fe.load(screen.as_bytes());
            fe.render();
            if boot {
                fe.tick(f.dt, &f.pad);
            }
        } else {
            fe.tick(f.dt, &f.pad);
        }
        let mine = std::mem::take(fe.z.trace.as_mut().unwrap());
        let port: &[String] = if i == k { &f.cmds[f.after_screen..] } else { &f.cmds };
        let after = snap(&fe);
        let mut vch: Vec<(String, u16)> =
            after.iter().filter(|(n, v)| before.get(*n) != Some(v)).map(|(n, v)| (n.clone(), *v)).collect();
        before = after;
        for (n, v) in &f.valves {
            port_valves.insert(n.clone(), *v);
        }
        // mc_changed_slot: what HasChanged leaves in a slot it does not write (the port's stack):
        // taken from the port's record, not compared
        if let Some((_, v)) = f.valves.iter().find(|(n, _)| n == "mc_changed_slot") {
            let i = fe.z.valve_create(b"mc_changed_slot", 1);
            fe.z.valves[i].value = *v;
            before.insert("mc_changed_slot".into(), *v);
        }
        // lodLevel: the video's (zVid_Init's Create("lodLevel", 1) after a tuner's 100 on the
        // port's first frames), copied like the card's slot
        if let Some((_, v)) = f.valves.iter().find(|(n, _)| n == "lodLevel") {
            let i = fe.z.valve_create(b"lodLevel", 1);
            fe.z.valves[i].value = *v;
            before.insert("lodLevel".into(), *v);
        }
        let unread = |n: &str| n == "mc_changed_slot" || n == "lodLevel";
        vch.retain(|(n, _)| !unread(n));
        let mut pv: Vec<_> = f.valves.iter().filter(|(n, _)| !unread(n)).cloned().collect();
        pv.sort();
        vch.sort();
        // a valve the port lists new at 0 (made by a lookup) is not a change here
        let pv: Vec<_> = pv.into_iter().filter(|(n, v)| *v != 0 || before.get(n).is_some_and(|x| x != v) || vch.iter().any(|c| &c.0 == n)).collect();
        let my_screens: Vec<String> = fe.screens[n0..].iter().map(|s| String::from_utf8_lossy(&s.1).into_owned()).collect();
        let port_screens: Vec<String> = if i == k { vec![] } else { f.screens.clone() };
        let my_screens = if i == k { vec![] } else { my_screens };
        cmds += port.len();
        cmds_same += mine.iter().zip(port).take_while(|(a, b)| a == b).count();
        let ok = mine == port && vch == pv && my_screens == port_screens;
        if ok {
            same += 1;
        } else if first_diff.is_none() {
            first_diff = Some(i);
            println!("frame {i} (field {}, dT {}, pad {:?}): DIFFERS", f.field, f.dt, f.pad);
            let n = mine.len().max(port.len());
            for j in 0..n {
                let (x, y) = (mine.get(j).map_or("-", |s| s), port.get(j).map_or("-", |s| s));
                println!("  {} {x:40} | {y}", if x == y { ' ' } else { '*' });
            }
            println!("  valves here {vch:?}\n  valves port {pv:?}\n  screens here {my_screens:?} port {port_screens:?}");
        }
        if verbose && ok {
            println!("frame {i}: {} commands, valves {vch:?}, screens {my_screens:?}", mine.len());
        }
        if let Some(r) = &fe.z.refused {
            println!("frame {i}: refused: {r}");
            break;
        }
        if first_diff.is_some() && !verbose {
            break;
        }
    }
    println!(
        "{screen} from frame {k}: {same} frames agree; {cmds_same} of {cmds} commands; screens {:?}",
        fe.screens.iter().map(|s| (s.0, String::from_utf8_lossy(&s.1).into_owned())).collect::<Vec<_>>()
    );
}
