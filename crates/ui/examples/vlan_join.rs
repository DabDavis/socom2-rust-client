//! (lane n10) The live harness with GENERATED datagrams (docs/lan-lane-scope.md N3 item 6): lane n9's vlan_peer
//! (`net::vlan`, instance 1 on socom-port's virtual LAN) with the joiner's own front end in the loop. The Rust front
//! end runs instance 1's record (`ui::replay::run_live`: its pad, frame times and keyboard the record's) in lockstep
//! with the live port, its datagrams the ones the port delivers now (each checked against the record's), and the
//! LOBBY's datagrams the joiner sends are made here rather than replayed:
//!   - the refresh broadcasts (RefreshGameList's `LanSend::Refresh` -> `net::lobby::refresh`), out at the field
//!     after the frame's start (`func_00616DA0`'s `rt_comm_send_to` is called at the frame's first field);
//!   - the info requests (DME's answer to a host's ServerResponse -> `net::lobby::info_request(port, ip)`), out at
//!     the field after RT reads the answer -- the reads are the socket's queue in arrival order, their instants
//!     the record's `call sceBInetRecvFrom` lines (RT's read schedule: the port's game timing, taken).
//! Every other datagram of instance 1 is the record's, at its field -- unless MODE is `dme`: then every connected
//! datagram comes from `net::send::Sender` run live (the record's game-level lines -- `field out`, `msg out`,
//! `time net`, RT's send and read instants -- with the datagrams the live port delivers as its input): RT's framing,
//! the seal, acks, pings, the object updates and application messages generated; what `net::send` takes (the key
//! exchange's RNG words, DME's and rt_p2p's own records, retransmissions) the record's bytes, counted by kind. Past
//! the front end's record (dlgLoad) the peer goes on.
//! (lane n11) In `dme` the joiner's DME and rt_p2p records are made by `net::client` (the tags, the ready, the
//! connect's, the join's, the ClientStates and ClientUpdates, the full updates -- the persona's bytes the Rust front
//! end's, `LanSend::Objects`); `dme-own` also makes the persona's field updates from the front end's bytes
//! (`LanSend::Persona`, `Sender::own_fields`), the record's `field out` lines for it the comparison.
//! Usage: `vlan_join DIR RECORD [lobby|dme|dme-own]` (DIR the port's PLAT_NET_LAN directory, instance 0 listening on DIR/lan.sock;
//! RECORD instance 1's run.log, PLAT_ZANIM_TRACE=4). Prints what the port sent as `[net] F in ...` lines on stdout,
//! a summary on stderr.
use std::collections::{BTreeMap, VecDeque};
use std::os::unix::net::UnixStream;

use net::vlan::{Dgram, Peer};
use ui::fe::record::{Frame, parse};

const ME: [u8; 4] = [10, 0, 0, 2];

/// The kinds made here: a refresh broadcast (18 bytes to .255) and an info request (22 bytes, id 0x021a).
fn generated_kind(d: &Dgram) -> Option<&'static str> {
    if d.dst[3] == 255 && d.data.len() == 18 {
        Some("refresh")
    } else if d.data.len() == 22 && d.data[12..14] == [2, 0x1a] {
        Some("info request")
    } else {
        None
    }
}

