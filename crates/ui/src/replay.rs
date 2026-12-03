//! The front end held to the port's record (`PLAT_ZANIM_TRACE=4`, socom-port's `ZANIM_TRACE=4
//! tools/fe_record.sh OUT`): from the frame the port loaded a screen on, each frame run with the
//! port's own frame time and pad, compared with the port's frame field for field -- every command
//! CmdTick ran (anim, sequence, place, type, result) in order, the valves changed, the screens
//! loaded -- and, where the record has them, the UI variables' strings every frame and the game
//! state at the load (CLoadState::Init) against the Deploy outcome. The `fe_replay` example prints
//! [`Report::text`]; `tests/fe_record.rs` asserts on it.
use std::collections::BTreeMap;
use std::fmt::Write;

use crate::fe::Frontend;
use crate::fe::record::Frame;

/// What a replay found.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub frames: usize,
    pub frames_same: usize,
    pub cmds: usize,
    pub cmds_same: usize,
    /// The first frame that differs.
    pub first_diff: Option<usize>,
    /// Frames whose UI variables were compared, and how many agreed.
    pub var_frames: usize,
    pub var_same: usize,
    /// Whether the Deploy outcome agrees with the port's load (None: neither has one).
    pub deploy: Option<bool>,
    pub refused: Option<String>,
    pub text: String,
    /// (lane n7) What the front end handed the network, by frame.
    pub sent: Vec<(usize, crate::lan::LanSend)>,
}

/// The replay: `fe` fresh (`Frontend::from_disc`), `frames` the record, `screen` the screen its
/// run starts from (the boot's `dlgIntroScreen.rdr`, or a later screen with the record's valves
/// before it), at most `limit` frames, `verbose` every frame's lines. None: the record never loads
/// the screen.
pub fn run(fe: Frontend, frames: &[Frame], screen: &str, limit: usize, verbose: bool) -> Option<Report> {
    run_keyed(fe, frames, screen, limit, verbose, None)
}

/// (lane n9) [`run`] with the session's software key pair (OVL2's: `net::crypt::KeyPair::software`): a LAN
/// record's datagrams are then taken in by `net::recv::Feed` -- the peer's bytes, as RT reads them -- and the
/// network's events the menus hear (a host's game info, an info request, the Game Signal, a client's connect
/// and join, the game and persona objects' callbacks) come from what it decodes, not from the record's lines.
pub fn run_keyed(fe: Frontend, frames: &[Frame], screen: &str, limit: usize, verbose: bool, key: Option<net::crypt::KeyPair>) -> Option<Report> {
    run_live(fe, frames, screen, limit, verbose, key, None)
}

/// (lane n10) The live harness's side of a replay (`examples/vlan_join.rs`): a live network in the record's place.
pub trait Live {
    /// Before frame `i`: the frame as the live network gives it -- the record's frame with its datagrams
    /// (`[net] F in`/`drop` lines) the ones the live peer delivered.
    fn before(&mut self, i: usize, frames: &[Frame]) -> Frame;
    /// After frame `i`: what the front end handed the network in it, the first `in_update` of them inside the frame's
    /// network update (its callbacks, before DME's object pass), the rest the menus' after it (lane n12).
    fn after(&mut self, i: usize, frames: &[Frame], sent: &[crate::lan::LanSend], in_update: usize);
    /// (lane n14) After frame `i`'s tick: the scheduler's tasks visited so far (`Zanim::sched_visits`), for the
    /// virtual clock's model (`net::census`).
    fn reads(&mut self, _i: usize, _sched_visits: u64) {}
}

