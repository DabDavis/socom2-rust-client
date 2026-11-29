//! Lane pworld11: the valves the mission's load leaves before its first walk (`client::mzfree::load_valves`), held to
//! the record's valve list at its first mission walk (`[fe] v`: every valve changed since the last look, in
//! CValve::m_list's order). MZ_VALVE_RECS (colon-separated), default rec22v and rec23s.
//!
//! Held: every AI SEAL's `<node>_error` 0, `<node>_valve_alive` 1, `<node>_valve_aware` 0, in the record's order (the
//! SEALs' making order), `player_valve_alive` 1; the team valves the SEALs alone fill equal the record's, and the ones
//! the record counts more on are the ones the turrets join (27 always: CTurret::Init's JoinTeam(27)) -- every team
//! valve is marked unknown here. Negative control MZ_NC=valvesnone: no load valves (the record's Foreman_valve_alive 1
//! missing).
//!
//! Lane pworld12: with the load's turrets and vehicles (`sim::hookups::load`: ai_turrets.rdr / ai_vehicles.rdr over the
//! world) and InitAiBrain's JoinTeam(26), RefreshTeamValves (`client::mzfree::refresh_team_valves`) gives all 32 team
//! valves equal and known. Negative controls MZ_NC=hooknone (no turrets: 27 and 30 differ) and MZ_NC=brainnone (no
//! JoinTeam(26): 26 differs) -- each must fail.

