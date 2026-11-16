//! The front end's scripts replayed against the port's record (`PLAT_ZANIM_TRACE=4`, made by
//! socom-port's `ZANIM_TRACE=4 tools/fe_record.sh OUT`): from the frame the port loaded SCREEN
//! (default dlgMenu.rdr) on, each frame run with the port's own frame time and pad (`ui::fe`),
//! and compared with the port's frame field for field -- every command CmdTick ran (anim,
//! sequence, place, type, result) in order, the valves changed, the screens loaded.
//! Usage: fe_replay REC_DIR [SCREEN] [FRAMES]   (FE_VERBOSE=1: every frame's lines)
use std::collections::BTreeMap;
use ui::assets::RdrArchives;
use ui::design::Design;
use ui::fe::Frontend;

#[derive(Default, Debug)]
struct Frame {
    cmds: Vec<String>,
    valves: Vec<(String, u16)>,
    screens: Vec<String>,
    /// the commands after the frame's screen line (the load's)
    after_screen: usize,
    dt: f32,
    pad: [u8; 16],
    field: u32,
}

fn hexf(s: &str) -> f32 {
    // C's %a of a double: [-]0xh.hhhp[+-]d
    let neg = s.starts_with('-');
    let s = s.trim_start_matches('-').trim_start_matches("0x");
    let (m, e) = s.split_once('p').unwrap();
    let (i, f) = m.split_once('.').unwrap_or((m, ""));
    let mut v = u64::from_str_radix(i, 16).unwrap() as f64;
    let mut scale = 1.0 / 16.0;
    for c in f.chars() {
        v += c.to_digit(16).unwrap() as f64 * scale;
        scale /= 16.0;
    }
    let v = v * 2f64.powi(e.parse().unwrap());
    (if neg { -v } else { v }) as f32
}

fn parse(log: &str) -> Vec<Frame> {
    let mut out = vec![];
    let mut cur = Frame::default();
    for l in log.lines() {
        if let Some(r) = l.strip_prefix("[fe] C ") {
            let w: Vec<&str> = r.split(' ').collect();
            // anim seq pc type name done -> anim seq pc type done
            let n = w.len();
            cur.cmds.push(format!("{} {}", w[..n - 2].join(" "), w[n - 1]));
        } else if let Some(r) = l.strip_prefix("[fe] V ") {
            let (n, v) = r.rsplit_once(' ').unwrap();
            cur.valves.push((n.to_string(), v.parse::<i32>().unwrap() as u16));
        } else if let Some(r) = l.strip_prefix("[ui] screen ") {
            cur.screens.push(r.split(' ').next().unwrap().to_string());
            cur.after_screen = cur.cmds.len();
        } else if let Some(r) = l.strip_prefix("[fe] F ") {
            let w: Vec<&str> = r.split(' ').collect();
            cur.field = w[1].parse().unwrap();
            cur.dt = hexf(w[2]);
            for (i, c) in w[3].chars().enumerate().take(16) {
                cur.pad[i] = c.to_digit(16).unwrap() as u8;
            }
            out.push(std::mem::take(&mut cur));
        }
    }
    out
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = &a[1];
    let screen = a.get(2).cloned().unwrap_or("dlgMenu.rdr".into());
    let limit: usize = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(usize::MAX);
    let verbose = std::env::var("FE_VERBOSE").is_ok();
    let log = String::from_utf8_lossy(&std::fs::read(format!("{dir}/run.log")).expect("run.log")).into_owned();
    let frames = parse(&log);
    let k = frames.iter().position(|f| f.screens.iter().any(|s| *s == screen)).expect("the screen's frame");
    let disc = oracle::disc().expect("the disc");
    let mut files = gamez::files::Files::new(disc);
    let sets = ui::zanim::load(&mut files, "RUN/UIZANIM.ZAR").expect("uizanim.zar");
    let arch = RdrArchives::front_end(&mut files);
    let mut eng = gamez::world::Engine::new();
    eng.load_world(&mut files, "ui").expect("refused").expect("ui.zed");
    let shared = std::rc::Rc::new(std::cell::RefCell::new((eng, files)));
    let sh = shared.clone();
    let designs = Box::new(move |n: &[u8]| {
        let d = arch.read(&String::from_utf8_lossy(n)).and_then(|r| Design::load(&r))?;
        let (eng, files) = &mut *sh.borrow_mut();
        for l in &d.libraries {
            eng.lib_ref(files, l);
        }
        Some(d)
    });
    let models = Box::new(move |n: &[u8]| {
        let (eng, _) = &*shared.borrow();
        eng.assets.find_model(n).map(|(l, m)| eng.assets.libs[l].models[m].node.clone())
    });
    let mut fe = Frontend::new(sets, designs, models);
    let disc2 = oracle::disc().expect("the disc");
    let zdbs: Vec<String> = disc2.entries().iter().map(|e| e.path.to_ascii_lowercase()).filter(|p| p.ends_with(".zdb")).collect();
    let mut files2 = gamez::files::Files::new(disc2);
    fe.s.mission_rdr = Some(Box::new(move |db: &[u8]| {
        let db = String::from_utf8_lossy(db).to_ascii_lowercase();
        let dir = if db.starts_with("mp") { "run/mp" } else { "run/sp" };
        // the map's package mounted (CPackage), its readerm.zar's mission.rdr
        let game = zdbs.iter().find(|p| p.ends_with(&format!("/{db}.zdb")))?;
        files2.mount(Some(game))?;
        let z = gamez::zar::Zar::open(&files2.open(&format!("{dir}/{db}/readerm.zar"))?, 0, 1)?;
        gamez::rdr::create(z.fetch(z.root.find(b"mission.rdr")?)?)
    }));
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
    for (i, f) in frames.iter().enumerate().skip(k).take(limit) {
        let n0 = fe.screens.len();
        if i == k {
            fe.load(screen.as_bytes());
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
        vch.retain(|(n, _)| n != "mc_changed_slot");
        let mut pv: Vec<_> = f.valves.iter().filter(|(n, _)| n != "mc_changed_slot").cloned().collect();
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