/// (lane n10) [`run_keyed`] with a live network ([`Live`]) in the record's datagrams' place.
pub fn run_live(
    mut fe: Frontend,
    frames: &[Frame],
    screen: &str,
    limit: usize,
    verbose: bool,
    key: Option<net::crypt::KeyPair>,
    mut live: Option<&mut dyn Live>,
) -> Option<Report> {
    let mut feed = key.map(net::recv::Feed::new);
    let mut out = String::new();
    let k = frames.iter().position(|f| f.screens.iter().any(|s| *s == screen))?;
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
        fe.z.valves
            .iter()
            .map(|v| (String::from_utf8_lossy(&v.name).into_owned(), v.value))
            .collect()
    };
    let mut before = snap(&fe);
    let (mut same, mut cmds_same, mut cmds) = (0, 0, 0);
    let mut first_diff = None;
    // the run's first screen is CMenuState::Init's load: the same frame's Tick follows it
    let boot = frames[..k].iter().all(|f| f.screens.is_empty());
    if boot {
        // the port's first frame lists every valve made since its start (global_valves.rdr's too)
        before.clear();
        // (lodLevel is SetDynamicLOD's, from the frame's processing time: see below)
    }
    // the UI variables' strings ([fe] U lines, records from port_trace_uivar.cpp on): the port's
    // by name, each Rust string variable the port holds as a string compared after every frame
    let mut port_vars: BTreeMap<String, (String, String)> = BTreeMap::new();
    let mut slots: BTreeMap<String, String> = BTreeMap::new();
    let (mut var_frames, mut var_same, mut var_diff) = (0, 0, None);
    let mut deploy = None;
    let mut sent = vec![];
    for f in &frames[..k] {
        take_vars(&f.uivars, &mut slots, &mut port_vars);
    }
    // lodLevel: zVid_Swap's SetDynamicLOD after each frame, from that frame's procTime (the record's
    // [fe] F procTime; the change shows in the next frame's valves). The first frame's value is
    // the swaps' before the front end (the boot's): taken from the record there, and wherever a
    // record has no procTime
    let modelled = |i: usize| i > k && frames[i - 1].proc_time.is_some();
    for (i, f) in frames.iter().enumerate().skip(k).take(limit) {
        let live_f;
        let f = match live.as_deref_mut() {
            Some(l) => {
                live_f = l.before(i, frames);
                &live_f
            }
            None => f,
        };
        let n0 = fe.screens.len();
        // (lane n7) the software keyboard's outcome, the player's typing: taken from the record (the
        // frame its variable is set, the frame skb_done goes to 1)
        if let Some((var, edit)) = fe.s.lan.skb.clone() {
            fe.s.lan.skb_events = skb_events(f, &var, &edit);
        }
        fe.s.lan.answers = net_answers(&frames[..=i], frames.get(i + 1), feed.is_none());
        if let Some(feed) = feed.as_mut() {
            fe.s.lan.answers.extend(feed_answers(feed, f));
        }
        if modelled(i) {
            fe.dynamic_lod(frames[i - 1].proc_time.unwrap());
        }
        if i == k {
            fe.load(screen.as_bytes());
            fe.render();
            if boot {
                fe.tick(f.dt, &f.pad);
            }
        } else {
            fe.tick(f.dt, &f.pad);
        }
        if let Some(crate::fe::Outcome::Deploy { mission, loadout }) = fe.outcome.clone() {
            deploy.get_or_insert((i, mission, loadout));
        }
        take_vars(&f.uivars, &mut slots, &mut port_vars);
        if !port_vars.is_empty() {
            var_frames += 1;
            let bad: Vec<String> =
                fe.s.uivars
                    .vars
                    .iter()
                    .filter_map(|(n, v, _)| {
                        let crate::equip::UiValue::Str(x) = v else { return None };
                        let n = String::from_utf8_lossy(n).into_owned();
                        let (ty, pv) = port_vars.get(&n)?;
                        let mine = port_text(x);
                        (ty != "3" || *pv != mine).then(|| format!("{n}: here {mine:?}, port type {ty} {pv:?}"))
                    })
                    .collect();
            if bad.is_empty() {
                var_same += 1;
            } else if var_diff.is_none() {
                var_diff = Some((i, bad));
            }
        }
        let now = std::mem::take(&mut fe.s.lan.sent);
        let in_update = std::mem::take(&mut fe.s.lan.sent_in_update).min(now.len());
        if let Some(l) = live.as_deref_mut() {
            l.reads(i, fe.z.sched_visits);
            l.after(i, frames, &now, in_update);
        }
        sent.extend(now.into_iter().map(|x| (i, x)));
        let mine = std::mem::take(fe.z.trace.as_mut().unwrap());
        let port: &[String] = if i == k { &f.cmds[f.after_screen..] } else { &f.cmds };
        let after = snap(&fe);
        let mut vch: Vec<(String, u16)> = after
            .iter()
            .filter(|(n, v)| before.get(*n) != Some(v))
            .map(|(n, v)| (n.clone(), *v))
            .collect();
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
        if !modelled(i) {
            if let Some((_, v)) = f.valves.iter().find(|(n, _)| n == "lodLevel") {
                let x = fe.z.valve_create(b"lodLevel", 1);
                fe.z.valves[x].value = *v;
                before.insert("lodLevel".into(), *v);
            }
        }
        let unread = |n: &str| n == "mc_changed_slot" || (n == "lodLevel" && !modelled(i));
        vch.retain(|(n, _)| !unread(n));
        let mut pv: Vec<_> = f.valves.iter().filter(|(n, _)| !unread(n)).cloned().collect();
        pv.sort();
        vch.sort();
        // a valve the port lists new at 0 (made by a lookup) is not a change here
        let pv: Vec<_> = pv
            .into_iter()
            .filter(|(n, v)| *v != 0 || before.get(n).is_some_and(|x| x != v) || vch.iter().any(|c| &c.0 == n))
            .collect();
        let my_screens: Vec<String> = fe.screens[n0..]
            .iter()
            .map(|s| String::from_utf8_lossy(&s.1).into_owned())
            // (the game states a SwitchMenu leaves for are in `fe.screens` but are no menu
            // design: the port's record names the next state's own)
            .filter(|n| !matches!(n.as_str(), "LOAD_SCREEN" | "POP_TO_MENU_STATE" | "MENU_SCREEN" | "SHUTDOWN" | "REBOOT"))
            .collect();
        let port_screens: Vec<String> = if i == k { vec![] } else { f.screens.clone() };
        let my_screens = if i == k { vec![] } else { my_screens };
        cmds += port.len();
        cmds_same += mine.iter().zip(port).take_while(|(a, b)| a == b).count();
        let ok = mine == port && vch == pv && my_screens == port_screens;
        if ok {
            same += 1;
        } else if first_diff.is_none() {
            first_diff = Some(i);
            let _ = writeln!(out, "frame {i} (field {}, dT {}, pad {:?}): DIFFERS", f.field, f.dt, f.pad);
            let n = mine.len().max(port.len());
            for j in 0..n {
                let (x, y) = (mine.get(j).map_or("-", |s| s), port.get(j).map_or("-", |s| s));
                let _ = writeln!(out, "  {} {x:40} | {y}", if x == y { ' ' } else { '*' });
            }
            let _ = writeln!(
                out,
                "  valves here {vch:?}\n  valves port {pv:?}\n  screens here {my_screens:?} port {port_screens:?}"
            );
        }
        if verbose && ok {
            let _ = writeln!(out, "frame {i}: {} commands, valves {vch:?}, screens {my_screens:?}", mine.len());
        }
        if let Some(r) = &fe.z.refused {
            let _ = writeln!(out, "frame {i}: refused: {r}");
            break;
        }
        if first_diff.is_some() && !verbose {
            break;
        }
    }
    if var_frames > 0 {
        let _ = writeln!(out, "UI variables (strings): {var_same} of {var_frames} frames agree");
        if let Some((i, b)) = var_diff {
            let _ = writeln!(out, "  first differs at frame {i}: {b:?}");
        }
    }
    // the load's game state (CLoadState::Init's [fe] D / L lines) against the Deploy outcome
    let load: Vec<&String> = frames.iter().flat_map(|f| &f.load).collect();
    let mut deploy_ok = None;
    if !load.is_empty() || deploy.is_some() {
        let here = deploy
            .as_ref()
            .map(|(_, m, l)| deploy_lines(&fe, m.as_deref(), l))
            .unwrap_or_default();
        let port: Vec<String> = load.iter().map(|s| s.to_string()).collect();
        deploy_ok = Some(here == port);
        let _ = writeln!(
            out,
            "DEPLOY {}: {}",
            if here == port {
                "agrees with the port's load"
            } else {
                "DIFFERS from the port's load"
            },
            here.len()
        );
        for j in 0..here.len().max(port.len()) {
            let (x, y) = (here.get(j).map_or("-", |s| s), port.get(j).map_or("-", |s| s));
            let _ = writeln!(out, "  {} {x:60} | {y}", if x == y { ' ' } else { '*' });
        }
    }
    let _ = writeln!(
        out,
        "{screen} from frame {k}: {same} frames agree; {cmds_same} of {cmds} commands; screens {:?}",
        fe.screens
            .iter()
            .map(|s| (s.0, String::from_utf8_lossy(&s.1).into_owned()))
            .collect::<Vec<_>>()
    );
    Some(Report {
        frames: frames.len().saturating_sub(k).min(limit),
        frames_same: same,
        cmds,
        cmds_same,
        first_diff,
        var_frames,
        var_same,
        deploy: deploy_ok,
        refused: fe.z.refused.clone(),
        text: out,
        sent,
    })
}

