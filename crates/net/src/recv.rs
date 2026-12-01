//! The receive side (lane n3, milestone N3 step 1): one console taking in its peers' datagrams as the game's RT and
//! DME do, down to the bytes of each remote object and the application messages handed to the game's handlers.
//!
//! - **RT** (rt_udp.c `func_006404D8` -> `func_00641490`): a connection's datagram goes into its receive ring; a
//!   reliable one (type bit 2) by its sequence, a duplicate (`func_00641BA0`: at or before the last handed up, or
//!   already in the ring) not at all; a sequenced one (bit 1) older than the newest dropped. The ring is handed up in
//!   order (a reliable datagram only once its predecessor is). An ack-flagged datagram's appended records are never
//!   handed up (`func_006404D8` reads the ack and stops: [`crate::rt::Body::Ack`]); key datagrams set the connection's
//!   receive sequence (`func_00640940`: `nRecvSeq = pRecv->nSeq`).
//! - **DME** (dmemessage.c): column 3 (`func_0061ED48`) copies each field of a live object into its data and calls
//!   the class's update callback (`RemoteObjectUpdate`, dmelocal.c:1012) with the object's owner, the index and the
//!   field id -- an object not live here is walked over. Column 4 (`func_0061E8B8`) makes the object (or rewrites it
//!   whole): every field copied in, then `RemoteObjectCreation` for a new one, `RemoteObjectUpdate(.., -1)` otherwise;
//!   a full update naming this console as its creator is its own object come back and is counted over. Column 10
//!   (`func_0061E6A8`) frees one. Row 2 goes to the application's handler by its id ([`Event::Msg`]).
//!
//! What the game's callbacks then do with an object ([`Event::Update`]) is the game's (the remote SEAL:
//! `IncrementalUpdateRemoteSeal`); this module holds the bytes they read.

use crate::dme::{Dme, Record};
use crate::rt::{Body, Datagram};
use crate::{app, schema};
use std::collections::BTreeMap;

/// Each class's field offsets within its registered struct (the `NetObjectField` calls' second argument: the
/// structs in fts_net_seal.cpp:38-95, fts_net_persona.cpp:213, fts_net_blather.cpp:87, fts_net_grenade.cpp:99,
/// fts_net_game.cpp:128, fts_net_bomb.cpp:169, fts_net_platform.cpp:146), in registration order.
pub const OFFSETS: [&[usize]; 7] = [
    &[
        0x00, 0x04, 0x08, 0x64, 0x68, 0x6a, 0x6c, 0x6e, 0x70, 0x72, 0x7a, 0x7b, 0x7c, 0x7e, 0x7f, 0x80, 0x81, 0x82, 0x83,
        0x84, 0x85, 0x86, 0x87, 0x88, 0x76, 0x89, 0x8a, 0x66, 0x74, 0x0c, 0x10, 0x7d, 0x8b, 0x78, 0x14, 0x34, 0x34,
    ],
    &[0x00, 0x04, 0x08, 0x0c, 0x0e, 0x2e, 0x3e, 0x3f, 0x40, 0x41, 0x42, 0x43],
    &[0x00],
    &[0x00, 0x0c, 0x1a, 0x18],
    &[0x00, 0x08, 0x0c, 0x10, 0x18, 0x14, 0x16, 0x1c, 0x1d, 0x1e, 0x1f, 0x20, 0x21, 0x22, 0x42],
    &[0x00, 0x10, 0x0c, 0x0e],
    &[0x00, 0x04, 0x08, 0x0c, 0x0e, 0x10],
];

/// A field's byte range in its class's struct.
pub fn field_range(class: u8, field: u8) -> Option<std::ops::Range<usize>> {
    let c = schema::class(class)?;
    let off = *OFFSETS.get(class as usize)?.get(field as usize)?;
    Some(off..off + c.fields.get(field as usize)?.bytes())
}

/// Whether byte `i` of a class's struct is some field's (the bytes DME writes; the rest is the game's own).
pub fn registered(class: u8, i: usize) -> bool {
    schema::class(class).is_some_and(|c| (0..c.fields.len()).any(|f| field_range(class, f as u8).is_some_and(|r| r.contains(&i))))
}

/// A remote object as DME holds it (`DmeObjectData`): its class, owner and creator, and its data (`pNew`).
#[derive(Clone, Debug, PartialEq)]
pub struct Object {
    pub class: u8,
    pub owner: i32,
    pub creator: i32,
    pub name: [u8; 16],
    pub data: Vec<u8>,
    /// `pnSent`: the net time each field was last taken up.
    pub stamped: Vec<u32>,
}

