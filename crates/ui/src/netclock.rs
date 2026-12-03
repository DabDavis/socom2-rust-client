//! (lane n14) DME's net time from the front end's own frames: `net::census` driven update by update. The model
//! makes each update's tNow from what this side knows -- the frames' fields and the scheduler's tasks visited
//! (`Zanim::sched_visits`, given per frame), zVid_Swap's pair a frame, RT's reads and metric, the datagrams RT read
//! and sent (the record's `call` lines: in lockstep they are the live port's instants too), the voice library's and
//! the connections' per-update reads from DME's milestones -- and `net::clock::NetTime` the net time over it.
//!
//! Taken from a clock record (socom-port `PLAT_NET_CLOCK=2`, lane n14's census.py: `CENSUS`), each by name: the boot
//! (RT's start and base, the read after the boot's 61 s gap, the first update -- the intro movies' `CMPEG::IdleTick`
//! reads), an update with reads the model does not make (rt_udp's flush/receive/acks of connected datagrams, DME's
//! ping answers, a blocking wait's spin, the voice library's rarer paths), and the net time DME sets itself
//! (JoinAccept's, the session master's ping re-bases).
use net::census::{Between, Census, Interval};
use net::clock::{FIELD_NS, NetTime, READ_NS, SPIN_NS};
use net::rtconn::{ConnUpdate, Rd};
use std::collections::{BTreeMap, VecDeque};

/// The census sources the model makes; any other in an update's census makes it taken.
pub const MODELLED: [&str; 8] = ["rt_local", "rt_elapsed", "rt_metric", "sched", "zvid", "voice", "voice_dc0", "voice_c20"];

/// (lane n16) The census sources rt_udp's connection model makes.
/// (lane n19) and DME's connection callback on a peer's p2p Ready (`func_0061D7A8`).
pub const CONN_SRC: [&str; 6] = ["flush", "flush_start", "recv", "ack", "ping", "other:func_0061D7A8"];

/// RT's datagrams and DME's milestones in one update's interval (between two `time net` lines).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ev {
    /// (lane n16) RT's reads in order, as RT tells them apart.
    pub rd: Vec<Rd>,
    /// (lane n16) The record's sends: the clock at each, its header's flags and sequence, whether connected, and
    /// (decoded, given the key) 1 a DME ping request, 2 a ping answer.
    pub sends: Vec<(i64, u8, u32, bool, u8)>,
    /// (lane n16) The record's datagrams carrying DME's and rt_p2p's own records (not pings, field updates or
    /// application messages): the clock at the send, RT's type, the records queued before tNow (DME's answers at
    /// rt_p2p's poll) and after (the object pass's full updates); (lane n18) each one's payload length, in order.
    pub own: Vec<(i64, u8, Vec<(usize, u32)>, Vec<usize>)>,
    /// (lane n16) DME's own records queued in this update (by [`own_queues`]): RT's type, before tNow, (lane n18) the
    /// payload's length (RT joins by it: `nMaxPacket`, [`net::rtconn::MAX_PACKET`]).
    pub own_q: Vec<OwnQ>,
    /// (lane n17) The datagrams of DME's own records queued in this update and sent in a later one (RT's type): a
    /// taken update leaves them in the ring unsent; (lane n18) with their payload's length.
    pub own_later: Vec<(u8, usize)>,
    /// (lane n19) RT's key answers queued in this update and sent in a later one (their sequence): the accepting end's
    /// key (`func_00640B70` -> `func_0063FA28`, after its read of the peer's key) -- a reliable message that sets no
    /// awaited sequence.
    pub key_later: Vec<u32>,
    /// (lane n18) The application messages zNetFlushMessages hands DME at this update's start, before L1 (RT's type, the
    /// payload's length): queued by the game in the interval before.
    pub start_msgs: Vec<(u8, usize)>,
    /// (lane n18) Application messages queued in this update and sent in a later one (RT's type, the payload's length):
    /// a taken update leaves them in the ring before DME's own (zNetFlushMessages runs first).
    pub msg_later: Vec<(u8, usize)>,
    /// (lane n16) The object pass's payloads (`field out`): RT's type and length.
    pub post: Vec<(u8, usize)>,
    /// (lane n16) Application messages (`msg out`) in the interval -- (lane n18) those sent at once (`now`).
    pub msgs: u32,
    /// (lane n16) The record's reads with the clock at each (a taken update's state follows them).
    pub rd_rec: Vec<(i64, Rd)>,
    pub lobby_reads: u32,
    pub voice_reads: u32,
    pub conn_reads: u32,
    pub unc_sends: u32,
    pub conn_sends: u32,
    pub spin_fields: u32,
    pub host_connect: bool,
    /// (lane n18) The net time of DME's first update after NetHostPeerToPeer (the call runs updates of its own, with
    /// no `time net` line: the host's first 3 s round is there).
    pub host_round: Option<u32>,
    /// (lane n18) DME's ping requests sent in the interval: the clock at the send and the request's time
    /// (`CurrentNetTime` there -- the round's `data_00651184`).
    pub ping_req: Vec<(i64, u32)>,
    /// (lane n18) The update's local reads (the record's `[clock] F update` line).
    pub locals: Vec<i64>,
}

/// (lane n18) The update's tNow from the record: NetUpdate's second local read -- unless DME's own ping requests
/// (`func_006192A0` at rt_p2p's poll: the master's NewClient sends three) read `nSent` between L1 and tNow, each a
/// few us after its send. The census takes the second read (the host's 7795: the first ping's `nSent`, 15 us early).
pub fn record_tnow(e: &Ev) -> Option<i64> {
    let reqs: Vec<i64> = e.sends.iter().filter(|x| x.3 && x.4 == 1).map(|x| x.0).collect();
    e.locals.iter().skip(1).copied().find(|&l| !reqs.iter().any(|&s| l > s && l - s <= 5_000 && !e.locals.iter().any(|&m| m > s && m < l)))
}