/// The [fe] U lines folded in: each slot's text, the port's variables by name (type, value).
fn take_vars(lines: &[String], slots: &mut BTreeMap<String, String>, vars: &mut BTreeMap<String, (String, String)>) {
    for l in lines {
        let (slot, rest) = l.split_once(' ').unwrap_or((l, ""));
        if let Some(old) = slots.insert(slot.to_string(), rest.to_string()) {
            if let Some(n) = old.splitn(3, ' ').nth(2).and_then(|x| x.split_once('=')).map(|x| x.0.to_string()) {
                vars.remove(&n);
            }
        }
        let w: Vec<&str> = rest.splitn(3, ' ').collect();
        if w.len() == 3 {
            if let Some((n, v)) = w[2].split_once('=') {
                vars.insert(n.to_string(), (w[1].to_string(), v.to_string()));
            }
        }
    }
}

/// A string as port_trace_uivar.cpp prints it: 120 bytes at most, control bytes `_`.
fn port_text(s: &[u8]) -> String {
    s.iter().take(120).map(|&c| if c < 0x20 { '_' } else { c as char }).collect()
}

/// The Deploy outcome as port_trace_load.cpp prints the load: `D <database> <UiCharSet>`, then
/// `L <i> <item>/<ammo>/<count>/<mags> ...` for each custom type.
fn deploy_lines(fe: &Frontend, mission: Option<&[u8]>, loadout: &[crate::fe::Loadout]) -> Vec<String> {
    let set = fe.z.valve_by_name(b"UiCharSet").map_or(-1, |v| fe.z.valves[v].value as i32);
    let mut out = vec![format!(
        "D {} {set}",
        mission.map_or("-".into(), |m| String::from_utf8_lossy(m).into_owned())
    )];
    for l in loadout {
        let c = fe.s.loadouts.custom[l.index].as_ref().unwrap();
        let mut s = format!("L {}", l.index);
        for w in c {
            s += &format!(
                " {}/{}/{}/{}",
                w.id,
                fe.s.weapons.ammo_id(w.ammo.as_deref()),
                w.ammo_count,
                w.mag_count
            );
        }
        out.push(s);
    }
    out
}