impl Object {
    pub fn field(&self, field: u8) -> Option<&[u8]> {
        Some(&self.data[field_range(self.class, field)?])
    }
}

/// What the game is told, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// `RemoteObjectCreation(creator, index)`: the class's creation callback.
    Create { client: i32, index: u16 },
    /// `RemoteObjectUpdate(client, index, field)`: the class's update callback (`field` -1: every field).
    Update { client: i32, index: u16, field: i32 },
    /// An object freed (`func_0061E6A8`).
    Free { index: u16 },
    /// An application message handed to its handler.
    Msg(app::Msg),
    /// (lane n9) A client connected to the session (`func_00614B18` over ClientConnectsPacketHandler: its record
    /// marked connected, the world's client callback -> the game's connect callback, `zRemoteClientConnectsCallback`).
    ClientConnects { client: u8 },
    /// (lane n9) A client joined (ClientUpdatePacketHandler's first record of a client while this console's own
    /// state is 4 or 5 -> NetClientJoins -> the client event 0 -> `zRemoteClientJoinsCallback`); `valid` the
    /// session's valid clients then (`zNetGetValidGameClientCount`).
    ClientJoins { client: u8, valid: u32 },
}

/// A connection's receive state (`RT_UDP_CONN`'s `nRecvSeq`, `x80`, the receive ring's reliable entries).
#[derive(Debug, Default)]
struct Conn {
    recv_seq: Option<u32>,
    seq_newest: Option<u32>,
    held: BTreeMap<u32, Vec<Record>>,
}

/// One console's receiving half: its connections, DME's object table, the net time.
#[derive(Debug, Default)]
pub struct Receiver {
    /// This console's DME client index (a full update it created comes back to it as its own).
    pub my_client: Option<u8>,
    /// DME's `CurrentNetTime` (ms) as of the last `time net` line: what the handlers stamp.
    pub now: u32,
    pub objects: BTreeMap<u16, Object>,
    conns: BTreeMap<String, Conn>,
    /// Records handed up that this module does not act on, by kind (fragments, streams, DME's own bookkeeping).
    pub ignored: BTreeMap<String, usize>,
    /// Datagrams dropped as duplicates or late.
    pub dropped: usize,
    /// (lane n9) DME's client records as far as the game's callbacks read them: each remote client's
    /// (connected, joined) -- `bConnected` set by func_00614B18, `field_00` by NetClientJoins.
    pub clients: BTreeMap<u8, (bool, bool)>,
    /// (lane n9) This console's own client state (`pLocal + 20`: its ClientState reports, 4 joined, 5 the
    /// session's host).
    pub my_state: u8,
}

fn newer(a: u32, b: u32) -> bool {
    (a.wrapping_sub(b) as i32) > 0
}

impl Receiver {
    /// (lane n9) `zNetGetValidGameClientCount` (func_00623090): this console and every client connected.
    pub fn valid_clients(&self) -> u32 {
        1 + self.clients.values().filter(|c| c.0).count() as u32
    }

    /// (lane n9) What this console sends that DME's own state follows: its client index (its ClientConnects,
    /// its objects' creator byte) and its client state (its ClientState reports).
    pub fn sent(&mut self, recs: &[Record]) {
        for r in recs {
            match r {
                Record::Dme(Dme::FullUpdate(u)) => {
                    self.my_client.get_or_insert(u.head.creator);
                }
                Record::Dme(Dme::ClientConnects(c)) => {
                    self.my_client.get_or_insert(c.client);
                }
                Record::Dme(Dme::ClientState(c)) if Some(c.client) == self.my_client => self.my_state = c.state,
                _ => {}
            }
        }
    }

