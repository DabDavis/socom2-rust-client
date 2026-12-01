//! (lane n14) The read census held offline: `fe_clock RECORD CENSUS` replays a LAN clock record's front end (as
//! `vlan_join` does, the record's datagrams in place of a live port), takes each frame's scheduler visits from the Rust
//! front end, and steps `net::census` from update to update: every update whose reads are all modelled is MADE (the
//! frames' blanks, zVid_Swap's and the scheduler's timer reads, RT's local reads and metric updates, the datagrams RT
//! read and sent), the others taken from CENSUS (lane n14's census.py over the same record, `PLAT_NET_CLOCK=2`) by
//! name. Each update's tNow read and net time are compared with the record's.
use std::collections::BTreeMap;
use ui::fe::record::{Frame, parse};

struct Probe {
    last: u64,
    out: Vec<(u32, u64)>,
}

impl ui::replay::Live for Probe {
    fn before(&mut self, i: usize, frames: &[Frame]) -> Frame {
        frames[i].clone()
    }
    fn after(&mut self, _i: usize, _frames: &[Frame], _sent: &[ui::lan::LanSend], _in_update: usize) {}
    fn reads(&mut self, i: usize, v: u64) {
        let _ = i;
        self.out.push((0, v - self.last));
        self.last = v;
    }
}

/// The sources the model makes; any other in an update's census makes it taken.
const MODELLED: [&str; 8] = ["rt_local", "rt_elapsed", "rt_metric", "sched", "zvid", "voice", "voice_dc0", "voice_c20"];

/// RT's datagrams and DME's milestones in one update's interval of the record.
#[derive(Clone, Copy, Debug, Default)]
struct Ev {
    lobby_reads: u32,
    voice_reads: u32,
    conn_reads: u32,
    unc_sends: u32,
    conn_sends: u32,
    spin_fields: u32,
    host_connect: bool,
}