/// (lane n18) One of DME's own records queued in an update.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnQ {
    pub ty: u8,
    /// Queued at rt_p2p's poll (before tNow), else by the object pass.
    pub pre: bool,
    pub len: usize,
    /// At the poll: the update's reads handed to DME before it ([`net::rtconn::Disp::after`]).
    pub after: usize,
    /// DME's ping requests right after it (JoinAccept's three).
    pub pings: u32,
}

/// The LAN lobby's unconnected datagrams (refresh, server response, info request, game info).
fn lobby(b: &[u8]) -> bool {
    b.len() >= 14 && matches!((b[12], b[13]), (0, 0x13) | (0, 0x14) | (2, 0x1a) | (2, 0x1b))
}

/// (lane n16) A datagram RT read, as RT tells it apart (its clear header).
pub fn rd_of(b: &[u8]) -> Rd {
    if b.len() >= 8 && b[4..8] != [0, 0, 0, 0] {
        if b[0] & 0x60 == 0x20 { Rd::Ack } else { Rd::Data { flags: b[0], len: b.len() } }
    } else if lobby(b) {
        Rd::Lobby
    } else {
        Rd::Voice
    }
}

/// A record's RT events per update interval, and its boot lines (RT's first read, its base, the read after the
/// boot's gap).
pub fn events(log: &str, key: Option<&net::crypt::KeyPair>) -> (Vec<Ev>, Option<(i64, i64, i64)>) {
    let mut sess = key.map(|k| net::rt::Session::new(k.clone()));
    let mut kinds: VecDeque<(u8, Vec<(usize, u32)>, Vec<usize>, u32, u32)> = VecDeque::new();
    // (lane n16) the out datagrams' kinds first (an `out` line prints a field after its send's `call` line)
    for d in log.lines().filter_map(net::record::datagram) {
            // (lane n16) what DME put in it (decoded with the key)
        if d.dir == net::record::Dir::Out {
            let mut k = (0u8, Vec::new(), Vec::new(), 0u32, 0u32);
            if let Some(Ok(g)) = sess.as_mut().map(|s| s.decode(d.peer(), &d.bytes)) {
                match &g.body {
                    net::rt::Body::Dme(recs) => {
                        for r in recs {
                            // (lane n18) the record's bytes: what DME hands func_0063E928
                            let mut w = Vec::new();
                            let n = net::dme::write(std::slice::from_ref(r), &mut w).map(|_| w.len()).unwrap_or(0);
                            match r {
                                net::dme::Record::Dme(net::dme::Dme::Ping(p)) => {
                                    k.0 = if p.request != 0 { 1 } else { 2 };
                                    k.4 = p.time as u32;
                                }
                                net::dme::Record::Dme(net::dme::Dme::FullUpdate(_)) => k.2.push(n),
                                net::dme::Record::Dme(net::dme::Dme::FieldUpdate(_)) => {}
                                net::dme::Record::App(_) => k.3 += 1,
                                // (lane n18) the master's NewClient (`func_0061FE18`): JoinAccept, the delay value,
                                // then three ping requests -- after the record that follows the JoinAccept
                                _ => {
                                    let after_ja = matches!(recs.iter().take_while(|x| !std::ptr::eq(*x, r)).last(),
                                        Some(net::dme::Record::Dme(net::dme::Dme::JoinAccept(_))));
                                    k.1.push((n, if after_ja { 3 } else { 0 }));
                                }
                            }
                        }
                    }
                    net::rt::Body::P2p(_) => k.1.push((u16::from_le_bytes([d.bytes[2], d.bytes[3]]) as usize, 0)),
                    _ => {}
                }
            }
            if d.bytes.len() >= 8 && d.bytes[4..8] != [0, 0, 0, 0] {
                kinds.push_back(k);
            }
        } else if let Some(s) = sess.as_mut() {
            let _ = s.decode(d.peer(), &d.bytes);
        }
    }
    let (mut first, mut base, mut gap) = (None, None, None);
    let mut send_ns = None;
    let mut recv_ns = None;
    let mut ev = vec![Ev::default()];
    let mut queue: VecDeque<Vec<u8>> = VecDeque::new();
    let mut msgs: VecDeque<(usize, (u8, usize))> = VecDeque::new();
    let mut pending: Vec<(u8, usize)> = Vec::new();
    let mut key_read: Option<usize> = None;
    // an `rt_comm_send_to` call is the next `out` line's datagram (which prints a field later)
    let mut outs: VecDeque<Vec<u8>> =
        log.lines().filter_map(net::record::datagram).filter(|d| d.dir == net::record::Dir::Out).map(|d| d.bytes).collect();
    for l in log.lines() {
        if let Some(r) = l.strip_prefix("[clock] ") {
            let w: Vec<&str> = r.split(' ').collect();
            let v = |key: &str| w.iter().position(|x| *x == key).and_then(|i| w.get(i + 1)).and_then(|x| x.parse::<i64>().ok());
            match w.get(1) {
                Some(&"cop0") if w[2] == "1" => first = v("ns"),
                Some(&"cop0") if first.is_some() && gap.is_none() => gap = v("ns"),
                Some(&"rtbase") => base = v("l"),
                Some(&"send") => send_ns = v("ns"),
                Some(&"recv") => recv_ns = v("ns"),
                Some(&"update") => {
                    if let Some(e) = ev.last_mut()
                        && e.host_connect
                        && e.host_round.is_none()
                    {
                        e.host_round = w.get(2).and_then(|x| x.parse().ok());
                    }
                    if let (Some(e), Some(i)) = (ev.last_mut(), w.iter().position(|x| *x == "n")) {
                        e.locals = w[i + 2..].iter().filter_map(|x| x.split(':').next()?.parse().ok()).collect();
                    }
                }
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
            let start_msgs = std::mem::take(&mut pending);
            for &m in &start_msgs {
                msgs.push_back((ev.len(), m));
            }
            ev.push(Ev { start_msgs, ..Ev::default() });
        } else if let Some(d) = net::record::datagram(l) {
            if d.dir == net::record::Dir::In {
                queue.push_back(d.bytes);
            }
        } else if rest.starts_with("call rt_comm_send_to(") {
            let ns = send_ns.take().unwrap_or(0);
            match outs.pop_front() {
                Some(b) if b.len() >= 8 && b[4..8] == [0, 0, 0, 0] => {
                    e.unc_sends += 1;
                    e.sends.push((ns, b[0], 0, false, 0));
                }
                Some(b) if b.len() >= 12 => {
                    e.conn_sends += 1;
                    let k = kinds.pop_front().unwrap_or_default();
                    // the key exchange's datagram (`0x408000`: 64 bytes, the shared byte's top bit): 3
                    let kind = if b.len() == 80 && b[1] & 0x80 != 0 { 3 } else { k.0 };
                    e.sends.push((ns, b[0], u32::from_le_bytes(b[8..12].try_into().unwrap()), true, kind));
                    if kind == 1 {
                        e.ping_req.push((ns, k.4));
                    }
                    if !k.1.is_empty() || !k.2.is_empty() {
                        e.own.push((ns, b[0] & 7, k.1, k.2));
                    }
                    // (lane n19) the accepting end's key, queued at its read of the peer's (a first send only: a
                    // retransmission is the ring's own)
                    let seq = u32::from_le_bytes(b[8..12].try_into().unwrap());
                    if kind == 3
                        && let Some(u) = key_read.take()
                        && u + 1 < ev.len()
                    {
                        ev[u].key_later.push(seq);
                    }
                    // (lane n18) the application messages it carries, in the order they were queued
                    let at = ev.len() - 1;
                    for _ in 0..k.3 {
                        if let Some((u, m)) = msgs.pop_front()
                            && u < at
                        {
                            ev[u].msg_later.push(m);
                        }
                    }
                }
                _ => e.conn_sends += 1,
            }
        } else if rest.starts_with("field out ") || rest.starts_with("msg out ") {
            match net::record::event(l) {
                Some(net::record::Event::FieldOut { class, pairs, .. }) => {
                    if let Some(mc) = net::send::update_class(class, &pairs) {
                        e.post.push((net::send::rt_type(mc), 6 + pairs.len()));
                    }
                }
                // (lane n18) a queued application message waits in CZNetwork's list until the NEXT zNetUpdate's
                // zNetFlushMessages, before NetUpdate (zNetDme.cpp); one sent `now` is not modelled
                Some(net::record::Event::MsgOut { class, now: false, data, .. }) => {
                    pending.push((net::send::rt_type(class), 2 + data.len()));
                }
                Some(net::record::Event::MsgOut { .. }) => e.msgs += 1,
                _ => {}
            }
        } else if let Some(x) = rest.strip_prefix("call sceBInetRecvFrom(") {
            if x.split("-> ").nth(1).and_then(|y| y.split(' ').next()).and_then(|y| y.parse::<u32>().ok()).unwrap_or(0) > 0 {
                let Some(b) = queue.pop_front() else { continue };
                let is_key = b.len() == 80 && b[4..8] != [0, 0, 0, 0];
                e.rd.push(rd_of(&b));
                e.rd_rec.push((recv_ns.take().unwrap_or(0), rd_of(&b)));
                if is_key {
                    key_read = Some(ev.len() - 1);
                }
                let e = ev.last_mut().unwrap();
                if b.len() >= 8 && b[4..8] != [0, 0, 0, 0] {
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
    (ev, first.zip(base).zip(gap).map(|((a, b), c)| (a, b, c)))
}

/// (lane n16) Where DME queued its own records (`own`): at rt_p2p's poll after the latest connected data read before
/// the send (an answer to it), its object pass's full updates after that update's tNow. The record's instants: the
/// state machines that make these records (`net::client`) run on the send side, not here.
pub fn own_queues(ev: &mut [Ev], census: &[Interval]) {
    let read_before = |ev: &[Ev], top: usize, ns: i64| {
        // the flush holds a datagram 30 ms at most: within the two updates before; past them a game call's (zNetJoin's)
        (top.saturating_sub(2)..=top).rev().find(|&j| ev[j].rd_rec.iter().any(|(t, r)| matches!(r, Rd::Data { .. }) && *t < ns)).unwrap_or(top)
    };
    for u in 0..ev.len() {
        for (ns, ty, pre, post) in ev[u].own.clone() {
            // (lane n18) sent ahead of an ack this update's receive queued (a reliable read before it): queued before
            // that receive, in an earlier update (the host's 7800 sends the ClientUpdates and full updates DME queued
            // at 7797's read of the joiner's ClientUpdate, then the ack of 7800's read)
            let before_ack = ev[u].sends.iter().any(|s| s.3 && s.0 > ns && s.1 & 0x60 == 0x20)
                && ev[u].rd_rec.iter().any(|(t, r)| *t < ns && matches!(r, Rd::Data { flags, .. } if flags & 0x44 == 0x44));
            let q = if before_ack && u > 0 { read_before(ev, u - 1, ns) } else { read_before(ev, u, ns) };
            // a full update sent before its update's tNow was queued by an earlier update's object pass
            let early = census.get(u).and_then(|c| c.tnow_ns).is_some_and(|t| ns < t);
            let qp = if early && u > 0 { read_before(ev, u - 1, ns) } else { q };
            // (lane n18) the read that made the poll's records: the last one not a ping before the send
            let trigger = ev[q].rd_rec.iter().rposition(|(t, r)| (q < u || *t < ns) && matches!(r, Rd::Data { flags, .. } if *flags != 0xC1));
            let after = trigger.map_or(ev[q].rd_rec.len(), |i| i + 1);
            for &(len, pings) in &pre {
                ev[q].own_q.push(OwnQ { ty, pre: true, len, after, pings });
            }
            for &len in &post {
                ev[qp].own_q.push(OwnQ { ty, pre: false, len, after: 0, pings: 0 });
            }
            let at = if !pre.is_empty() { q } else { qp };
            if at < u {
                ev[at].own_later.push((ty, pre.iter().map(|x| x.0).chain(post.iter().copied()).sum()));
            }
        }
    }
}

/// How an update's net time was come by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// tNow from the model, the net time NetTime's over it.
    Made,
    /// tNow from the record (some of its reads not modelled), the net time NetTime's over it.
    Taken,
    /// Set by DME itself (JoinAccept, a ping re-base): the record's.
    DmeSet,
}

/// The model run update by update as the frames come.
pub struct Driver {
    census: Vec<Interval>,
    ev: Vec<Ev>,
    boot: (i64, i64, i64),
    c: Option<Census>,
    nt: NetTime,
    next: usize,
    /// Each frame's field and tasks visited.
    frames: Vec<(u32, u64)>,
    /// Each update's net time by field, and how.
    pub times: BTreeMap<u32, (u32, How)>,
    /// Updates whose made tNow is not the record's (the model wrong: counted, the made value kept).
    pub wrong: Vec<String>,
    /// Taken updates by the source that made them so.
    pub why: BTreeMap<String, u64>,
    /// The taken updates' fields and why.
    pub taken_at: Vec<(u32, Vec<String>)>,
    /// (lane n14) DME's seed array (`func_00616820`'s `setNewSeed`), made at the first update.
    pub seed: Option<Vec<u32>>,
    /// The RTC's time of day at RT's start (seconds: the port's `PLAT_CLOCK` modulo a day) and the platform's seed
    /// word (`z_ee_seed_word`: `0x9E3779B9 * (PLAT_NET_ID + 1)`).
    pub tod: u32,
    pub seed_word: u32,
    /// (lane n15) RT's reads as the harness made them (each datagram at the first update at or after its arrival),
    /// by field: lobby, voice, connected. Through `reads_through` an update's read counts are these, not the record's
    /// `call sceBInetRecvFrom` lines (which become the comparison: `reads_differ`).
    reads: BTreeMap<u32, (u32, u32, u32)>,
    /// (lane n16) The same reads as RT tells them apart, in order.
    rd: BTreeMap<u32, Vec<Rd>>,
    /// (lane n16) DME's ping timer (`data_00651184`: the net time of the last round), learned from the record's first
    /// ping request in a taken update.
    pub ping_round: Option<u32>,
    /// (lane n16) Connected updates made by the rt_udp model whose sends (count) are not the record's: taken.
    pub conn_differ: Vec<String>,
    /// (lane n16) Connected updates made whose sends' places (before or after tNow) are not the record's clock's.
    pub sends_placed: (usize, usize),
    pub reads_through: u32,
    pub reads_differ: Vec<String>,
    /// (lane n17) The sends of RT's flush in each connected update the model made, by the update's field (its `time
    /// net` line's): the send side's sends there ([`Resend`]), the record's `rt_comm_send_to` lines the comparison.
    pub flushes: BTreeMap<u32, Vec<net::rtconn::Sent>>,
}

impl Driver {
    /// From a clock record and its census.
    pub fn new(log: &str, census: &str) -> Option<Self> {
        Self::keyed(log, census, None)
    }

    /// (lane n16) With the software key pair: the record's datagrams decoded (DME's pings and own records told apart).
    pub fn keyed(log: &str, census: &str, key: Option<&net::crypt::KeyPair>) -> Option<Self> {
        let (mut ev, boot) = events(log, key);
        let mut census = net::census::parse(census);
        // (lane n18) DME's own pings before tNow: the record's tNow past their `nSent` reads
        for (e, iv) in ev.iter().zip(census.iter_mut()) {
            if let (Some(t), Some(old)) = (record_tnow(e), iv.tnow_ns)
                && t != old
                && t > old
            {
                let d = ((t - old) / READ_NS) as u32;
                iv.tnow_ns = Some(t);
                iv.after = iv.after.map(|a| a.saturating_sub(d));
            }
        }
        own_queues(&mut ev, &census);
        Some(Driver {
            census,
            ev,
            boot: boot?,
            c: None,
            nt: NetTime::default(),
            next: 0,
            frames: Vec::new(),
            times: BTreeMap::new(),
            wrong: Vec::new(),
            why: BTreeMap::new(),
            taken_at: Vec::new(),
            seed: None,
            tod: 0,
            seed_word: 0,
            reads: BTreeMap::new(),
            rd: BTreeMap::new(),
            ping_round: None,
            conn_differ: Vec::new(),
            sends_placed: (0, 0),
            reads_through: 0,
            reads_differ: Vec::new(),
            flushes: BTreeMap::new(),
        })
    }

    /// A frame ran: its field and the tasks its scheduler visited.
    pub fn frame(&mut self, field: u32, tasks: u64) {
        self.frames.push((field, tasks));
    }

    /// (lane n15) RT read one datagram (`bytes`) in the update at `field`.
    pub fn read(&mut self, field: u32, bytes: &[u8]) {
        self.rd.entry(field).or_default().push(rd_of(bytes));
        let r = self.reads.entry(field).or_default();
        if bytes.len() >= 8 && bytes[4..8] != [0, 0, 0, 0] {
            r.2 += 1;
        } else if lobby(bytes) {
            r.0 += 1;
        } else {
            r.1 += 1;
        }
    }

    /// The update `i`'s RT events: the record's, its reads the harness's through `reads_through`.
    fn ev_at(&mut self, i: usize) -> Ev {
        let mut e = self.ev.get(i).cloned().unwrap_or_default();
        let (Some(pv), Some(iv)) = (i.checked_sub(1).and_then(|j| self.census.get(j)), self.census.get(i)) else { return e };
        if iv.field > self.reads_through {
            return e;
        }
        e.rd = self.rd.range(pv.field + 1..=iv.field).flat_map(|(_, v)| v.iter().copied()).collect();
        let (mut l, mut v, mut c) = (0, 0, 0);
        for (_, r) in self.reads.range(pv.field + 1..=iv.field) {
            (l, v, c) = (l + r.0, v + r.1, c + r.2);
        }
        if (l, v, c) != (e.lobby_reads, e.voice_reads, e.conn_reads) && self.reads_differ.len() < 8 {
            self.reads_differ.push(format!(
                "update at {}: reads made (lobby, voice, connected) {:?}, the record's {:?}",
                iv.field,
                (l, v, c),
                (e.lobby_reads, e.voice_reads, e.conn_reads)
            ));
        }
        (e.lobby_reads, e.voice_reads, e.conn_reads) = (l, v, c);
        e
    }

    pub fn census(&self) -> &Census {
        self.c.as_ref().expect("an update run")
    }

    /// Every update through `field` whose frames have all run.
    pub fn upto(&mut self, field: u32) {
        let last = self.frames.last().map_or(0, |f| f.0);
        while self.next < self.census.len() && self.census[self.next].field <= field.min(last) {
            self.step();
        }
    }

    fn step(&mut self) {
        let i = self.next;
        self.next += 1;
        let iv = self.census[i].clone();
        let e = self.ev_at(i);
        let step = match i.checked_sub(1).map(|j| self.census[j].clone()) {
            None => {
                let (first, base, gap) = self.boot;
                let mut c = Census::new(first, base);
                // DME's seed at the read after the boot's gap (rt_mt's third: the connection's random words)
                self.seed = Some(c.dme_seed(gap, self.tod, self.seed_word));
                // rt_comm_metric_init: in the gap read's frame, a few reads after it (the seed's, DME's starts); its
                // second is a second away from any boundary the records test
                c.metric_init_at(gap + 3 * READ_NS);
                let s = c.first(iv.tnow_ns.expect("the first tNow"));
                self.c = Some(c);
                s
            }
            Some(pv) => {
                let tasks: u64 = self.frames.iter().filter(|(f, _)| pv.field < *f && *f <= iv.field).map(|x| x.1).sum();
                let nframes = self.frames.iter().filter(|(f, _)| pv.field < *f && *f <= iv.field).count() as u32;
                let c = self.c.as_mut().unwrap();
                // the menus' unconnected sends come after the update before; a lobby read answered at once (a server
                // response's info request, a refresh's server response) is DME's, in the update
                let replies = e.unc_sends.min(e.lobby_reads);
                let b = Between {
                    vsyncs: iv.field - pv.field,
                    frames: nframes,
                    tasks: tasks as u32,
                    sends: e.unc_sends - replies,
                    reads: e.lobby_reads + e.voice_reads,
                    replies,
                    voice_reads: e.voice_reads,
                };
                let mut other: Vec<(String, u32)> =
                    iv.reads.iter().filter(|(k, _)| !MODELLED.contains(&k.as_str())).map(|(k, v)| (k.clone(), *v)).collect();
                // a modelled source with more (or fewer) reads than the model's paths make: a path not modelled
                // (a retransmission timer's, the voice library's rarer ones), taken by the source's name
                let on = c.metric_on || b.reads > 0;
                let expect = [
                    ("rt_elapsed", b.sends + b.reads + b.replies + b.voice_reads + on as u32 + c.conn),
                    ("rt_local", 5),
                    ("voice_c20", 2 * b.voice_reads),
                    ("zvid", 2 * b.frames),
                    ("sched", 2 * b.tasks),
                ];
                for (k, n) in expect {
                    if iv.get(k) != n {
                        other.push((format!("{k} beyond the model"), iv.get(k).abs_diff(n)));
                    }
                }
                if e.conn_reads + e.conn_sends > 0 {
                    other.push(("connected datagrams (rt_udp's flush, receive, acks)".into(), e.conn_reads + e.conn_sends));
                }
                if e.spin_fields > 0 || iv.vsyncs != b.vsyncs {
                    other.push(("DME's blocking wait (connect, join)".into(), e.spin_fields));
                }
                // (lane n16) on a connection: rt_udp's reads from the model ([`net::rtconn`]) -- unless a path it does
                // not make is in the update (a blocking wait, the voice library's rarer reads, a site not RT's)
                let soft = |k: &str| CONN_SRC.contains(&k) || k.ends_with(" beyond the model") && !k.starts_with("voice") || k.starts_with("connected datagrams");
                let mut conn_made = None;
                // (lane n18: a burst of ping reads is no longer refused -- the host's 7797 reads the answers to the three
                // NewClient pings, each answer's callback as a lone one's once `ping_out` counts those pings)
                if c.conn_rt.is_some() && iv.spins == 0 && e.msgs == 0 && other.iter().all(|(k, _)| soft(k)) {
                    let mut c2 = c.clone();
                    let mut post = e.post.clone();
                    post.extend(e.own_q.iter().filter(|x| !x.pre).map(|x| (x.ty, x.len)));
                    let dispatch = e.own_q.iter().filter(|x| x.pre).map(|x| net::rtconn::Disp { ty: x.ty, len: x.len, after: x.after, pings: x.pings }).collect();
                    let u = ConnUpdate { reads: e.rd.clone(), unc_sends: b.sends, post, pings: 0, dispatch, start: e.start_msgs.clone() };
                    let b2 = Between { sends: 0, ..b.clone() };
                    let (nt, mut round) = (self.nt.clone(), self.ping_round);
                    let mut rule = |local: u32| {
                        let mut t = nt.clone();
                        t.update(local);
                        let now = t.current as u32;
                        match round {
                            Some(r) if r.wrapping_add(3000) < now => {
                                round = Some(now);
                                1
                            }
                            _ => 0,
                        }
                    };
                    let (s, out) = c2.update_conn(&b2, &u, &mut rule);
                    let rec: Vec<bool> = e.sends.iter().filter(|x| x.3).map(|x| Some(x.0) < iv.tnow_ns).collect();
                    let mine: Vec<bool> = out.iter().map(|x| x.pre).collect();
                    if rec.len() == mine.len() {
                        if rec == mine {
                            self.sends_placed.0 += 1;
                        } else {
                            self.sends_placed.1 += 1;
                        }
                        *c = c2;
                        self.ping_round = round;
                        conn_made = Some(s);
                        self.flushes.insert(iv.field, out);
                    } else if self.conn_differ.len() < 16 {
                        self.conn_differ.push(format!(
                            "update at {}: {} sends made, the record's {} (ring before {:?}, reads {:?})",
                            iv.field,
                            mine.len(),
                            rec.len(),
                            c.conn_rt.as_ref().map(|k| k.ring.iter().map(|m| (m.ty, m.seq, m.sends)).collect::<Vec<_>>()),
                            e.rd
                        ));
                    }
                }
                if let Some(s) = conn_made {
                    if Some(s.tnow_ns) != iv.tnow_ns {
                        self.wrong.push(format!(
                            "field {}: made tNow {} ({:+} us from the record's; connected)",
                            iv.field,
                            s.tnow_ns,
                            (s.tnow_ns - iv.tnow_ns.unwrap_or(0)) / READ_NS
                        ));
                    }
                    s
                } else if other.is_empty() && iv.spins == 0 {
                    let s = c.update(&b);
                    if Some(s.tnow_ns) != iv.tnow_ns {
                        self.wrong.push(format!(
                            "field {}: made tNow {} ({:+} us from the record's)",
                            iv.field,
                            s.tnow_ns,
                            (s.tnow_ns - iv.tnow_ns.unwrap_or(0)) / READ_NS
                        ));
                    }
                    s
                } else {
                    for (k, _) in &other {
                        *self.why.entry(k.clone()).or_default() += 1;
                    }
                    self.taken_at.push((iv.field, other.iter().map(|(k, v)| format!("{k}={v}")).collect()));
                    let r = (iv.tnow_ns.unwrap() - pv.tnow_ns.unwrap() - iv.vsyncs as i64 * FIELD_NS - iv.spins as i64 * SPIN_NS) / READ_NS;
                    let why: Vec<(&str, u32)> = other.iter().map(|(k, v)| (k.as_str(), *v)).collect();
                    // (lane n16) rt_udp's state follows the record's reads and sends, at their instants
                    let mut rt0 = c.rt.clone();
                    let st = c.update_taken(r, iv.vsyncs, iv.spins, iv.after.unwrap_or(3), iv.get("rt_metric") > 0, &why);
                    let mut evs: Vec<(i64, Option<Rd>, u8, u32)> = e.rd_rec.iter().map(|(ns, r)| (*ns, Some(*r), 0, 0)).collect();
                    // (the key exchange's datagrams are not followed: no update reads their timers)
                    evs.extend(e.sends.iter().filter(|x| x.3).map(|x| (x.0, None, x.1, x.2)));
                    evs.sort_by_key(|x| x.0);
                    if c.conn_rt.is_none() && e.conn_reads + e.conn_sends > 0 {
                        // (lane n29) rt_udp starts tLastRecv at the connection's making (rt_udp.c:679/1837): the first
                        // of the record's connected events here
                        let first = e.rd_rec.iter().map(|x| x.0).chain(e.sends.iter().filter(|x| x.3).map(|x| x.0)).min();
                        let t = rt0.clone().update(net::clock::cop0_count(first.unwrap_or(st.tnow_ns)));
                        c.conn_rt = Some(net::rtconn::RtConn { last_recv: t, ..net::rtconn::RtConn::default() });
                    }
                    for (ns, r, flags, seq) in evs {
                        let stamp = rt0.update(net::clock::cop0_count(ns));
                        match r {
                            Some(r @ Rd::Data { flags: 0xC1, len: 26 }) => {
                                c.ping_out = c.ping_out.saturating_sub(1);
                                if let Some(k) = c.conn_rt.as_mut() {
                                    k.record_read(stamp, r);
                                }
                            }
                            Some(r) => {
                                if let Some(k) = c.conn_rt.as_mut() {
                                    k.record_read(stamp, r);
                                }
                            }
                            None => {
                                if flags == 0xC1 && self.ev.get(i).is_some_and(|x| x.sends.iter().any(|y| y.0 == ns && y.4 == 1)) {
                                    // (lane n18) the round's time is the request's own (a blocking wait's update has no
                                    // `time net` line: the interval's is a later update's)
                                    let t = e.ping_req.iter().find(|x| x.0 == ns).map_or(iv.time, |x| x.1);
                                    self.ping_round = Some(t);
                                    c.ping_out += 1;
                                }
                                if let Some(k) = c.conn_rt.as_mut() {
                                    k.record_send(stamp, flags, seq, self.ev.get(i).is_some_and(|x| x.sends.iter().any(|y| y.0 == ns && y.4 == 3)));
                                }
                            }
                        }
                    }
                    // (lane n29) rt_udp's switch, its read at tNow's stamp (a few reads before it: the same millisecond
                    // but at a boundary): silence past 30 s, a close, a free
                    let tn = c.stamp_at(st.tnow_ns);
                    if let Some(k) = c.conn_rt.as_mut() {
                        let t = k.switch_reads().then_some(tn);
                        if k.switch(t) == net::rtconn::Switch::Closed {
                            c.left += 1;
                        }
                    }
                    // (lane n17) what DME queued here and the record sends later stays in the ring
                    if let Some(k) = c.conn_rt.as_mut() {
                        for &seq in &e.key_later {
                            k.state = 9;
                            k.ring.push(net::rtconn::RtMsg { ty: 0x44, seq, len: 64, sends: 0, stamp: (0, 0) });
                            k.next_seq = k.next_seq.max(seq.wrapping_add(1));
                        }
                        for &(ty, len) in e.msg_later.iter().chain(&e.own_later) {
                            let ty = ty | 0x40;
                            let seq = if ty & 4 != 0 {
                                let s = k.next_seq;
                                k.next_seq = k.next_seq.wrapping_add(1).max(1);
                                s
                            } else {
                                0
                            };
                            if ty & 1 != 0 {
                                k.reliable += 1;
                            }
                            if k.await_seq == 0 && ty & 4 != 0 {
                                k.await_seq = seq;
                            }
                            k.ring.push(net::rtconn::RtMsg { ty, seq, len, sends: 0, stamp: (0, 0) });
                        }
                    }
                    st
                }
            }
        };
        let made = self.c.as_ref().unwrap().last_made;
        self.nt.update(step.local);
        let how = if self.nt.current as u32 != iv.time {
            // DME's own: JoinAccept's NetResetTime, the master's ping re-base
            // (lane n18) a jump (JoinAccept's) leaves DME's ping timer in the old time, as it is: the next round when the
            // new time passes it by 3 s (the joiner's 7794 request at 73,896, JoinAccept to 71,765, the next 8104 at 76,908)
            self.nt.reset(iv.time as i32);
            How::DmeSet
        } else if made {
            How::Made
        } else {
            How::Taken
        };
        self.times.insert(iv.field, (self.nt.current as u32, how));
        // (lane n18) DME's 3 s rounds (func_0061BEE8: `data_00651184 + 3000 < CurrentNetTime` while the world is joined)
        // run whether or not a client is there to ping: the timer moves at every round. The host's starts at its
        // NetHostPeerToPeer (zNetJoin zeroes it: the round at once) -- chained from there, every request of the record
        // (7529, 7709, 7889, 8069) is a round
        let now = self.nt.current as u32;
        if e.host_connect {
            self.ping_round = Some(e.host_round.unwrap_or(now));
        } else if let Some(r) = self.ping_round
            && r.wrapping_add(3000) < now
        {
            self.ping_round = Some(now);
        }
        // DME's milestones take effect from the next update: the host's NetHostPeerToPeer (the voice library up and
        // joined, the endpoint's timer), a connection's first datagram read (rt_udp's timers), the joiner's connect
        // and join (a blocking wait's spin fields; one can run into the next update's interval)
        let c = self.c.as_mut().unwrap();
        if e.host_connect {
            (c.voice, c.conn) = (3, 1);
        }
        if e.conn_reads > 0 && c.conn == 1 {
            c.conn = 4;
        }
        if c.conn == 4 && c.conn_rt.is_none() {
            // (lane n29) tLastRecv started at the connection's making (rt_udp.c:679/1837): its first read is this update's
            let t = c.stamp_at(c.ns);
            c.conn_rt = Some(net::rtconn::RtConn { last_recv: t, ..net::rtconn::RtConn::default() });
        }
        let episode = e.spin_fields > 0 && i > 0 && self.ev.get(i - 1).is_none_or(|p| p.spin_fields == 0);
        if episode {
            if c.voice == 0 {
                (c.voice, c.conn) = (2, 4);
            } else {
                c.voice = 3;
            }
        }
    }

    /// The net time of the update at `field`, and how it was come by.
    pub fn time(&self, field: u32) -> Option<(u32, How)> {
        self.times.get(&field).copied()
    }

    /// Counts: made, taken, set by DME.
    pub fn counts(&self) -> (usize, usize, usize) {
        let n = |h: How| self.times.values().filter(|x| x.1 == h).count();
        (n(How::Made), n(How::Taken), n(How::DmeSet))
    }
}

/// (lane n17) The send side's event stream with RT's flush placed by the model: in a connected update the model made
/// ([`Driver::flushes`]) the record's connected `rt_comm_send_to` lines are dropped and the model's sends go in as
/// [`net::record::Event::Flush`] at their places -- before tNow and a ping's after the update's reads (before its
/// first `field out`), the object pass's after the `field out` whose queueing flushed them, the rest (the full
/// updates the pass queued) before its `time net`. Elsewhere (a taken update, past the front end) the record's sends.
#[derive(Default)]
pub struct Resend {
    /// Whether each of the record's `out` lines is connected (a session id), in order: tells the record's sends apart.
    out_conn: Vec<bool>,
    out_at: usize,
    /// The update being fed (its field) and the model's sends not yet placed in it; `None` when not the model's.
    at: Option<u32>,
    sends: VecDeque<net::rtconn::Sent>,
    outs: u32,
    /// The last update fed (its field): not fed twice.
    fed: Option<u32>,
    /// The record's connected sends dropped, the model's placed.
    pub dropped: usize,
    pub placed: usize,
}

impl Resend {
    /// Over the record's events (their `out` lines tell its sends apart).
    pub fn new(events: &[net::record::Event]) -> Self {
        let out_conn = events
            .iter()
            .filter_map(|e| match e {
                net::record::Event::Datagram(l) if l.dir == net::record::Dir::Out => Some(l.bytes.len() >= 8 && l.bytes[4..8] != [0, 0, 0, 0]),
                _ => None,
            })
            .collect();
        Resend { out_conn, ..Default::default() }
    }

    fn place(&mut self, upto: u32, field: u32, t: Option<u32>, out: &mut Vec<(net::record::Event, Option<u32>)>) {
        while self.sends.front().is_some_and(|s| s.post <= upto) {
            self.sends.pop_front();
            self.placed += 1;
            out.push((net::record::Event::Flush { field }, t));
        }
    }

    /// The events to run for the record's event `e` (its update's net time `t`), the model's [`Driver`] stepped
    /// through `e`'s field by the caller.
    pub fn feed(&mut self, d: &Driver, e: &net::record::Event, t: Option<u32>) -> Vec<(net::record::Event, Option<u32>)> {
        use net::record::Event;
        let f = e.field();
        if self.at.is_some_and(|a| a != f) {
            self.at = None;
        }
        if self.at.is_none()
            && !matches!(e, Event::Datagram(_))
            && self.fed != Some(f)
            && let Some(s) = d.flushes.get(&f)
        {
            self.at = Some(f);
            self.sends = s.iter().copied().collect();
            self.outs = 0;
            self.fed = Some(f);
            // (lane n18) zNetFlushMessages' sends come before the update's own events
            let mut out = Vec::new();
            while self.sends.front().is_some_and(|s| s.start) {
                self.sends.pop_front();
                self.placed += 1;
                out.push((Event::Flush { field: f }, t));
            }
            if !out.is_empty() {
                out.extend(self.feed(d, e, t));
                return out;
            }
        }
        let mut out = Vec::new();
        match e {
            Event::Send { .. } => {
                let conn = self.out_conn.get(self.out_at).copied().unwrap_or(false);
                self.out_at += 1;
                if conn && self.at.is_some() {
                    self.dropped += 1;
                    return out;
                }
            }
            Event::FieldOut { .. } | Event::MsgOut { .. } if self.at.is_some() => {
                self.place(self.outs, f, t, &mut out);
                out.push((e.clone(), t));
                self.outs += 1;
                self.place(self.outs, f, t, &mut out);
                return out;
            }
            Event::TimeNet { .. } if self.at.is_some() => {
                self.place(u32::MAX, f, t, &mut out);
                self.at = None;
            }
            _ => {}
        }
        out.push((e.clone(), t));
        out
    }
}

/// (lane n29) What rt_udp's silence comes to over a record's own clock ([`silence`]).
#[derive(Clone, Debug, Default)]
pub struct Silence {
    /// Each change the switch made: the update's field, the change, `tLastRecv`'s age (ms) at its tNow.
    pub changes: Vec<(u32, net::rtconn::Switch, u32)>,
    /// Updates with the connection made, the oldest `tLastRecv` (age, field) and the field of its last stamp.
    pub updates: usize,
    pub oldest: (u32, u32),
    pub last_stamp: u32,
    /// The intervals against the record's `time net` lines (each update's field is the line's, by order; the last
    /// interval, after the last line, has none: one more is whole).
    pub intervals: (usize, usize),
}

impl Silence {
    /// The updates whose tick closes the connection (event 6: rt_p2p's leave -> NetClientLeaves).
    pub fn leaves(&self) -> Vec<u32> {
        self.changes.iter().filter(|c| c.1 == net::rtconn::Switch::Closed).map(|c| c.0).collect()
    }
}

/// (lane n29) rt_udp's silence held against a LAN clock record (socom-port `PLAT_NET_CLOCK=2`): its connected
/// datagrams followed through `net::rtconn::RtConn` at their own instants (as [`Driver`]'s taken updates do: each read
/// and send at the record's clock, RT's stamp over it) and `func_0063F4C8`'s switch run at each update's tNow -- silent
/// past 30 s (state 2), closed (event 6: the peer's leave), freed. RT's stamp keeps 32-bit Count differences: every
/// read goes through ONE `Rt` in clock order (converted from the boot's alone the wraps of every 14.6 s gap are lost).
/// None: not a clock record. On ctc4/1 (the host gone after 15061): silent at 16855, closed at 16856 -- the record's own
/// leave (`[ai] o`, the remote SEAL's OnDeath) in that update.
pub fn silence(log: &str, key: Option<&net::crypt::KeyPair>) -> Option<Silence> {
    use net::rtconn::{RtConn, Switch};
    let (evs, boot) = events(log, key);
    let (first, base, _) = boot?;
    let mut rt = Census::new(first, base).rt;
    let mut at = |ns: i64| rt.update(net::clock::cop0_count(ns));
    let fields: Vec<u32> = log
        .lines()
        .filter(|l| l.starts_with("[net] ") && l.contains(" time net "))
        .filter_map(|l| l.split_whitespace().nth(1)?.parse().ok())
        .collect();
    let mut out = Silence { intervals: (evs.len(), fields.len()), ..Silence::default() };
    let mut conn: Option<RtConn> = None;
    type Item = (i64, Option<Rd>, u8, u32);
    let follow = |k: &mut RtConn, list: &[Item], at: &mut dyn FnMut(i64) -> (u32, u32), last: &mut u32, field: u32| {
        for &(ns, r, flags, seq) in list {
            let stamp = at(ns);
            let before = k.last_recv;
            match r {
                Some(r) => k.record_read(stamp, r),
                None => k.record_send(stamp, flags, seq, false),
            }
            if k.last_recv != before {
                *last = field;
            }
        }
    };
    for (i, e) in evs.iter().enumerate() {
        let field = fields.get(i).copied().unwrap_or(0);
        let mut ev: Vec<Item> = e.rd_rec.iter().map(|(ns, r)| (*ns, Some(*r), 0, 0)).collect();
        ev.extend(e.sends.iter().filter(|x| x.3).map(|x| (x.0, None, x.1, x.2)));
        ev.sort_by_key(|x| x.0);
        let tnow = record_tnow(e);
        // the switch runs before tNow (rt_p2p's tick); the object pass's sends come after it
        let (pre, post): (Vec<Item>, Vec<Item>) = ev.into_iter().partition(|x| tnow.is_none_or(|t| x.0 <= t));
        if conn.is_none() && e.conn_reads + e.conn_sends > 0 {
            // rt_udp starts tLastRecv at the connection's making (rt_udp.c:679/1837)
            let t = at(pre.first().or(post.first()).map_or(0, |x| x.0));
            conn = Some(RtConn { last_recv: t, ..RtConn::default() });
        }
        let Some(k) = conn.as_mut() else {
            for x in pre.iter().chain(&post) {
                at(x.0);
            }
            if let Some(t) = tnow {
                at(t);
            }
            continue;
        };
        follow(k, &pre, &mut at, &mut out.last_stamp, field);
        let Some(tn) = tnow else {
            follow(k, &post, &mut at, &mut out.last_stamp, field);
            continue;
        };
        out.updates += 1;
        let now = at(tn);
        let age = net::census::elapsed_ms(k.last_recv, now);
        if age > out.oldest.0 && k.state != 0 {
            out.oldest = (age, field);
        }
        let t = k.switch_reads().then_some(now);
        let sw = k.switch(t);
        if sw != Switch::Kept {
            out.changes.push((field, sw, age));
        }
        follow(k, &post, &mut at, &mut out.last_stamp, field);
    }
    Some(out)
}