    /// A datagram from `peer`, decoded ([`crate::rt::Session::decode`]): what it hands the game, in order.
    pub fn datagram(&mut self, peer: &str, d: &Datagram) -> Vec<Event> {
        let c = self.conns.entry(peer.to_string()).or_default();
        let recs = match &d.body {
            Body::Key(_) => {
                // func_00640940: the first key on a connection sets its receive sequence
                if c.recv_seq.is_none() {
                    c.recv_seq = Some(d.seq);
                }
                return Vec::new();
            }
            Body::Dme(r) => r.clone(),
            // rt_p2p's own messages take their place in the reliable sequence and hand the game nothing
            Body::P2p(_) => Vec::new(),
            _ => return Vec::new(),
        };
        let ty = d.flags & 0x7F;
        let mut ready: Vec<Vec<Record>> = Vec::new();
        if ty & 4 != 0 {
            match c.recv_seq {
                Some(s) if !newer(d.seq, s) || c.held.contains_key(&d.seq) => {
                    self.dropped += 1;
                    return Vec::new();
                }
                Some(_) => {
                    c.held.insert(d.seq, recs);
                }
                None => {
                    c.recv_seq = Some(d.seq.wrapping_sub(1));
                    c.held.insert(d.seq, recs);
                }
            }
            while let Some(s) = c.recv_seq.map(|s| s.wrapping_add(1)) {
                let Some(r) = c.held.remove(&s) else { break };
                c.recv_seq = Some(s);
                ready.push(r);
            }
        } else {
            if ty & 2 != 0 {
                if c.seq_newest.is_some_and(|n| !newer(d.seq, n)) {
                    self.dropped += 1;
                    return Vec::new();
                }
                c.seq_newest = Some(d.seq);
            }
            ready.push(recs);
        }
        let mut out = Vec::new();
        for recs in ready {
            for r in &recs {
                self.record(r, &mut out);
            }
        }
        out
    }

    /// One record handed up (rt_table.c's dispatch by row and column).
    pub fn record(&mut self, r: &Record, out: &mut Vec<Event>) {
        match r {
            Record::App(m) => out.push(Event::Msg(m.clone())),
            Record::Dme(Dme::FieldUpdate(u)) => {
                let Some(o) = self.objects.get_mut(&u.index) else { return };
                for f in &u.fields {
                    let Some(rg) = field_range(o.class, f.field) else { return };
                    o.data[rg].copy_from_slice(&f.data);
                    if let Some(s) = o.stamped.get_mut(f.field as usize) {
                        *s = self.now;
                    }
                    out.push(Event::Update { client: o.owner, index: u.index, field: f.field as i32 });
                }
            }
            Record::Dme(Dme::FullUpdate(u)) => {
                let h = &u.head;
                let Some(c) = schema::class(h.class) else { return };
                if Some(h.creator) == self.my_client && !self.objects.contains_key(&h.index) {
                    // its own object come back (func_00616290 finds it by name): counted over
                    *self.ignored.entry("full update of an own object".into()).or_default() += 1;
                    return;
                }
                let new = !self.objects.contains_key(&h.index);
                let o = self.objects.entry(h.index).or_insert_with(|| Object {
                    class: h.class,
                    owner: 0,
                    creator: h.creator as i32,
                    name: [0; 16],
                    data: vec![0; c.size],
                    stamped: vec![0; c.fields.len()],
                });
                if o.data.len() != c.size {
                    o.data = vec![0; c.size];
                    o.stamped = vec![0; c.fields.len()];
                }
                o.owner = h.owner as i32;
                o.class = h.class;
                o.name = h.name.0;
                for f in u.fields() {
                    let rg = field_range(h.class, f.field).unwrap();
                    o.data[rg].copy_from_slice(&f.data);
                    o.stamped[f.field as usize] = self.now;
                }
                out.push(if new {
                    Event::Create { client: o.creator, index: h.index }
                } else {
                    Event::Update { client: o.creator, index: h.index, field: -1 }
                });
            }
            // (lane n9) a client's address and key: its record connected, once (func_00614B18 returns early
            // for a connected one)
            Record::Dme(Dme::ClientConnects(c)) => {
                if Some(c.client) == self.my_client {
                    return;
                }
                let e = self.clients.entry(c.client).or_default();
                if !e.0 {
                    e.0 = true;
                    out.push(Event::ClientConnects { client: c.client });
                }
            }
            // (lane n9) ClientUpdatePacketHandler: only while our own state is 4 or 5; a client's first record
            // joins it (NetClientJoins)
            Record::Dme(Dme::ClientUpdate(u)) => {
                if !(4..=5).contains(&self.my_state) || Some(u.client) == self.my_client {
                    return;
                }
                let e = self.clients.entry(u.client).or_default();
                if !e.1 {
                    e.1 = true;
                    let valid = self.valid_clients();
                    out.push(Event::ClientJoins { client: u.client, valid });
                }
            }
            Record::Dme(Dme::ObjectFree(i)) => {
                if self.objects.remove(i).is_some() {
                    out.push(Event::Free { index: *i });
                }
            }
            Record::Dme(d) => *self.ignored.entry(crate::dme::DME_NAMES[d.column() as usize].into()).or_default() += 1,
        }
    }
}