/// (lane n7) The keyboard's outcomes a recorded frame shows: its variable set (`Apply`, the shown
/// text's variable beside it), `skb_done` set to 1 (`Done`).
fn skb_events(f: &Frame, var: &[u8], edit: &[u8]) -> Vec<crate::lan::SkbEvent> {
    let mut out = vec![];
    let val = |name: &[u8]| {
        f.uivars.iter().find_map(|l| {
            let (n, v) = l.splitn(4, ' ').nth(3)?.split_once('=')?;
            n.as_bytes().eq_ignore_ascii_case(name).then(|| v.as_bytes().to_vec())
        })
    };
    if let Some(text) = val(var) {
        out.push(crate::lan::SkbEvent::Apply { text, shown: val(edit).unwrap_or_default(), second: false });
    }
    if f.valves.iter().any(|(n, v)| n == "skb_done" && *v == 1) {
        out.push(crate::lan::SkbEvent::Done);
    }
    out
}

/// (lane n7) The network's answers a recorded frame shows: InitNetwork's link (its UI line's
/// done/waiting past the call that starts the machine).
fn net_answers(upto: &[Frame], next: Option<&Frame>, from_lines: bool) -> Vec<crate::lan::NetAnswer> {
    let f = upto.last().unwrap();
    let calls = |f: &Frame, v: &str| -> Vec<bool> {
        f.ui.iter()
            .filter_map(|l| {
                let (_, r) = l.split_once(" UI ")?;
                r.starts_with(v).then(|| r.ends_with("-> done"))
            })
            .collect()
    };
    let mut out = vec![];
    // (lane n8) the frame's net time: the DME update's last NetGetTime ([net] F time net T -> r)
    if let Some(t) = f.net.iter().rev().find_map(|l| l.split(" time net ").nth(1)?.split(' ').next()?.parse::<i32>().ok()) {
        out.push(crate::lan::NetAnswer::Time(t));
    }
    // (lane n9) with the session's keys every event below comes from the datagrams ([`feed_answers`])
    let init = calls(f, "InitNetwork(");
    let up_next = next.is_some_and(|n| calls(n, "InitNetwork(").first() == Some(&true));
    if !from_lines {
        for (k, _) in init.iter().enumerate() {
            out.push(crate::lan::NetAnswer::LinkUp(up_next && k + 1 == init.len()));
        }
        return out;
    }
    // (lane n8) a host's game info heard: RT reads it (`call sceBInetRecvFrom(..) -> 414`) -- the
    // datagram the k-th such read takes is the k-th 414-byte one in (unconnected, never sealed)
    let reads = |fr: &[Frame]| fr.iter().flat_map(|f| &f.net).filter(|l| l.contains("call sceBInetRecvFrom") && l.contains("-> 414 ")).count();
    let (before, now) = (reads(&upto[..upto.len() - 1]), reads(std::slice::from_ref(f)));
    let ins: Vec<&String> = upto.iter().flat_map(|f| &f.net).filter(|l| {
        let w: Vec<&str> = l.split(' ').collect();
        w.len() == 5 && w[1] == "in" && w[3] == "414"
    }).collect();
    for l in ins.iter().skip(before).take(now) {
        let w: Vec<&str> = l.split(' ').collect();
        {
            let b: Vec<u8> = (0..w[4].len() / 2).filter_map(|k| u8::from_str_radix(&w[4][2 * k..2 * k + 2], 16).ok()).collect();
            let mut s = net::rt::Session::new(net::crypt::KeyPair { modulus: [0; 64], private: [0; 64] });
            if let Ok(d) = s.decode(w[2].split('>').next().unwrap_or(""), &b)
                && let net::rt::Body::Dme(recs) = d.body
            {
                for r in recs {
                    if let net::dme::Record::App(net::app::Msg::LanGameInfo(i)) = r {
                        out.push(crate::lan::NetAnswer::GameInfo(i));
                    }
                }
            }
        }
    }
    // (lane n8) a console's info request, answered in the same network update as the host's game info
    // goes out: the frame's 414-byte datagram out names the request it answers (the last 22-byte
    // LanInfoRequest in before it)
    if f.net.iter().any(|l| l.split(' ').nth(1) == Some("out") && l.split(' ').nth(3) == Some("414")) {
        let req = upto.iter().flat_map(|f| &f.net).filter_map(|l| {
            let w: Vec<&str> = l.split(' ').collect();
            (w.len() == 5 && w[1] == "in" && w[3] == "22" && w[4].get(24..28) == Some("021a")).then(|| w[4].to_string())
        }).last();
        if let Some(h) = req {
            let b: Vec<u8> = (0..h.len() / 2).filter_map(|k| u8::from_str_radix(&h[2 * k..2 * k + 2], 16).ok()).collect();
            out.push(crate::lan::NetAnswer::InfoRequest(i32::from_le_bytes(b[14..18].try_into().unwrap()), i32::from_le_bytes(b[18..22].try_into().unwrap()), None));
        }
    }
    // (lane n8) the master's Game Signal at its handler ([net] F msg in Game Signal .. HEX: the packet as
    // the handler reads it -- the database, the argument, the signal, the side, the slot, the flag)
    for l in f.net.iter().filter(|l| l.contains(" msg in Game Signal ")) {
        let hex = l.rsplit(' ').next().unwrap_or("");
        let b: Vec<u8> = (0..hex.len() / 2).filter_map(|k| u8::from_str_radix(&hex[2 * k..2 * k + 2], 16).ok()).collect();
        if b.len() >= 16 {
            let mut m_0 = [0u8; 5];
            m_0.copy_from_slice(&b[..5]);
            out.push(crate::lan::NetAnswer::GameSignal(net::app::GameSignal {
                m_0,
                pad5: net::wire::Pad([0; 3]),
                m_8: i32::from_le_bytes([b[8], b[9], b[10], b[11]]),
                m_c: b[12],
                m_d: b[13],
                m_e: b[14],
                m_f: b[15],
                m_10: b.get(16).copied().unwrap_or(0),
                pad11: net::wire::Pad([0; 3]),
            }));
        }
    }
    // the link seen up at the call before the one that answers done (the machine's Finish)
    for (k, _) in init.iter().enumerate() {
        out.push(crate::lan::NetAnswer::LinkUp(up_next && k + 1 == init.len()));
    }
    out
}