/// The LAN lobby's unconnected datagrams (refresh, server response, info request, game info).
fn lobby(b: &[u8]) -> bool {
    b.len() >= 14 && matches!((b[12], b[13]), (0, 0x13) | (0, 0x14) | (2, 0x1a) | (2, 0x1b))
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (rec, cen) = (&a[1], &a[2]);
    let log = String::from_utf8_lossy(&gamez::runlog::read(rec).expect("the record")).into_owned();
    let census = net::census::parse(&std::fs::read_to_string(cen).expect("the census"));
    let frames = parse(&log);
    let fe = ui::fe::Frontend::from_disc(&|| oracle::disc().map(gamez::files::Files::new)).expect("the front end's data");
    let key = {
        let mut disc = oracle::disc().expect("the disc");
        let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
        net::crypt::KeyPair::software(|va, n| ovl.zsealetc.at(va, n).map(|s| s.to_vec()))
    };
    let mut p = Probe { last: 0, out: vec![] };
    let k = frames.iter().position(|f| f.screens.iter().any(|s| s == "dlgIntroScreen.rdr")).expect("the boot screen");
    let r = ui::replay::run_live(fe, &frames, "dlgIntroScreen.rdr", usize::MAX, false, key, Some(&mut p)).expect("the boot screen");
    eprintln!("fe_clock: the front end {} of {} frames held", r.frames_same, r.frames);
    // each frame's field and tasks visited
    let fr: Vec<(u32, u64)> = p.out.iter().enumerate().map(|(j, (_, v))| (frames[k + j].field, *v)).collect();
    let last_fe = fr.last().map_or(0, |x| x.0);
    // the record's boot lines and RT's datagrams between updates
    let (mut first, mut base, mut gap) = (None, None, None);
    let mut ev: Vec<Ev> = vec![Ev::default()];
    let mut queue: std::collections::VecDeque<Vec<u8>> = Default::default();
    // RT's sends in order (an `rt_comm_send_to` call is the next `out` line's datagram, which prints a field later)
    let mut outs: std::collections::VecDeque<Vec<u8>> =
        log.lines().filter_map(net::record::datagram).filter(|d| d.dir == net::record::Dir::Out).map(|d| d.bytes).collect();
    for l in log.lines() {
        if let Some(r) = l.strip_prefix("[clock] ") {
            let w: Vec<&str> = r.split(' ').collect();
            let v = |key: &str| w.iter().position(|x| *x == key).and_then(|i| w.get(i + 1)).and_then(|x| x.parse::<i64>().ok());
            match w.get(1) {
                Some(&"cop0") if w[2] == "1" => first = v("ns"),
                Some(&"cop0") if first.is_some() && gap.is_none() => gap = v("ns"),
                Some(&"rtbase") => base = v("l"),
                _ => {}
            }
            continue;
        }
        let Some(r) = l.strip_prefix("[net] ") else { continue };
        let (f, rest) = r.split_once(' ').unwrap_or(("", ""));
        if f.parse::<u32>().is_err() {
            continue;
        }
        let e = ev.last_mut().unwrap();
        if rest.starts_with("time net ") {
            ev.push(Ev::default());
        } else if let Some(d) = net::record::datagram(l) {
            let unc = d.bytes.len() >= 8 && d.bytes[4..8] == [0, 0, 0, 0];
            let _ = unc;
            if d.dir == net::record::Dir::In {
                queue.push_back(d.bytes);
            }
        } else if rest.starts_with("call rt_comm_send_to(") {
            let b = outs.pop_front().expect("the send's datagram");
            if b[4..8] == [0, 0, 0, 0] {
                e.unc_sends += 1;
            } else {
                e.conn_sends += 1;
            }
        } else if let Some(x) = rest.strip_prefix("call sceBInetRecvFrom(") {
            if x.split("-> ").nth(1).and_then(|y| y.split(' ').next()).and_then(|y| y.parse::<u32>().ok()).unwrap_or(0) > 0 {
                let b = queue.pop_front().expect("a datagram RT read");
                if b[4..8] != [0, 0, 0, 0] {
                    e.conn_reads += 1;
                } else if lobby(&b) {
                    e.lobby_reads += 1;
                } else {
                    e.voice_reads += 1;
                }
            }
        } else if rest == "spin field" {
            e.spin_fields += 1;
        } else if rest.contains("NetHostPeerToPeer") {
            e.host_connect = true;
        }
    }
    let (first, base, gap) = (first.expect("RT's first read"), base.expect("RT's base"), gap.expect("the boot's gap read"));
    let mut c = net::census::Census::new(first, base);
    c.rt_read_at(gap);
    // rt_comm_metric_init: in the gap read's frame, three reads after it (the seed's, DME's starts)
    c.metric_init_at(gap + 3 * net::clock::READ_NS);
    let mut nt = net::clock::NetTime::default();
    let (mut same_ns, mut same_t, mut dme_set, mut wrong, mut n) = (0, 0, 0, 0, 0);
    let mut why_all: BTreeMap<String, u64> = BTreeMap::new();
    let mut prev: Option<&net::census::Interval> = None;
    for (i, iv) in census.iter().enumerate() {
        if iv.field > last_fe {
            break;
        }
        n += 1;
        let step = match prev {
            None => c.first(iv.tnow_ns.expect("the first tNow")),
            Some(pv) => {
                let tasks: u64 = fr.iter().filter(|(f, _)| pv.field < *f && *f <= iv.field).map(|x| x.1).sum();
                let nframes = fr.iter().filter(|(f, _)| pv.field < *f && *f <= iv.field).count() as u32;
                let e = ev.get(i).copied().unwrap_or_default();
                // the menus' unconnected sends come after the update before; a lobby read answered at once (the info
                // request: a server response read) is DME's, in the update
                let replies = e.unc_sends.min(e.lobby_reads);
                let b = net::census::Between {
                    vsyncs: iv.field - pv.field,
                    frames: nframes,
                    tasks: tasks as u32,
                    sends: e.unc_sends - replies,
                    reads: e.lobby_reads + e.voice_reads,
                    replies,
                    voice_reads: e.voice_reads,
                };
                let mut other: Vec<(String, u32)> = iv.reads.iter().filter(|(k, _)| !MODELLED.contains(&k.as_str())).map(|(k, v)| (k.clone(), *v)).collect();
                if e.conn_reads + e.conn_sends > 0 {
                    other.push(("connected datagrams (rt_udp's flush, receive, acks)".into(), e.conn_reads + e.conn_sends));
                }
                if e.spin_fields > 0 {
                    other.push(("DME's blocking wait (connect, join)".into(), e.spin_fields));
                }
                if other.is_empty() && iv.vsyncs == b.vsyncs && iv.spins == 0 {
                    let save = c.clone();
                    let s = c.update(&b);
                    if Some(s.tnow_ns) != iv.tnow_ns {
                        wrong += 1;
                        if wrong <= 10 {
                            println!("update {} (field {}) voice {} conn {}: made tNow {} ({:+} us), record {:?}; {:?}; census {:?}", i, iv.field, save.voice, save.conn, s.tnow_ns, (s.tnow_ns - iv.tnow_ns.unwrap_or(0)) / 1000, iv.tnow_ns, b, iv.reads);
                        }
                        // go on from the record's
                        c = save;
                        let r = (iv.tnow_ns.unwrap() - pv.tnow_ns.unwrap() - iv.vsyncs as i64 * net::clock::FIELD_NS) / net::clock::READ_NS;
                        c.update_taken(r, iv.vsyncs, 0, iv.after.unwrap_or(3), iv.get("rt_metric") > 0, &[("model wrong", 1)])
                    } else {
                        s
                    }
                } else {
                    for (k, v) in &other {
                        *why_all.entry(k.clone()).or_default() += 1;
                        let _ = v;
                    }
                    if iv.vsyncs != b.vsyncs {
                        *why_all.entry("spin fields".into()).or_default() += 1;
                    }
                    let r = (iv.tnow_ns.unwrap() - pv.tnow_ns.unwrap() - iv.vsyncs as i64 * net::clock::FIELD_NS - iv.spins as i64 * net::clock::SPIN_NS) / net::clock::READ_NS;
                    let why: Vec<(&str, u32)> = other.iter().map(|(k, v)| (k.as_str(), *v)).collect();
                    c.update_taken(r, iv.vsyncs, iv.spins, iv.after.unwrap_or(3), iv.get("rt_metric") > 0, &why)
                }
            }
        };
        if Some(step.tnow_ns) == iv.tnow_ns {
            same_ns += 1;
        }
        // DME's milestones, from the update after: the host's NetHostPeerToPeer (the voice library up and joined, the
        // endpoint's timer), a connection's first datagram read (rt_udp's timers), the joiner's connect and join spins
        let e = ev.get(i).copied().unwrap_or_default();
        if e.host_connect {
            (c.voice, c.conn) = (3, 1);
        }
        if e.conn_reads > 0 && c.conn == 1 {
            c.conn = 4;
        }
        // a blocking wait's spin fields can run into the next update's interval: an episode starts after an update
        // with none
        let episode = e.spin_fields > 0 && i > 0 && ev.get(i - 1).is_none_or(|p| p.spin_fields == 0);
        if episode {
            if c.voice == 0 {
                (c.voice, c.conn) = (2, 4);
            } else {
                c.voice = 3;
            }
        }
        nt.update(step.local);
        if nt.current as u32 == iv.time {
            same_t += 1;
        } else {
            dme_set += 1;
            nt.reset(iv.time as i32);
        }
        prev = Some(iv);
    }
    println!(
        "fe_clock: {n} updates in the front end: {} made, {} taken ({wrong} of the made wrong); tNow equal {same_ns}; net time equal {same_t}, set by DME (taken) {dme_set}",
        c.made - wrong,
        c.taken_updates
    );
    println!("  taken: updates with each source {why_all:?}");
}