/// A `[net] F field in OBJ class C client K id I HEX` line (platform/net_trace.c: zNetRemoteObjectUpdateCallback's
/// entry; HEX the field's bytes, or the whole struct for id -1), or a `msg in NAME type T a A b B c C HEX` line
/// (a registered handler's entry, HEX the registered size's bytes).
#[derive(Clone, Debug, PartialEq)]
pub enum Seen {
    FieldIn { field: u32, index: u16, class: u8, client: i32, id: i32, hex: Vec<u8> },
    MsgIn { field: u32, ty: u8, hex: Vec<u8> },
}

impl Seen {
    pub fn field(&self) -> u32 {
        match self {
            Seen::FieldIn { field, .. } | Seen::MsgIn { field, .. } => *field,
        }
    }
}

pub fn seen(line: &str) -> Option<Seen> {
    let rest = line.strip_prefix("[net] ")?;
    let (field, rest) = rest.split_once(' ')?;
    let field: u32 = field.parse().ok()?;
    if let Some(r) = rest.strip_prefix("field in ") {
        let w: Vec<&str> = r.split(' ').collect();
        if w.len() < 8 || w[1] != "class" || w[3] != "client" || w[5] != "id" {
            return None;
        }
        return Some(Seen::FieldIn {
            field,
            index: w[0].parse::<i32>().ok()? as u16,
            class: w[2].parse().ok()?,
            client: w[4].parse().ok()?,
            id: w[6].parse().ok()?,
            hex: crate::record::hex(w[7])?,
        });
    }
    if let Some(r) = rest.strip_prefix("msg in ") {
        let (_, r) = r.split_once(" type ")?;
        let w: Vec<&str> = r.split(' ').collect();
        if w.len() < 7 {
            return None;
        }
        return Some(Seen::MsgIn { field, ty: w[0].parse().ok()?, hex: w.get(7).map_or(Some(Vec::new()), |h| crate::record::hex(h))? });
    }
    None
}

/// What a run of one instance's record came to.
#[derive(Debug, Default)]
pub struct Report {
    /// Datagrams received (`in` lines) and decoded.
    pub datagrams: usize,
    /// `field in` lines the record holds, and of them generated equal at their field.
    pub fields: usize,
    pub fields_equal: usize,
    /// `msg in` lines (the game's handlers: not the voice library's, not the lobby's), and equal.
    pub msgs: usize,
    pub msgs_equal: usize,
    /// Struct bytes of a whole-object line no field covers (the game's own members), not compared.
    pub unregistered: usize,
    /// Bytes a `msg in` line prints past the message the handler consumes (its registered size is larger).
    pub past_message: usize,
    pub divergences: Vec<String>,
}

/// One instance's record: every inbound datagram decoded and taken in, the game's view of each remote object and
/// message compared with the record's `field in` / `msg in` lines. `each` sees every event as it happens (the
/// remote SEAL's apply rides on it), with the receiver as it stands then.
/// One instance's `[net]` lines fed in order: the session's keys from what it sends, its inbound datagrams taken
/// in at RT's socket reads (the record's `sceBInetRecvFrom`; at their arrival, the `in` lines, 3,711 of the 6,865
/// `field in` lines held -- the control run in lane n3), the net time from `time net`.
pub struct Feed {
    pub session: crate::rt::Session,
    pub rx: Receiver,
    ins: std::collections::VecDeque<crate::record::Line>,
    pub datagrams: usize,
    pub problems: Vec<String>,
}

impl Feed {
    pub fn new(sw: crate::crypt::KeyPair) -> Self {
        Feed { session: crate::rt::Session::new(sw), rx: Receiver::default(), ins: Default::default(), datagrams: 0, problems: Vec::new() }
    }

    /// One line (any): the events it hands the game, with the field they happen at.
    pub fn line(&mut self, line: &str) -> Option<(u32, Vec<Event>)> {
        use crate::record::{self as rec, Dir};
        if !line.starts_with("[net] ") {
            return None;
        }
        match rec::event(line)? {
            rec::Event::TimeNet { time, .. } => self.rx.now = time,
            rec::Event::Datagram(l) if l.dir == Dir::In => self.ins.push_back(l),
            rec::Event::Datagram(l) => {
                // what this end sends: its keys for the session, its own objects' creator byte
                let Ok(d) = self.session.decode(l.peer(), &l.bytes) else {
                    self.problems.push(format!("field {}: a datagram sent that does not decode", l.field));
                    return None;
                };
                if let Body::Dme(recs) = &d.body {
                    self.rx.sent(recs);
                }
            }
            // RT reads the socket (func_00640408): the datagram goes in at the read, not at its arrival
            rec::Event::Recv { field, n } if n > 0 => {
                let Some(l) = self.ins.pop_front() else {
                    self.problems.push(format!("field {field}: a read the record shows no datagram for"));
                    return None;
                };
                if l.bytes.len() != n {
                    self.problems.push(format!("field {field}: the read ({n} bytes) is not the next in line"));
                }
                let Ok(d) = self.session.decode(l.peer(), &l.bytes) else {
                    self.problems.push(format!("field {field}: a datagram that does not decode"));
                    return None;
                };
                self.datagrams += 1;
                return Some((field, self.rx.datagram(l.peer(), &d)));
            }
            _ => {}
        }
        None
    }
}

