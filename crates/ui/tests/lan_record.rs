//! (lane n7) The LAN path's front end and its lobby datagrams, held to a LAN pair recorded with the front
//! end's trace (socom-port `ZANIM=4 tools/lan_record.sh`, the reference binary: [net] lines identical to
//! lane netjoin's ref-quiet). The records are game-derived and live outside every repository: SOCOM_LAN_REC
//! (a lan_record.sh directory, default ~/.cache/socom-n7/quiet); missing, SKIP.
//!
//! - the front end from boot on each instance: every frame's commands, valves and screens equal up to the
//!   first command not modelled (`HOLD` below: the frames each instance is held to);
//! - the refreshes the front end hands the network: as many as the port's (`call func_00616DA0`), each
//!   broadcast datagram equal to `net::lobby::refresh`;
//! - the host's answers (`server_response`), the joiner's info requests (`info_request`, from the answer
//!   heard), the host's game info (`ui::lan::game_info`: the menus' valves and variables at the send, the
//!   network's words -- players, the net game's state, the request's) and the Game Signal's packet
//!   (`ui::lan::game_signal`), each equal to the record's bytes.
use std::collections::BTreeMap;
use ui::fe::Frontend;
use ui::fe::record::{Frame, parse};

/// (instance, frames held from boot, the command it stops at). (lane n8) The host through dlgCreateGame
/// into dlgGameLobby, up to the joiner's join (player_join_count: DME's zRemoteClientJoinsCallback); the
/// joiner through the game list, JoinMPGame, ConnectToGameServer and the Game Signal, up to the session's
/// game object (its valves: RemoteGameUpdateCallback). (lane n9) With the session's events from the
/// datagrams (`net::recv::Feed`): both whole, through the ready states and AllReadyToLoad to the launch
/// (SWITCHMENU(LOAD_SCREEN)) -- the record's last frame.
const HOLD: [(usize, usize, &str); 2] = [(0, 4807, ""), (1, 4748, "")];

/// OVL2's software key pair (the session's datagrams decoded as RT does).
fn software_key() -> Option<net::crypt::KeyPair> {
    let mut disc = oracle::disc()?;
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).ok()?;
    net::crypt::KeyPair::software(|va, n| ovl.zsealetc.at(va, n).map(|s| s.to_vec()))
}

fn rec_dir() -> String {
    std::env::var("SOCOM_LAN_REC").unwrap_or_else(|_| format!("{}/.cache/socom-n7/quiet", std::env::var("HOME").unwrap_or_default()))
}

fn frames(i: usize) -> Option<Vec<Frame>> {
    let log = gamez::runlog::read(format!("{}/{i}/run.log", rec_dir())).ok()?;
    Some(parse(&String::from_utf8_lossy(&log)))
}

/// `[net] F DIR SRC>DST LEN HEX` lines: (field, dir, dst, bytes).
fn datagrams(fr: &[Frame]) -> Vec<(u32, String, String, Vec<u8>)> {
    let mut out = vec![];
    for f in fr {
        for l in &f.net {
            let w: Vec<&str> = l.split(' ').collect();
            if w.len() == 5 && (w[1] == "out" || w[1] == "in") {
                let dst = w[2].split('>').nth(1).unwrap_or("").to_string();
                let b = (0..w[4].len() / 2).map(|k| u8::from_str_radix(&w[4][2 * k..2 * k + 2], 16).unwrap()).collect();
                out.push((w[0].parse().unwrap_or(0), w[1].to_string(), dst, b));
            }
        }
    }
    out
}