/// (lane n9) The frame's `[net]` lines taken in by the session's receiving half (`net::recv::Feed`: the
/// datagrams at RT's reads, decoded with the session's keys): what DME hands the game, as the menus hear it.
fn feed_answers(feed: &mut net::recv::Feed, f: &Frame) -> Vec<crate::lan::NetAnswer> {
    use crate::lan::NetAnswer as A;
    use net::recv::Event as E;
    let mut out = vec![];
    for l in &f.net {
        let mine = feed.rx.my_client;
        let got = feed.line(&format!("[net] {l}"));
        // this console's DME client index, as its own records name it
        if let Some(c) = feed.rx.my_client.filter(|&c| Some(c) != mine) {
            out.push(A::MyClient(c));
        }
        let Some((_, events)) = got else { continue };
        for e in events {
            match e {
                E::Msg(net::app::Msg::LanGameInfo(i)) => out.push(A::GameInfo(i)),
                E::Msg(net::app::Msg::LanInfoRequest(q)) => out.push(A::InfoRequest(q.m_0, q.m_4, Some(feed.rx.valid_clients()))),
                E::Msg(net::app::Msg::GameSignal(p)) => out.push(A::GameSignal(p)),
                E::ClientConnects { client } => out.push(A::ClientConnects { client, flags: 0 }),
                E::ClientJoins { client, valid } => out.push(A::ClientJoins { client, valid }),
                E::Create { client, index } | E::Update { client, index, field: _ } if feed.rx.objects.contains_key(&index) => {
                    let o = &feed.rx.objects[&index];
                    let field = match e {
                        E::Update { field, .. } => Some(field),
                        _ => None,
                    };
                    out.push(A::Object { class: o.class, client, index, field, data: o.data.clone() });
                }
                E::Free { index } => out.push(A::Free { index }),
                _ => {}
            }
        }
    }
    out
}