fn hexs(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn ip(a: [u8; 4]) -> String {
    format!("{}.{}.{}.{}", a[0], a[1], a[2], a[3])
}

/// (MODE dme) The send side run live.
struct Live {
    sender: net::send::Sender,
    events: Vec<(net::record::Event, Option<u32>)>,
    at: usize,
    outs: VecDeque<net::record::Line>,
    ins: VecDeque<net::record::Line>,
    /// What went out, by how it was come by.
    how: BTreeMap<&'static str, usize>,
}

struct Harness {
    peer: Peer<UnixStream>,
    send: Option<Live>,
    /// The record's instance-1 datagrams out, by field (the generated kinds left out).
    replayed: BTreeMap<u32, Vec<Dgram>>,
    /// The record's generated-kind datagrams, by field (the comparison).
    want: BTreeMap<u32, Vec<Dgram>>,
    /// What this side made, by the field it goes out at.
    made: BTreeMap<u32, Vec<Dgram>>,
    /// The lobby's datagrams made here, as made (the comparison).
    lobby: Vec<(u32, Dgram)>,
    /// The port's datagrams received and not yet handed to a frame, by field.
    live: BTreeMap<u32, VecDeque<Dgram>>,
    /// The socket's queue: datagrams delivered and not yet read by RT.
    queue: VecDeque<Dgram>,
    /// The next field to receive; the field received whose answer is held until the frame ran.
    next: u32,
    held: Option<u32>,
    sent_upto: u32,
    port_done: bool,
    /// Counts: datagrams received, equal to the record's; sent; late generated ones.
    got: usize,
    same_in: usize,
    diff_in: Vec<String>,
    sent: usize,
    late: Vec<String>,
    /// (lane n11) Objects the front end made and handed the send side.
    objects: usize,
}

impl Harness {
    fn recv_one(&mut self) {
        match self.peer.recv().expect("the port's list") {
            None => self.port_done = true,
            Some((field, ds)) => {
                for d in &ds {
                    println!("[net] {field} in {}:{}>{}:{} {} {}", ip(d.src), d.sport, ip(d.dst), d.dport, d.data.len(), hexs(&d.data));
                }
                self.got += ds.len();
                self.next = field + 1;
                self.held = Some(field);
                if let Some(l) = self.send.as_mut() {
                    // the live datagrams, the send side's input (its events run when this field's answer goes out:
                    // `run_sender`, after the frame that took them in -- the game's calls of that frame first)
                    for d in &ds {
                        let e = |a: [u8; 4], p: u16| format!("{}:{p}", ip(a));
                        l.ins.push_back(net::record::Line { field, dir: net::record::Dir::In, src: e(d.src, d.sport), dst: e(d.dst, d.dport), bytes: d.data.clone() });
                    }
                }
                self.live.entry(field).or_default().extend(ds);
            }
        }
    }

    /// (MODE dme) The send side's events through `field`, its datagrams for that field made.
    fn run_sender(&mut self, field: u32) {
        if let Some(mut l) = self.send.take() {
            while l.at < l.events.len() && l.events[l.at].0.field() <= field {
                let (ev, t) = &l.events[l.at];
                l.sender.event(ev, &mut l.outs, &mut l.ins, *t);
                l.at += 1;
            }
            for w in std::mem::take(l.sender.wire.as_mut().unwrap()) {
                let mut g = Dgram::from_line(&w.line).expect("an address");
                g.data = w.bytes;
                if generated_kind(&g).is_some() {
                    continue; // the lobby's: the front end's (below)
                }
                *l.how.entry(w.how).or_default() += 1;
                let f = w.line.field;
                if f < field {
                    self.late.push(format!("{} datagram for field {f} made at {field}", w.how));
                }
                self.made.entry(f.max(field)).or_default().push(g);
            }
            self.send = Some(l);
        }
    }

    fn send_held(&mut self) {
        let Some(field) = self.held.take() else { return };
        self.run_sender(field);
        let mut mine = self.replayed.remove(&field).unwrap_or_default();
        mine.extend(self.made.remove(&field).unwrap_or_default());
        self.sent += mine.len();
        if self.peer.send(field, &mine).is_err() {
            self.port_done = true;
        }
        self.sent_upto = field;
    }

    /// Exchange every field through `upto`, the last one's answer held.
    fn exchange_to(&mut self, upto: u32) {
        while !self.port_done && self.next <= upto {
            self.send_held();
            if self.port_done {
                break;
            }
            self.recv_one();
        }
    }

    fn make(&mut self, field: u32, data: Vec<u8>, dst: [u8; 4], what: &str) {
        if field <= self.sent_upto && self.held != Some(field) {
            self.late.push(format!("{what} for field {field} (sent through {})", self.sent_upto));
        }
        let d = Dgram { src: ME, dst, sport: 3658, dport: 3658, data };
        self.lobby.push((field, d.clone()));
        self.made.entry(field).or_default().push(d);
    }
}

impl ui::replay::Live for Harness {
    fn before(&mut self, i: usize, frames: &[Frame]) -> Frame {
        let a = if i == 0 { frames[0].field.saturating_sub(2) } else { frames[i - 1].field };
        // through the field after the frame's start -- or, for a frame that spins fields inside one call (DME's
        // blocking connect: no menu sends there), through its last datagram's
        let last_in = frames[i].net.iter().filter_map(|l| {
            let w: Vec<&str> = l.splitn(3, ' ').collect();
            (w.len() == 3 && w[1] == "in").then(|| w[0].parse::<u32>().ok()).flatten()
        }).max();
        self.exchange_to(last_in.map_or(a + 1, |x| x.max(a + 1)));
        let mut f = frames[i].clone();
        let mut reads = vec![];
        for l in f.net.iter_mut() {
            let w: Vec<&str> = l.split(' ').collect();
            if w.len() == 5 && w[1] == "in" {
                let field: u32 = w[0].parse().unwrap_or(0);
                match self.live.get_mut(&field).and_then(|q| q.pop_front()) {
                    Some(d) => {
                        let rec = format!("{}:{}>{}:{} {} {}", ip(d.src), d.sport, ip(d.dst), d.dport, d.data.len(), hexs(&d.data));
                        if rec == format!("{} {} {}", w[2], w[3], w[4]) {
                            self.same_in += 1;
                        } else if self.diff_in.len() < 8 {
                            self.diff_in.push(format!("field {field}: live {rec}, record {}", &l[w[0].len() + 4..]));
                        }
                        *l = format!("{field} in {rec}");
                        self.queue.push_back(d);
                    }
                    None => {
                        if self.diff_in.len() < 8 {
                            self.diff_in.push(format!("field {field}: the record's {l} never came"));
                        }
                    }
                }
            } else if let Some(r) = l.split(" call sceBInetRecvFrom(").nth(1) {
                // RT reads the socket's next datagram (the instant the record's)
                let n: usize = r.split("-> ").nth(1).and_then(|x| x.split(' ').next()).and_then(|x| x.parse().ok()).unwrap_or(0);
                if let Some(d) = self.queue.pop_front() {
                    assert_eq!(d.data.len(), n, "the socket's queue at {l}");
                    reads.push((w[0].parse::<u32>().unwrap_or(0), d));
                }
            }
        }
        // DME's answer to a host's ServerResponse: the info request, out after the read
        for (field, d) in reads {
            if d.data.len() == 22 && d.data[12..14] == [0, 0x14] {
                let port = i32::from_le_bytes(d.data[14..18].try_into().unwrap());
                let addr = i32::from_le_bytes(d.data[18..22].try_into().unwrap());
                let q = net::lobby::info_request(addr, port).expect("the info request");
                self.make(field + 1, q, d.src, "info request");
            }
        }
        f
    }

    fn after(&mut self, i: usize, frames: &[Frame], sent: &[ui::lan::LanSend]) {
        let a = if i == 0 { frames[0].field.saturating_sub(2) } else { frames[i - 1].field };
        for s in sent {
            if *s == ui::lan::LanSend::Refresh {
                self.make(a + 1, net::lobby::refresh().expect("the refresh"), [10, 0, 0, 255], "refresh");
            }
            // (lane n11) CreateLocalPersona's objects from the Rust front end: DME sends them whole (the persona's
            // m_c is the blather's index, DME's next free after the persona's)
            // The blather is not handed in: its ten UI variables (MPLOCALSOP1-5, MPTAUNTMSG1-5) are a design's
            // PERSISTENT UIVARs (RUN/UI/READERC.ZAR) the Rust front end has not loaded on this path -- its bytes stay
            // the record's.
            if let (ui::lan::LanSend::Objects { persona, .. }, Some(l)) = (s, self.send.as_mut()) {
                let mut persona = persona.clone();
                let next = l.sender.client.as_ref().map_or(0, |c| c.next_index());
                persona[0xc..0xe].copy_from_slice(&(next + 1).to_le_bytes());
                l.sender.objects.push((1, b"PersonaObject".to_vec(), persona, None));
                self.objects += 1;
            }
            if let (ui::lan::LanSend::Persona(p), Some(l)) = (s, self.send.as_mut()) {
                let mut p = p.clone();
                let c = l.sender.client.as_ref();
                let blather = c.and_then(|c| c.object(2, b"BlatherObject")).map_or(c.map_or(0, |c| c.next_index() + 1), |o| o.index);
                p[0xc..0xe].copy_from_slice(&blather.to_le_bytes());
                l.sender.set_object(1, b"PersonaObject", &p);
            }
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (dir, rec) = (&a[1], &a[2]);
    let dme = a.get(3).is_some_and(|m| m == "dme" || m == "dme-own");
    // (lane n11) `dme-own`: the persona's field updates DME's pass over the Rust front end's bytes, not the record's
    // `field out` lines (which become the comparison)
    let own = a.get(3).is_some_and(|m| m == "dme-own");
    let log = String::from_utf8_lossy(&gamez::runlog::read(rec).expect("the peer's record")).into_owned();
    let frames = parse(&log);
    let (mut replayed, mut want): (BTreeMap<u32, Vec<Dgram>>, BTreeMap<u32, Vec<Dgram>>) = Default::default();
    for l in log.lines() {
        if let Some(d) = net::record::datagram(l).filter(|d| d.dir == net::record::Dir::Out) {
            let g = Dgram::from_line(&d).expect("an address");
            if generated_kind(&g).is_some() {
                want.entry(d.field).or_default().push(g);
            } else if !dme {
                replayed.entry(d.field).or_default().push(g);
            }
        }
    }
    let fe = ui::fe::Frontend::from_disc(&|| oracle::disc().map(gamez::files::Files::new)).expect("the front end's data");
    let key = {
        let mut disc = oracle::disc().expect("the disc");
        let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
        net::crypt::KeyPair::software(|va, n| ovl.zsealetc.at(va, n).map(|s| s.to_vec()))
    };
    let send = dme.then(|| {
        let events: Vec<net::record::Event> = log.lines().filter_map(net::record::event).collect();
        let outs = events
            .iter()
            .filter_map(|e| if let net::record::Event::Datagram(l) = e { (l.dir == net::record::Dir::Out).then(|| l.clone()) } else { None })
            .collect();
        let mut sender = net::send::Sender::new(key.clone().expect("the software key"));
        sender.wire = Some(vec![]);
        sender.own_fields = own;
        Live { sender, events: net::send::timed(&events), at: 0, outs, ins: VecDeque::new(), how: BTreeMap::new() }
    });
    let path = format!("{dir}/lan.sock");
    let sock = (0..1200)
        .find_map(|_| {
            UnixStream::connect(&path).ok().or_else(|| {
                std::thread::sleep(std::time::Duration::from_millis(100));
                None
            })
        })
        .expect("instance 0 never listened");
    let want_all = want.clone();
    let mut h = Harness {
        peer: Peer { sock },
        send,
        replayed,
        want,
        made: BTreeMap::new(),
        lobby: vec![],
        live: BTreeMap::new(),
        queue: VecDeque::new(),
        next: 0,
        held: None,
        sent_upto: 0,
        port_done: false,
        got: 0,
        same_in: 0,
        diff_in: vec![],
        sent: 0,
        late: vec![],
        objects: 0,
    };
    let r = ui::replay::run_live(fe, &frames, "dlgIntroScreen.rdr", usize::MAX, false, key, Some(&mut h)).expect("the boot screen");
    eprintln!("vlan_join: the front end {} of {} frames held, refused {:?}", r.frames_same, r.frames, r.refused);
    // past the front end's record: the record's datagrams (and anything made but not yet sent)
    loop {
        h.send_held();
        if h.port_done {
            break;
        }
        h.recv_one();
        if h.port_done {
            break;
        }
    }
    let _ = &h.want;
    let left: usize = h.replayed.values().map(Vec::len).sum::<usize>() + h.made.values().map(Vec::len).sum::<usize>();
    eprintln!(
        "vlan_join: {} fields to {}, {} datagrams sent, {} received ({} equal to the record's in the front end's frames), {left} not sent",
        h.sent_upto, h.next, h.sent, h.got, h.same_in
    );
    if let Some(l) = &h.send {
        eprintln!("vlan_join: the send side's datagrams by how they were come by: {:?}", l.how);
        let r = &l.sender.report;
        eprintln!(
            "vlan_join: made by DME's/rt_p2p's state machines: {:?}; opaque bytes carried {}; the game's calls' instants {:?}; objects from the front end {} ({} not taken up); own objects' field updates made {}, the record's {}, equal {}",
            r.made, r.opaque_carried, r.instants, h.objects, l.sender.objects.len(), r.own_fields.0, r.own_fields.1, r.own_fields.2
        );
        for d in l.sender.report.divergences.iter().take(3) {
            eprintln!("  send side DIVERGED: {d}");
        }
    }
    for d in &h.diff_in {
        eprintln!("  received differs: {d}");
    }
    for l in &h.late {
        eprintln!("  LATE: {l}");
    }
    // the generated datagrams against the record's of the same kinds, field and bytes
    let flat = |m: &BTreeMap<u32, Vec<Dgram>>| -> Vec<(u32, Dgram)> { m.iter().flat_map(|(f, v)| v.iter().map(move |d| (*f, d.clone()))).collect() };
    let (mine, port) = (h.lobby.clone(), flat(&want_all));
    let same = mine.iter().zip(&port).take_while(|(x, y)| x == y).count();
    eprintln!("vlan_join: generated {} lobby datagrams, the record's {}: {same} equal (field, addresses, bytes) in order", mine.len(), port.len());
    for (x, y) in mine.iter().zip(&port).skip(same).take(1) {
        eprintln!("  first differs: made {} {:?} {}, record {} {:?} {}", x.0, generated_kind(&x.1), hexs(&x.1.data), y.0, generated_kind(&y.1), hexs(&y.1.data));
    }
}