#[test]
fn mzfree_valves() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("MZ_VALVE_RECS").unwrap_or(format!("{home}/.cache/socom-mstart/rec22v:{home}/.cache/socom-mstart/rec23s"));
    let present: Vec<&str> = recs.split(':').filter(|d| gamez::runlog::exists(format!("{d}/run.log"))).collect();
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    if present.is_empty() {
        println!("SKIP: no record");
        return;
    }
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
    let maps = sim::aimap::AiMaps::load(&mut files, "m51", &ovl.zsealetc).expect("aimaps.mps");
    let z = files
        .open("run/sp/m51/readerm.zar")
        .and_then(|f| gamez::zar::Zar::open(&f, 0, 1))
        .expect("readerm.zar");
    let v = z
        .root
        .find(b"vehicles.rdr")
        .and_then(|k| z.fetch(k))
        .and_then(gamez::rdr::create)
        .expect("vehicles.rdr");
    let entries = sim::mstart::read_vehicles(&v);
    let mut lcg = sim::ai::Lcg::srand(37);
    let out = sim::mstart::load_vehicles(&entries, &maps, 0, &mut lcg, &|_| true);
    let seals: Vec<client::mzfree::FreeSeal> = out
        .iter()
        .filter_map(|o| if let sim::mstart::Outcome::Placed(p) = o { Some(p) } else { None })
        .map(|p| client::mzfree::FreeSeal {
            name: p.name.clone(),
            team: p.teams,
            player: p.player,
            pos: p.pos,
            child: None,
            ai_params: None,
            alive: true,
            nosnooze: None,
        })
        .collect();
    let nc = std::env::var("MZ_NC").unwrap_or_default();
    let mut seals = seals;
    if nc == "brainnone" {
        // the control: InitAiBrain's join undone (a navy SEAL counted as an AI not on team 1)
        for s in seals.iter_mut().filter(|s| !s.player) {
            s.team &= !2;
        }
    }
    let mut zz = ui::exec::Zanim::default();
    if nc != "valvesnone" {
        client::mzfree::load_valves(&mut zz, &seals);
    }
    // lane pworld12: the turrets and vehicles
    let td = gamez::chars::read_rdr(&mut files, b"ai_turrets.rdr")
        .map(|t| sim::hookups::defs(&t, b"TURRET"))
        .expect("ai_turrets.rdr");
    let vd = gamez::chars::read_rdr(&mut files, b"ai_vehicles.rdr")
        .map(|v| sim::hookups::defs(&v, b"VEHICLE"))
        .expect("ai_vehicles.rdr");
    let mut eng = gamez::world::Engine::new();
    let w = eng.load_world(&mut files, "m51").flatten().expect("the world");
    let hookups: Vec<client::mzfree::Hookup> = if nc == "hooknone" {
        vec![]
    } else {
        sim::hookups::load(&w.landmarks, &w.tree, &td, &vd)
            .into_iter()
            .map(|(name, team, turret)| client::mzfree::Hookup {
                name,
                team,
                turret,
                alive: true,
            })
            .collect()
    };
    println!(
        "turrets and vehicles: {:?}",
        hookups
            .iter()
            .map(|h| (String::from_utf8_lossy(&h.name).into_owned(), format!("{:08x}", h.team)))
            .collect::<Vec<_>>()
    );
    let unknown_before = zz.unknown_valves.len();
    if nc != "valvesnone" {
        client::mzfree::refresh_team_valves(&mut zz, &seals, &hookups);
    }
    let ours: Vec<(String, i32)> = zz
        .valves
        .iter()
        .map(|v| (String::from_utf8_lossy(&v.name).into_owned(), v.value as i32))
        .collect();
    for d in present {
        use std::io::BufRead;
        let mut rd = gamez::runlog::open(format!("{d}/run.log")).expect("run.log");
        // the first mission walk's look: the block of `[fe] v` lines that holds player_valve_alive
        let mut block: Vec<(String, i32)> = vec![];
        let mut buf = vec![];
        let mut done = false;
        while !done {
            buf.clear();
            if rd.read_until(b'\n', &mut buf).expect("read") == 0 {
                break;
            }
            let l = String::from_utf8_lossy(&buf);
            match l.trim_end().strip_prefix("[fe] v ").and_then(|r| r.rsplit_once(' ')) {
                Some((n, v)) => block.push((n.to_string(), v.parse().unwrap())),
                None => {
                    done = block.iter().any(|b| b.0 == "player_valve_alive");
                    if !done {
                        block.clear();
                    }
                }
            }
        }
        assert!(done, "{d}: no look with player_valve_alive");
        // the SEALs' valves, in order
        let theirs: Vec<&(String, i32)> = block
            .iter()
            .filter(|b| b.0.ends_with("_error") || b.0.contains("_valve_"))
            .collect();
        let mine: Vec<&(String, i32)> = ours.iter().filter(|b| b.0.ends_with("_error") || b.0.contains("_valve_")).collect();
        // a valve the record lists only when changed: an `_error` / `_valve_aware` at 0 is listed (new: seen at 0x7fffffff)
        assert_eq!(mine, theirs, "{d}: the SEALs' valves");
        let mut same = 0;
        let mut differ = vec![];
        for i in 0..32 {
            let n = format!("aiteam_{i:02}");
            let o = ours.iter().find(|x| x.0 == n).map(|x| x.1).unwrap();
            // a team valve the record does not list kept its earlier value: 0 (made at 0 by the front end)
            let t = block.iter().find(|x| x.0 == n).map_or(0, |x| x.1);
            if o == t {
                same += 1;
            } else {
                differ.push(i);
            }
        }
        println!(
            "{d}: {} SEAL valves in order; team valves {same} equal, differ {differ:?}",
            theirs.len()
        );
        assert!(differ.is_empty(), "{d}: team valves {differ:?} differ from the record");
        assert!(
            unknown_before == 32 && zz.unknown_valves.is_empty(),
            "every team valve unknown before the hookups, known after"
        );

        // lane combat: every later death (`kill_seal`: the SEAL's alive valve 0, the team valves counted again over the
        // living) against the record's looks -- each group of `[fe] v` lines that ends with a `<node>_valve_alive 0` is
        // one death's valves, in m_list's order: exactly the valves kill_seal changes, at the values it gives. A death
        // the record shows that the free walk's SEALs do not hold (a vehicle's crew made later) is reported.
        let mut z2 = zz.clone();
        let mut ss = seals.clone();
        let (mut held, mut skipped) = (0, 0);
        let mut group: Vec<(String, i32)> = vec![];
        loop {
            buf.clear();
            if rd.read_until(b'\n', &mut buf).expect("read") == 0 {
                break;
            }
            let l = String::from_utf8_lossy(&buf);
            let Some((n, v)) = l.trim_end().strip_prefix("[fe] v ").and_then(|r| r.rsplit_once(' ')) else {
                continue;
            };
            let v: i32 = v.parse().unwrap();
            group.push((n.to_string(), v));
            if !(v == 0 && n.ends_with("_valve_alive") && n != "player_valve_alive") {
                if !(n.starts_with("aiteam_") || n.ends_with("_valve_alive")) {
                    group.clear();
                }
                continue;
            }
            let name = n.trim_end_matches("_valve_alive");
            let Some(i) = ss.iter().position(|s| s.name == name.as_bytes() && s.alive) else {
                skipped += 1;
                group.clear();
                continue;
            };
            let before: Vec<i32> = z2.valves.iter().map(|v| v.value as i32).collect();
            let nc_alive = nc == "deathnone";
            if nc_alive {
                ss[i].alive = false;
            } else {
                client::mzfree::kill_seal(&mut z2, &mut ss, &hookups, i);
            }
            let changed: Vec<(String, i32)> = z2
                .valves
                .iter()
                .enumerate()
                .filter(|(k, v)| before.get(*k).is_none_or(|b| *b != v.value as i32))
                .map(|(_, v)| (String::from_utf8_lossy(&v.name).into_owned(), v.value as i32))
                .collect();
            assert_eq!(changed, group, "{d}: {name}'s death");
            held += 1;
            group.clear();
        }
        println!("{d}: deaths held {held}, not the walk's SEALs {skipped}");
    }
}