#[test]
fn lan_front_end_and_lobby_datagrams() {
    if oracle::disc().is_none() {
        println!("SKIP: no disc");
        return;
    }
    let Some(all) = frames(0).zip(frames(1)) else {
        println!("SKIP: {} (no run.log)", rec_dir());
        return;
    };
    let recs = [all.0, all.1];
    let mut sent = vec![];
    for (i, held, stop) in HOLD {
        let fr = &recs[i];
        let fe = Frontend::from_disc(&|| oracle::disc().map(gamez::files::Files::new)).expect("the front end's data");
        let r = ui::replay::run_keyed(fe, fr, "dlgIntroScreen.rdr", usize::MAX, false, software_key()).expect("the boot screen");
        println!("instance {i}: {} of {} frames, {} of {} commands, refused {:?}", r.frames_same, r.frames, r.cmds_same, r.cmds, r.refused);
        assert!(r.frames_same >= held.min(fr.len()), "instance {i}: {}", r.text);
        sent.push(r.sent.clone());
        assert!(r.first_diff.is_none_or(|d| d == r.frames_same), "{}", r.text);
        // (lane n10) a record that reaches CLoadState::Init: the MP launch's game state (the database,
        // UiCharSet, the eight custom types out of chartype.rdr) equal to the port's [fe] D / L lines
        if r.frames_same == fr.len() && fr.iter().any(|f| !f.load.is_empty()) {
            assert_eq!(r.deploy, Some(true), "instance {i}: {}", r.text);
        }
        if !stop.is_empty() {
            assert!(r.refused.as_deref().is_some_and(|x| x.contains("mission.rdr") || x.contains(stop)), "{:?}", r.refused);
        }
        // the refreshes: as many as the port's within the frames held, each broadcast equal
        let last = fr[r.frames_same.min(fr.len() - 1)].field;
        let port_calls = fr.iter().filter(|f| f.field < last).flat_map(|f| &f.net).filter(|l| l.contains("LAN refresh")).count();
        // (lane n8) the host's game info, made from Rust's own front end (CreateGame's info, the valves,
        // the mission sequence, the net game's state at the request), each equal to the record's bytes
        let sends: Vec<_> = datagrams(fr).into_iter().filter(|d| d.1 == "out" && d.3.len() == 414 && d.0 < last).collect();
        let infos: Vec<_> = r.sent.iter().filter_map(|(_, s)| if let ui::lan::LanSend::GameInfo(g) = s { Some(g.clone()) } else { None }).collect();
        assert_eq!(infos.len(), sends.len(), "instance {i}: the game infos sent");
        for (g, d) in infos.into_iter().zip(&sends) {
            let mut mine = net::lobby::game_info(*g).unwrap();
            // m_name's bytes past its NUL: the UI variables' string pool (CopyField's 64), carried
            let at = 14 + 0x4c;
            let nul = d.3[at..at + 64].iter().position(|&c| c == 0).unwrap_or(64);
            mine[at + nul..at + 64].copy_from_slice(&d.3[at + nul..at + 64]);
            assert_eq!(mine, d.3, "instance {i}: Rust's game info at field {}", d.0);
        }
        println!("instance {i}: {} game infos from Rust's own state", sends.len());
        let mine = r.sent.iter().filter(|(_, s)| *s == ui::lan::LanSend::Refresh).count();
        println!("instance {i}: refreshes here {mine}, port {port_calls}");
        assert_eq!(mine, port_calls);
        let bc: Vec<_> = datagrams(fr).into_iter().filter(|d| d.1 == "out" && d.2.ends_with(".255:3658")).collect();
        let want = net::lobby::refresh().unwrap();
        for d in bc.iter().take(mine) {
            assert_eq!(d.3, want, "instance {i}: the refresh at {}", d.0);
        }
    }
    // the host's answers, the joiner's requests, the host's game info, the Game Signal
    let (host, join) = (datagrams(&recs[0]), datagrams(&recs[1]));
    let mut n = [0usize; 4];
    for d in host.iter().filter(|d| d.1 == "out" && d.3.len() == 22 && d.3[12..14] == [0, 0x14]) {
        assert_eq!(d.3, net::lobby::server_response(3658, [10, 0, 0, 1]).unwrap(), "the host's answer at {}", d.0);
        n[0] += 1;
    }
    let answers: Vec<_> = join.iter().filter(|d| d.1 == "in" && d.3.len() == 22 && d.3[12..14] == [0, 0x14]).collect();
    let requests: Vec<_> = join.iter().filter(|d| d.1 == "out" && d.3.len() == 22 && d.3[12..14] == [2, 0x1a]).collect();
    assert_eq!(answers.len(), requests.len());
    for (a, q) in answers.iter().zip(&requests) {
        let port = i32::from_le_bytes(a.3[14..18].try_into().unwrap());
        let ip = i32::from_le_bytes(a.3[18..22].try_into().unwrap());
        assert_eq!(q.3, net::lobby::info_request(ip, port).unwrap(), "the joiner's request at {}", q.0);
        n[1] += 1;
    }
    // the game info: the port's menus at the send (valves, UI variables), the network's words
    let mut valves: BTreeMap<String, i32> = BTreeMap::new();
    let mut vars: BTreeMap<String, String> = BTreeMap::new();
    let mut major = 0u8;
    let missions = {
        let mut files = gamez::files::Files::new(oracle::disc().unwrap());
        ui::lan::MissionList::read(gamez::chars::read_rdr(&mut files, b"missionlist.rdr").as_ref())
    };
    // the playlist: AVAILABLE_MP_MISSIONS' first row (Medley, 254: mp_allow_respawn off), the pad's
    // choice -- the record prints the variable's count only
    let seq = missions.sequence(&[254], false).expect("the medley");
    let ins: Vec<_> = host.iter().filter(|d| d.1 == "in" && d.3.len() == 22 && d.3[12..14] == [2, 0x1a]).collect();
    for f in &recs[0] {
        for (nm, v) in &f.valves {
            valves.insert(nm.clone(), *v as i32);
        }
        for u in &f.uivars {
            if let Some((nm, v)) = u.splitn(4, ' ').nth(3).and_then(|x| x.split_once('=')) {
                vars.insert(nm.to_string(), v.to_string());
            }
        }
        for l in &f.net {
            if let Some(x) = l.split(" state major ").nth(1) {
                major = x.split(' ').next().unwrap_or("0").parse().unwrap_or(0);
            }
        }
        for d in datagrams(std::slice::from_ref(f)).iter().filter(|d| d.1 == "out" && d.3.len() == 414) {
            let q = ins.iter().rev().find(|q| q.0 < d.0).expect("the request answered");
            let x = ui::lan::InfoIn {
                players: 1,
                major_state: major,
                side: 0,
                missions: seq,
                request: (i32::from_le_bytes(q.3[14..18].try_into().unwrap()), i32::from_le_bytes(q.3[18..22].try_into().unwrap())),
            };
            let db = vars.get("DBNAME").cloned().unwrap_or_default();
            let info = ui::lan::game_info(&|n| valves.get(&*String::from_utf8_lossy(n)).copied(), &|n| vars.get(&*String::from_utf8_lossy(n)).map(|s| s.as_bytes().to_vec()), db.as_bytes(), &x);
            let mut mine = net::lobby::game_info(info).unwrap();
            // m_name's bytes past its NUL: the UI variables' string pool (CopyField's 64), carried
            let at = 14 + 0x4c;
            let nul = d.3[at..at + 64].iter().position(|&c| c == 0).unwrap_or(64);
            mine[at + nul..at + 64].copy_from_slice(&d.3[at + nul..at + 64]);
            assert_eq!(mine, d.3, "the host's game info at {} (field {})", d.0, f.field);
            n[2] += 1;
        }
        for l in f.net.iter().filter(|l| l.contains(" msg out Game Signal ")) {
            let hex = l.rsplit(' ').next().unwrap();
            let b: Vec<u8> = (0..hex.len() / 2).map(|j| u8::from_str_radix(&hex[2 * j..2 * j + 2], 16).unwrap()).collect();
            // (lane n9) zRemoteClientConnectsCallback's, from Rust's state: the side the counts give (the
            // host's persona a terrorist: the SEALs, 2), that side's first free slot (0), the master's
            // major state (1, the menus), GetTimeLeft (0) -- sent in the frame the ClientConnects is read
            let mine: Vec<_> = sent[0].iter().filter_map(|(k, s)| match s {
                ui::lan::LanSend::GameSignal { to, packet } => Some((*k, *to, packet.clone())),
                _ => None,
            }).collect();
            let (k, to, p) = mine.get(n[3]).cloned().expect("Rust's Game Signal");
            let mut w = vec![];
            net::wire::Wire::put(&p, &mut w);
            assert_eq!(w, b, "the Game Signal at field {}", f.field);
            assert_eq!(fr0_index(&recs[0], f.field), Some(k), "the Game Signal's frame");
            assert_eq!(to, 1);
            n[3] += 1;
        }
    }
        println!("held equal: {} host answers, {} joiner requests, {} game infos, {} Game Signals", n[0], n[1], n[2], n[3]);
    assert!(n.iter().all(|&x| x > 0));
    // (lane n9) the session master's game object made from Rust's state (UpdateLocalGame): each field the
    // host's DME sends (`[net] F field out 0 class 4 n N ID BYTES..`) equal to the object Rust last wrote by
    // that frame, and the whole object the joiner received at its creation equal to the one Rust wrote before
    // the host sent it -- all but the node count (field 6: zdb::NodeUniverse, the world's) and m_124 (field 11: the heap's)
    let objs: Vec<(usize, ui::lan::session::GameObject)> = sent[0].iter().filter_map(|(k, s)| match s {
        ui::lan::LanSend::LocalGame(g) => Some((*k, (**g).clone())),
        _ => None,
    }).collect();
    let mut fields = 0;
    for (fi, f) in recs[0].iter().enumerate() {
        for l in f.net.iter().filter(|l| l.contains(" field out 0 class 4 ")) {
            let hex = l.rsplit(' ').next().unwrap();
            let b: Vec<u8> = (0..hex.len() / 2).map(|j| u8::from_str_radix(&hex[2 * j..2 * j + 2], 16).unwrap()).collect();
            let g = objs.iter().rev().find(|(k, _)| *k <= fi).expect("Rust's game object").1.bytes();
            let mut at = 0;
            while at < b.len() {
                let id = b[at];
                let rg = net::recv::field_range(4, id).expect("a game object field");
                let len = rg.len();
                if id != 6 {
                    assert_eq!(&b[at + 1..at + 1 + len], &g[rg], "the game object's field {id} sent at field {}", f.field);
                    fields += 1;
                }
                at += 1 + len;
            }
        }
    }
    let text = String::from_utf8_lossy(&gamez::runlog::read(format!("{}/1/run.log", rec_dir())).unwrap()).into_owned();
    let mut got = None;
    net::recv::run(&text, software_key().unwrap(), |field, e, rx| {
        if let net::recv::Event::Create { index, .. } = e
            && rx.objects[index].class == 4
            && got.is_none()
        {
            got = Some((field, rx.objects[index].data.clone()));
        }
    });
    let (field, mut data) = got.expect("the joiner's game object");
    // the host sent it at the field before (its out line); Rust's object as written by the host's frame then
    let k = fr0_index(&recs[0], field - 2).unwrap();
    let mut g = objs.iter().rev().find(|(j, _)| *j <= k).unwrap().1.bytes();
    data[22..24].fill(0);
    g[22..24].fill(0);
    // m_20 (the net game's m_124): CZNetGame's constructor and Initialize never write it before a round's
    // end -- the port's heap left 0xdc; Rust holds 0 (field 11 is never sent incrementally in the lobby)
    data[0x20] = 0;
    assert_eq!(g, data, "the game object the joiner received (field {field})");
    println!("game object: {fields} fields sent equal, the joiner's whole object equal");
    assert!(fields > 0);
}

/// The frame index of the host's record whose lines hold `field` (the frame's F line closes it).
fn fr0_index(fr: &[Frame], field: u32) -> Option<usize> {
    fr.iter().position(|f| f.field >= field)
}