pub fn run(text: &str, sw: crate::crypt::KeyPair, mut each: impl FnMut(u32, &Event, &Receiver)) -> Report {
    let mut feed = Feed::new(sw);
    let mut rep = Report::default();
    let mut want: Vec<Seen> = Vec::new();
    let mut got: Vec<Seen> = Vec::new();
    for line in text.lines() {
        if let Some(x) = seen(line) {
            want.push(x);
            continue;
        }
        let Some((field, events)) = feed.line(line) else { continue };
        let rx = &feed.rx;
        for e in events {
            each(field, &e, rx);
            match &e {
                // the trace prints at the update callback; a creation goes to the class's creation callback
                Event::Update { client, index, field: id } => {
                    let id = *id;
                    let o = &rx.objects[index];
                    let hex = if id < 0 { o.data.clone() } else { o.field(id as u8).unwrap().to_vec() };
                    got.push(Seen::FieldIn { field, index: *index, class: o.class, client: *client, id, hex });
                }
                Event::Msg(m) => {
                    let mut b = Vec::new();
                    m.put(&mut b);
                    got.push(Seen::MsgIn { field, ty: m.id(), hex: b });
                }
                _ => {}
            }
        }
    }
    rep.datagrams = feed.datagrams;
    rep.divergences.extend(feed.problems);
    // the voice library's Radio/Channel Status and the lobby's two reach their handlers by other paths
    want.retain(|w| !matches!(w, Seen::MsgIn { ty, .. } if *ty >= 24));
    got.retain(|w| !matches!(w, Seen::MsgIn { ty, .. } if *ty >= 24));
    rep.fields = want.iter().filter(|w| matches!(w, Seen::FieldIn { .. })).count();
    rep.msgs = want.len() - rep.fields;
    let (mut i, mut j) = (0, 0);
    while i < want.len() || j < got.len() {
        let (w, g) = (want.get(i), got.get(j));
        let eq = match (w, g) {
            (Some(Seen::FieldIn { field: f1, index: i1, class: c1, client: k1, id: d1, hex: h1 }),
             Some(Seen::FieldIn { field: f2, index: i2, class: c2, client: k2, id: d2, hex: h2 })) => {
                f1 == f2 && i1 == i2 && c1 == c2 && k1 == k2 && d1 == d2 && h1.len() == h2.len() && {
                    let mut ok = true;
                    for (b, (x, y)) in h1.iter().zip(h2).enumerate() {
                        if *d1 < 0 && !registered(*c1, b) {
                            rep.unregistered += 1;
                        } else if x != y {
                            ok = false;
                        }
                    }
                    ok
                }
            }
            (Some(Seen::MsgIn { field: f1, ty: t1, hex: h1 }), Some(Seen::MsgIn { field: f2, ty: t2, hex: h2 })) => {
                // the trace prints the registered size, which is not the handler's length: Wep Ammo PU registers more
                // than it consumes (the trace's tail is the datagram's next record), Wep PU less
                let n = h1.len().min(h2.len());
                rep.past_message += h1.len() - n;
                f1 == f2 && t1 == t2 && h1[..n] == h2[..n]
            }
            _ => false,
        };
        if eq {
            if matches!(w, Some(Seen::FieldIn { .. })) {
                rep.fields_equal += 1;
            } else {
                rep.msgs_equal += 1;
            }
            i += 1;
            j += 1;
            continue;
        }
        rep.divergences.push(format!("record {w:02x?}\n  generated {g:02x?}"));
        // resynchronise: skip whichever is earlier
        match (w, g) {
            (Some(a), Some(b)) if a.field() < b.field() => i += 1,
            (Some(a), Some(b)) if a.field() > b.field() => j += 1,
            (Some(_), Some(_)) => {
                i += 1;
                j += 1;
            }
            (Some(_), None) => i += 1,
            _ => j += 1,
        }
    }
    rep
}
